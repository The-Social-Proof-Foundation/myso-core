// Copyright (c) Mysten Labs, Inc.
// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

/// A test coin for multi-currency stress testing.
///
/// MySo only lets the coin-creation admin register a currency after genesis, so the benchmark mints
/// from a witness-created `Supply` instead: a plain `Balance<TEST_COIN>` / `Coin<TEST_COIN>` is all
/// the workload needs, with no registry entry or metadata.
module basics::test_coin;

use myso::balance::{Self, Balance, Supply};
use myso::coin::{Self, Coin};

public struct TEST_COIN has drop {}

/// The supply, owned by the publisher until `create_cap` shares it.
public struct TestCoinSupply has key, store {
    id: UID,
    supply: Supply<TEST_COIN>,
}

public struct TestCoinCap has key, store {
    id: UID,
    supply: Supply<TEST_COIN>,
}

fun init(witness: TEST_COIN, ctx: &mut TxContext) {
    transfer::public_transfer(
        TestCoinSupply { id: object::new(ctx), supply: balance::create_supply(witness) },
        ctx.sender(),
    );
}

public fun create_cap(supply: TestCoinSupply, ctx: &mut TxContext) {
    let TestCoinSupply { id, supply } = supply;
    id.delete();
    transfer::share_object(TestCoinCap {
        id: object::new(ctx),
        supply,
    });
}

public fun mint(cap: &mut TestCoinCap, amount: u64, ctx: &mut TxContext): Coin<TEST_COIN> {
    coin::from_balance(cap.supply.increase_supply(amount), ctx)
}

public fun mint_balance(cap: &mut TestCoinCap, amount: u64): Balance<TEST_COIN> {
    cap.supply.increase_supply(amount)
}

public fun burn(cap: &mut TestCoinCap, coin: Coin<TEST_COIN>) {
    cap.supply.decrease_supply(coin.into_balance());
}
