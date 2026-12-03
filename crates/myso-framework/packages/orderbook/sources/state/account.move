// Copyright (c) Mysten Labs, Inc.
// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

/// Account module manages the account data for each user.
module orderbook::account;

use orderbook::{balances::{Self, Balances}, fill::Fill};

const EFeeConsumesOutput: u64 = 0;
use myso::vec_set::{Self, VecSet};

// === Structs ===
/// Account data that is updated every epoch.
/// One Account struct per BalanceManager object.
public struct Account has copy, drop, store {
    epoch: u64,
    open_orders: VecSet<u128>,
    taker_volume: u128,
    maker_volume: u128,
    settled_balances: Balances,
    owed_balances: Balances,
}

// === Public-View Functions ===
public fun open_orders(self: &Account): VecSet<u128> {
    self.open_orders
}

public fun taker_volume(self: &Account): u128 {
    self.taker_volume
}

public fun maker_volume(self: &Account): u128 {
    self.maker_volume
}

public fun total_volume(self: &Account): u128 {
    self.taker_volume + self.maker_volume
}

public fun epoch(self: &Account): u64 {
    self.epoch
}

public fun settled_balances(self: &Account): Balances {
    self.settled_balances
}

// === Public-Package Functions ===
public(package) fun empty(ctx: &TxContext): Account {
    Account {
        epoch: ctx.epoch(),
        open_orders: vec_set::empty(),
        taker_volume: 0,
        maker_volume: 0,
        settled_balances: balances::empty(),
        owed_balances: balances::empty(),
    }
}

/// Reset the per-epoch volumes when the epoch changes.
public(package) fun update(self: &mut Account, ctx: &TxContext) {
    if (self.epoch == ctx.epoch()) return;

    self.epoch = ctx.epoch();
    self.maker_volume = 0;
    self.taker_volume = 0;
}

/// Given a fill, update the account balances and volumes as the maker.
public(package) fun process_maker_fill(self: &mut Account, fill: &Fill) {
    let settled_balances = fill.get_settled_maker_quantities();
    self.settled_balances.add_balances(settled_balances);
    if (!fill.expired()) {
        self.maker_volume = self.maker_volume + (fill.base_quantity() as u128);
    };
    if (fill.expired() || fill.completed()) {
        self.open_orders.remove(&fill.maker_order_id());
    }
}

public(package) fun add_taker_volume(self: &mut Account, volume: u64) {
    self.taker_volume = self.taker_volume + (volume as u128);
}

public(package) fun add_settled_balances(self: &mut Account, balances: Balances) {
    self.settled_balances.add_balances(balances);
}

/// Remove a received-asset trading fee from a maker credit. The fee must be smaller than the output.
public(package) fun debit_received_fee(self: &mut Account, fee: Balances) {
    if (fee.base() > 0) {
        assert!(self.settled_balances.base() > fee.base(), EFeeConsumesOutput);
        self.settled_balances.sub_base(fee.base());
    };
    if (fee.quote() > 0) {
        assert!(self.settled_balances.quote() > fee.quote(), EFeeConsumesOutput);
        self.settled_balances.sub_quote(fee.quote());
    };
}

public(package) fun add_owed_balances(self: &mut Account, balances: Balances) {
    self.owed_balances.add_balances(balances);
}

/// Settle the account balances. Returns the settled and
/// owed balances by this account. Vault uses these values
/// to perform any necessary transfers.
public(package) fun settle(self: &mut Account): (Balances, Balances) {
    let settled = self.settled_balances.reset();
    let owed = self.owed_balances.reset();

    (settled, owed)
}

public(package) fun add_order(self: &mut Account, order_id: u128) {
    self.open_orders.insert(order_id);
}

public(package) fun remove_order(self: &mut Account, order_id: u128) {
    self.open_orders.remove(&order_id)
}

// === Test Functions ===
#[test_only]
public fun owed_balances(self: &Account): Balances {
    self.owed_balances
}
