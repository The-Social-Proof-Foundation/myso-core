// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0
#[test_only]
module social_contracts::ecosystem_treasury_tests {
    use myso::{test_scenario::{Self, Scenario}, coin::{Self, Coin}, clock::{Self, Clock}, myso::MYSO};
    use social_contracts::profile::{Self, EcosystemTreasury, EcosystemTreasuryAdminCap};
    const ADMIN: address = @0xAD;
    public struct OtherToken has drop {}

    fun setup(): Scenario {
        let mut s = test_scenario::begin(ADMIN);
        let ctx = test_scenario::ctx(&mut s);
        profile::share_treasury_for_testing(@0xBEEF, ctx);
        transfer::public_transfer(profile::treasury_admin_for_testing(ctx), ADMIN);
        clock::share_for_testing(clock::create_for_testing(ctx));
        test_scenario::next_tx(&mut s, ADMIN);
        s
    }

    #[test]
    fun partial_unequal_multi_recipient_withdrawal_preserves_other_tokens_and_drains_exactly() {
        let mut s = setup();
        let mut t = test_scenario::take_shared<EcosystemTreasury>(&s);
        let clock = test_scenario::take_shared<Clock>(&s);
        let cap = test_scenario::take_from_sender<EcosystemTreasuryAdminCap>(&s);
        let ctx = test_scenario::ctx(&mut s);
        profile::fund_ecosystem_treasury(&mut t, coin::mint_for_testing<MYSO>(1000, ctx), &clock, ctx);
        profile::fund_ecosystem_treasury(&mut t, coin::mint_for_testing<MYSO>(500, ctx), &clock, ctx);
        profile::fund_ecosystem_treasury(&mut t, coin::mint_for_testing<OtherToken>(700, ctx), &clock, ctx);
        profile::withdraw_from_ecosystem_treasury<MYSO>(&cap, &mut t, vector[@0xA, @0xB], vector[250, 375], 7, &clock, ctx);
        assert!(profile::ecosystem_treasury_balance<MYSO>(&t) == 875, 0);
        assert!(profile::ecosystem_treasury_balance<OtherToken>(&t) == 700, 1);
        profile::withdraw_from_ecosystem_treasury<OtherToken>(&cap, &mut t, vector[@0xC], vector[100], 8, &clock, ctx);
        profile::withdraw_from_ecosystem_treasury<MYSO>(&cap, &mut t, vector[@0xD], vector[875], 9, &clock, ctx);
        assert!(profile::ecosystem_treasury_balance<MYSO>(&t) == 0, 2);
        assert!(profile::ecosystem_treasury_balance<OtherToken>(&t) == 600, 3);
        test_scenario::return_shared(t);
        test_scenario::return_shared(clock);
        test_scenario::return_to_sender(&s, cap);
        test_scenario::next_tx(&mut s, @0xA);
        let coin = test_scenario::take_from_sender<Coin<MYSO>>(&s);
        assert!(coin.value() == 250, 4); coin::burn_for_testing(coin);
        test_scenario::next_tx(&mut s, @0xB);
        let coin = test_scenario::take_from_sender<Coin<MYSO>>(&s);
        assert!(coin.value() == 375, 5); coin::burn_for_testing(coin);
        test_scenario::next_tx(&mut s, @0xC);
        let coin = test_scenario::take_from_sender<Coin<OtherToken>>(&s);
        assert!(coin.value() == 100, 6); coin::burn_for_testing(coin);
        test_scenario::next_tx(&mut s, @0xD);
        let coin = test_scenario::take_from_sender<Coin<MYSO>>(&s);
        assert!(coin.value() == 875, 7); coin::burn_for_testing(coin);
        test_scenario::end(s);
    }

    #[test]
    fun funded_coins_are_partially_distributed_by_new_cap_holder() {
        let mut s = setup();
        let cap = test_scenario::take_from_sender<EcosystemTreasuryAdminCap>(&s);
        transfer::public_transfer(cap, @0x99);
        let mut t = test_scenario::take_shared<EcosystemTreasury>(&s);
        let clock = test_scenario::take_shared<Clock>(&s);
        let ctx = test_scenario::ctx(&mut s);
        let first = coin::mint_for_testing<MYSO>(100, ctx);
        let second = coin::mint_for_testing<MYSO>(40, ctx);
        profile::fund_ecosystem_treasury(&mut t, first, &clock, ctx);
        profile::fund_ecosystem_treasury(&mut t, second, &clock, ctx);
        test_scenario::return_shared(t); test_scenario::return_shared(clock);
        test_scenario::next_tx(&mut s, @0x99);
        let mut t = test_scenario::take_shared<EcosystemTreasury>(&s);
        let clock = test_scenario::take_shared<Clock>(&s);
        let cap = test_scenario::take_from_sender<EcosystemTreasuryAdminCap>(&s);
        profile::withdraw_from_ecosystem_treasury<MYSO>(&cap, &mut t, vector[@0xA, @0xB], vector[50, 35], 1, &clock, test_scenario::ctx(&mut s));
        assert!(profile::ecosystem_treasury_balance<MYSO>(&t) == 55, 1);
        test_scenario::return_shared(t); test_scenario::return_shared(clock);
        test_scenario::return_to_sender(&s, cap);
        test_scenario::next_tx(&mut s, @0xA);
        let coin = test_scenario::take_from_sender<Coin<MYSO>>(&s);
        assert!(coin.value() == 50, 2); coin::burn_for_testing(coin);
        test_scenario::next_tx(&mut s, @0xB);
        let coin = test_scenario::take_from_sender<Coin<MYSO>>(&s);
        assert!(coin.value() == 35, 3); coin::burn_for_testing(coin);
        test_scenario::end(s);
    }

    #[test, expected_failure(abort_code = 3, location = myso::test_scenario)]
    fun payout_wallet_cannot_withdraw_without_the_admin_capability() {
        let mut s = setup();
        test_scenario::next_tx(&mut s, @0xBEEF);
        let mut t = test_scenario::take_shared<EcosystemTreasury>(&s);
        let clock = test_scenario::take_shared<Clock>(&s);
        let cap = test_scenario::take_from_sender<EcosystemTreasuryAdminCap>(&s);
        profile::withdraw_from_ecosystem_treasury<MYSO>(&cap, &mut t, vector[@0xBEEF], vector[1], 0, &clock, test_scenario::ctx(&mut s));
        test_scenario::return_to_sender(&s, cap);
        test_scenario::return_shared(t); test_scenario::return_shared(clock);
        test_scenario::end(s);
    }

    #[test, expected_failure(abort_code = 52, location = social_contracts::profile)]
    fun completed_withdrawal_cannot_spend_the_same_balance_again() {
        let mut s = setup();
        let mut t = test_scenario::take_shared<EcosystemTreasury>(&s);
        let clock = test_scenario::take_shared<Clock>(&s);
        let cap = test_scenario::take_from_sender<EcosystemTreasuryAdminCap>(&s);
        let ctx = test_scenario::ctx(&mut s);
        profile::fund_ecosystem_treasury(&mut t, coin::mint_for_testing<MYSO>(100, ctx), &clock, ctx);
        profile::withdraw_from_ecosystem_treasury<MYSO>(&cap, &mut t, vector[@0xA], vector[100], 0, &clock, ctx);
        test_scenario::return_to_sender(&s, cap);
        test_scenario::return_shared(t); test_scenario::return_shared(clock);
        test_scenario::next_tx(&mut s, ADMIN);
        let mut t = test_scenario::take_shared<EcosystemTreasury>(&s);
        let clock = test_scenario::take_shared<Clock>(&s);
        let cap = test_scenario::take_from_sender<EcosystemTreasuryAdminCap>(&s);
        profile::withdraw_from_ecosystem_treasury<MYSO>(&cap, &mut t, vector[@0xA], vector[100], 0, &clock, test_scenario::ctx(&mut s));
        test_scenario::return_to_sender(&s, cap);
        test_scenario::return_shared(t); test_scenario::return_shared(clock);
        test_scenario::end(s);
    }

    fun rejected_payment(recipients: vector<address>, amounts: vector<u64>, other_token: bool) {
        let mut s = setup();
        let mut t = test_scenario::take_shared<EcosystemTreasury>(&s);
        let clock = test_scenario::take_shared<Clock>(&s);
        let cap = test_scenario::take_from_sender<EcosystemTreasuryAdminCap>(&s);
        let ctx = test_scenario::ctx(&mut s);
        profile::fund_ecosystem_treasury(&mut t, coin::mint_for_testing<MYSO>(100, ctx), &clock, ctx);
        if (other_token) profile::withdraw_from_ecosystem_treasury<OtherToken>(&cap, &mut t, recipients, amounts, 0, &clock, ctx)
        else profile::withdraw_from_ecosystem_treasury<MYSO>(&cap, &mut t, recipients, amounts, 0, &clock, ctx);
        test_scenario::return_to_sender(&s, cap);
        test_scenario::return_shared(t); test_scenario::return_shared(clock);
        test_scenario::end(s);
    }

    #[test, expected_failure(abort_code = 48, location = social_contracts::profile)]
    fun empty_recipients_abort() { rejected_payment(vector[], vector[], false); }
    #[test, expected_failure(abort_code = 49, location = social_contracts::profile)]
    fun mismatched_amounts_abort() { rejected_payment(vector[@0xA, @0xB], vector[20], false); }
    #[test, expected_failure(abort_code = 50, location = social_contracts::profile)]
    fun zero_amount_aborts() { rejected_payment(vector[@0xA], vector[0], false); }
    #[test, expected_failure(abort_code = 51, location = social_contracts::profile)]
    fun zero_recipient_aborts() { rejected_payment(vector[@0x0], vector[1], false); }
    #[test, expected_failure(abort_code = 52, location = social_contracts::profile)]
    fun insufficient_total_aborts() { rejected_payment(vector[@0xA, @0xB], vector[60, 50], false); }
    #[test, expected_failure(abort_code = 52, location = social_contracts::profile)]
    fun wrong_token_cannot_spend_another_balance() { rejected_payment(vector[@0xA], vector[1], true); }
    #[test, expected_failure(abort_code = 17, location = social_contracts::profile)]
    fun overflowing_total_aborts() { rejected_payment(vector[@0xA, @0xB], vector[18446744073709551615, 1], false); }
}
