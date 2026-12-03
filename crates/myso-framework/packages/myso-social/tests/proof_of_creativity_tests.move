// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

#[test_only]
#[allow(unused_use, unused_variable, unused_assignment, duplicate_alias)]
module social_contracts::proof_of_creativity_tests {
    use social_contracts::proof_of_creativity as poc;
    use social_contracts::governance;

    use social_contracts::post::{Self, Post};
    use social_contracts::media_asset::{Self, MediaAsset, MediaResolutionRequest};
    use social_contracts::profile::{Self, EcosystemTreasury};
    use social_contracts::poc_vault::PoCVaultDirectory;

    use myso::test_scenario::{Self, Scenario};
    use myso::clock::{Self, Clock};
    use myso::coin;
    use myso::myso::MYSO;

    // Test addresses
    const ADMIN: address = @0xA0;
    const OWNER: address = @0xB0;
    const STRANGER: address = @0xC0;
    const VOTER: address = @0xD0;

    const MEDIA_IMAGE: u8 = 1;
    const MEDIA_VIDEO: u8 = 2;

    #[test]
    fun test_poc_bootstrap_and_update_config() {
        let mut scen = test_scenario::begin(ADMIN);

        test_scenario::next_tx(&mut scen, ADMIN);
        {
            let clock = clock::create_for_testing(test_scenario::ctx(&mut scen));
            let ctx = test_scenario::ctx(&mut scen);
            let gov_ids = governance::bootstrap_init(&clock, ctx);
            poc::test_init(&clock, gov_ids.poc_governance_registry_id(), ctx);
            clock::share_for_testing(clock);
        };

        // Update PoC config including max_votes_per_dispute
        test_scenario::next_tx(&mut scen, ADMIN);
        {
            let clock = test_scenario::take_shared<Clock>(&scen);
            let admin_cap = test_scenario::take_from_sender<poc::PoCAdminCap>(&scen);
            let mut cfg = test_scenario::take_shared<poc::PoCConfig>(&scen);
            poc::update_poc_config(
                &admin_cap,
                &mut cfg,
                ADMIN, // oracle_address
                95,    // image_threshold
                95,    // video_threshold
                95,    // audio_threshold
                100,   // revenue_redirect_percentage
                6_000_000_000, // dispute_cost
                1_000_000_000, // min_vote_stake
                100_000_000_000, // max_vote_stake
                7 * 24 * 60 * 60 * 1000, // voting_duration_ms
                5000,  // max_reasoning_length
                10,    // max_evidence_urls
                5000,  // max_votes_per_dispute
                100,   // claim_treasury_fee_bps (1%)
                500,   // max_referral_bps (5%)
                3000,  // video_embedded_audio_redirect_bps (30% ceiling)
                0,     // dispute_quorum_base_stake (disabled)
                10000, // dispute_second_round_fee_multiplier_bps (1x)
                10000, // dispute_second_round_quorum_multiplier_bps (1x)
                500,   // username_beneficiary_join_referral_bps (5%)
                3,     // max_disputes_per_post
                1,     // min_vault_deposit_amount
                10_000_000_000, // media_asset_dispute_cost
                2,     // max_disputes_per_media_asset
                5000,  // max_embedded_asset_redirect_bps
                &clock,
                test_scenario::ctx(&mut scen)
            );
            test_scenario::return_shared(clock);
            test_scenario::return_to_sender(&scen, admin_cap);
            test_scenario::return_shared(cfg);
        };

        test_scenario::end(scen);
    }

    #[test]
    fun test_second_round_fee_multiplier_math() {
        assert!(poc::test_mul_div_u64_loose(5_000_000_000, 15000, 10000) == 7_500_000_000);
        assert!(poc::test_mul_div_u64_loose(100, 10000, 10000) == 100);
    }

    #[test]
    fun test_bps_to_redirect_percent_rounds() {
        assert!(poc::test_bps_to_redirect_percent(0) == 0);
        assert!(poc::test_bps_to_redirect_percent(50) == 1);
        assert!(poc::test_bps_to_redirect_percent(3000) == 30);
        assert!(poc::test_bps_to_redirect_percent(10000) == 100);
    }

    #[test]
    fun test_similarity_redirect_embed_audio_ceiling_vs_full_video() {
        let threshold = 95u64;
        let score = 100u64;
        let embed_ceiling = poc::test_bps_to_redirect_percent(3000);
        let full_ceiling = 100u64;
        let embed_redirect = poc::test_similarity_redirect_percentage(threshold, score, embed_ceiling);
        let full_redirect = poc::test_similarity_redirect_percentage(threshold, score, full_ceiling);
        assert!(embed_redirect == 30);
        assert!(full_redirect == 100);
    }

    #[test]
    fun test_similarity_same_score_video_vs_audio_threshold() {
        let threshold_video = 90u64;
        let threshold_audio = 95u64;
        let score = 97u64;
        let ceiling = 100u64;
        let video_redirect = poc::test_similarity_redirect_percentage(threshold_video, score, ceiling);
        let audio_redirect = poc::test_similarity_redirect_percentage(threshold_audio, score, ceiling);
        assert!(video_redirect == 70);
        assert!(audio_redirect == 40);
    }

    #[test]
    fun test_assert_embed_audio_flag_ok_for_video() {
        poc::test_assert_embed_audio_derivative_media_type(true, MEDIA_VIDEO);
        poc::test_assert_embed_audio_derivative_media_type(false, MEDIA_IMAGE);
    }

    #[test]
    #[expected_failure(abort_code = poc::EInvalidMediaType, location = social_contracts::proof_of_creativity)]
    fun test_assert_embed_audio_flag_requires_video() {
        poc::test_assert_embed_audio_derivative_media_type(true, MEDIA_IMAGE);
    }

    #[test]
    fun test_self_match_clears_original_creator() {
        let owner = @0xA11CE;
        let cleared = poc::test_clear_self_match_original_creator(owner, option::some(owner));
        assert!(option::is_none(&cleared));
        let other = @0xB0B;
        let kept = poc::test_clear_self_match_original_creator(owner, option::some(other));
        assert!(option::is_some(&kept));
        assert!(*option::borrow(&kept) == other);
    }

    #[test]
    fun test_self_match_skips_derivative_redirect() {
        let owner = @0xA11CE;
        assert!(!poc::test_would_apply_derivative_redirect(owner, option::some(owner), 100, 95));
        assert!(poc::test_would_apply_derivative_redirect(owner, option::some(@0xB0B), 100, 95));
    }

    // === Post-first composition: oracle attaches resolved assets then analyzes in the same PTB ===

    fun soundtrack_id(): ID { object::id_from_address(@0x501) }
    fun video_id(): ID { object::id_from_address(@0x502) }

    /// ADMIN is the oracle (bootstrap default); OWNER's post starts with only the soundtrack.
    fun setup_post_first(): Scenario {
        let mut scen = test_scenario::begin(ADMIN);
        {
            let clock = clock::create_for_testing(test_scenario::ctx(&mut scen));
            let ctx = test_scenario::ctx(&mut scen);
            let gov_ids = governance::bootstrap_init(&clock, ctx);
            poc::test_init(&clock, gov_ids.poc_governance_registry_id(), ctx);
            profile::share_treasury_for_testing(ADMIN, ctx);
            clock::share_for_testing(clock);
        };
        test_scenario::next_tx(&mut scen, OWNER);
        {
            let clock = test_scenario::take_shared<Clock>(&scen);
            post::test_create_post_with_media_asset_ids(
                OWNER,
                vector[soundtrack_id()],
                &clock,
                test_scenario::ctx(&mut scen),
            );
            test_scenario::return_shared(clock);
        };
        scen
    }

    fun attach(scen: &mut Scenario, sender: address, ids: vector<ID>) {
        test_scenario::next_tx(scen, sender);
        let clock = test_scenario::take_shared<Clock>(scen);
        let cfg = test_scenario::take_shared<poc::PoCConfig>(scen);
        let mut p = test_scenario::take_shared<Post>(scen);
        poc::attach_resolved_media_assets(&cfg, &mut p, ids, &clock, test_scenario::ctx(scen));
        test_scenario::return_shared(p);
        test_scenario::return_shared(cfg);
        test_scenario::return_shared(clock);
    }

    fun analyze(scen: &mut Scenario, ids: vector<ID>, contains_unresolved_assets: bool) {
        test_scenario::next_tx(scen, ADMIN);
        let mut clock = test_scenario::take_shared<Clock>(scen);
        clock::increment_for_testing(&mut clock, 1);
        let cfg = test_scenario::take_shared<poc::PoCConfig>(scen);
        let mut registry = test_scenario::take_shared<poc::PoCRegistry>(scen);
        let mut dir = test_scenario::take_shared<PoCVaultDirectory>(scen);
        let mut p = test_scenario::take_shared<Post>(scen);
        let analysis = media_asset::test_composition_analysis_for_assets(
            clock::timestamp_ms(&clock),
            media_asset::usage_social_post(),
            ids,
        );
        poc::analyze_post_composition(
            &cfg,
            &mut registry,
            &mut dir,
            &mut p,
            media_asset::composition_verified(),
            0,
            analysis,
            option::none(),
            option::none(),
            option::none(),
            false,
            contains_unresolved_assets,
            &clock,
            test_scenario::ctx(scen),
        );
        test_scenario::return_shared(p);
        test_scenario::return_shared(dir);
        test_scenario::return_shared(registry);
        test_scenario::return_shared(cfg);
        test_scenario::return_shared(clock);
    }

    fun assert_post_assets(scen: &mut Scenario, expected: vector<ID>) {
        test_scenario::next_tx(scen, ADMIN);
        let p = test_scenario::take_shared<Post>(scen);
        assert!(*post::media_asset_ids(&p) == expected, 0);
        test_scenario::return_shared(p);
    }

    fun badges_issued(scen: &mut Scenario): u64 {
        test_scenario::next_tx(scen, ADMIN);
        let registry = test_scenario::take_shared<poc::PoCRegistry>(scen);
        let (badges, _, _, _) = poc::get_registry_stats(&registry);
        test_scenario::return_shared(registry);
        badges
    }

    #[test]
    fun test_post_first_attach_then_analyze_succeeds() {
        let mut scen = setup_post_first();
        attach(&mut scen, ADMIN, vector[video_id()]);
        assert_post_assets(&mut scen, vector[soundtrack_id(), video_id()]);
        analyze(&mut scen, vector[soundtrack_id(), video_id()], false);
        test_scenario::next_tx(&mut scen, ADMIN);
        {
            let p = test_scenario::take_shared<Post>(&scen);
            assert!(post::composition_status(&p) == media_asset::composition_verified(), 1);
            test_scenario::return_shared(p);
        };
        test_scenario::end(scen);
    }

    #[test]
    #[expected_failure(abort_code = 3, location = social_contracts::proof_of_creativity)]
    fun test_post_first_analyze_without_attach_aborts() {
        let mut scen = setup_post_first();
        analyze(&mut scen, vector[soundtrack_id(), video_id()], false);
        test_scenario::end(scen);
    }

    #[test]
    #[expected_failure(abort_code = 12, location = social_contracts::proof_of_creativity)]
    fun test_attach_from_non_oracle_aborts() {
        let mut scen = setup_post_first();
        attach(&mut scen, STRANGER, vector[video_id()]);
        test_scenario::end(scen);
    }

    #[test]
    fun test_attach_existing_id_is_noop_and_preserves_order() {
        let mut scen = setup_post_first();
        attach(&mut scen, ADMIN, vector[soundtrack_id()]);
        assert_post_assets(&mut scen, vector[soundtrack_id()]);
        attach(&mut scen, ADMIN, vector[video_id(), soundtrack_id()]);
        assert_post_assets(&mut scen, vector[soundtrack_id(), video_id()]);
        attach(&mut scen, ADMIN, vector[video_id()]);
        assert_post_assets(&mut scen, vector[soundtrack_id(), video_id()]);
        test_scenario::end(scen);
    }

    #[test]
    #[expected_failure(abort_code = 6, location = social_contracts::post)]
    fun test_attach_past_max_aborts() {
        let mut scen = setup_post_first();
        let mut ids = vector::empty<ID>();
        let mut i = 0u64;
        while (i < 10u64) {
            vector::push_back(&mut ids, object::id_from_address(myso::address::from_u256((0x900 + i) as u256)));
            i = i + 1;
        };
        attach(&mut scen, ADMIN, ids);
        test_scenario::end(scen);
    }

    #[test]
    fun test_reanalyze_overwrites_and_counts_stats_once() {
        let mut scen = setup_post_first();
        analyze(&mut scen, vector[soundtrack_id()], true);
        assert!(badges_issued(&mut scen) == 1, 0);
        attach(&mut scen, ADMIN, vector[video_id()]);
        analyze(&mut scen, vector[soundtrack_id(), video_id()], false);
        assert!(badges_issued(&mut scen) == 1, 1);
        test_scenario::next_tx(&mut scen, ADMIN);
        {
            let p = test_scenario::take_shared<Post>(&scen);
            let analysis = post::composition_analysis(&p);
            assert!(option::is_some(&analysis), 2);
            assert!(
                media_asset::composition_analysis_matches_assets_for_testing(
                    option::borrow(&analysis),
                    &vector[soundtrack_id(), video_id()],
                ),
                3,
            );
            test_scenario::return_shared(p);
        };
        test_scenario::end(scen);
    }

    fun open_dispute(scen: &mut Scenario) {
        test_scenario::next_tx(scen, OWNER);
        let clock = test_scenario::take_shared<Clock>(scen);
        let cfg = test_scenario::take_shared<poc::PoCConfig>(scen);
        let mut registry = test_scenario::take_shared<poc::PoCRegistry>(scen);
        let treasury = test_scenario::take_shared<EcosystemTreasury>(scen);
        let mut p = test_scenario::take_shared<Post>(scen);
        let payment = coin::mint_for_testing<MYSO>(10_000_000_000, test_scenario::ctx(scen));
        poc::submit_poc_dispute(
            &cfg,
            &mut registry,
            &treasury,
            &mut p,
            std::string::utf8(b"not mine"),
            payment,
            &clock,
            test_scenario::ctx(scen),
        );
        test_scenario::return_shared(p);
        test_scenario::return_shared(treasury);
        test_scenario::return_shared(registry);
        test_scenario::return_shared(cfg);
        test_scenario::return_shared(clock);
    }

    #[test]
    #[expected_failure(abort_code = 34, location = social_contracts::proof_of_creativity)]
    fun test_reanalyze_while_dispute_voting_aborts() {
        let mut scen = setup_post_first();
        analyze(&mut scen, vector[soundtrack_id()], false);
        open_dispute(&mut scen);
        analyze(&mut scen, vector[soundtrack_id()], false);
        test_scenario::end(scen);
    }

    #[test]
    fun test_reanalyze_after_dispute_resolved_succeeds() {
        let mut scen = setup_post_first();
        analyze(&mut scen, vector[soundtrack_id()], false);
        open_dispute(&mut scen);

        test_scenario::next_tx(&mut scen, VOTER);
        {
            let clock = test_scenario::take_shared<Clock>(&scen);
            let cfg = test_scenario::take_shared<poc::PoCConfig>(&scen);
            let mut registry = test_scenario::take_shared<poc::PoCRegistry>(&scen);
            let mut dispute = test_scenario::take_shared<poc::PoCDispute>(&scen);
            let stake = coin::mint_for_testing<MYSO>(1_000_000_000, test_scenario::ctx(&mut scen));
            poc::vote_on_dispute(&cfg, &mut registry, &mut dispute, 1, stake, &clock, test_scenario::ctx(&mut scen));
            test_scenario::return_shared(dispute);
            test_scenario::return_shared(registry);
            test_scenario::return_shared(cfg);
            test_scenario::return_shared(clock);
        };

        test_scenario::next_tx(&mut scen, VOTER);
        {
            let mut clock = test_scenario::take_shared<Clock>(&scen);
            clock::increment_for_testing(&mut clock, 8 * 24 * 60 * 60 * 1000);
            let mut dispute = test_scenario::take_shared<poc::PoCDispute>(&scen);
            let mut p = test_scenario::take_shared<Post>(&scen);
            poc::resolve_dispute_voting(&mut dispute, &mut p, &clock, test_scenario::ctx(&mut scen));
            assert!(post::open_composition_disputes(&p) == 0, 0);
            test_scenario::return_shared(p);
            test_scenario::return_shared(dispute);
            test_scenario::return_shared(clock);
        };

        analyze(&mut scen, vector[soundtrack_id()], false);
        test_scenario::end(scen);
    }

    #[test]
    fun test_analyze_from_parts_builds_matching_analysis() {
        let mut scen = setup_post_first();
        attach(&mut scen, ADMIN, vector[video_id()]);
        test_scenario::next_tx(&mut scen, ADMIN);
        {
            let clock = test_scenario::take_shared<Clock>(&scen);
            let cfg = test_scenario::take_shared<poc::PoCConfig>(&scen);
            let mut registry = test_scenario::take_shared<poc::PoCRegistry>(&scen);
            let mut dir = test_scenario::take_shared<PoCVaultDirectory>(&scen);
            let mut p = test_scenario::take_shared<Post>(&scen);
            poc::analyze_post_composition_from_parts(
                &cfg,
                &mut registry,
                &mut dir,
                &mut p,
                media_asset::composition_verified(),
                0,
                1,
                media_asset::usage_social_post(),
                vector[soundtrack_id(), video_id()],
                vector[1, 1],
                vector[1, 1],
                vector[1, 1],
                vector[media_asset::usage_music_soundtrack(), media_asset::usage_social_post()],
                vector[STRANGER, OWNER],
                vector[5_000, 5_000],
                vector[option::some(video_id()), option::none()],
                vector[0, 0],
                option::none(),
                option::none(),
                false,
                false,
                &clock,
                test_scenario::ctx(&mut scen),
            );
            assert!(post::composition_status(&p) == media_asset::composition_verified(), 0);
            assert!(option::is_some(&post::revenue_manifest(&p)), 1);
            post::record_embedded_bindings_from_parts(
                ADMIN,
                &mut p,
                vector[1],
                vector[soundtrack_id()],
                vector[media_asset::usage_music_soundtrack()],
                vector[0],
                vector[3],
                vector[option::none()],
                &clock,
                test_scenario::ctx(&mut scen),
            );
            post::submit_candidate_revenue_manifest_from_parts(
                ADMIN,
                &mut p,
                vector[STRANGER, OWNER],
                vector[5_000, 5_000],
                vector[option::some(video_id()), option::none()],
                vector[0, 0],
                1,
                &clock,
                test_scenario::ctx(&mut scen),
            );
            test_scenario::return_shared(p);
            test_scenario::return_shared(dir);
            test_scenario::return_shared(registry);
            test_scenario::return_shared(cfg);
            test_scenario::return_shared(clock);
        };
        test_scenario::end(scen);
    }

    fun bootstrap(scen: &mut Scenario) {
        let clock = clock::create_for_testing(test_scenario::ctx(scen));
        let ctx = test_scenario::ctx(scen);
        let gov_ids = governance::bootstrap_init(&clock, ctx);
        poc::test_init(&clock, gov_ids.poc_governance_registry_id(), ctx);
        clock::share_for_testing(clock);
    }

    #[test]
    fun test_finalize_from_parts_mints_original_and_manifest_sums() {
        let mut scen = test_scenario::begin(ADMIN);
        bootstrap(&mut scen);

        test_scenario::next_tx(&mut scen, OWNER);
        {
            let clock = test_scenario::take_shared<Clock>(&scen);
            media_asset::submit_media_resolution(x"11", x"22", MEDIA_VIDEO, &clock, test_scenario::ctx(&mut scen));
            test_scenario::return_shared(clock);
        };

        test_scenario::next_tx(&mut scen, ADMIN);
        {
            let clock = test_scenario::take_shared<Clock>(&scen);
            let cfg = test_scenario::take_shared<poc::PoCConfig>(&scen);
            let request = test_scenario::take_shared<MediaResolutionRequest>(&scen);
            let rights = media_asset::right_reproduction() | media_asset::right_public_display();
            poc::finalize_media_asset_from_parts(
                &cfg,
                request,
                option::none(),
                media_asset::originality_original(),
                option::none(),
                media_asset::asset_kind_visual_work(),
                option::none(),
                vector[1, 3, 4],
                vector[OWNER, OWNER, OWNER],
                vector[option::none(), option::none(), option::none()],
                vector[0, media_asset::all_statutory_rights(), 0],
                vector[0, 0, 0],
                vector[2, 2, 2],
                vector[option::none(), option::none(), option::none()],
                vector[media_asset::usage_social_post()],
                vector[rights],
                vector[media_asset::license_non_exclusive()],
                vector[media_asset::compensation_none()],
                vector[0],
                vector[false],
                vector[true],
                vector[true],
                vector[0],
                vector[option::none()],
                vector[true],
                vector[OWNER],
                vector[10_000],
                &clock,
                test_scenario::ctx(&mut scen),
            );
            test_scenario::return_shared(cfg);
            test_scenario::return_shared(clock);
        };

        test_scenario::next_tx(&mut scen, ADMIN);
        {
            let asset = test_scenario::take_shared<MediaAsset>(&scen);
            test_scenario::return_shared(asset);
        };
        test_scenario::end(scen);
    }

    #[test]
    #[expected_failure(abort_code = 3, location = social_contracts::media_asset)]
    fun test_finalize_from_parts_rejects_non_oracle() {
        let mut scen = test_scenario::begin(ADMIN);
        bootstrap(&mut scen);

        test_scenario::next_tx(&mut scen, OWNER);
        {
            let clock = test_scenario::take_shared<Clock>(&scen);
            media_asset::submit_media_resolution(x"11", x"22", MEDIA_VIDEO, &clock, test_scenario::ctx(&mut scen));
            test_scenario::return_shared(clock);
        };

        test_scenario::next_tx(&mut scen, STRANGER);
        {
            let clock = test_scenario::take_shared<Clock>(&scen);
            let cfg = test_scenario::take_shared<poc::PoCConfig>(&scen);
            let request = test_scenario::take_shared<MediaResolutionRequest>(&scen);
            let rights = media_asset::right_reproduction() | media_asset::right_public_display();
            poc::finalize_media_asset_from_parts(
                &cfg,
                request,
                option::none(),
                media_asset::originality_original(),
                option::none(),
                media_asset::asset_kind_visual_work(),
                option::none(),
                vector[1, 3, 4],
                vector[OWNER, OWNER, OWNER],
                vector[option::none(), option::none(), option::none()],
                vector[0, media_asset::all_statutory_rights(), 0],
                vector[0, 0, 0],
                vector[2, 2, 2],
                vector[option::none(), option::none(), option::none()],
                vector[media_asset::usage_social_post()],
                vector[rights],
                vector[media_asset::license_non_exclusive()],
                vector[media_asset::compensation_none()],
                vector[0],
                vector[false],
                vector[true],
                vector[true],
                vector[0],
                vector[option::none()],
                vector[true],
                vector[OWNER],
                vector[10_000],
                &clock,
                test_scenario::ctx(&mut scen),
            );
            test_scenario::return_shared(cfg);
            test_scenario::return_shared(clock);
        };
        test_scenario::end(scen);
    }
}
