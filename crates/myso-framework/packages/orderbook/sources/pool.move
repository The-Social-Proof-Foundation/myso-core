// Copyright (c) Mysten Labs, Inc.
// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

/// Public-facing interface for the package.
module orderbook::pool;

use orderbook::{
    account::Account,
    balance_manager::{
        Self,
        BalanceManager,
        TradeProof,
        TradeCap,
        DepositCap,
        WithdrawCap
    },
    balances::{Self, Balances},
    big_vector::BigVector,
    book::{Self, Book},
    constants,
    myso_price::{Self, MySoPrice, OrderMySoPrice, emit_myso_price_added},
    ewma::{init_ewma_state, EWMAState},
    math,
    order::Order,
    order_info::{Self, OrderInfo},
    registry::{OrderbookAdminCap, Registry, FeeRecipient},
    state::{Self, State},
    vault::{Self, Vault, FlashLoan}
};
use std::type_name;
use myso::{
    balance::Balance,
    clock::Clock,
    coin::{Self, Coin},
    dynamic_field as df,
    event,
    vec_set::{Self, VecSet},
    versioned::{Self, Versioned}
};
use myso::myso::MYSO;
#[test_only]
use myso::test_scenario::{Self, Scenario};

use fun df::add as UID.add;
use fun df::borrow as UID.borrow;
use fun df::borrow_mut as UID.borrow_mut;
use fun df::exists_ as UID.exists_;

// === Errors ===
const EInvalidFee: u64 = 1;
const ESameBaseAndQuote: u64 = 2;
const EInvalidTickSize: u64 = 3;
const EInvalidLotSize: u64 = 4;
const EInvalidMinSize: u64 = 5;
const EInvalidQuantityIn: u64 = 6;
const EIneligibleReferencePool: u64 = 7;
const EInvalidOrderBalanceManager: u64 = 9;
const EIneligibleTargetPool: u64 = 10;
const EPackageVersionDisabled: u64 = 11;
const EMinimumQuantityOutNotMet: u64 = 12;
const EPoolNotRegistered: u64 = 14;
const EPoolCannotBeBothWhitelistedAndStable: u64 = 15;
const EInvalidEWMAAlpha: u64 = 17;
const EInvalidZScoreThreshold: u64 = 18;
const EInvalidAdditionalTakerFee: u64 = 19;

// === Structs ===
public struct Pool<phantom BaseAsset, phantom QuoteAsset> has key {
    id: UID,
    inner: Versioned,
}

public struct PoolInner<phantom BaseAsset, phantom QuoteAsset> has store {
    allowed_versions: VecSet<u64>,
    pool_id: ID,
    book: Book,
    state: State,
    vault: Vault<BaseAsset, QuoteAsset>,
    myso_price: MySoPrice,
    registered_pool: bool,
    /// Bound Social treasury identity; the payout wallet is resolved per transaction.
    ecosystem_treasury: ID,
}

public struct PoolCreated<phantom BaseAsset, phantom QuoteAsset> has copy, drop, store {
    pool_id: ID,
    taker_fee: u64,
    maker_fee: u64,
    /// Share of each fill's taker fee credited to the filled maker, scaled by 1e9.
    maker_rebate_share: u64,
    tick_size: u64,
    lot_size: u64,
    min_size: u64,
    whitelisted_pool: bool,
    treasury_address: address,
}

public struct BookParamsUpdated<phantom BaseAsset, phantom QuoteAsset> has copy, drop, store {
    pool_id: ID,
    tick_size: u64,
    lot_size: u64,
    min_size: u64,
    timestamp: u64,
}

/// Emitted once per trade that charged fees: the part of those fees not credited to makers,
/// paid to the ecosystem wallet in the same transaction.
public struct UnrebatedFeesAccrued has copy, drop {
    pool_id: ID,
    recipient: address,
    base_type: type_name::TypeName,
    quote_type: type_name::TypeName,
    base_amount: u64,
    quote_amount: u64,
    myso_amount: u64,
}

// === Public-Mutative Functions * POOL CREATION * ===
/// Create a new pool. The pool is registered in the registry.
/// Checks are performed to ensure the tick size, lot size,
/// and min size are valid.
/// The creation fee is transferred to the ecosystem treasury.
/// Returns the id of the pool created
public fun create_permissionless_pool<BaseAsset, QuoteAsset>(
    registry: &mut Registry,
    fee_route: &FeeRecipient,
    tick_size: u64,
    lot_size: u64,
    min_size: u64,
    creation_fee: Coin<MYSO>,
    ctx: &mut TxContext,
): ID {
    assert!(creation_fee.value() == constants::pool_creation_fee(), EInvalidFee);
    let base_type = type_name::with_defining_ids<BaseAsset>();
    let quote_type = type_name::with_defining_ids<QuoteAsset>();
    let whitelisted_pool = false;
    let stable_pool = registry.is_stablecoin(base_type) && registry.is_stablecoin(quote_type);

    create_pool<BaseAsset, QuoteAsset>(
        registry,
        fee_route,
        tick_size,
        lot_size,
        min_size,
        creation_fee,
        whitelisted_pool,
        stable_pool,
        ctx,
    )
}

// === Public-Mutative Functions * EXCHANGE * ===
/// Place a limit order. Quantity is in base asset terms.
/// `pay_with_myso` selects native MYSO or the asset the order receives.
public fun place_limit_order<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
    fee_route: &FeeRecipient,
    balance_manager: &mut BalanceManager,
    trade_proof: &TradeProof,
    client_order_id: u64,
    order_type: u8,
    self_matching_option: u8,
    price: u64,
    quantity: u64,
    is_bid: bool,
    pay_with_myso: bool,
    expire_timestamp: u64,
    clock: &Clock,
    ctx: &mut TxContext,
): OrderInfo {
    self.place_order_int(
        fee_route,
        balance_manager,
        trade_proof,
        client_order_id,
        order_type,
        self_matching_option,
        price,
        quantity,
        is_bid,
        pay_with_myso,
        expire_timestamp,
        clock,
        false,
        ctx,
    )
}

/// Place a market order. Quantity is in base asset terms. Calls
/// place_limit_order with
/// a price of MAX_PRICE for bids and MIN_PRICE for asks. Any quantity not
/// filled is cancelled.
public fun place_market_order<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
    fee_route: &FeeRecipient,
    balance_manager: &mut BalanceManager,
    trade_proof: &TradeProof,
    client_order_id: u64,
    self_matching_option: u8,
    quantity: u64,
    is_bid: bool,
    pay_with_myso: bool,
    clock: &Clock,
    ctx: &mut TxContext,
): OrderInfo {
    self.place_order_int(
        fee_route,
        balance_manager,
        trade_proof,
        client_order_id,
        constants::immediate_or_cancel(),
        self_matching_option,
        if (is_bid) constants::max_price() else constants::min_price(),
        quantity,
        is_bid,
        pay_with_myso,
        clock.timestamp_ms(),
        clock,
        true,
        ctx,
    )
}

/// Swap exact base quantity without needing a `balance_manager`.
/// MYSO quantity can be overestimated. Returns three `Coin` objects:
/// base, quote, and myso. Some base quantity may be left over, if the
/// input quantity is not divisible by lot size.
public fun swap_exact_base_for_quote<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
    fee_route: &FeeRecipient,
    base_in: Coin<BaseAsset>,
    myso_in: Coin<MYSO>,
    min_quote_out: u64,
    pay_with_myso: bool,
    clock: &Clock,
    ctx: &mut TxContext,
): (Coin<BaseAsset>, Coin<QuoteAsset>, Coin<MYSO>) {
    let quote_in = coin::zero(ctx);

    self.swap_exact_quantity(
        fee_route,
        base_in,
        quote_in,
        myso_in,
        min_quote_out,
        pay_with_myso,
        clock,
        ctx,
    )
}

/// Swap exact base for quote with a `balance_manager`.
/// `pay_with_myso` selects the fee asset. MYSO is charged only when that flag is true and the rounded fee is positive.
public fun swap_exact_base_for_quote_with_manager<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
    fee_route: &FeeRecipient,
    balance_manager: &mut BalanceManager,
    trade_cap: &TradeCap,
    deposit_cap: &DepositCap,
    withdraw_cap: &WithdrawCap,
    base_in: Coin<BaseAsset>,
    min_quote_out: u64,
    pay_with_myso: bool,
    clock: &Clock,
    ctx: &mut TxContext,
): (Coin<BaseAsset>, Coin<QuoteAsset>) {
    let quote_in = coin::zero(ctx);

    self.swap_exact_quantity_with_manager(
        fee_route,
        balance_manager,
        trade_cap,
        deposit_cap,
        withdraw_cap,
        base_in,
        quote_in,
        min_quote_out,
        pay_with_myso,
        clock,
        ctx,
    )
}

/// Swap exact quote quantity without needing a `balance_manager`.
/// MYSO quantity can be overestimated. Returns three `Coin` objects:
/// base, quote, and myso. Some quote quantity may be left over if the
/// input quantity is not divisible by lot size.
public fun swap_exact_quote_for_base<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
    fee_route: &FeeRecipient,
    quote_in: Coin<QuoteAsset>,
    myso_in: Coin<MYSO>,
    min_base_out: u64,
    pay_with_myso: bool,
    clock: &Clock,
    ctx: &mut TxContext,
): (Coin<BaseAsset>, Coin<QuoteAsset>, Coin<MYSO>) {
    let base_in = coin::zero(ctx);

    self.swap_exact_quantity(
        fee_route,
        base_in,
        quote_in,
        myso_in,
        min_base_out,
        pay_with_myso,
        clock,
        ctx,
    )
}

/// Swap exact quote for base with a `balance_manager`.
/// `pay_with_myso` selects the fee asset. MYSO is charged only when that flag is true and the rounded fee is positive.
public fun swap_exact_quote_for_base_with_manager<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
    fee_route: &FeeRecipient,
    balance_manager: &mut BalanceManager,
    trade_cap: &TradeCap,
    deposit_cap: &DepositCap,
    withdraw_cap: &WithdrawCap,
    quote_in: Coin<QuoteAsset>,
    min_base_out: u64,
    pay_with_myso: bool,
    clock: &Clock,
    ctx: &mut TxContext,
): (Coin<BaseAsset>, Coin<QuoteAsset>) {
    let base_in = coin::zero(ctx);

    self.swap_exact_quantity_with_manager(
        fee_route,
        balance_manager,
        trade_cap,
        deposit_cap,
        withdraw_cap,
        base_in,
        quote_in,
        min_base_out,
        pay_with_myso,
        clock,
        ctx,
    )
}

/// Swap exact quantity without needing a balance_manager.
public fun swap_exact_quantity<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
    fee_route: &FeeRecipient,
    base_in: Coin<BaseAsset>,
    quote_in: Coin<QuoteAsset>,
    myso_in: Coin<MYSO>,
    min_out: u64,
    pay_with_myso: bool,
    clock: &Clock,
    ctx: &mut TxContext,
): (Coin<BaseAsset>, Coin<QuoteAsset>, Coin<MYSO>) {
    let mut base_quantity = base_in.value();
    let quote_quantity = quote_in.value();
    assert!((base_quantity > 0) != (quote_quantity > 0), EInvalidQuantityIn);

    let is_bid = quote_quantity > 0;
    if (is_bid) {
        (base_quantity, _, _) =
            self.book_quantity_out(0, quote_quantity, pay_with_myso, clock);
    } else {
        base_quantity = base_quantity - base_quantity % self.load_inner().book.lot_size();
    };
    base_quantity = base_quantity - base_quantity % self.load_inner().book.lot_size();
    if (base_quantity < self.load_inner().book.min_size()) {
        return (base_in, quote_in, myso_in)
    };

    let mut temp_balance_manager = balance_manager::new(ctx);
    let trade_proof = temp_balance_manager.generate_proof_as_owner(ctx);
    temp_balance_manager.deposit(base_in, ctx);
    temp_balance_manager.deposit(quote_in, ctx);
    temp_balance_manager.deposit(myso_in, ctx);

    self.place_market_order(
        fee_route,
        &mut temp_balance_manager,
        &trade_proof,
        0,
        constants::self_matching_allowed(),
        base_quantity,
        is_bid,
        pay_with_myso,
        clock,
        ctx,
    );

    let base_out = temp_balance_manager.withdraw_all<BaseAsset>(ctx);
    let quote_out = temp_balance_manager.withdraw_all<QuoteAsset>(ctx);
    let myso_out = temp_balance_manager.withdraw_all<MYSO>(ctx);

    if (is_bid) {
        assert!(base_out.value() >= min_out, EMinimumQuantityOutNotMet);
    } else {
        assert!(quote_out.value() >= min_out, EMinimumQuantityOutNotMet);
    };

    temp_balance_manager.delete();

    (base_out, quote_out, myso_out)
}

/// Swap exact quantity with a `balance_manager`.
/// `pay_with_myso` selects the fee asset. MYSO is charged only when that flag is true and the rounded fee is positive.
public fun swap_exact_quantity_with_manager<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
    fee_route: &FeeRecipient,
    balance_manager: &mut BalanceManager,
    trade_cap: &TradeCap,
    deposit_cap: &DepositCap,
    withdraw_cap: &WithdrawCap,
    base_in: Coin<BaseAsset>,
    quote_in: Coin<QuoteAsset>,
    min_out: u64,
    pay_with_myso: bool,
    clock: &Clock,
    ctx: &mut TxContext,
): (Coin<BaseAsset>, Coin<QuoteAsset>) {
    let mut adjusted_base_quantity = base_in.value();
    let base_quantity = base_in.value();
    let quote_quantity = quote_in.value();
    assert!((adjusted_base_quantity > 0) != (quote_quantity > 0), EInvalidQuantityIn);

    let is_bid = quote_quantity > 0;
    if (is_bid) {
        (adjusted_base_quantity, _, _) =
            self.book_quantity_out(0, quote_quantity, pay_with_myso, clock);
    } else {
        adjusted_base_quantity =
            adjusted_base_quantity - adjusted_base_quantity % self.load_inner().book.lot_size();
    };
    if (adjusted_base_quantity < self.load_inner().book.min_size()) {
        return (base_in, quote_in)
    };

    balance_manager.deposit_with_cap(deposit_cap, base_in, ctx);
    balance_manager.deposit_with_cap(deposit_cap, quote_in, ctx);
    let trade_proof = balance_manager.generate_proof_as_trader(trade_cap, ctx);
    let order_info = self.place_market_order(
        fee_route,
        balance_manager,
        &trade_proof,
        0,
        constants::self_matching_allowed(),
        adjusted_base_quantity,
        is_bid,
        pay_with_myso,
        clock,
        ctx,
    );

    let output_fee = if (order_info.fee_is_myso()) {
        0
    } else {
        order_info.paid_fees()
    };
    let (base_out_quantity, quote_out_quantity) = if (is_bid) {
        let quote_left = quote_quantity - order_info.cumulative_quote_quantity();
        (order_info.executed_quantity() - output_fee, quote_left)
    } else {
        let base_left = base_quantity - order_info.executed_quantity();
        (base_left, order_info.cumulative_quote_quantity() - output_fee)
    };

    let base_out = if (base_out_quantity > 0) {
        balance_manager.withdraw_with_cap(withdraw_cap, base_out_quantity, ctx)
    } else {
        coin::zero(ctx)
    };
    let quote_out = if (quote_out_quantity > 0) {
        balance_manager.withdraw_with_cap(withdraw_cap, quote_out_quantity, ctx)
    } else {
        coin::zero(ctx)
    };

    if (is_bid) {
        assert!(base_out.value() >= min_out, EMinimumQuantityOutNotMet);
    } else {
        assert!(quote_out.value() >= min_out, EMinimumQuantityOutNotMet);
    };

    (base_out, quote_out)
}

/// Modifies an order given order_id and new_quantity.
/// New quantity must be less than the original quantity and more
/// than the filled quantity. Order must not have already expired.
public fun modify_order<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
    balance_manager: &mut BalanceManager,
    trade_proof: &TradeProof,
    order_id: u128,
    new_quantity: u64,
    clock: &Clock,
    ctx: &TxContext,
) {
    let previous_quantity = self.get_order(order_id).quantity();

    let self = self.load_inner_mut();
    let (cancel_quantity, order) = self
        .book
        .modify_order(order_id, new_quantity, clock.timestamp_ms());
    assert!(order.balance_manager_id() == balance_manager.id(), EInvalidOrderBalanceManager);
    let (settled, owed) = self
        .state
        .process_modify(
            balance_manager.id(),
            cancel_quantity,
            order,
            self.pool_id,
            ctx,
        );
    self.vault.settle_balance_manager(settled, owed, balance_manager, trade_proof);

    order.emit_order_modified(
        self.pool_id,
        previous_quantity,
        ctx.sender(),
        clock.timestamp_ms(),
    );
}

/// Cancel an order. The order must be owned by the balance_manager.
/// The order is removed from the book and the balance_manager's open orders.
/// The balance_manager's balance is updated with the order's remaining
/// quantity.
/// Order canceled event is emitted.
public fun cancel_order<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
    balance_manager: &mut BalanceManager,
    trade_proof: &TradeProof,
    order_id: u128,
    clock: &Clock,
    ctx: &TxContext,
) {
    let self = self.load_inner_mut();
    let mut order = self.book.cancel_order(order_id);
    assert!(order.balance_manager_id() == balance_manager.id(), EInvalidOrderBalanceManager);
    let (settled, owed) = self
        .state
        .process_cancel(&mut order, balance_manager.id(), self.pool_id, ctx);
    self.vault.settle_balance_manager(settled, owed, balance_manager, trade_proof);

    order.emit_order_canceled(
        self.pool_id,
        ctx.sender(),
        clock.timestamp_ms(),
    );
}

/// Cancel multiple orders within a vector. The orders must be owned by the
/// balance_manager.
/// The orders are removed from the book and the balance_manager's open orders.
/// Order canceled events are emitted.
/// If any order fails to cancel, no orders will be cancelled.
public fun cancel_orders<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
    balance_manager: &mut BalanceManager,
    trade_proof: &TradeProof,
    order_ids: vector<u128>,
    clock: &Clock,
    ctx: &TxContext,
) {
    let mut i = 0;
    let num_orders = order_ids.length();
    while (i < num_orders) {
        let order_id = order_ids[i];
        self.cancel_order(balance_manager, trade_proof, order_id, clock, ctx);
        i = i + 1;
    }
}

/// Cancel all open orders placed by the balance manager in the pool.
public fun cancel_all_orders<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
    balance_manager: &mut BalanceManager,
    trade_proof: &TradeProof,
    clock: &Clock,
    ctx: &TxContext,
) {
    let inner = self.load_inner_mut();
    let mut open_orders = vector[];
    if (inner.state.account_exists(balance_manager.id())) {
        open_orders = inner.state.account(balance_manager.id()).open_orders().into_keys();
    };

    let mut i = 0;
    let num_orders = open_orders.length();
    while (i < num_orders) {
        let order_id = open_orders[i];
        self.cancel_order(balance_manager, trade_proof, order_id, clock, ctx);
        i = i + 1;
    }
}

/// Withdraw settled amounts to the `balance_manager`.
public fun withdraw_settled_amounts<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
    balance_manager: &mut BalanceManager,
    trade_proof: &TradeProof,
) {
    let self = self.load_inner_mut();
    let (settled, owed) = self.state.withdraw_settled_amounts(balance_manager.id());
    self.vault.settle_balance_manager(settled, owed, balance_manager, trade_proof);
}

/// Withdraw settled amounts permissionlessly to the `balance_manager`.
public fun withdraw_settled_amounts_permissionless<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
    balance_manager: &mut BalanceManager,
) {
    let self = self.load_inner_mut();
    let (settled, owed) = self.state.withdraw_settled_amounts(balance_manager.id());
    self.vault.settle_balance_manager_permissionless(settled, owed, balance_manager);
}

// === Public-Mutative Functions * FLASHLOAN * ===
/// Borrow base assets from the Pool. A hot potato is returned,
/// forcing the borrower to return the assets within the same transaction.
public fun borrow_flashloan_base<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
    base_amount: u64,
    ctx: &mut TxContext,
): (Coin<BaseAsset>, FlashLoan) {
    let self = self.load_inner_mut();
    self.vault.borrow_flashloan_base(self.pool_id, base_amount, ctx)
}

/// Borrow quote assets from the Pool. A hot potato is returned,
/// forcing the borrower to return the assets within the same transaction.
public fun borrow_flashloan_quote<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
    quote_amount: u64,
    ctx: &mut TxContext,
): (Coin<QuoteAsset>, FlashLoan) {
    let self = self.load_inner_mut();
    self.vault.borrow_flashloan_quote(self.pool_id, quote_amount, ctx)
}

/// Return the flashloaned base assets to the Pool.
/// FlashLoan object will only be unwrapped if the assets are returned,
/// otherwise the transaction will fail.
public fun return_flashloan_base<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
    coin: Coin<BaseAsset>,
    flash_loan: FlashLoan,
) {
    let self = self.load_inner_mut();
    self.vault.return_flashloan_base(self.pool_id, coin, flash_loan);
}

/// Return the flashloaned quote assets to the Pool.
/// FlashLoan object will only be unwrapped if the assets are returned,
/// otherwise the transaction will fail.
public fun return_flashloan_quote<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
    coin: Coin<QuoteAsset>,
    flash_loan: FlashLoan,
) {
    let self = self.load_inner_mut();
    self.vault.return_flashloan_quote(self.pool_id, coin, flash_loan);
}

// === Public-Mutative Functions * OPERATIONAL * ===

/// Adds a price point along with a timestamp to the myso price.
/// Allows for the calculation of myso price per base asset.
public fun add_myso_price_point<BaseAsset, QuoteAsset, ReferenceBaseAsset, ReferenceQuoteAsset>(
    target_pool: &mut Pool<BaseAsset, QuoteAsset>,
    reference_pool: &Pool<ReferenceBaseAsset, ReferenceQuoteAsset>,
    clock: &Clock,
) {
    assert!(
        reference_pool.whitelisted() && reference_pool.registered_pool(),
        EIneligibleReferencePool,
    );
    let reference_pool_price = reference_pool.mid_price(clock);

    let target_pool = target_pool.load_inner_mut();
    let reference_base_type = type_name::with_defining_ids<ReferenceBaseAsset>();
    let reference_quote_type = type_name::with_defining_ids<ReferenceQuoteAsset>();
    let target_base_type = type_name::with_defining_ids<BaseAsset>();
    let target_quote_type = type_name::with_defining_ids<QuoteAsset>();
    let myso_type = type_name::with_defining_ids<MYSO>();
    let timestamp = clock.timestamp_ms();

    assert!(
        reference_base_type == myso_type || reference_quote_type == myso_type,
        EIneligibleTargetPool,
    );

    let reference_myso_is_base = reference_base_type == myso_type;
    let reference_other_type = if (reference_myso_is_base) {
        reference_quote_type
    } else {
        reference_base_type
    };
    let reference_other_is_target_base = reference_other_type == target_base_type;
    let reference_other_is_target_quote = reference_other_type == target_quote_type;
    assert!(
        reference_other_is_target_base || reference_other_is_target_quote,
        EIneligibleTargetPool,
    );

    // For MYSO/USDC pool, reference_myso_is_base is true, MYSO per USDC is
    // reference_pool_price
    // For USDC/MYSO pool, reference_myso_is_base is false, USDC per MYSO is
    // reference_pool_price
    let myso_per_reference_other_price = if (reference_myso_is_base) {
        math::div(1_000_000_000, reference_pool_price)
    } else {
        reference_pool_price
    };

    // For USDC/MYSO pool, reference_other_is_target_base is true, add price
    // point to myso per base
    // For MYSO/USDC pool, reference_other_is_target_base is false, add price
    // point to myso per quote
    target_pool
        .myso_price
        .add_price_point(
            myso_per_reference_other_price,
            timestamp,
            reference_other_is_target_base,
        );
    emit_myso_price_added(
        myso_per_reference_other_price,
        timestamp,
        reference_other_is_target_base,
        reference_pool.load_inner().pool_id,
        target_pool.pool_id,
    );
}

// === Public-Mutative Functions * ADMIN * ===
/// Create a new pool. The pool is registered in the registry.
/// Checks are performed to ensure the tick size, lot size, and min size are
/// valid.
/// Returns the id of the pool created
public fun create_pool_admin<BaseAsset, QuoteAsset>(
    registry: &mut Registry,
    fee_route: &FeeRecipient,
    tick_size: u64,
    lot_size: u64,
    min_size: u64,
    whitelisted_pool: bool,
    stable_pool: bool,
    _cap: &OrderbookAdminCap,
    ctx: &mut TxContext,
): ID {
    let creation_fee = coin::zero(ctx);
    create_pool<BaseAsset, QuoteAsset>(
        registry,
        fee_route,
        tick_size,
        lot_size,
        min_size,
        creation_fee,
        whitelisted_pool,
        stable_pool,
        ctx,
    )
}

/// Unregister a pool in case it needs to be redeployed.
public fun unregister_pool_admin<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
    registry: &mut Registry,
    _cap: &OrderbookAdminCap,
) {
    let self = self.load_inner_mut();
    assert!(self.registered_pool, EPoolNotRegistered);
    self.registered_pool = false;
    registry.unregister_pool<BaseAsset, QuoteAsset>();
}

/// Takes the registry and updates the allowed version within pool
/// Only admin can update the allowed versions
/// This function does not have version restrictions
public fun update_allowed_versions<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
    registry: &Registry,
    _cap: &OrderbookAdminCap,
) {
    let allowed_versions = registry.allowed_versions();
    let inner: &mut PoolInner<BaseAsset, QuoteAsset> = self.inner.load_value_mut();
    inner.allowed_versions = allowed_versions;
}

/// Takes the registry and updates the allowed version within pool
/// Permissionless equivalent of `update_allowed_versions`
/// This function does not have version restrictions
public fun update_pool_allowed_versions<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
    registry: &Registry,
) {
    let allowed_versions = registry.allowed_versions();
    let inner: &mut PoolInner<BaseAsset, QuoteAsset> = self.inner.load_value_mut();
    inner.allowed_versions = allowed_versions;
}

/// Adjust the tick size of the pool. Only admin can adjust the tick size.
public fun adjust_tick_size_admin<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
    new_tick_size: u64,
    _cap: &OrderbookAdminCap,
    clock: &Clock,
) {
    let self = self.load_inner_mut();
    assert!(new_tick_size > 0, EInvalidTickSize);
    assert!(math::is_power_of_ten(new_tick_size), EInvalidTickSize);
    self.book.set_tick_size(new_tick_size);

    event::emit(BookParamsUpdated<BaseAsset, QuoteAsset> {
        pool_id: self.pool_id,
        tick_size: self.book.tick_size(),
        lot_size: self.book.lot_size(),
        min_size: self.book.min_size(),
        timestamp: clock.timestamp_ms(),
    });
}

/// Adjust and lot size and min size of the pool. New lot size must be smaller
/// than current lot size. Only admin can adjust the min size and lot size.
public fun adjust_min_lot_size_admin<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
    new_lot_size: u64,
    new_min_size: u64,
    _cap: &OrderbookAdminCap,
    clock: &Clock,
) {
    let self = self.load_inner_mut();
    let lot_size = self.book.lot_size();
    assert!(new_lot_size > 0, EInvalidLotSize);
    assert!(lot_size % new_lot_size == 0, EInvalidLotSize);
    assert!(math::is_power_of_ten(new_lot_size), EInvalidLotSize);
    assert!(new_min_size > 0, EInvalidMinSize);
    assert!(new_min_size % new_lot_size == 0, EInvalidMinSize);
    assert!(math::is_power_of_ten(new_min_size), EInvalidMinSize);
    self.book.set_lot_size(new_lot_size);
    self.book.set_min_size(new_min_size);

    event::emit(BookParamsUpdated<BaseAsset, QuoteAsset> {
        pool_id: self.pool_id,
        tick_size: self.book.tick_size(),
        lot_size: self.book.lot_size(),
        min_size: self.book.min_size(),
        timestamp: clock.timestamp_ms(),
    });
}

/// Schedule this pool's taker fee for the next epoch. Bounded by the pool class:
/// 1-10 bps for volatile pools, 0.1-1 bps for stable pools. Whitelisted pools stay free.
public fun set_taker_fee_admin<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
    _cap: &OrderbookAdminCap,
    taker_fee: u64,
    ctx: &TxContext,
) {
    let self = self.load_inner_mut();
    self.state.set_next_taker_fee(self.pool_id, taker_fee, ctx);
}

/// Schedule the share of each fill's taker fee that this pool credits to the filled
/// maker, starting next epoch. Scaled by 1e9 and bounded to 50%-90%.
public fun set_maker_rebate_share_admin<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
    _cap: &OrderbookAdminCap,
    maker_rebate_share: u64,
    ctx: &TxContext,
) {
    let self = self.load_inner_mut();
    self.state.set_next_maker_rebate_share(self.pool_id, maker_rebate_share, ctx);
}

/// Enable the EWMA state for the pool. This allows the pool to use
/// the EWMA state for volatility calculations and additional taker fees.
public fun enable_ewma_state<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
    _cap: &OrderbookAdminCap,
    enable: bool,
    clock: &Clock,
    ctx: &mut TxContext,
) {
    let _ = self.load_inner_mut();
    let ewma_state = self.update_ewma_state(clock, ctx);
    if (enable) {
        ewma_state.enable();
    } else {
        ewma_state.disable();
    }
}

/// Set the EWMA parameters for the pool.
/// Only admin can set the parameters.
public fun set_ewma_params<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
    _cap: &OrderbookAdminCap,
    alpha: u64,
    z_score_threshold: u64,
    additional_taker_fee: u64,
    clock: &Clock,
    ctx: &mut TxContext,
) {
    assert!(alpha <= constants::max_ewma_alpha(), EInvalidEWMAAlpha);
    assert!(z_score_threshold <= constants::max_z_score_threshold(), EInvalidZScoreThreshold);
    assert!(
        additional_taker_fee <= constants::max_additional_taker_fee(),
        EInvalidAdditionalTakerFee,
    );
    let _ = self.load_inner_mut();
    let ewma_state = self.update_ewma_state(clock, ctx);
    ewma_state.set_alpha(alpha);
    ewma_state.set_z_score_threshold(z_score_threshold);
    ewma_state.set_additional_taker_fee(additional_taker_fee);
}

// === Public-View Functions ===
/// Accessor to check if the pool is whitelisted.
public fun whitelisted<BaseAsset, QuoteAsset>(self: &Pool<BaseAsset, QuoteAsset>): bool {
    self.load_inner().state.governance().whitelisted()
}

/// Accessor to check if the pool is a stablecoin pool.
public fun stable_pool<BaseAsset, QuoteAsset>(self: &Pool<BaseAsset, QuoteAsset>): bool {
    self.load_inner().state.governance().stable()
}

public fun registered_pool<BaseAsset, QuoteAsset>(self: &Pool<BaseAsset, QuoteAsset>): bool {
    self.load_inner().registered_pool
}

/// Taker fee a fill in this transaction would charge: the pool's fee for this
/// epoch (including a scheduled change at an epoch boundary) plus the EWMA add-on.
/// A whitelisted pool stays at zero, so the add-on cannot create a fee.
fun execution_taker_fee<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
    clock: &Clock,
    ctx: &TxContext,
): u64 {
    let base_fee = {
        let gov = self.load_inner().state.governance();
        if (gov.whitelisted()) {
            return 0
        };
        let params = if (gov.epoch() == ctx.epoch()) {
            gov.trade_params()
        } else {
            gov.next_trade_params()
        };
        params.taker_fee()
    };
    let ewma = if (self.id.exists_(constants::ewma_df_key())) {
        self.load_ewma_state()
    } else {
        init_ewma_state(ctx)
    };
    ewma.preview(clock, ctx).apply_taker_penalty(base_fee, ctx)
}

/// Dry run to determine the quote quantity out for a given base quantity.
/// Uses MYSO token as fee. The MYSO amount is the fee this trader would pay
/// in this transaction.
public fun get_quote_quantity_out<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
    base_quantity: u64,
    clock: &Clock,
    ctx: &TxContext,
): (u64, u64, u64) {
    self.get_quantity_out(base_quantity, 0, clock, ctx)
}

/// Dry run to determine the base quantity out for a given quote quantity.
/// Uses MYSO token as fee.
public fun get_base_quantity_out<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
    quote_quantity: u64,
    clock: &Clock,
    ctx: &TxContext,
): (u64, u64, u64) {
    self.get_quantity_out(0, quote_quantity, clock, ctx)
}

/// Dry run to determine the quote quantity out for a given base quantity.
/// Fees are deducted from the received quote.
public fun get_quote_quantity_out_trading_asset_fee<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
    base_quantity: u64,
    clock: &Clock,
    ctx: &TxContext,
): (u64, u64, u64) {
    self.get_quantity_out_trading_asset_fee(base_quantity, 0, clock, ctx)
}

/// Dry run to determine the base quantity out for a given quote quantity.
/// Fees are deducted from the received base.
public fun get_base_quantity_out_trading_asset_fee<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
    quote_quantity: u64,
    clock: &Clock,
    ctx: &TxContext,
): (u64, u64, u64) {
    self.get_quantity_out_trading_asset_fee(0, quote_quantity, clock, ctx)
}

/// Dry run to determine the quantity out for a given base or quote quantity.
/// Only one out of base or quote quantity should be non-zero.
/// Returns the (base_quantity_out, quote_quantity_out, myso_quantity_required)
/// Uses MYSO token as fee. The third value is the MYSO this trader would owe
/// in this transaction, after the EWMA add-on and any epoch change.
public fun get_quantity_out<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
    base_quantity: u64,
    quote_quantity: u64,
    clock: &Clock,
    ctx: &TxContext,
): (u64, u64, u64) {
    let (first, second, _) = self.book_quantity_out(base_quantity, quote_quantity, true, clock);
    let (filled_base, filled_quote) =
        filled_amounts(base_quantity, quote_quantity, first, second);
    let fee = self.execution_taker_fee(clock, ctx);
    let myso = if (fee == 0 || self.whitelisted()) {
        0
    } else {
        let price = self.load_inner().myso_price.get_order_myso_price(false);
        let mut notional = price.fee_quantity(filled_base, filled_quote, quote_quantity > 0);
        notional.apply_fee_rate(fee, false);
        notional.myso()
    };
    (first, second, myso)
}

fun filled_amounts(
    base_quantity: u64,
    quote_quantity: u64,
    first: u64,
    second: u64,
): (u64, u64) {
    let is_bid = quote_quantity > 0;
    if (is_bid) {
        let filled_quote = if (quote_quantity > second) {
            quote_quantity - second
        } else {
            0
        };
        (first, filled_quote)
    } else {
        let filled_base = if (base_quantity > first) {
            base_quantity - first
        } else {
            0
        };
        (filled_base, second)
    }
}

/// Match against the book. A MYSO price is read only when this order pays a native MYSO fee.
fun book_quantity_out<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
    base_quantity: u64,
    quote_quantity: u64,
    pay_with_myso: bool,
    clock: &Clock,
): (u64, u64, u64) {
    let charge_myso = pay_with_myso && !self.whitelisted();
    let inner = self.load_inner();
    let taker_fee = if (charge_myso) {
        inner.state.governance().trade_params().taker_fee()
    } else {
        0
    };
    let myso_price = if (charge_myso) {
        inner.myso_price.get_order_myso_price(false)
    } else {
        inner.myso_price.empty_myso_price()
    };
    inner
        .book
        .get_quantity_out(
            base_quantity,
            quote_quantity,
            taker_fee,
            myso_price,
            inner.book.lot_size(),
            charge_myso,
            clock.timestamp_ms(),
        )
}

/// Dry run for a fee paid from the received asset.
/// Returns net output. The third value is always zero.
public fun get_quantity_out_trading_asset_fee<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
    base_quantity: u64,
    quote_quantity: u64,
    clock: &Clock,
    ctx: &TxContext,
): (u64, u64, u64) {
    let (first, second, _) = self.book_quantity_out(base_quantity, quote_quantity, false, clock);
    let taker_fee = self.execution_taker_fee(clock, ctx);
    let is_bid = quote_quantity > 0;
    let mut base_out = if (is_bid) first else 0;
    let mut quote_out = if (is_bid) 0 else second;
    if (is_bid) {
        base_out = net_output(base_out, taker_fee);
    } else {
        quote_out = net_output(quote_out, taker_fee);
    };
    (base_out, quote_out, 0)
}

fun net_output(gross: u64, taker_fee: u64): u64 {
    if (gross == 0) {
        return 0
    };
    let fee = math::received_asset_fee(gross, taker_fee);
    if (fee >= gross) {
        0
    } else {
        gross - fee
    }
}

public struct TradeQuote has copy, drop {
    pay_with_myso: bool,
    fee_asset: u8,
    fee_amount: u64,
    gross_base_out: u64,
    net_base_out: u64,
    gross_quote_out: u64,
    net_quote_out: u64,
    myso_required: u64,
}

public fun quote_pay_with_myso(self: &TradeQuote): bool { self.pay_with_myso }
public fun quote_fee_asset(self: &TradeQuote): u8 { self.fee_asset }
public fun quote_fee_amount(self: &TradeQuote): u64 { self.fee_amount }
public fun quote_gross_base_out(self: &TradeQuote): u64 { self.gross_base_out }
public fun quote_net_base_out(self: &TradeQuote): u64 { self.net_base_out }
public fun quote_gross_quote_out(self: &TradeQuote): u64 { self.gross_quote_out }
public fun quote_net_quote_out(self: &TradeQuote): u64 { self.net_quote_out }
public fun quote_myso_required(self: &TradeQuote): u64 { self.myso_required }

/// Quote a swap in this transaction.
/// Exactly one of `base_quantity` and `quote_quantity` is non-zero.
/// Net output uses the fee execution would charge now: epoch parameters and the
/// EWMA add-on. That net is what
/// `min_out` is compared against when the swap runs in this same transaction.
public fun quote_swap<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
    base_quantity: u64,
    quote_quantity: u64,
    pay_with_myso: bool,
    clock: &Clock,
    ctx: &TxContext,
): TradeQuote {
    assert!((base_quantity > 0) != (quote_quantity > 0), EInvalidQuantityIn);
    let (first, second, _) =
        self.book_quantity_out(base_quantity, quote_quantity, pay_with_myso, clock);
    let is_bid = quote_quantity > 0;
    let (filled_base, filled_quote) =
        filled_amounts(base_quantity, quote_quantity, first, second);
    let taker_fee = self.execution_taker_fee(clock, ctx);
    let gross_base = if (is_bid) first else 0;
    let gross_quote = if (is_bid) 0 else second;
    let fee_free = taker_fee == 0;
    let myso = if (!pay_with_myso || fee_free) {
        0
    } else {
        let price = self.load_inner().myso_price.get_order_myso_price(false);
        let mut notional = price.fee_quantity(filled_base, filled_quote, is_bid);
        notional.apply_fee_rate(taker_fee, false);
        notional.myso()
    };
    let (net_base, net_quote, fee_amount, myso_required) = if (pay_with_myso || fee_free) {
        (gross_base, gross_quote, if (pay_with_myso) myso else 0, myso)
    } else if (is_bid) {
        let net = net_output(gross_base, taker_fee);
        let fee = if (gross_base > net) gross_base - net else 0;
        (net, 0, fee, 0)
    } else {
        let net = net_output(gross_quote, taker_fee);
        let fee = if (gross_quote > net) gross_quote - net else 0;
        (0, net, fee, 0)
    };
    TradeQuote {
        pay_with_myso,
        fee_asset: constants::fee_asset(pay_with_myso, is_bid),
        fee_amount,
        gross_base_out: gross_base,
        net_base_out: net_base,
        gross_quote_out: gross_quote,
        net_quote_out: net_quote,
        myso_required,
    }
}

/// Dry run to determine the base quantity needed to sell to receive a target quote quantity.
/// Returns (base_quantity_in, actual_quote_quantity_out, myso_quantity_required)
/// Returns (0, 0, 0) if insufficient liquidity or if result would be below min_size.
public fun get_base_quantity_in<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
    target_quote_quantity: u64,
    pay_with_myso: bool,
    clock: &Clock,
    ctx: &TxContext,
): (u64, u64, u64) {
    self.quantity_in_with_execution_fee(
        0,
        target_quote_quantity,
        pay_with_myso,
        clock,
        ctx,
    )
}

/// Dry run to determine the quote quantity needed to buy a target base quantity.
/// Returns (actual_base_quantity_out, quote_quantity_in, myso_quantity_required)
/// Returns (0, 0, 0) if insufficient liquidity or if result would be below min_size.
public fun get_quote_quantity_in<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
    target_base_quantity: u64,
    pay_with_myso: bool,
    clock: &Clock,
    ctx: &TxContext,
): (u64, u64, u64) {
    self.quantity_in_with_execution_fee(
        target_base_quantity,
        0,
        pay_with_myso,
        clock,
        ctx,
    )
}

fun quantity_in_with_execution_fee<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
    target_base_quantity: u64,
    target_quote_quantity: u64,
    pay_with_myso: bool,
    clock: &Clock,
    ctx: &TxContext,
): (u64, u64, u64) {
    let fee = self.execution_taker_fee(clock, ctx);
    let inner = self.load_inner();
    let myso_price = if (pay_with_myso && !inner.state.governance().whitelisted()) {
        inner.myso_price.get_order_myso_price(false)
    } else {
        inner.myso_price.empty_myso_price()
    };
    let timestamp = clock.timestamp_ms();
    if (target_base_quantity > 0) {
        inner.book.get_quote_quantity_in(
            target_base_quantity,
            fee,
            myso_price,
            pay_with_myso,
            timestamp,
        )
    } else {
        inner.book.get_base_quantity_in(
            target_quote_quantity,
            fee,
            myso_price,
            pay_with_myso,
            timestamp,
        )
    }
}

/// Returns the mid price of the pool.
public fun mid_price<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
    clock: &Clock,
): u64 {
    self.load_inner().book.mid_price(clock.timestamp_ms())
}

/// Returns the order_id for all open order for the balance_manager in the pool.
public fun account_open_orders<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
    balance_manager: &BalanceManager,
): VecSet<u128> {
    let self = self.load_inner();

    if (!self.state.account_exists(balance_manager.id())) {
        return vec_set::empty()
    };

    self.state.account(balance_manager.id()).open_orders()
}

/// Returns the (price_vec, quantity_vec) for the level2 order book.
/// The price_low and price_high are inclusive, all orders within the range are
/// returned.
/// is_bid is true for bids and false for asks.
public fun get_level2_range<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
    price_low: u64,
    price_high: u64,
    is_bid: bool,
    clock: &Clock,
): (vector<u64>, vector<u64>) {
    self
        .load_inner()
        .book
        .get_level2_range_and_ticks(
            price_low,
            price_high,
            constants::max_u64(),
            is_bid,
            clock.timestamp_ms(),
        )
}

/// Returns the (price_vec, quantity_vec) for the level2 order book.
/// Ticks are the maximum number of ticks to return starting from best bid and
/// best ask.
/// (bid_price, bid_quantity, ask_price, ask_quantity) are returned as 4
/// vectors.
/// The price vectors are sorted in descending order for bids and ascending
/// order for asks.
public fun get_level2_ticks_from_mid<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
    ticks: u64,
    clock: &Clock,
): (vector<u64>, vector<u64>, vector<u64>, vector<u64>) {
    let self = self.load_inner();
    let (bid_price, bid_quantity) = self
        .book
        .get_level2_range_and_ticks(
            constants::min_price(),
            constants::max_price(),
            ticks,
            true,
            clock.timestamp_ms(),
        );
    let (ask_price, ask_quantity) = self
        .book
        .get_level2_range_and_ticks(
            constants::min_price(),
            constants::max_price(),
            ticks,
            false,
            clock.timestamp_ms(),
        );

    (bid_price, bid_quantity, ask_price, ask_quantity)
}

/// Get all balances held in this pool.
public fun vault_balances<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
): (u64, u64, u64) {
    self.load_inner().vault.balances()
}

/// Get the ID of the pool given the asset types.
public fun get_pool_id_by_asset<BaseAsset, QuoteAsset>(registry: &Registry): ID {
    registry.get_pool_id<BaseAsset, QuoteAsset>()
}

/// Get the Order struct
public fun get_order<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
    order_id: u128,
): Order {
    self.load_inner().book.get_order(order_id)
}

/// Get multiple orders given a vector of order_ids.
public fun get_orders<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
    order_ids: vector<u128>,
): vector<Order> {
    let mut orders = vector[];
    let mut i = 0;
    let num_orders = order_ids.length();
    while (i < num_orders) {
        let order_id = order_ids[i];
        orders.push_back(self.get_order(order_id));
        i = i + 1;
    };

    orders
}

/// Return a copy of all orders that are in the book for this account.
public fun get_account_order_details<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
    balance_manager: &BalanceManager,
): vector<Order> {
    let acct_open_orders = self.account_open_orders(balance_manager).into_keys();

    self.get_orders(acct_open_orders)
}

/// Return the MYSO price for the pool.
public fun get_order_myso_price<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
): OrderMySoPrice {
    let whitelist = self.whitelisted();
    let self = self.load_inner();

    self.myso_price.get_order_myso_price(whitelist)
}

/// Returns the myso required for an order if it's taker or maker given quantity
/// and price
/// Does not include the EWMA add-on
/// Returns (myso_required_taker, myso_required_maker)
public fun get_order_myso_required<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
    base_quantity: u64,
    price: u64,
): (u64, u64) {
    let order_myso_price = self.get_order_myso_price();
    let self = self.load_inner();
    let maker_fee = self.state.governance().trade_params().maker_fee();
    let taker_fee = self.state.governance().trade_params().taker_fee();
    let myso_quantity = order_myso_price
        .fee_quantity(
            base_quantity,
            math::mul(base_quantity, price),
            true,
        )
        .myso();

    (math::mul(taker_fee, myso_quantity), math::mul(maker_fee, myso_quantity))
}

/// Returns the locked balance for the balance_manager in the pool
/// Returns (base_quantity, quote_quantity, myso_quantity)
public fun locked_balance<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
    balance_manager: &BalanceManager,
): (u64, u64, u64) {
    let account_orders = self.get_account_order_details(balance_manager);
    let self = self.load_inner();
    if (!self.state.account_exists(balance_manager.id())) {
        return (0, 0, 0)
    };

    let mut base_quantity = 0;
    let mut quote_quantity = 0;
    let mut myso_quantity = 0;

    account_orders.do_ref!(|order| {
        let maker_fee = self.state.history().historic_maker_fee(order.epoch());
        let locked_balance = order.locked_balance(maker_fee);
        base_quantity = base_quantity + locked_balance.base();
        quote_quantity = quote_quantity + locked_balance.quote();
        myso_quantity = myso_quantity + locked_balance.myso();
    });

    let settled_balances = self.state.account(balance_manager.id()).settled_balances();
    base_quantity = base_quantity + settled_balances.base();
    quote_quantity = quote_quantity + settled_balances.quote();
    myso_quantity = myso_quantity + settled_balances.myso();

    (base_quantity, quote_quantity, myso_quantity)
}

/// Check if a limit order can be placed based on balance manager balances.
/// Returns true if the balance manager has sufficient balance (accounting for fees) to place the order, false otherwise.
/// Assumes the limit order is a taker order as a worst case scenario.
public fun can_place_limit_order<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
    balance_manager: &BalanceManager,
    price: u64,
    quantity: u64,
    is_bid: bool,
    pay_with_myso: bool,
    expire_timestamp: u64,
    clock: &Clock,
    ctx: &TxContext,
): bool {
    if (
        !self.check_limit_order_params(
            price,
            quantity,
            expire_timestamp,
            clock,
        )
    ) {
        return false
    };

    let quote_quantity = math::mul(quantity, price);
    let taker_fee = self.execution_taker_fee(clock, ctx);
    let whitelist = self.whitelisted();
    let pool_inner = self.load_inner();
    let order_myso_price = if (pay_with_myso && !whitelist) {
        pool_inner.myso_price.get_order_myso_price(false)
    } else {
        pool_inner.myso_price.empty_myso_price()
    };
    let mut fee_balances = order_myso_price.fee_quantity(quantity, quote_quantity, is_bid);
    fee_balances.apply_fee_rate(taker_fee, !pay_with_myso || whitelist);

    // Received-asset fees come out of proceeds, so only the input must be funded.
    let mut required_base = 0;
    let mut required_quote = 0;
    let mut required_myso = 0;

    if (is_bid) {
        required_quote = quote_quantity;
    } else {
        required_base = quantity;
    };
    if (pay_with_myso && !whitelist) {
        required_myso = fee_balances.myso();
    };

    // Get current balances from balance manager. Accounts for settled balances.
    let settled_balances = if (!self.account_exists(balance_manager)) {
        balances::empty()
    } else {
        self.account(balance_manager).settled_balances()
    };
    let available_base = balance_manager.balance<BaseAsset>() + settled_balances.base();
    let available_quote = balance_manager.balance<QuoteAsset>() + settled_balances.quote();
    let available_myso = balance_manager.balance<MYSO>() + settled_balances.myso();

    // Check if available balances are sufficient
    (available_base >= required_base) && (available_quote >= required_quote) && (available_myso >= required_myso)
}

/// Check if a market order can be placed based on balance manager balances.
/// Returns true if the balance manager has sufficient balance (accounting for fees) to place the order, false otherwise.
/// The taker fee includes the EWMA add-on and an epoch change.
public fun can_place_market_order<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
    balance_manager: &BalanceManager,
    quantity: u64,
    is_bid: bool,
    pay_with_myso: bool,
    clock: &Clock,
    ctx: &TxContext,
): bool {
    // Validate order parameters against pool book params
    if (!self.check_market_order_params(quantity)) {
        return false
    };

    let mut required_base = 0;
    let mut required_myso = 0;

    // Get current balances from balance manager. Accounts for settled balances.
    let settled_balances = if (!self.account_exists(balance_manager)) {
        balances::empty()
    } else {
        self.account(balance_manager).settled_balances()
    };
    let available_base = balance_manager.balance<BaseAsset>() + settled_balances.base();
    let available_quote = balance_manager.balance<QuoteAsset>() + settled_balances.quote();
    let available_myso = balance_manager.balance<MYSO>() + settled_balances.myso();

    if (is_bid) {
        // For bid orders: calculate quote needed to acquire desired base quantity
        // get_quote_quantity_in returns (base_out, quote_needed, myso_required)
        let (base_out, quote_needed, myso_required) = self.get_quote_quantity_in(
            quantity,
            pay_with_myso,
            clock,
            ctx,
        );

        // Not enough liquidity or available quote for the base quantity
        if (base_out < quantity || available_quote < quote_needed) {
            return false
        };

        if (pay_with_myso) {
            required_myso = myso_required;
        };
    } else {
        let (_, _, myso_required) = if (pay_with_myso) {
            self.get_quantity_out(quantity, 0, clock, ctx)
        } else {
            self.get_quantity_out_trading_asset_fee(quantity, 0, clock, ctx)
        };
        required_base = quantity;
        if (pay_with_myso && !self.whitelisted()) {
            required_myso = myso_required;
        };
    };

    // Check if available balances are sufficient
    (available_base >= required_base) && (available_myso >= required_myso)
}

/// Check if a market order can be placed based on pool book params.
/// Returns true if the order parameters are valid, false otherwise.
public fun check_market_order_params<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
    quantity: u64,
): bool {
    let pool_inner = self.load_inner();
    pool_inner.book.check_market_order_params(quantity)
}

/// Check if a limit order can be placed based on pool book params.
/// Returns true if the order parameters are valid, false otherwise.
public fun check_limit_order_params<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
    price: u64,
    quantity: u64,
    expire_timestamp: u64,
    clock: &Clock,
): bool {
    let pool_inner = self.load_inner();
    pool_inner
        .book
        .check_limit_order_params(price, quantity, expire_timestamp, clock.timestamp_ms())
}

/// Returns the trade params in effect this epoch:
/// (taker_fee, maker_fee, maker_rebate_share), each scaled by 1e9.
public fun pool_trade_params<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
): (u64, u64, u64) {
    let params = self.load_inner().state.governance().trade_params();

    (params.taker_fee(), params.maker_fee(), params.maker_rebate_share())
}

/// Returns the trade params scheduled for the next epoch:
/// (taker_fee, maker_fee, maker_rebate_share), each scaled by 1e9.
public fun pool_trade_params_next<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
): (u64, u64, u64) {
    let params = self.load_inner().state.governance().next_trade_params();

    (params.taker_fee(), params.maker_fee(), params.maker_rebate_share())
}

/// Returns the tick size, lot size, and min size for the pool.
public fun pool_book_params<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
): (u64, u64, u64) {
    let self = self.load_inner();
    let tick_size = self.book.tick_size();
    let lot_size = self.book.lot_size();
    let min_size = self.book.min_size();

    (tick_size, lot_size, min_size)
}

public fun account_exists<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
    balance_manager: &BalanceManager,
): bool {
    let self = self.load_inner();
    self.state.account_exists(balance_manager.id())
}

public fun account<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
    balance_manager: &BalanceManager,
): Account {
    let self = self.load_inner();

    *self.state.account(balance_manager.id())
}

public fun id<BaseAsset, QuoteAsset>(self: &Pool<BaseAsset, QuoteAsset>): ID {
    self.load_inner().pool_id
}


// === Public-Package Functions ===
public(package) fun create_pool<BaseAsset, QuoteAsset>(
    registry: &mut Registry,
    fee_route: &FeeRecipient,
    tick_size: u64,
    lot_size: u64,
    min_size: u64,
    creation_fee: Coin<MYSO>,
    whitelisted_pool: bool,
    stable_pool: bool,
    ctx: &mut TxContext,
): ID {
    assert!(tick_size > 0, EInvalidTickSize);
    assert!(math::is_power_of_ten(tick_size), EInvalidTickSize);
    assert!(lot_size >= 1000, EInvalidLotSize);
    assert!(math::is_power_of_ten(lot_size), EInvalidLotSize);
    assert!(min_size > 0, EInvalidMinSize);
    assert!(min_size % lot_size == 0, EInvalidMinSize);
    assert!(math::is_power_of_ten(min_size), EInvalidMinSize);
    assert!(!(whitelisted_pool && stable_pool), EPoolCannotBeBothWhitelistedAndStable);
    assert!(
        type_name::with_defining_ids<BaseAsset>() != type_name::with_defining_ids<QuoteAsset>(),
        ESameBaseAndQuote,
    );

    let pool_id = object::new(ctx);
    let pool_inner = PoolInner<BaseAsset, QuoteAsset> {
        allowed_versions: registry.allowed_versions(),
        pool_id: pool_id.to_inner(),
        book: book::empty(tick_size, lot_size, min_size, ctx),
        state: state::empty(whitelisted_pool, stable_pool, ctx),
        vault: vault::empty(),
        myso_price: myso_price::empty(),
        registered_pool: true,
        ecosystem_treasury: registry.bound_treasury(),
    };
    let params = pool_inner.state.governance().trade_params();
    let taker_fee = params.taker_fee();
    let maker_fee = params.maker_fee();
    let maker_rebate_share = params.maker_rebate_share();
    let treasury_address = fee_route.recipient(pool_inner.ecosystem_treasury);

    let pool = Pool<BaseAsset, QuoteAsset> {
        id: pool_id,
        inner: versioned::create(constants::current_version(), pool_inner, ctx),
    };
    let pool_id = object::id(&pool);
    registry.register_pool<BaseAsset, QuoteAsset>(pool_id);
    event::emit(PoolCreated<BaseAsset, QuoteAsset> {
        pool_id,
        taker_fee,
        maker_fee,
        maker_rebate_share,
        tick_size,
        lot_size,
        min_size,
        whitelisted_pool,
        treasury_address,
    });

    pay_fee(creation_fee.into_balance(), treasury_address, ctx);
    transfer::share_object(pool);

    pool_id
}

public(package) fun bids<BaseAsset, QuoteAsset>(
    self: &PoolInner<BaseAsset, QuoteAsset>,
): &BigVector<Order> {
    self.book.bids()
}

public(package) fun asks<BaseAsset, QuoteAsset>(
    self: &PoolInner<BaseAsset, QuoteAsset>,
): &BigVector<Order> {
    self.book.asks()
}

public(package) fun load_inner<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
): &PoolInner<BaseAsset, QuoteAsset> {
    let inner: &PoolInner<BaseAsset, QuoteAsset> = self.inner.load_value();
    let package_version = constants::current_version();
    assert!(inner.allowed_versions.contains(&package_version), EPackageVersionDisabled);

    inner
}

public(package) fun load_inner_mut<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
): &mut PoolInner<BaseAsset, QuoteAsset> {
    let inner: &mut PoolInner<BaseAsset, QuoteAsset> = self.inner.load_value_mut();
    let package_version = constants::current_version();
    assert!(inner.allowed_versions.contains(&package_version), EPackageVersionDisabled);

    inner
}

public(package) fun load_ewma_state<BaseAsset, QuoteAsset>(
    self: &Pool<BaseAsset, QuoteAsset>,
): EWMAState {
    *self.id.borrow(constants::ewma_df_key())
}

// === Private Functions ===
fun place_order_int<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
    fee_route: &FeeRecipient,
    balance_manager: &mut BalanceManager,
    trade_proof: &TradeProof,
    client_order_id: u64,
    order_type: u8,
    self_matching_option: u8,
    price: u64,
    quantity: u64,
    is_bid: bool,
    pay_with_myso: bool,
    expire_timestamp: u64,
    clock: &Clock,
    market_order: bool,
    ctx: &mut TxContext,
): OrderInfo {
    let whitelist = self.whitelisted();
    self.update_ewma_state(clock, ctx);
    let ewma_state = self.load_ewma_state();
    let order_info = {
        let pool_inner = self.load_inner_mut();
        // Resolve the wallet first so a route for another treasury aborts even on a no-fee order.
        let fee_recipient = fee_route.recipient(pool_inner.ecosystem_treasury);

        let order_myso_price = if (pay_with_myso && !whitelist) {
            pool_inner.myso_price.get_order_myso_price(false)
        } else {
            pool_inner.myso_price.empty_myso_price()
        };

        let mut order_info = order_info::new(
            pool_inner.pool_id,
            balance_manager.id(),
            client_order_id,
            ctx.sender(),
            order_type,
            self_matching_option,
            price,
            quantity,
            is_bid,
            pay_with_myso,
            ctx.epoch(),
            expire_timestamp,
            order_myso_price,
            market_order,
            clock.timestamp_ms(),
        );
        pool_inner.book.create_order(&mut order_info, clock.timestamp_ms());
        let (settled, owed, ecosystem_fees) = pool_inner
            .state
            .process_create(
                &mut order_info,
                &ewma_state,
                pool_inner.pool_id,
                ctx,
            );
        pool_inner.vault.settle_balance_manager(settled, owed, balance_manager, trade_proof);
        pool_inner.pay_ecosystem_fees(fee_recipient, ecosystem_fees, ctx);
        order_info.emit_order_info();
        order_info.emit_orders_filled(clock.timestamp_ms());
        order_info.emit_order_fully_filled_if_filled(clock.timestamp_ms());

        order_info
    };


    order_info
}


/// Pays one trade's fees not credited to makers to the ecosystem wallet: one coin per asset with a balance.
fun pay_ecosystem_fees<BaseAsset, QuoteAsset>(
    self: &mut PoolInner<BaseAsset, QuoteAsset>,
    recipient: address,
    amounts: Balances,
    ctx: &mut TxContext,
) {
    if (amounts.base() == 0 && amounts.quote() == 0 && amounts.myso() == 0) return;
    let (base, quote, myso) = self.vault.withdraw_ecosystem_fees(amounts);
    pay_fee(base, recipient, ctx);
    pay_fee(quote, recipient, ctx);
    pay_fee(myso, recipient, ctx);
    event::emit(UnrebatedFeesAccrued {
        pool_id: self.pool_id,
        recipient,
        base_type: type_name::with_defining_ids<BaseAsset>(),
        quote_type: type_name::with_defining_ids<QuoteAsset>(),
        base_amount: amounts.base(),
        quote_amount: amounts.quote(),
        myso_amount: amounts.myso(),
    });
}

fun pay_fee<T>(fee: Balance<T>, recipient: address, ctx: &mut TxContext) {
    if (fee.value() == 0) {
        fee.destroy_zero();
    } else {
        transfer::public_transfer(fee.into_coin(ctx), recipient);
    }
}

fun update_ewma_state<BaseAsset, QuoteAsset>(
    self: &mut Pool<BaseAsset, QuoteAsset>,
    clock: &Clock,
    ctx: &TxContext,
): &mut EWMAState {
    let pool_id = self.id();
    if (!self.id.exists_(constants::ewma_df_key())) {
        self.id.add(constants::ewma_df_key(), init_ewma_state(ctx));
    };

    let ewma_state: &mut EWMAState = self
        .id
        .borrow_mut(
            constants::ewma_df_key(),
        );
    ewma_state.update(pool_id, clock, ctx);

    ewma_state
}

#[test_only]
public struct FeeBase has drop {}

#[test_only]
public struct FeeQuote has drop {}

#[test_only]
const FEE_ADMIN: address = @0xAD;
#[test_only]
const FEE_PRICE: u64 = 1_000_000_000;
#[test_only]
const FEE_QTY: u64 = 1_000_000;
#[test_only]
const FEE_EXPIRE: u64 = 1_000_000_000;
#[test_only]
const TAKER_RECEIVED_FEE: u64 = 1_250;
#[test_only]
const MAKER_RECEIVED_FEE: u64 = 0;
/// 70% of the 1,250-unit received-asset taker fee.
#[test_only]
const MAKER_REBATE: u64 = 875;
#[test_only]
const TREASURY_SHARE: u64 = 375;

#[test_only]
fun fee_route_for_tests(): FeeRecipient {
    orderbook::registry::fee_route_for_testing(object::id_from_address(FEE_ADMIN), FEE_ADMIN)
}

#[test_only]
public fun open_fee_pool(scenario: &mut Scenario, whitelisted: bool) {
    test_scenario::next_tx(scenario, FEE_ADMIN);
    {
        let ctx = test_scenario::ctx(scenario);
        myso::clock::share_for_testing(myso::clock::create_for_testing(ctx));
        orderbook::registry::test_registry(ctx);
        transfer::public_transfer(
            orderbook::registry::get_admin_cap_for_testing(ctx),
            FEE_ADMIN,
        );
    };
    test_scenario::next_tx(scenario, FEE_ADMIN);
    let mut registry = test_scenario::take_shared<Registry>(scenario);
    let cap = test_scenario::take_from_sender<OrderbookAdminCap>(scenario);
    let mut clock = test_scenario::take_shared<Clock>(scenario);
    myso::clock::set_for_testing(&mut clock, 120_000);
    {
        let ctx = test_scenario::ctx(scenario);
        let _id = create_pool_admin<FeeBase, FeeQuote>(
            &mut registry, &fee_route_for_tests(),
            1_000_000,
            1_000,
            1_000,
            whitelisted,
            false,
            &cap,
            ctx,
        );
    };
    test_scenario::return_shared(registry);
    test_scenario::return_shared(clock);
    test_scenario::return_to_sender(scenario, cap);
}

#[test_only]
public fun place_fee_order(
    scenario: &mut Scenario,
    who: address,
    base_in: u64,
    quote_in: u64,
    myso_in: u64,
    quantity: u64,
    is_bid: bool,
    pay_with_myso: bool,
    with_price: bool,
): u128 {
    place_fee_order_with_route(scenario,
        &fee_route_for_tests(),
        who, base_in, quote_in, myso_in, quantity, is_bid, pay_with_myso, with_price)
}

#[test_only]
public fun place_fee_order_with_route(
    scenario: &mut Scenario,
    fee_route: &FeeRecipient,
    who: address,
    base_in: u64,
    quote_in: u64,
    myso_in: u64,
    quantity: u64,
    is_bid: bool,
    pay_with_myso: bool,
    with_price: bool,
): u128 {
    test_scenario::next_tx(scenario, who);
    let mut pool = test_scenario::take_shared<Pool<FeeBase, FeeQuote>>(scenario);
    let clock = test_scenario::take_shared<Clock>(scenario);
    if (with_price) {
        let inner = pool.load_inner_mut();
        inner.myso_price.add_price_point(FEE_PRICE, 120_000, false);
    };
    let order_id = {
        let ctx = test_scenario::ctx(scenario);
        let mut manager = balance_manager::new(ctx);
        if (base_in > 0) {
            manager.deposit(coin::mint_for_testing<FeeBase>(base_in, ctx), ctx);
        };
        if (quote_in > 0) {
            manager.deposit(coin::mint_for_testing<FeeQuote>(quote_in, ctx), ctx);
        };
        manager.deposit(coin::mint_for_testing<MYSO>(myso_in, ctx), ctx);
        let proof = manager.generate_proof_as_owner(ctx);
        let info = pool.place_limit_order(
        fee_route,
            &mut manager,
            &proof,
            1,
            constants::no_restriction(),
            constants::self_matching_allowed(),
            FEE_PRICE,
            quantity,
            is_bid,
            pay_with_myso,
            FEE_EXPIRE,
            &clock,
            ctx,
        );
        let order_id = info.order_id();
        transfer::public_transfer(manager, who);
        order_id
    };
    test_scenario::return_shared(pool);
    test_scenario::return_shared(clock);
    order_id
}

#[test_only]
fun pull_settled(scenario: &mut Scenario, who: address) {
    test_scenario::next_tx(scenario, who);
    let mut pool = test_scenario::take_shared<Pool<FeeBase, FeeQuote>>(scenario);
    let mut manager = test_scenario::take_from_sender<BalanceManager>(scenario);
    {
        let ctx = test_scenario::ctx(scenario);
        let proof = manager.generate_proof_as_owner(ctx);
        pool.withdraw_settled_amounts(&mut manager, &proof);
    };
    test_scenario::return_shared(pool);
    test_scenario::return_to_sender(scenario, manager);
}

#[test_only]
fun balances_of(scenario: &mut Scenario, who: address): (u64, u64, u64) {
    test_scenario::next_tx(scenario, who);
    let manager = test_scenario::take_from_sender<BalanceManager>(scenario);
    let base = manager.balance<FeeBase>();
    let quote = manager.balance<FeeQuote>();
    let myso = manager.balance<MYSO>();
    test_scenario::return_to_sender(scenario, manager);
    (base, quote, myso)
}

#[test]
fun received_asset_charges_output_in_both_directions_and_cancel_returns_input() {
    let mut scenario = test_scenario::begin(FEE_ADMIN);
    open_fee_pool(&mut scenario, false);
    let maker = @0xA1;
    let taker = @0xB1;
    place_fee_order(&mut scenario, maker, FEE_QTY, 0, 0, FEE_QTY, false, false, false);
    place_fee_order(&mut scenario, taker, 0, FEE_QTY, 0, FEE_QTY, true, false, false);
    let (base, quote, myso) = balances_of(&mut scenario, taker);
    assert!(base == FEE_QTY - TAKER_RECEIVED_FEE, 0);
    assert!(quote == 0, 1);
    assert!(myso == 0, 2);
    pull_settled(&mut scenario, maker);
    let (base, quote, myso) = balances_of(&mut scenario, maker);
    // The unstaked maker earns its share of the taker fee in the asset the taker paid.
    assert!(base == MAKER_REBATE, 3);
    assert!(quote == FEE_QTY - MAKER_RECEIVED_FEE, 4);
    assert!(myso == 0, 5);

    let bid_maker = @0xA2;
    let ask_taker = @0xB2;
    place_fee_order(&mut scenario, bid_maker, 0, FEE_QTY, 0, FEE_QTY, true, false, false);
    place_fee_order(&mut scenario, ask_taker, FEE_QTY, 0, 0, FEE_QTY, false, false, false);
    let (base, quote, myso) = balances_of(&mut scenario, ask_taker);
    assert!(base == 0, 6);
    assert!(quote == FEE_QTY - TAKER_RECEIVED_FEE, 7);
    assert!(myso == 0, 8);
    pull_settled(&mut scenario, bid_maker);
    let (base, quote, _) = balances_of(&mut scenario, bid_maker);
    assert!(base == FEE_QTY - MAKER_RECEIVED_FEE, 9);
    assert!(quote == MAKER_REBATE, 10);

    let resting = @0xA3;
    let order_id = place_fee_order(
        &mut scenario,
        resting,
        FEE_QTY * 2,
        0,
        0,
        FEE_QTY * 2,
        false,
        false,
        false,
    );
    place_fee_order(&mut scenario, @0xB3, 0, FEE_QTY, 0, FEE_QTY, true, false, false);
    test_scenario::next_tx(&mut scenario, resting);
    let mut pool = test_scenario::take_shared<Pool<FeeBase, FeeQuote>>(&scenario);
    let clock = test_scenario::take_shared<Clock>(&scenario);
    let mut manager = test_scenario::take_from_sender<BalanceManager>(&scenario);
    {
        let ctx = test_scenario::ctx(&mut scenario);
        let proof = manager.generate_proof_as_owner(ctx);
        pool.cancel_order(&mut manager, &proof, order_id, &clock, ctx);
        let proof = manager.generate_proof_as_owner(ctx);
        pool.withdraw_settled_amounts(&mut manager, &proof);
    };
    assert!(manager.balance<FeeBase>() == FEE_QTY + MAKER_REBATE, 11);
    assert!(manager.balance<FeeQuote>() == FEE_QTY - MAKER_RECEIVED_FEE, 12);
    test_scenario::return_shared(pool);
    test_scenario::return_shared(clock);
    test_scenario::return_to_sender(&scenario, manager);
    test_scenario::end(scenario);
}

#[test]
fun whitelist_charges_zero_without_a_myso_price() {
    let mut scenario = test_scenario::begin(FEE_ADMIN);
    open_fee_pool(&mut scenario, true);
    let (taker_fee, maker_fee) = {
        test_scenario::next_tx(&mut scenario, FEE_ADMIN);
        let pool = test_scenario::take_shared<Pool<FeeBase, FeeQuote>>(&scenario);
        let (taker_fee, maker_fee, _) = pool.pool_trade_params();
        test_scenario::return_shared(pool);
        (taker_fee, maker_fee)
    };
    assert!(taker_fee == 0 && maker_fee == 0, 0);
    place_fee_order(&mut scenario, @0xA1, FEE_QTY * 2, 0, 0, FEE_QTY * 2, false, true, false);
    test_scenario::next_tx(&mut scenario, FEE_ADMIN);
    let pool = test_scenario::take_shared<Pool<FeeBase, FeeQuote>>(&scenario);
    let clock = test_scenario::take_shared<Clock>(&scenario);
    let ctx = test_scenario::ctx(&mut scenario);
    let manager = balance_manager::new(ctx);
    let myso_quote = pool.quote_swap(0, FEE_QTY, true, &clock, ctx);
    let asset_quote = pool.quote_swap(0, FEE_QTY, false, &clock, ctx);
    transfer::public_transfer(manager, FEE_ADMIN);
    assert!(quote_fee_amount(&myso_quote) == 0, 1);
    assert!(quote_myso_required(&myso_quote) == 0, 2);
    assert!(quote_net_base_out(&myso_quote) == FEE_QTY, 3);
    assert!(quote_fee_asset(&myso_quote) == constants::fee_asset_myso(), 4);
    assert!(quote_fee_amount(&asset_quote) == 0, 5);
    assert!(quote_net_base_out(&asset_quote) == FEE_QTY, 6);
    assert!(quote_fee_asset(&asset_quote) == constants::fee_asset_base(), 7);
    test_scenario::return_shared(pool);
    test_scenario::return_shared(clock);
    place_fee_order(&mut scenario, @0xB1, 0, FEE_QTY, 0, FEE_QTY, true, false, false);
    let (base, _, myso) = balances_of(&mut scenario, @0xB1);
    assert!(base == FEE_QTY, 8);
    assert!(myso == 0, 9);
    pull_settled(&mut scenario, @0xA1);
    let (_, quote, myso) = balances_of(&mut scenario, @0xA1);
    assert!(quote == FEE_QTY, 10);
    assert!(myso == 0, 11);
    test_scenario::end(scenario);
}

#[test]
fun mixed_modes_apply_premium_only_to_the_received_asset_order() {
    let mut scenario = test_scenario::begin(FEE_ADMIN);
    open_fee_pool(&mut scenario, false);
    place_fee_order(&mut scenario, @0xA1, FEE_QTY, 0, 10_000, FEE_QTY, false, true, true);
    place_fee_order(&mut scenario, @0xB1, 0, FEE_QTY, 0, FEE_QTY, true, false, false);
    let (base, _, myso) = balances_of(&mut scenario, @0xB1);
    assert!(base == FEE_QTY - TAKER_RECEIVED_FEE, 0);
    assert!(myso == 0, 1);
    pull_settled(&mut scenario, @0xA1);
    let (_, quote, myso) = balances_of(&mut scenario, @0xA1);
    assert!(quote == FEE_QTY, 2);
    assert!(myso == 10_000, 3);

    place_fee_order(&mut scenario, @0xA2, FEE_QTY, 0, 0, FEE_QTY, false, false, false);
    place_fee_order(&mut scenario, @0xB2, 0, FEE_QTY, 10_000, FEE_QTY, true, true, false);
    let (base, _, myso) = balances_of(&mut scenario, @0xB2);
    assert!(base == FEE_QTY, 4);
    assert!(myso == 10_000 - 1_000, 5);
    pull_settled(&mut scenario, @0xA2);
    let (_, quote, myso) = balances_of(&mut scenario, @0xA2);
    assert!(quote == FEE_QTY - MAKER_RECEIVED_FEE, 6);
    // 70% of the 1,000 MYSO taker fee.
    assert!(myso == 700, 7);
    test_scenario::end(scenario);
}

#[test]
#[expected_failure(abort_code = 2, location = orderbook::myso_price)]
fun myso_mode_without_a_price_aborts() {
    let mut scenario = test_scenario::begin(FEE_ADMIN);
    open_fee_pool(&mut scenario, false);
    place_fee_order(&mut scenario, @0xA1, FEE_QTY, 0, 10_000, FEE_QTY, false, true, false);
    test_scenario::end(scenario);
}

#[test]
fun explicit_swaps_pay_from_output_and_quote_matches_net() {
    let mut scenario = test_scenario::begin(FEE_ADMIN);
    open_fee_pool(&mut scenario, false);
    place_fee_order(&mut scenario, @0xA1, FEE_QTY * 3, 0, 0, FEE_QTY * 3, false, false, false);

    let net = FEE_QTY - TAKER_RECEIVED_FEE;
    test_scenario::next_tx(&mut scenario, @0xB1);
    let mut pool = test_scenario::take_shared<Pool<FeeBase, FeeQuote>>(&scenario);
    let clock = test_scenario::take_shared<Clock>(&scenario);
    let quote = {
        let ctx = test_scenario::ctx(&mut scenario);
        let manager = balance_manager::new(ctx);
        let quote = pool.quote_swap(0, FEE_QTY, false, &clock, ctx);
        transfer::public_transfer(manager, @0xB1);
        quote
    };
    assert!(quote_fee_asset(&quote) == constants::fee_asset_base(), 0);
    assert!(quote_fee_amount(&quote) == TAKER_RECEIVED_FEE, 1);
    assert!(quote_gross_base_out(&quote) == FEE_QTY, 2);
    assert!(quote_net_base_out(&quote) == net, 3);
    assert!(quote_myso_required(&quote) == 0, 4);
    {
        let ctx = test_scenario::ctx(&mut scenario);
        let (base_out, quote_out, myso_out) = pool.swap_exact_quote_for_base(&fee_route_for_tests(),
            coin::mint_for_testing<FeeQuote>(FEE_QTY, ctx),
            coin::mint_for_testing<MYSO>(0, ctx),
            net,
            false,
            &clock,
            ctx,
        );
        assert!(base_out.value() == net, 5);
        assert!(myso_out.value() == 0, 6);
        coin::burn_for_testing(base_out);
        coin::burn_for_testing(quote_out);
        coin::burn_for_testing(myso_out);
        let (base_out, quote_out, myso_out) = pool.swap_exact_quantity(&fee_route_for_tests(),
            coin::zero<FeeBase>(ctx),
            coin::mint_for_testing<FeeQuote>(FEE_QTY, ctx),
            coin::mint_for_testing<MYSO>(0, ctx),
            net,
            false,
            &clock,
            ctx,
        );
        assert!(base_out.value() == net, 7);
        coin::burn_for_testing(base_out);
        coin::burn_for_testing(quote_out);
        coin::burn_for_testing(myso_out);
        let mut manager = balance_manager::new(ctx);
        let trade = manager.mint_trade_cap(ctx);
        let deposit = manager.mint_deposit_cap(ctx);
        let withdraw = manager.mint_withdraw_cap(ctx);
        let (base_out, quote_out) = pool.swap_exact_quote_for_base_with_manager(&fee_route_for_tests(),
            &mut manager,
            &trade,
            &deposit,
            &withdraw,
            coin::mint_for_testing<FeeQuote>(FEE_QTY, ctx),
            net,
            false,
            &clock,
            ctx,
        );
        assert!(base_out.value() == net, 8);
        coin::burn_for_testing(base_out);
        coin::burn_for_testing(quote_out);
        transfer::public_transfer(manager, @0xB1);
        transfer::public_transfer(trade, @0xB1);
        transfer::public_transfer(deposit, @0xB1);
        transfer::public_transfer(withdraw, @0xB1);
    };
    test_scenario::return_shared(pool);
    test_scenario::return_shared(clock);

    place_fee_order(&mut scenario, @0xA2, 0, FEE_QTY * 3, 0, FEE_QTY * 3, true, false, false);
    test_scenario::next_tx(&mut scenario, @0xB2);
    let mut pool = test_scenario::take_shared<Pool<FeeBase, FeeQuote>>(&scenario);
    let clock = test_scenario::take_shared<Clock>(&scenario);
    {
        let ctx = test_scenario::ctx(&mut scenario);
        let mut manager = balance_manager::new(ctx);
        let trade = manager.mint_trade_cap(ctx);
        let deposit = manager.mint_deposit_cap(ctx);
        let withdraw = manager.mint_withdraw_cap(ctx);
        let (base_out, quote_out) = pool.swap_exact_base_for_quote_with_manager(&fee_route_for_tests(),
            &mut manager,
            &trade,
            &deposit,
            &withdraw,
            coin::mint_for_testing<FeeBase>(FEE_QTY, ctx),
            net,
            false,
            &clock,
            ctx,
        );
        assert!(quote_out.value() == net, 9);
        coin::burn_for_testing(base_out);
        coin::burn_for_testing(quote_out);
        let (base_out, quote_out, myso_out) = pool.swap_exact_base_for_quote(&fee_route_for_tests(),
            coin::mint_for_testing<FeeBase>(FEE_QTY, ctx),
            coin::mint_for_testing<MYSO>(0, ctx),
            net,
            false,
            &clock,
            ctx,
        );
        assert!(quote_out.value() == net, 10);
        coin::burn_for_testing(base_out);
        coin::burn_for_testing(quote_out);
        coin::burn_for_testing(myso_out);
        let (base_out, quote_out, myso_out) = pool.swap_exact_quantity(&fee_route_for_tests(),
            coin::mint_for_testing<FeeBase>(FEE_QTY, ctx),
            coin::zero<FeeQuote>(ctx),
            coin::mint_for_testing<MYSO>(0, ctx),
            net,
            false,
            &clock,
            ctx,
        );
        assert!(quote_out.value() == net, 11);
        coin::burn_for_testing(base_out);
        coin::burn_for_testing(quote_out);
        coin::burn_for_testing(myso_out);
        transfer::public_transfer(manager, @0xB1);
        transfer::public_transfer(trade, @0xB1);
        transfer::public_transfer(deposit, @0xB1);
        transfer::public_transfer(withdraw, @0xB1);
    };
    test_scenario::return_shared(pool);
    test_scenario::return_shared(clock);
    test_scenario::end(scenario);
}

#[test]
#[expected_failure(abort_code = 12, location = orderbook::pool)]
fun min_out_at_gross_output_fails() {
    let mut scenario = test_scenario::begin(FEE_ADMIN);
    open_fee_pool(&mut scenario, false);
    place_fee_order(&mut scenario, @0xA1, FEE_QTY, 0, 0, FEE_QTY, false, false, false);
    test_scenario::next_tx(&mut scenario, @0xB1);
    let mut pool = test_scenario::take_shared<Pool<FeeBase, FeeQuote>>(&scenario);
    let clock = test_scenario::take_shared<Clock>(&scenario);
    {
        let ctx = test_scenario::ctx(&mut scenario);
        let (base_out, quote_out, myso_out) = pool.swap_exact_quote_for_base(&fee_route_for_tests(),
            coin::mint_for_testing<FeeQuote>(FEE_QTY, ctx),
            coin::mint_for_testing<MYSO>(0, ctx),
            FEE_QTY,
            false,
            &clock,
            ctx,
        );
        coin::burn_for_testing(base_out);
        coin::burn_for_testing(quote_out);
        coin::burn_for_testing(myso_out);
    };
    test_scenario::return_shared(pool);
    test_scenario::return_shared(clock);
    test_scenario::end(scenario);
}

#[test_only]
fun treasury_coin_value<T>(scenario: &Scenario): u64 {
    let ids = test_scenario::ids_for_address<Coin<T>>(FEE_ADMIN);
    let mut total = 0;
    ids.do!(|id| {
        let coin = test_scenario::take_from_address_by_id<Coin<T>>(scenario, FEE_ADMIN, id);
        total = total + coin.value();
        test_scenario::return_to_address(FEE_ADMIN, coin);
    });
    total
}

#[test]
fun each_trade_pays_treasury_and_maker_immediately_and_only_once() {
    let mut scenario = test_scenario::begin(FEE_ADMIN);
    open_fee_pool(&mut scenario, false);
    place_fee_order(&mut scenario, @0xA1, FEE_QTY, 0, 0, FEE_QTY, false, false, false);
    place_fee_order(&mut scenario, @0xB1, 0, FEE_QTY, 0, FEE_QTY, true, false, false);

    // No stake, epoch change or claim: both shares move in the trade itself.
    test_scenario::next_tx(&mut scenario, FEE_ADMIN);
    assert!(treasury_coin_value<FeeBase>(&scenario) == TREASURY_SHARE, 0);
    assert!(treasury_coin_value<FeeQuote>(&scenario) == 0, 1);
    pull_settled(&mut scenario, @0xA1);
    let (base, quote, _) = balances_of(&mut scenario, @0xA1);
    assert!(base == MAKER_REBATE && quote == FEE_QTY, 2);

    // Orders that don't fill and later epochs never pay again.
    place_fee_order(&mut scenario, @0xA2, FEE_QTY, 0, 0, FEE_QTY, false, false, false);
    test_scenario::next_epoch(&mut scenario, FEE_ADMIN);
    place_fee_order(&mut scenario, @0xA3, FEE_QTY, 0, 0, FEE_QTY, false, false, false);
    test_scenario::next_tx(&mut scenario, FEE_ADMIN);
    assert!(treasury_coin_value<FeeBase>(&scenario) == TREASURY_SHARE, 3);
    assert!(treasury_coin_value<FeeQuote>(&scenario) == 0, 4);
    test_scenario::end(scenario);
}

#[test]
fun trades_pay_treasury_and_makers_in_all_assets() {
    let mut scenario = test_scenario::begin(FEE_ADMIN);
    open_fee_pool(&mut scenario, false);
    place_fee_order(&mut scenario, @0xA1, FEE_QTY, 0, 0, FEE_QTY, false, false, false);
    place_fee_order(&mut scenario, @0xB1, 0, FEE_QTY, 0, FEE_QTY, true, false, false);
    place_fee_order(&mut scenario, @0xA2, 0, FEE_QTY, 0, FEE_QTY, true, false, false);
    place_fee_order(&mut scenario, @0xB2, FEE_QTY, 0, 0, FEE_QTY, false, false, false);
    place_fee_order(&mut scenario, @0xA3, FEE_QTY, 0, 0, FEE_QTY, false, true, true);
    place_fee_order(&mut scenario, @0xB3, 0, FEE_QTY, 10_000, FEE_QTY, true, true, false);

    test_scenario::next_tx(&mut scenario, FEE_ADMIN);
    assert!(treasury_coin_value<FeeBase>(&scenario) == TREASURY_SHARE, 0);
    assert!(treasury_coin_value<FeeQuote>(&scenario) == TREASURY_SHARE, 1);
    assert!(treasury_coin_value<MYSO>(&scenario) == 300, 2);
    pull_settled(&mut scenario, @0xA2);
    let (base, quote, _) = balances_of(&mut scenario, @0xA2);
    assert!(base == FEE_QTY && quote == MAKER_REBATE, 3);
    pull_settled(&mut scenario, @0xA3);
    let (_, quote, myso) = balances_of(&mut scenario, @0xA3);
    assert!(quote == FEE_QTY && myso == 700, 4);
    test_scenario::end(scenario);
}

#[test]
fun exact_output_quote_fills_one_large_order() {
    let mut scenario = test_scenario::begin(FEE_ADMIN);
    open_fee_pool(&mut scenario, false);
    let target = 1_000_000_000;
    place_fee_order(
        &mut scenario,
        @0xA1,
        1_100_000_000,
        0,
        0,
        1_100_000_000,
        false,
        false,
        false,
    );
    test_scenario::next_tx(&mut scenario, @0xB1);
    let pool = test_scenario::take_shared<Pool<FeeBase, FeeQuote>>(&scenario);
    let clock = test_scenario::take_shared<Clock>(&scenario);
    let (base_out, quote_in, myso) = {
        let ctx = test_scenario::ctx(&mut scenario);
        let manager = balance_manager::new(ctx);
        let (base_out, quote_in, myso) = pool.get_quote_quantity_in(
            target,
            false,
            &clock,
            ctx,
        );
        transfer::public_transfer(manager, @0xB1);
        (base_out, quote_in, myso)
    };
    assert!(base_out >= target, 0);
    assert!(quote_in > 0, 1);
    assert!(myso == 0, 2);
    test_scenario::return_shared(pool);
    test_scenario::return_shared(clock);
    test_scenario::end(scenario);
}

#[test]
fun quote_net_includes_the_ewma_addon() {
    let mut scenario = test_scenario::begin(FEE_ADMIN);
    open_fee_pool(&mut scenario, false);
    place_fee_order(&mut scenario, @0xA1, FEE_QTY, 0, 0, FEE_QTY, false, false, false);
    test_scenario::next_tx(&mut scenario, FEE_ADMIN);
    let mut pool = test_scenario::take_shared<Pool<FeeBase, FeeQuote>>(&scenario);
    let cap = test_scenario::take_from_sender<OrderbookAdminCap>(&scenario);
    let clock = test_scenario::take_shared<Clock>(&scenario);
    let net = {
        let ctx = test_scenario::ctx(&mut scenario);
        let _gas = tx_context::create(
            FEE_ADMIN,
            x"3a985da74fe225b2045c172d6bd390bd855f086e3e9d525b46bfe24511431532",
            0,
            0,
            0,
            1,
            1000,
            1_000_000_000,
            option::none(),
        );
        pool.enable_ewma_state(&cap, true, &clock, ctx);
        pool.set_ewma_params(
            &cap,
            constants::default_ewma_alpha(),
            0,
            1_000_000,
            &clock,
            ctx,
        );
        {
            let ewma: &mut EWMAState = pool.id.borrow_mut(constants::ewma_df_key());
            ewma.set_observation_for_testing(0, 1);
        };
        let manager = balance_manager::new(ctx);
        let quote = pool.quote_swap(0, FEE_QTY, false, &clock, ctx);
        let net = quote_net_base_out(&quote);
        let (base_out, quote_out, myso_out) = pool.swap_exact_quote_for_base(&fee_route_for_tests(),
            coin::mint_for_testing<FeeQuote>(FEE_QTY, ctx),
            coin::mint_for_testing<MYSO>(0, ctx),
            net,
            false,
            &clock,
            ctx,
        );
        assert!(base_out.value() >= net, 1);
        coin::burn_for_testing(base_out);
        coin::burn_for_testing(quote_out);
        coin::burn_for_testing(myso_out);
        transfer::public_transfer(manager, FEE_ADMIN);
        net
    };
    assert!(net > 0 && net < FEE_QTY - TAKER_RECEIVED_FEE, 0);
    test_scenario::return_shared(pool);
    test_scenario::return_shared(clock);
    test_scenario::return_to_sender(&scenario, cap);
    test_scenario::end(scenario);
}

#[test]
fun each_maker_earns_only_from_its_own_fill() {
    let mut scenario = test_scenario::begin(FEE_ADMIN);
    open_fee_pool(&mut scenario, false);
    place_fee_order(&mut scenario, @0xA1, FEE_QTY, 0, 0, FEE_QTY, false, false, true);
    place_fee_order(&mut scenario, @0xA2, FEE_QTY * 3, 0, 0, FEE_QTY * 3, false, false, false);
    place_fee_order(&mut scenario, @0xB1, 0, FEE_QTY * 2, 10_000, FEE_QTY * 2, true, true, false);
    test_scenario::next_tx(&mut scenario, FEE_ADMIN);
    // 2,000 MYSO in taker fees over two equal fills: 700 to each maker, 600 to the treasury.
    assert!(treasury_coin_value<MYSO>(&scenario) == 600, 0);
    pull_settled(&mut scenario, @0xA1);
    let (_, _, myso) = balances_of(&mut scenario, @0xA1);
    assert!(myso == 700, 1);
    pull_settled(&mut scenario, @0xA2);
    let (_, _, myso) = balances_of(&mut scenario, @0xA2);
    assert!(myso == 700, 2);
    test_scenario::end(scenario);
}

#[test]
fun multi_fill_rounding_attributes_exactly_the_taker_fee_charged() {
    let mut scenario = test_scenario::begin(FEE_ADMIN);
    open_fee_pool(&mut scenario, false);
    place_fee_order(&mut scenario, @0xA1, 1000, 0, 0, 1000, false, false, false);
    place_fee_order(&mut scenario, @0xA2, 1000, 0, 0, 1000, false, false, false);
    place_fee_order(&mut scenario, @0xA3, 1000, 0, 0, 1000, false, false, false);
    place_fee_order(&mut scenario, @0xA4, 1000, 0, 0, 1000, false, false, false);
    test_scenario::next_tx(&mut scenario, @0xB1);
    let mut pool = test_scenario::take_shared<Pool<FeeBase, FeeQuote>>(&scenario);
    let clock = test_scenario::take_shared<Clock>(&scenario);
    let ctx = test_scenario::ctx(&mut scenario);
    let mut manager = balance_manager::new(ctx);
    manager.deposit(coin::mint_for_testing<FeeQuote>(4000, ctx), ctx);
    let proof = manager.generate_proof_as_owner(ctx);
    let mut info = pool.place_limit_order(&fee_route_for_tests(), &mut manager, &proof, 1, constants::no_restriction(),
        constants::self_matching_allowed(), FEE_PRICE, 4000, true, false, FEE_EXPIRE, &clock, ctx);
    assert!(info.paid_fees() == 5, 0);
    let fills = info.fills_ref();
    let mut sum = 0;
    let mut i = 0;
    while (i < fills.length()) { sum = sum + fills[i].taker_fee(); i = i + 1; };
    assert!(fills.length() == 4 && sum == 5, 1);
    assert!(manager.balance<FeeBase>() == 3995, 2);
    test_scenario::return_shared(pool); test_scenario::return_shared(clock);
    transfer::public_transfer(manager, @0xB1);
    test_scenario::end(scenario);
}

#[test]
fun allowed_self_trade_still_pays_the_treasury_its_share() {
    let mut scenario = test_scenario::begin(FEE_ADMIN);
    open_fee_pool(&mut scenario, false);
    place_fee_order(&mut scenario, FEE_ADMIN, FEE_QTY, FEE_QTY, 0, FEE_QTY, false, false, false);
    test_scenario::next_tx(&mut scenario, FEE_ADMIN);
    let mut pool = test_scenario::take_shared<Pool<FeeBase, FeeQuote>>(&scenario);
    let clock = test_scenario::take_shared<Clock>(&scenario);
    let mut manager = test_scenario::take_from_sender<BalanceManager>(&scenario);
    let ctx = test_scenario::ctx(&mut scenario);
    let proof = manager.generate_proof_as_owner(ctx);
    pool.place_limit_order(&fee_route_for_tests(), &mut manager, &proof, 1, constants::no_restriction(),
        constants::self_matching_allowed(), FEE_PRICE, FEE_QTY, true, false, FEE_EXPIRE, &clock, ctx);
    // The trader's maker side is credited before its taker side settles.
    assert!(manager.balance<FeeBase>() == FEE_QTY - TREASURY_SHARE, 0);
    assert!(manager.balance<FeeQuote>() == FEE_QTY, 1);
    test_scenario::return_shared(pool);
    test_scenario::return_shared(clock);
    test_scenario::return_to_sender(&scenario, manager);
    test_scenario::next_tx(&mut scenario, FEE_ADMIN);
    // Controlling both the maker and the treasury changes custody, not total assets.
    assert!(treasury_coin_value<FeeBase>(&scenario) == TREASURY_SHARE, 2);
    test_scenario::end(scenario);
}

#[test_only]
fun set_share_as_admin(scenario: &mut Scenario, share: u64) {
    test_scenario::next_tx(scenario, FEE_ADMIN);
    let mut pool = test_scenario::take_shared<Pool<FeeBase, FeeQuote>>(scenario);
    let cap = test_scenario::take_from_sender<OrderbookAdminCap>(scenario);
    pool.set_maker_rebate_share_admin(&cap, share, test_scenario::ctx(scenario));
    test_scenario::return_shared(pool);
    test_scenario::return_to_sender(scenario, cap);
}

#[test_only]
fun assert_admin_share_applies_next_epoch(share: u64) {
    let mut scenario = test_scenario::begin(FEE_ADMIN);
    open_fee_pool(&mut scenario, false);
    place_fee_order(&mut scenario, @0xA1, FEE_QTY * 2, 0, 0, FEE_QTY * 2, false, false, true);
    set_share_as_admin(&mut scenario, share);
    test_scenario::next_tx(&mut scenario, FEE_ADMIN);
    {
        let pool = test_scenario::take_shared<Pool<FeeBase, FeeQuote>>(&scenario);
        let (_, _, current) = pool.pool_trade_params();
        let (_, _, next) = pool.pool_trade_params_next();
        assert!(current == 700_000_000 && next == share, 0);
        test_scenario::return_shared(pool);
    };
    // The change cannot touch fills in the current epoch.
    place_fee_order(&mut scenario, @0xB1, 0, FEE_QTY, 10_000, FEE_QTY, true, true, false);
    test_scenario::next_epoch(&mut scenario, @0xB2);
    place_fee_order(&mut scenario, @0xB2, 0, FEE_QTY, 10_000, FEE_QTY, true, true, false);
    test_scenario::next_tx(&mut scenario, FEE_ADMIN);
    assert!(treasury_coin_value<MYSO>(&scenario) == 300 + 1000 - math::mul(1000, share), 1);
    pull_settled(&mut scenario, @0xA1);
    let (_, _, myso) = balances_of(&mut scenario, @0xA1);
    assert!(myso == 700 + math::mul(1000, share), 2);
    test_scenario::end(scenario);
}

#[test]
fun admin_sixty_forty_split_applies_next_epoch() {
    assert_admin_share_applies_next_epoch(600_000_000);
}

#[test]
fun admin_minimum_fifty_percent_share_applies_next_epoch() {
    assert_admin_share_applies_next_epoch(500_000_000);
}

#[test]
fun admin_maximum_ninety_percent_share_applies_next_epoch() {
    assert_admin_share_applies_next_epoch(900_000_000);
}

#[test]
#[expected_failure(abort_code = 6, location = orderbook::governance)]
fun admin_cannot_give_makers_the_whole_fee() {
    let mut scenario = test_scenario::begin(FEE_ADMIN);
    open_fee_pool(&mut scenario, false);
    set_share_as_admin(&mut scenario, 1_000_000_000);
    test_scenario::end(scenario);
}

#[test]
#[expected_failure(abort_code = 14, location = orderbook::registry)]
fun trade_rejects_route_from_another_treasury_even_without_fees() {
    let mut scenario = test_scenario::begin(FEE_ADMIN);
    open_fee_pool(&mut scenario, false);
    let wrong = orderbook::registry::fee_route_for_testing(object::id_from_address(@0xBAD), @0xBAD);
    // A resting order charges no fee but must still be refused.
    place_fee_order_with_route(&mut scenario, &wrong, @0xA1, FEE_QTY, 0, 0, FEE_QTY, false, false, false);
    test_scenario::end(scenario);
}
