// Copyright (c) Mysten Labs, Inc.
// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

/// Governance module holds the fee parameters of the `Pool` it is attached to.
/// The orderbook admin schedules changes, which apply at the start of the next epoch
/// so fills in the current epoch always use the terms they were quoted at.
module orderbook::governance;

use orderbook::{constants, trade_params::{Self, TradeParams}};
use myso::event;

// === Errors ===
const EInvalidTakerFee: u64 = 2;
const EWhitelistedPoolCannotChange: u64 = 5;
const EInvalidMakerRebateShare: u64 = 6;

// === Constants ===
const FEE_MULTIPLE: u64 = 1000; // 0.01 basis points
const MIN_TAKER_STABLE: u64 = 10000; // 0.1 basis points
const MAX_TAKER_STABLE: u64 = 100000; // 1 basis points
const MIN_TAKER_VOLATILE: u64 = 100000; // 1 basis points
const MAX_TAKER_VOLATILE: u64 = 1000000; // 10 basis points

// === Structs ===
public struct Governance has store {
    /// Tracks refreshes.
    epoch: u64,
    /// If Pool is whitelisted.
    whitelisted: bool,
    /// If Pool is stable or volatile.
    stable: bool,
    /// Trade parameters for the current epoch.
    trade_params: TradeParams,
    /// Trade parameters for the next epoch.
    next_trade_params: TradeParams,
}

/// Event emitted when trade parameters take effect for a new epoch.
public struct TradeParamsUpdateEvent has copy, drop {
    pool_id: ID,
    taker_fee: u64,
    maker_fee: u64,
    maker_rebate_share: u64,
}

// === Public-Package Functions ===
public(package) fun empty(whitelisted: bool, stable_pool: bool, ctx: &TxContext): Governance {
    let default_taker = if (whitelisted) {
        0
    } else if (stable_pool) {
        MAX_TAKER_STABLE
    } else {
        MAX_TAKER_VOLATILE
    };
    let params = trade_params::new(default_taker, 0, constants::default_maker_rebate_share());
    Governance {
        epoch: ctx.epoch(),
        whitelisted,
        stable: stable_pool,
        trade_params: params,
        next_trade_params: params,
    }
}

public(package) fun whitelisted(self: &Governance): bool {
    self.whitelisted
}

public(package) fun epoch(self: &Governance): u64 {
    self.epoch
}

public(package) fun stable(self: &Governance): bool {
    self.stable
}

/// Update the governance state. This is called at the start of every epoch.
public(package) fun update(self: &mut Governance, pool_id: ID, ctx: &TxContext) {
    let epoch = ctx.epoch();
    if (self.epoch == epoch) return;

    self.epoch = epoch;
    self.trade_params = self.next_trade_params;

    event::emit(TradeParamsUpdateEvent {
        pool_id,
        taker_fee: self.trade_params.taker_fee(),
        maker_fee: self.trade_params.maker_fee(),
        maker_rebate_share: self.trade_params.maker_rebate_share(),
    });
}

/// Schedule the taker fee for the next epoch, within the pool class bounds.
public(package) fun set_next_taker_fee(self: &mut Governance, taker_fee: u64) {
    assert!(!self.whitelisted, EWhitelistedPoolCannotChange);
    assert!(taker_fee % FEE_MULTIPLE == 0, EInvalidTakerFee);
    let (min, max) = if (self.stable) {
        (MIN_TAKER_STABLE, MAX_TAKER_STABLE)
    } else {
        (MIN_TAKER_VOLATILE, MAX_TAKER_VOLATILE)
    };
    assert!(taker_fee >= min && taker_fee <= max, EInvalidTakerFee);
    self.next_trade_params =
        trade_params::new(
            taker_fee,
            self.next_trade_params.maker_fee(),
            self.next_trade_params.maker_rebate_share(),
        );
}

/// Schedule the maker rebate share for the next epoch, within the protocol bounds.
public(package) fun set_next_maker_rebate_share(self: &mut Governance, maker_rebate_share: u64) {
    assert!(!self.whitelisted, EWhitelistedPoolCannotChange);
    assert!(
        maker_rebate_share >= constants::min_maker_rebate_share()
            && maker_rebate_share <= constants::max_maker_rebate_share(),
        EInvalidMakerRebateShare,
    );
    self.next_trade_params =
        trade_params::new(
            self.next_trade_params.taker_fee(),
            self.next_trade_params.maker_fee(),
            maker_rebate_share,
        );
}

public(package) fun trade_params(self: &Governance): TradeParams {
    self.trade_params
}

public(package) fun next_trade_params(self: &Governance): TradeParams {
    self.next_trade_params
}

// === Tests ===
#[test]
fun all_pool_classes_start_with_zero_maker_fees_and_default_share() {
    let ctx = myso::tx_context::dummy();
    let volatile = empty(false, false, &ctx);
    let stable = empty(false, true, &ctx);
    let free = empty(true, false, &ctx);
    assert!(volatile.trade_params().maker_fee() == 0, 0);
    assert!(stable.trade_params().maker_fee() == 0, 1);
    assert!(free.trade_params().maker_fee() == 0 && free.trade_params().taker_fee() == 0, 2);
    assert!(volatile.trade_params().maker_rebate_share() == 700_000_000, 3);
    std::unit_test::destroy(volatile);
    std::unit_test::destroy(stable);
    std::unit_test::destroy(free);
}

#[test]
fun admin_changes_apply_only_next_epoch() {
    let hash = x"0000000000000000000000000000000000000000000000000000000000000000";
    let ctx = myso::tx_context::new(@0x1, hash, 0, 0, 0);
    let mut g = empty(false, false, &ctx);
    g.set_next_maker_rebate_share(600_000_000);
    g.set_next_taker_fee(500_000);
    assert!(g.trade_params().maker_rebate_share() == 700_000_000, 0);
    assert!(g.trade_params().taker_fee() == MAX_TAKER_VOLATILE, 1);
    assert!(g.next_trade_params().maker_rebate_share() == 600_000_000, 2);
    assert!(g.next_trade_params().taker_fee() == 500_000, 3);
    // A second change in the same epoch replaces only its own field.
    g.set_next_maker_rebate_share(900_000_000);
    assert!(g.next_trade_params().taker_fee() == 500_000, 4);
    let next = myso::tx_context::new(@0x1, hash, 1, 0, 0);
    g.update(object::id_from_address(@0xB), &next);
    assert!(g.trade_params().maker_rebate_share() == 900_000_000, 5);
    assert!(g.trade_params().taker_fee() == 500_000, 6);
    std::unit_test::destroy(g);
}

#[test]
#[expected_failure(abort_code = 6, location = orderbook::governance)]
fun share_below_fifty_percent_is_rejected() {
    let ctx = myso::tx_context::dummy();
    let mut g = empty(false, false, &ctx);
    g.set_next_maker_rebate_share(499_999_999);
    std::unit_test::destroy(g);
}

#[test]
#[expected_failure(abort_code = 6, location = orderbook::governance)]
fun share_above_ninety_percent_is_rejected() {
    let ctx = myso::tx_context::dummy();
    let mut g = empty(false, false, &ctx);
    g.set_next_maker_rebate_share(900_000_001);
    std::unit_test::destroy(g);
}

#[test]
#[expected_failure(abort_code = 2, location = orderbook::governance)]
fun stable_taker_fee_above_bound_is_rejected() {
    let ctx = myso::tx_context::dummy();
    let mut g = empty(false, true, &ctx);
    g.set_next_taker_fee(MAX_TAKER_STABLE + FEE_MULTIPLE);
    std::unit_test::destroy(g);
}

#[test]
#[expected_failure(abort_code = 5, location = orderbook::governance)]
fun whitelisted_pool_cannot_change_share() {
    let ctx = myso::tx_context::dummy();
    let mut g = empty(true, false, &ctx);
    g.set_next_maker_rebate_share(600_000_000);
    std::unit_test::destroy(g);
}
