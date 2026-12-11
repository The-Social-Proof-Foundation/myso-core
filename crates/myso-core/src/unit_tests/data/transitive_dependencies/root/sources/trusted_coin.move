// Copyright (c) Mysten Labs, Inc.
// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

/// Example coin with a trusted owner responsible for minting/burning (e.g., a stablecoin)
module examples::trusted_coin {
    use std::option;
    use myso::coin::{Self, CoinCreationAdminCap, TreasuryCap};
    use myso::transfer;
    use myso::tx_context::{Self, TxContext};

    /// Name of the coin
    public struct TRUSTED_COIN has drop {}

    /// Register the trusted currency to acquire its `TreasuryCap`. After genesis only the
    /// `CoinCreationAdminCap` holder can create a coin, so this is not a module initializer.
    public fun register(admin_cap: &CoinCreationAdminCap, ctx: &mut TxContext) {
        // Get a treasury cap for the coin and give it to the transaction
        // sender
        let (treasury_cap, metadata) = coin::create_currency_with_admin<TRUSTED_COIN>(2, b"TRUSTED", b"", b"", option::none(), admin_cap, ctx);
        transfer::public_freeze_object(metadata);
        transfer::public_transfer(treasury_cap, tx_context::sender(ctx))
    }

    public entry fun mint(treasury_cap: &mut TreasuryCap<TRUSTED_COIN>, ctx: &mut TxContext) {
        let coin = coin::mint<TRUSTED_COIN>(treasury_cap, a::a::a(), ctx);
        transfer::public_transfer(coin, tx_context::sender(ctx));
    }

    public entry fun transfer(treasury_cap: TreasuryCap<TRUSTED_COIN>, recipient: address) {
        transfer::public_transfer(treasury_cap, recipient);
    }
}
