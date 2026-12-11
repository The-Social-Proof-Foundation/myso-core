// Copyright (c) Mysten Labs, Inc.
// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

module coin_deny_list_v2::regulated_coin;

use myso::coin::{Self, CoinCreationAdminCap};

public struct REGULATED_COIN has drop {}

/// After genesis only the `CoinCreationAdminCap` holder can create a coin, and `init` can't
/// take the cap, so the coin is created by this call instead of at publish.
public fun create(admin_cap: &CoinCreationAdminCap, ctx: &mut TxContext) {
  let (mut treasury_cap, deny_cap, metadata) = coin::create_regulated_currency_with_admin<REGULATED_COIN>(
    9,
    b"RC",
    b"REGULATED_COIN",
    b"A new regulated coin",
    option::none(),
    true,
    admin_cap,
    ctx,
  );
  transfer::public_transfer(deny_cap, tx_context::sender(ctx));

  let coin = treasury_cap.mint(100_000_000, ctx);
  coin.send_funds(tx_context::sender(ctx));
  transfer::public_freeze_object(treasury_cap);
  transfer::public_freeze_object(metadata);
}
