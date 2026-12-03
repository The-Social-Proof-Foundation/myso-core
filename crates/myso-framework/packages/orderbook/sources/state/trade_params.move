// Copyright (c) Mysten Labs, Inc.
// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

/// TradeParams module contains the trade parameters for a trading pair.
module orderbook::trade_params;

// === Structs ===
public struct TradeParams has copy, drop, store {
    taker_fee: u64,
    maker_fee: u64,
    /// Fraction of each fill's taker fee credited to the filled maker, scaled by 1e9.
    maker_rebate_share: u64,
}

// === Public-Package Functions ===
public(package) fun new(taker_fee: u64, maker_fee: u64, maker_rebate_share: u64): TradeParams {
    assert!(maker_fee == 0, 0);
    assert!(maker_rebate_share <= orderbook::constants::float_scaling(), 1);
    TradeParams { taker_fee, maker_fee, maker_rebate_share }
}

public(package) fun maker_fee(trade_params: &TradeParams): u64 {
    trade_params.maker_fee
}

public(package) fun taker_fee(trade_params: &TradeParams): u64 {
    trade_params.taker_fee
}

public(package) fun maker_rebate_share(self: &TradeParams): u64 {
    self.maker_rebate_share
}
