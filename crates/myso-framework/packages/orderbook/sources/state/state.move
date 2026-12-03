// Copyright (c) Mysten Labs, Inc.
// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

/// State module represents the current state of the pool. It maintains all
/// the accounts, history, and fee parameters. It also processes all the
/// transactions and updates the state accordingly.
module orderbook::state;

use orderbook::{
    account::{Self, Account},
    balances::{Self, Balances},
    constants,
    ewma::EWMAState,
    fill::Fill,
    governance::{Self, Governance},
    history::{Self, History},
    order::Order,
    order_info::OrderInfo
};
use myso::{event, table::{Self, Table}};

// === Errors ===
const EMaxOpenOrders: u64 = 2;

// === Structs ===
public struct State has store {
    accounts: Table<ID, Account>,
    history: History,
    governance: Governance,
}

public struct TakerFeePenaltyApplied has copy, drop {
    pool_id: ID,
    balance_manager_id: ID,
    order_id: u128,
    taker_fee_without_penalty: u64,
    taker_fee: u64,
}

public(package) fun empty(whitelisted: bool, stable_pool: bool, ctx: &mut TxContext): State {
    let governance = governance::empty(whitelisted, stable_pool, ctx);
    let trade_params = governance.trade_params();
    let history = history::empty(trade_params, ctx);

    State { history, governance, accounts: table::new(ctx) }
}

/// Up until this point, an OrderInfo object has been created and potentially
/// filled. The OrderInfo object contains all of the necessary information to
/// update the state of the pool. This includes the volumes for the taker and
/// potentially multiple makers.
/// Fills are processed first, settling funds for those makers. Then the taker's
/// fee is charged and each filled maker is credited its share of that fee on its
/// own fill. Finally, the taker's balances are settled.
/// Also returns the fees not credited to makers; the pool pays them to the
/// ecosystem wallet in the same transaction.
public(package) fun process_create(
    self: &mut State,
    order_info: &mut OrderInfo,
    ewma_state: &EWMAState,
    pool_id: ID,
    ctx: &TxContext,
): (Balances, Balances, Balances) {
    self.refresh(pool_id, ctx);
    let mut ecosystem_fees = self.process_fills(order_info.fills_ref(), ctx);

    let taker = order_info.balance_manager_id();
    self.update_account(taker, ctx);

    // Whitelisted pools store a zero taker fee. `apply_taker_penalty` leaves that zero alone.
    let taker_fee_without_penalty = self.governance.trade_params().taker_fee();
    let taker_fee = ewma_state.apply_taker_penalty(taker_fee_without_penalty, ctx);
    if (taker_fee > taker_fee_without_penalty) {
        event::emit(TakerFeePenaltyApplied {
            pool_id,
            balance_manager_id: taker,
            order_id: order_info.order_id(),
            taker_fee_without_penalty,
            taker_fee,
        });
    };
    let maker_fee = self.governance.trade_params().maker_fee();

    {
        let account = &mut self.accounts[taker];
        if (order_info.order_inserted()) {
            assert!(account.open_orders().length() < constants::max_open_orders(), EMaxOpenOrders);
            account.add_order(order_info.order_id());
        };
        account.add_taker_volume(order_info.executed_quantity());
    };

    let (mut settled, mut owed) = order_info.calculate_partial_fill_balances(
        taker_fee,
        maker_fee,
    );
    let paid_fees = order_info.paid_fees_balances();
    self.history.add_total_fees_collected(paid_fees);
    ecosystem_fees.add_balances(paid_fees);

    // Credited before the taker settles, so a self-matching taker receives its own rebate now.
    let rebates = self.credit_maker_rebates(order_info.fills_ref());
    ecosystem_fees.sub_base(rebates.base());
    ecosystem_fees.sub_quote(rebates.quote());
    ecosystem_fees.sub_myso(rebates.myso());

    let (old_settled, old_owed) = self.accounts[taker].settle();
    settled.add_balances(old_settled);
    owed.add_balances(old_owed);

    (settled, owed, ecosystem_fees)
}

public(package) fun withdraw_settled_amounts(
    self: &mut State,
    balance_manager_id: ID,
): (Balances, Balances) {
    if (self.accounts.contains(balance_manager_id)) {
        let account = &mut self.accounts[balance_manager_id];

        account.settle()
    } else {
        (balances::empty(), balances::empty())
    }
}

/// Update account settled balances and volumes.
/// Remove order from account orders.
public(package) fun process_cancel(
    self: &mut State,
    order: &mut Order,
    balance_manager_id: ID,
    pool_id: ID,
    ctx: &TxContext,
): (Balances, Balances) {
    self.refresh(pool_id, ctx);
    self.update_account(balance_manager_id, ctx);
    order.set_canceled();

    let epoch = order.epoch();
    let maker_fee = self.history.historic_maker_fee(epoch);
    let balances = order.calculate_cancel_refund(maker_fee, option::none());

    let account = &mut self.accounts[balance_manager_id];
    account.remove_order(order.order_id());
    account.add_settled_balances(balances);

    account.settle()
}

/// Given the modified quantity, update account settled balances and volumes.
public(package) fun process_modify(
    self: &mut State,
    balance_manager_id: ID,
    cancel_quantity: u64,
    order: &Order,
    pool_id: ID,
    ctx: &TxContext,
): (Balances, Balances) {
    self.refresh(pool_id, ctx);
    self.update_account(balance_manager_id, ctx);

    let epoch = order.epoch();
    let maker_fee = self.history.historic_maker_fee(epoch);
    let balances = order.calculate_cancel_refund(
        maker_fee,
        option::some(cancel_quantity),
    );

    self.accounts[balance_manager_id].add_settled_balances(balances);

    self.accounts[balance_manager_id].settle()
}

/// Schedule the taker fee for the next epoch.
public(package) fun set_next_taker_fee(
    self: &mut State,
    pool_id: ID,
    taker_fee: u64,
    ctx: &TxContext,
) {
    self.refresh(pool_id, ctx);
    self.governance.set_next_taker_fee(taker_fee);
}

/// Schedule the maker rebate share for the next epoch.
public(package) fun set_next_maker_rebate_share(
    self: &mut State,
    pool_id: ID,
    maker_rebate_share: u64,
    ctx: &TxContext,
) {
    self.refresh(pool_id, ctx);
    self.governance.set_next_maker_rebate_share(maker_rebate_share);
}

public(package) fun governance(self: &State): &Governance {
    &self.governance
}

public(package) fun account_exists(self: &State, balance_manager_id: ID): bool {
    self.accounts.contains(balance_manager_id)
}

public(package) fun account(self: &State, balance_manager_id: ID): &Account {
    &self.accounts[balance_manager_id]
}

public(package) fun history(self: &State): &History {
    &self.history
}

// === Private Functions ===
/// Roll fee parameters and history into the current epoch.
fun refresh(self: &mut State, pool_id: ID, ctx: &TxContext) {
    self.governance.update(pool_id, ctx);
    self.history.update(self.governance.trade_params(), pool_id, ctx);
}

/// Process fills for all makers. Update maker accounts and history.
/// Returns the maker fees collected on these fills (0 under current fee rules).
fun process_fills(self: &mut State, fills: &mut vector<Fill>, ctx: &TxContext): Balances {
    let mut maker_fees = balances::empty();
    let mut i = 0;
    let num_fills = fills.length();
    while (i < num_fills) {
        let fill = &mut fills[i];
        let maker = fill.balance_manager_id();
        self.update_account(maker, ctx);
        let account = &mut self.accounts[maker];
        account.process_maker_fill(fill);

        let base_volume = fill.base_quantity();
        let quote_volume = fill.quote_quantity();
        let historic_maker_fee = self.history.historic_maker_fee(fill.maker_epoch());
        let maker_is_bid = !fill.taker_is_bid();
        let maker_pays_myso = fill.maker_fee_is_myso();
        let mut fee_quantity = fill
            .maker_myso_price()
            .fee_quantity(base_volume, quote_volume, maker_is_bid);

        fee_quantity.apply_fee_rate(historic_maker_fee, !maker_pays_myso);

        if (!fill.expired()) {
            fill.set_fill_maker_fee(&fee_quantity);
            self.history.add_volume(base_volume);
            self.history.add_total_fees_collected(fee_quantity);
            maker_fees.add_balances(fee_quantity);
            if (!maker_pays_myso) {
                account.debit_received_fee(fee_quantity);
            };
        } else if (maker_pays_myso) {
            account.add_settled_balances(fee_quantity);
        };

        i = i + 1;
    };
    maker_fees
}

/// Credit each filled maker its share of the taker fee charged on its own fill.
/// The credit sits in the maker's settled balance, withdrawn with its trade proceeds.
/// Returns the total credited.
fun credit_maker_rebates(self: &mut State, fills: &mut vector<Fill>): Balances {
    let mut total = balances::empty();
    let mut i = 0;
    let num_fills = fills.length();
    while (i < num_fills) {
        let fill = &mut fills[i];
        if (!fill.expired()) {
            let rebate = self.history.maker_rebate(fill.taker_fee_balances());
            fill.set_fill_maker_rebate(&rebate);
            self.accounts[fill.balance_manager_id()].add_settled_balances(rebate);
            total.add_balances(rebate);
        };
        i = i + 1;
    };
    self.history.add_maker_rebates_paid(total);
    total
}

/// If account doesn't exist, create it. Roll its volumes into the current epoch.
fun update_account(self: &mut State, balance_manager_id: ID, ctx: &TxContext) {
    if (!self.accounts.contains(balance_manager_id)) {
        self.accounts.add(balance_manager_id, account::empty(ctx));
    };

    self.accounts[balance_manager_id].update(ctx);
}
