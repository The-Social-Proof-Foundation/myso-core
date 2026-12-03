// Copyright (c) Mysten Labs, Inc.
// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

/// History module tracks the volume and fee data for the current epoch and past
/// epochs. Past maker fees are used to calculate fills for old orders.
module orderbook::history;

use orderbook::{balances::{Self, Balances}, trade_params::TradeParams};
use myso::{event, table::{Self, Table}};

// === Errors ===
const EHistoricVolumesNotFound: u64 = 0;

// === Structs ===
/// `Volumes` represents volume data for a single epoch.
/// Using flashloans on a whitelisted pool, assuming 1_000_000 * 1_000_000_000
/// in volume per trade, at 1 trade per millisecond, the total volume can reach
/// 1_000_000 * 1_000_000_000 * 1000 * 60 * 60 * 24 * 365 = 8.64e22 in one
/// epoch.
public struct Volumes has copy, drop, store {
    total_volume: u128,
    total_fees_collected: Balances,
    maker_rebates_paid: Balances,
    trade_params: TradeParams,
}

/// `History` represents the volume data for the current epoch and past epochs.
public struct History has store {
    epoch: u64,
    volumes: Volumes,
    historic_volumes: Table<u64, Volumes>,
}

public struct EpochData has copy, drop, store {
    epoch: u64,
    pool_id: ID,
    total_volume: u128,
    base_fees_collected: u64,
    quote_fees_collected: u64,
    myso_fees_collected: u64,
    base_maker_rebates: u64,
    quote_maker_rebates: u64,
    myso_maker_rebates: u64,
    taker_fee: u64,
    maker_fee: u64,
    maker_rebate_share: u64,
}

// === Public-Package Functions ===
/// Create a new `History` instance. Called once upon pool creation. A single
/// blank `Volumes` instance is created and added to the historic_volumes table.
public(package) fun empty(trade_params: TradeParams, ctx: &mut TxContext): History {
    let volumes = new_volumes(trade_params);
    let mut history = History {
        epoch: ctx.epoch(),
        volumes,
        historic_volumes: table::new(ctx),
    };
    history.historic_volumes.add(ctx.epoch(), volumes);

    history
}

/// Update the epoch if it has changed, archiving the closed epoch's volume data.
public(package) fun update(
    self: &mut History,
    trade_params: TradeParams,
    pool_id: ID,
    ctx: &TxContext,
) {
    let epoch = ctx.epoch();
    if (self.epoch == epoch) return;
    if (self.historic_volumes.contains(self.epoch)) {
        self.historic_volumes.remove(self.epoch);
    };
    self.historic_volumes.add(self.epoch, self.volumes);

    event::emit(EpochData {
        epoch: self.epoch,
        pool_id,
        total_volume: self.volumes.total_volume,
        base_fees_collected: self.volumes.total_fees_collected.base(),
        quote_fees_collected: self.volumes.total_fees_collected.quote(),
        myso_fees_collected: self.volumes.total_fees_collected.myso(),
        base_maker_rebates: self.volumes.maker_rebates_paid.base(),
        quote_maker_rebates: self.volumes.maker_rebates_paid.quote(),
        myso_maker_rebates: self.volumes.maker_rebates_paid.myso(),
        taker_fee: self.volumes.trade_params.taker_fee(),
        maker_fee: self.volumes.trade_params.maker_fee(),
        maker_rebate_share: self.volumes.trade_params.maker_rebate_share(),
    });

    self.epoch = epoch;
    self.reset_volumes(trade_params);
    self.historic_volumes.add(self.epoch, self.volumes);
}

/// Reset the current epoch's volume data.
public(package) fun reset_volumes(self: &mut History, trade_params: TradeParams) {
    event::emit(self.volumes);
    self.volumes = new_volumes(trade_params);
}

public(package) fun add_volume(self: &mut History, maker_volume: u64) {
    self.volumes.total_volume = self.volumes.total_volume + (maker_volume as u128);
}

/// The current epoch's share of `fees` that the filled maker earns. Rounds down, so
/// rounding dust stays with the treasury and a rebate can never exceed the fee.
public(package) fun maker_rebate(self: &History, fees: Balances): Balances {
    let mut rebate = fees;
    rebate.mul(self.volumes.trade_params.maker_rebate_share());
    rebate
}

public(package) fun add_maker_rebates_paid(self: &mut History, rebates: Balances) {
    self.volumes.maker_rebates_paid.add_balances(rebates);
}

public(package) fun historic_maker_fee(self: &History, epoch: u64): u64 {
    assert!(self.historic_volumes.contains(epoch), EHistoricVolumesNotFound);

    self.historic_volumes[epoch].trade_params.maker_fee()
}

public(package) fun add_total_fees_collected(self: &mut History, fees: Balances) {
    self.volumes.total_fees_collected.add_balances(fees);
}

fun new_volumes(trade_params: TradeParams): Volumes {
    Volumes {
        total_volume: 0,
        total_fees_collected: balances::empty(),
        maker_rebates_paid: balances::empty(),
        trade_params,
    }
}

#[test]
fun maker_rebate_rounds_down_and_never_exceeds_the_fee() {
    let mut ctx = myso::tx_context::dummy();
    let params = orderbook::trade_params::new(
        1_000_000,
        0,
        orderbook::constants::default_maker_rebate_share(),
    );
    let h = empty(params, &mut ctx);
    let r = h.maker_rebate(balances::new(1, 2, 3));
    assert!(r.base() == 0 && r.quote() == 1 && r.myso() == 2, 0);
    let r = h.maker_rebate(balances::new(1000, 0, 10));
    assert!(r.base() == 700 && r.quote() == 0 && r.myso() == 7, 1);
    let r = h.maker_rebate(balances::empty());
    assert!(r.base() == 0 && r.quote() == 0 && r.myso() == 0, 2);
    std::unit_test::destroy(h);
}
