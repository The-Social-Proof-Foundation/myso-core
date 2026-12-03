// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0
#[test_only]
module social_contracts::orderbook_wallet_routing_tests {
    use myso::{test_scenario::{Self, Scenario}, coin::{Self, Coin}, clock::{Self, Clock}, myso::MYSO};
    use orderbook::{registry::{Self, Registry, FeeRecipient}, pool::{Self, Pool, FeeBase, FeeQuote}, balance_manager::BalanceManager, constants};
    use social_contracts::profile::{Self, EcosystemTreasury, EcosystemTreasuryAdminCap};

    const ADMIN: address = @0xAD;

    fun live_route(s: &Scenario): FeeRecipient {
        let treasury = test_scenario::take_shared<EcosystemTreasury>(s);
        let route = profile::orderbook_fee_recipient(&treasury);
        test_scenario::return_shared(treasury);
        route
    }

    fun change_wallet(s: &mut Scenario, wallet: address) {
        test_scenario::next_tx(s, ADMIN);
        let mut treasury = test_scenario::take_shared<EcosystemTreasury>(s);
        let cap = test_scenario::take_from_sender<EcosystemTreasuryAdminCap>(s);
        let clock = test_scenario::take_shared<Clock>(s);
        profile::update_treasury_address(&cap, &mut treasury, wallet, &clock, test_scenario::ctx(s));
        test_scenario::return_shared(treasury);
        test_scenario::return_shared(clock);
        test_scenario::return_to_sender(s, cap);
    }

    #[test]
    fun creation_and_trade_fees_pay_live_wallet_immediately_and_makers_can_withdraw() {
        let mut s = test_scenario::begin(ADMIN);
        profile::share_treasury_for_testing(@0xBEEF, test_scenario::ctx(&mut s));
        transfer::public_transfer(profile::treasury_admin_for_testing(test_scenario::ctx(&mut s)), ADMIN);
        clock::share_for_testing(clock::create_for_testing(test_scenario::ctx(&mut s)));
        test_scenario::next_tx(&mut s, ADMIN);
        let treasury = test_scenario::take_shared<EcosystemTreasury>(&s);
        let treasury_id = object::id(&treasury);
        registry::test_registry_for_treasury(treasury_id, test_scenario::ctx(&mut s));
        test_scenario::return_shared(treasury);
        test_scenario::next_tx(&mut s, ADMIN);
        let mut registry = test_scenario::take_shared<Registry>(&s);
        let route = live_route(&s);
        let creation_fee = coin::mint_for_testing<MYSO>(constants::pool_creation_fee(), test_scenario::ctx(&mut s));
        pool::create_permissionless_pool<FeeBase, FeeQuote>(&mut registry, &route,
            1_000_000, 1000, 1000, creation_fee, test_scenario::ctx(&mut s));
        test_scenario::return_shared(registry);
        test_scenario::next_tx(&mut s, @0xBEEF);
        let creation_fee = test_scenario::take_from_sender<Coin<MYSO>>(&s);
        assert!(creation_fee.value() == constants::pool_creation_fee(), 0);
        coin::burn_for_testing(creation_fee);

        let route = live_route(&s);
        pool::place_fee_order_with_route(&mut s, &route, @0xA1, 2_000_000, 0, 0, 2_000_000, false, false, false);
        test_scenario::next_tx(&mut s, @0xB1);
        let route = live_route(&s);
        // Each trade pays its 375-unit ecosystem share (30% of 1,250) to the wallet set at that moment.
        pool::place_fee_order_with_route(&mut s, &route, @0xB1, 0, 1_000_000, 0, 1_000_000, true, false, false);
        test_scenario::next_tx(&mut s, @0xBEEF);
        let fee = test_scenario::take_from_sender<Coin<FeeBase>>(&s);
        assert!(fee.value() == 375, 10); coin::burn_for_testing(fee);
        change_wallet(&mut s, @0xCAFE);
        test_scenario::next_epoch(&mut s, @0xB2);
        let route = live_route(&s);
        pool::place_fee_order_with_route(&mut s, &route, @0xB2, 0, 1_000_000, 0, 1_000_000, true, false, false);
        test_scenario::next_epoch(&mut s, @0x99);

        test_scenario::next_tx(&mut s, @0xA1);
        let mut pool = test_scenario::take_shared<Pool<FeeBase, FeeQuote>>(&s);
        let mut manager = test_scenario::take_from_sender<BalanceManager>(&s);
        let ctx = test_scenario::ctx(&mut s);
        let proof = manager.generate_proof_as_owner(ctx);
        // The maker's 70% of both fees (875 each) was credited by the trades themselves.
        pool.withdraw_settled_amounts(&mut manager, &proof);
        assert!(manager.balance<FeeBase>() == 1750, 1);
        pool.withdraw_settled_amounts(&mut manager, &proof);
        assert!(manager.balance<FeeBase>() == 1750, 2);
        coin::burn_for_testing(manager.withdraw<FeeBase>(1750, ctx));
        test_scenario::return_shared(pool);
        test_scenario::return_to_sender(&s, manager);

        test_scenario::next_tx(&mut s, @0xCAFE);
        let fee = test_scenario::take_from_sender<Coin<FeeBase>>(&s);
        assert!(fee.value() == 375, 3); coin::burn_for_testing(fee);
        let treasury = test_scenario::take_shared<EcosystemTreasury>(&s);
        assert!(profile::ecosystem_treasury_balance<FeeBase>(&treasury) == 0, 5);
        assert!(test_scenario::ids_for_address<Coin<FeeBase>>(treasury_id.to_address()).is_empty(), 6);
        assert!(test_scenario::ids_for_address<Coin<FeeBase>>(@0xBEEF).is_empty(), 7);
        test_scenario::return_shared(treasury);
        test_scenario::end(s);
    }
}
