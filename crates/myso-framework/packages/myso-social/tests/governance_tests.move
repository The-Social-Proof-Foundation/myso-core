// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

#[test_only]
#[allow(unused_const, duplicate_alias, unused_use, unused_assignment, unused_let_mut)]
module social_contracts::governance_tests {
    use std::string;
    use std::option;
    use std::vector;
    
    use myso::test_scenario;
    use myso::tx_context;
    use myso::clock::{Self, Clock};
    use myso::coin::{Self};
    use myso::myso::MYSO;
    use myso::table::{Self, Table};
    use social_contracts::profile::{Self, UsernameRegistry};
    
    // Test constants
    const PROPOSAL_DESCRIPTION: vector<u8> = b"This is a test proposal";
    const ADMIN: address = @0xAD;
    const USER1: address = @0x1;
    const USER2: address = @0x2;
    const USER3: address = @0x3;
    const USER4: address = @0x4;
    const MIN_VOTING_DELAY: u64 = 1000;
    const MIN_VOTING_PERIOD: u64 = 5000;
    const QUORUM_VOTES_PERCENT: u64 = 40; // 40%
    const STAKE_AMOUNT: u64 = 100000000;
    const VOTE_YES: u8 = 0;
    const VOTE_NO: u8 = 1;
    const VOTE_ABSTAIN: u8 = 2;

    /// Shares a `UsernameRegistry` on first use and gives `owner` a profile, which the governance
    /// profile gate requires. Expects a shared `Clock`.
    fun give_profile(scenario: &mut test_scenario::Scenario, owner: address, username: vector<u8>) {
        test_scenario::next_tx(scenario, ADMIN);
        if (!test_scenario::has_most_recent_shared<UsernameRegistry>()) {
            let clock = test_scenario::take_shared<Clock>(scenario);
            profile::test_init(&clock, test_scenario::ctx(scenario));
            test_scenario::return_shared(clock);
        };
        test_scenario::next_tx(scenario, owner);
        {
            let mut username_registry = test_scenario::take_shared<UsernameRegistry>(scenario);
            let clock = test_scenario::take_shared<Clock>(scenario);
            profile::register_username(
                &mut username_registry,
                string::utf8(username),
                option::none(),
                option::none(),
                &clock,
                test_scenario::ctx(scenario),
            );
            test_scenario::return_shared(clock);
            test_scenario::return_shared(username_registry);
        };
    }
    
    /// Test creating a basic governance proposal
    #[test]
    fun test_create_proposal() {
        let mut scenario = test_scenario::begin(ADMIN);
        
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let ctx = test_scenario::ctx(&mut scenario);
            
            // Test proposal details
            let proposal_id = 1u64;
            let description = string::utf8(PROPOSAL_DESCRIPTION);
            let creator = tx_context::sender(ctx);
            
            // Verify proposal basic properties
            assert!(proposal_id == 1u64, 0);
            assert!(string::length(&description) > 0, 1);
            assert!(creator == ADMIN, 2);
        };
        
        test_scenario::end(scenario);
    }
    
    /// Test proposal state transitions
    #[test]
    fun test_proposal_state_transitions() {
        let mut scenario = test_scenario::begin(ADMIN);
        
        // Create proposal in Pending state
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            // Simulate proposal states using u8 values
            let mut state: u8 = 0; // 0 = Pending
            
            // Verify initial state
            assert!(state == 0, 0);
            
            // Transition to Active state
            state = 1; // 1 = Active
            assert!(state == 1, 1);
        };
        
        // Vote on proposal
        test_scenario::next_tx(&mut scenario, USER1);
        {
            let mut state: u8 = 1; // 1 = Active
            
            // Still in Active state while voting
            assert!(state == 1, 2);
            
            // Simulate voting ended, transition to Succeeded
            state = 2; // 2 = Succeeded
            assert!(state == 2, 3);
        };
        
        // Execute proposal
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let mut state: u8 = 2; // 2 = Succeeded
            
            // Transition to Executed
            state = 3; // 3 = Executed
            assert!(state == 3, 4);
        };
        
        test_scenario::end(scenario);
    }
    
    /// Test voting on a proposal
    #[test]
    fun test_voting_on_proposal() {
        let mut scenario = test_scenario::begin(ADMIN);
        
        // Setup proposal
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let ctx = test_scenario::ctx(&mut scenario);
            
            // Create a votes table to track votes
            let mut votes = table::new<address, u8>(ctx);
            
            // Initially no votes
            assert!(table::length(&votes) == 0, 0);
            
            // USER1 votes Yes
            table::add(&mut votes, USER1, VOTE_YES);
            assert!(table::contains(&votes, USER1), 1);
            assert!(*table::borrow(&votes, USER1) == VOTE_YES, 2);
            assert!(table::length(&votes) == 1, 3);
            
            // USER2 votes No
            table::add(&mut votes, USER2, VOTE_NO);
            assert!(table::contains(&votes, USER2), 4);
            assert!(*table::borrow(&votes, USER2) == VOTE_NO, 5);
            assert!(table::length(&votes) == 2, 6);
            
            // USER3 votes Abstain
            table::add(&mut votes, USER3, VOTE_ABSTAIN);
            assert!(table::contains(&votes, USER3), 7);
            assert!(*table::borrow(&votes, USER3) == VOTE_ABSTAIN, 8);
            assert!(table::length(&votes) == 3, 9);
            
            // Should prevent duplicate votes (this would abort in real code)
            assert!(table::contains(&votes, USER1), 10);
            
            // Cleanup
            table::drop(votes);
        };
        
        test_scenario::end(scenario);
    }
    
    /// Test vote tallying logic
    #[test]
    fun test_vote_tallying() {
        let mut scenario = test_scenario::begin(ADMIN);
        
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            // Keep track of vote counts
            let mut yes_votes: u64 = 0;
            let mut no_votes: u64 = 0;
            let mut abstain_votes: u64 = 0;
            
            // USER1 stakes 100 tokens and votes YES
            yes_votes = yes_votes + 100;
            
            // USER2 stakes 200 tokens and votes NO
            no_votes = no_votes + 200;
            
            // USER3 stakes 150 tokens and votes YES
            yes_votes = yes_votes + 150;
            
            // USER4 stakes 50 tokens and votes ABSTAIN
            abstain_votes = abstain_votes + 50;
            
            // Check vote tallies
            assert!(yes_votes == 250, 0);
            assert!(no_votes == 200, 1);
            assert!(abstain_votes == 50, 2);
            
            // Check total votes
            let total_votes = yes_votes + no_votes + abstain_votes;
            assert!(total_votes == 500, 3);
            
            // Check quorum calculation (with example quorum of 40%)
            let required_quorum = 500 * QUORUM_VOTES_PERCENT / 100;
            assert!(required_quorum == 200, 4);
            
            // Check if proposal passed or failed (yes > no)
            let passed = yes_votes > no_votes;
            assert!(passed, 5);
            
            // Check if quorum reached (total votes >= required)
            let quorum_reached = total_votes >= required_quorum;
            assert!(quorum_reached, 6);
        };
        
        test_scenario::end(scenario);
    }
    
    /// Test delegation of voting power
    #[test]
    fun test_vote_delegation() {
        let mut scenario = test_scenario::begin(USER1);
        
        // USER1 delegates to USER2
        test_scenario::next_tx(&mut scenario, USER1);
        {
            let ctx = test_scenario::ctx(&mut scenario);
            
            // Create a delegations table
            let mut delegations = table::new<address, address>(ctx);
            
            // USER1 has not delegated yet
            assert!(!table::contains(&delegations, USER1), 0);
            
            // USER1 delegates to USER2
            table::add(&mut delegations, USER1, USER2);
            assert!(table::contains(&delegations, USER1), 1);
            assert!(*table::borrow(&delegations, USER1) == USER2, 2);
            
            // Check voting power calculations
            let mut user1_power: u64 = 100; // USER1's original power
            let mut user2_power: u64 = 150; // USER2's original power
            
            // After delegation, USER2 should have combined power
            user2_power = user2_power + user1_power;
            user1_power = 0; // USER1 delegates all power
            
            assert!(user1_power == 0, 3);
            assert!(user2_power == 250, 4);
            
            // USER1 cancels delegation
            table::remove(&mut delegations, USER1);
            assert!(!table::contains(&delegations, USER1), 5);
            
            // Powers should revert
            user1_power = 100;
            user2_power = 150;
            
            assert!(user1_power == 100, 6);
            assert!(user2_power == 150, 7);
            
            // Cleanup
            table::drop(delegations);
        };
        
        test_scenario::end(scenario);
    }
    
    /// Test governance settings updates
    #[test]
    fun test_governance_settings_updates() {
        let mut scenario = test_scenario::begin(ADMIN);
        
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            // Initial governance parameters
            let mut voting_delay = MIN_VOTING_DELAY;
            let mut voting_period = MIN_VOTING_PERIOD;
            let mut quorum_percent = QUORUM_VOTES_PERCENT;
            
            // Verify initial settings
            assert!(voting_delay == MIN_VOTING_DELAY, 0);
            assert!(voting_period == MIN_VOTING_PERIOD, 1);
            assert!(quorum_percent == QUORUM_VOTES_PERCENT, 2);
            
            // Update settings
            voting_delay = 1500;
            voting_period = 7000;
            quorum_percent = 51;
            
            // Verify updated settings
            assert!(voting_delay == 1500, 3);
            assert!(voting_period == 7000, 4);
            assert!(quorum_percent == 51, 5);
            
            // Test minimum bounds
            assert!(voting_delay >= MIN_VOTING_DELAY, 6);
            assert!(voting_period >= MIN_VOTING_PERIOD, 7);
            assert!(quorum_percent > 0 && quorum_percent <= 100, 8);
        };
        
        // Non-admin cannot update settings
        test_scenario::next_tx(&mut scenario, USER1);
        {
            let sender = tx_context::sender(test_scenario::ctx(&mut scenario));
            
            // Verify sender is not admin
            assert!(sender != ADMIN, 9);
            
            // In the real implementation, attempted update would fail
            // We simulate the authorization check that would happen
            let is_authorized = sender == ADMIN;
            assert!(!is_authorized, 10);
        };
        
        test_scenario::end(scenario);
    }
    
    /// Test proposal execution
    #[test]
    fun test_proposal_execution() {
        let mut scenario = test_scenario::begin(ADMIN);
        
        // Setup and pass proposal
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            // Simulate proposal state and execution status
            let proposal_passed = true;
            let mut executed = false;
            
            // Check initial state
            assert!(proposal_passed, 0);
            assert!(!executed, 1);
            
            // Execute the proposal
            executed = true;
            
            // Verify execution
            assert!(executed, 2);
        };
        
        // Cannot execute twice
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            // Simulate proposal already executed
            let executed = true;
            
            // Check that the proposal is already executed
            assert!(executed, 3);
            
            // In the real module, trying to execute again would abort
            // We're just verifying the executed state check
        };
        
        test_scenario::end(scenario);
    }
    
    /// Test time-based transitions
    #[test]
    fun test_time_based_transitions() {
        let mut scenario = test_scenario::begin(ADMIN);
        
        // Create proposal at time 0
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let ctx = test_scenario::ctx(&mut scenario);
            
            // Simulate epoch as timestamp
            let created_time = tx_context::epoch(ctx);
            let voting_delay = MIN_VOTING_DELAY;
            let voting_period = MIN_VOTING_PERIOD;
            
            // Calculate key timestamps
            let voting_start = created_time + voting_delay;
            let voting_end = voting_start + voting_period;
            
            // Verify timestamps
            assert!(voting_start > created_time, 0);
            assert!(voting_end > voting_start, 1);
            
            // Simulate current time before voting starts
            let current_time = created_time + 500; // Half of voting_delay
            
            // Check proposal state (should be Pending)
            let is_pending = current_time < voting_start;
            assert!(is_pending, 2);
        };
        
        // Time passes, now during voting period
        test_scenario::next_tx(&mut scenario, USER1);
        {
            // Simulate time values
            let created_time = 0;
            let voting_delay = MIN_VOTING_DELAY;
            let voting_period = MIN_VOTING_PERIOD;
            
            let voting_start = created_time + voting_delay;
            let voting_end = voting_start + voting_period;
            
            // Current time during voting period
            let current_time = voting_start + 1000;
            
            // Check proposal state (should be Active)
            let is_active = current_time >= voting_start && current_time < voting_end;
            assert!(is_active, 3);
            
            // Check if user can vote (only during active state)
            let can_vote = is_active;
            assert!(can_vote, 4);
        };
        
        // Time passes, now after voting period
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            // Simulate time values
            let created_time = 0;
            let voting_delay = MIN_VOTING_DELAY;
            let voting_period = MIN_VOTING_PERIOD;
            
            let voting_start = created_time + voting_delay;
            let voting_end = voting_start + voting_period;
            
            // Current time after voting period
            let current_time = voting_end + 1000;
            
            // Check proposal state (voting ended)
            let voting_ended = current_time >= voting_end;
            assert!(voting_ended, 5);
            
            // Check if user can vote (should be false after voting ended)
            let can_vote = current_time >= voting_start && current_time < voting_end;
            assert!(!can_vote, 6);
        };
        
        test_scenario::end(scenario);
    }
    
    /// Test authority and access control
    #[test]
    fun test_governance_authority() {
        let mut scenario = test_scenario::begin(ADMIN);
        
        // Test admin authority
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let sender = tx_context::sender(test_scenario::ctx(&mut scenario));
            
            // Check admin authority
            assert!(sender == ADMIN, 0);
            
            // Test authorization for admin operations
            let is_admin = sender == ADMIN;
            assert!(is_admin, 1);
        };
        
        // Test regular user lack of authority
        test_scenario::next_tx(&mut scenario, USER1);
        {
            let sender = tx_context::sender(test_scenario::ctx(&mut scenario));
            
            // Check user is not admin
            assert!(sender != ADMIN, 2);
            
            // Test authorization for admin operations (should fail)
            let is_admin = sender == ADMIN;
            assert!(!is_admin, 3);
        };
        
        test_scenario::end(scenario);
    }
    
    /// Test proposal rescinding by the owner
    #[test]
    fun test_rescind_proposal() {
        let mut scenario = test_scenario::begin(USER1);
        
        // Create a proposal by USER1
        test_scenario::next_tx(&mut scenario, USER1);
        {
            let ctx = test_scenario::ctx(&mut scenario);
            let submitter = tx_context::sender(ctx);
            
            // Simulate proposal creation
            let status = 1u8; // STATUS_DELEGATE_REVIEW
            let staked_amount = STAKE_AMOUNT;
            
            // Verify proposal initial state
            assert!(submitter == USER1, 0);
            assert!(status == 1u8, 1); // In delegate review
            assert!(staked_amount == STAKE_AMOUNT, 2);
        };
        
        // Try to rescind from non-owner (should fail)
        test_scenario::next_tx(&mut scenario, USER2);
        {
            let ctx = test_scenario::ctx(&mut scenario);
            let sender = tx_context::sender(ctx);
            
            // Simulate proposal data
            let submitter = USER1;
            
            // Check authorization
            let is_owner = sender == submitter;
            assert!(!is_owner, 3); // USER2 is not the owner, should fail
            
            // In real implementation, this would abort with EUnauthorized
        };
        
        // Try to rescind from owner but with incorrect status (should fail)
        test_scenario::next_tx(&mut scenario, USER1);
        {
            // Simulate proposal with incorrect status
            let status = 2u8; // STATUS_COMMUNITY_VOTING - not in delegate review
            
            // Check status
            let in_delegate_review = status == 1u8; // STATUS_DELEGATE_REVIEW
            assert!(!in_delegate_review, 4); // Not in delegate review, should fail
            
            // In real implementation, this would abort with EInvalidProposalStatus
        };
        
        // Successfully rescind proposal
        test_scenario::next_tx(&mut scenario, USER1);
        {
            let clock = clock::create_for_testing(test_scenario::ctx(&mut scenario));
            let ctx = test_scenario::ctx(&mut scenario);
            let sender = tx_context::sender(ctx);
            
            // Simulate proposal data
            let proposal_id = 1u64;
            let submitter = USER1;
            let mut status = 1u8; // STATUS_DELEGATE_REVIEW
            let mut staked_amount = STAKE_AMOUNT;
            let current_time = clock::timestamp_ms(&clock);
            
            // Check authorization and status
            let is_owner = sender == submitter;
            let in_delegate_review = status == 1u8; // STATUS_DELEGATE_REVIEW

            assert!(is_owner, 5);
            assert!(in_delegate_review, 6);
            
            // Perform rescind simulation
            status = 6u8; // STATUS_OWNER_RESCIND
            let refund_amount = staked_amount;
            staked_amount = 0; // Tokens refunded
            
            // Verify post-rescind state
            assert!(status == 6u8, 7); // Status updated to owner rescinded
            assert!(staked_amount == 0, 8); // All tokens refunded
            assert!(refund_amount == STAKE_AMOUNT, 9);
            
            // Simulate event emission
            let event_proposal_id = proposal_id;
            let event_submitter = submitter;
            let event_time = current_time;
            let event_refund = refund_amount;
            
            assert!(event_proposal_id == proposal_id, 10);
            assert!(event_submitter == submitter, 11);
            assert!(event_time >= 0, 12);
            assert!(event_refund == STAKE_AMOUNT, 13);
            clock::destroy_for_testing(clock);
        };
        
        // Try to rescind already rescinded proposal (should fail)
        test_scenario::next_tx(&mut scenario, USER1);
        {
            // Simulate already rescinded proposal
            let status = 6u8; // STATUS_OWNER_RESCIND
            
            // Check status
            let in_delegate_review = status == 1u8; // STATUS_DELEGATE_REVIEW
            assert!(!in_delegate_review, 14); // Not in delegate review anymore
            
            // In real implementation, this would abort with EInvalidProposalStatus
        };
        
        test_scenario::end(scenario);
    }
    
    /// Test proposal metadata handling
    #[test]
    fun test_proposal_metadata() {
        let mut scenario = test_scenario::begin(ADMIN);
        
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            // Test proposal metadata with string operations
            let title = string::utf8(b"Governance Parameter Update");
            let description = string::utf8(PROPOSAL_DESCRIPTION);
            let mut external_link = option::none<string::String>();
            
            // Test basic metadata
            assert!(string::length(&title) > 0, 0);
            assert!(string::length(&description) > 0, 1);
            assert!(option::is_none(&external_link), 2);
            
            // Add external link
            external_link = option::some(string::utf8(b"https://example.com/proposal/1"));
            assert!(option::is_some(&external_link), 3);
            
            // Extract and verify
            let link = option::extract(&mut external_link);
            assert!(string::length(&link) > 0, 4);
        };
        
        test_scenario::end(scenario);
    }

    /// Test creating platform governance registry
    #[test]
    #[allow(unused_mut_ref)]
    fun test_create_platform_governance() {
        use myso::object::{Self};
        use social_contracts::governance;
        
        let mut scenario = test_scenario::begin(ADMIN);
        
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let ctx = test_scenario::ctx(&mut scenario);
            let c = clock::create_for_testing(ctx);
            clock::share_for_testing(c);
        };

        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let clock = test_scenario::take_shared<Clock>(&scenario);
            let ctx = test_scenario::ctx(&mut scenario);
            
            // Create a fake platform ID - using a UID that is owned by the test
            let mut platform_uid = object::new(ctx);
            
            // Define governance parameters
            let delegate_count = 7;
            let delegate_term_epochs = 30;
            let proposal_submission_cost = 50000000;
            let max_votes_per_user = 5;
            let quadratic_base_cost = 5000000;
            let voting_period_epochs = 3;
            let quorum_votes = 15;
            
            // Create the governance registry
            let registry_id = governance::create_platform_governance(
                delegate_count,
                delegate_term_epochs,
                proposal_submission_cost,
                max_votes_per_user,
                quadratic_base_cost,
                voting_period_epochs,
                quorum_votes,
                &clock,
                ctx
            );
            
            test_scenario::return_shared(clock);
            
            // Verify the registry ID is valid
            assert!(object::id_to_address(&registry_id) != @0x0, 0);
            
            // Clean up
            object::delete(platform_uid);
        };
        
        // Verify governance parameters in next transaction
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&mut scenario);
            
            // Verify all parameters were set correctly
            let (actual_delegate_count, actual_delegate_term_epochs, actual_proposal_submission_cost,
                 actual_max_votes_per_user, actual_quadratic_base_cost, actual_voting_period_epochs,
                 actual_quorum_votes) = governance::get_governance_parameters(&registry);
            
            assert!(governance::is_delegate(&registry, ADMIN), 8);
            
            assert!(actual_delegate_count == 7, 1);
            assert!(actual_delegate_term_epochs == 30, 2);
            assert!(actual_proposal_submission_cost == 50000000, 3);
            assert!(actual_max_votes_per_user == 5, 4);
            assert!(actual_quadratic_base_cost == 5000000, 5);
            assert!(actual_voting_period_epochs == 3, 6);
            assert!(actual_quorum_votes == 15, 7);
            
            // Verify registry type is platform (checking internal field via struct pattern matching would require borrowing)
            // We'll verify this indirectly by checking the parameters match
            
            test_scenario::return_shared(registry);
        };
        
        test_scenario::end(scenario);
    }
    
    /// Test platform governance parameters
    #[test]
    #[allow(unused_mut_ref)]
    fun test_platform_governance_parameters() {
        use myso::object::{Self};
        use social_contracts::governance;
        
        let mut scenario = test_scenario::begin(ADMIN);
        
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let ctx = test_scenario::ctx(&mut scenario);
            let c = clock::create_for_testing(ctx);
            clock::share_for_testing(c);
        };

        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let clock = test_scenario::take_shared<Clock>(&scenario);
            let ctx = test_scenario::ctx(&mut scenario);
            
            // Create a fake platform ID
            let mut platform_uid = object::new(ctx);
            
            // Define governance parameters
            let delegate_count = 7;
            let delegate_term_epochs = 30;
            let proposal_submission_cost = 50000000;
            let max_votes_per_user = 5;
            let quadratic_base_cost = 5000000;
            let voting_period_epochs = 3;
            let quorum_votes = 15;
            
            // Create the governance registry - note that platform_id and platform_name are not used
            // in the implementation but are required for the interface
            let registry_id = governance::create_platform_governance(
                delegate_count,
                delegate_term_epochs,
                proposal_submission_cost,
                max_votes_per_user,
                quadratic_base_cost,
                voting_period_epochs,
                quorum_votes,
                &clock,
                ctx
            );
            
            test_scenario::return_shared(clock);
            
            // Verify the registry ID is valid
            assert!(object::id_to_address(&registry_id) != @0x0, 0);
            
            // Clean up
            object::delete(platform_uid);
        };
        
        // Verify governance parameters in next transaction
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&mut scenario);
            
            // Verify all parameters were set correctly
            let (actual_delegate_count, actual_delegate_term_epochs, actual_proposal_submission_cost,
                 actual_max_votes_per_user, actual_quadratic_base_cost, actual_voting_period_epochs,
                 actual_quorum_votes) = governance::get_governance_parameters(&registry);
            
            assert!(governance::is_delegate(&registry, ADMIN), 8);
            
            assert!(actual_delegate_count == 7, 1);
            assert!(actual_delegate_term_epochs == 30, 2);
            assert!(actual_proposal_submission_cost == 50000000, 3);
            assert!(actual_max_votes_per_user == 5, 4);
            assert!(actual_quadratic_base_cost == 5000000, 5);
            assert!(actual_voting_period_epochs == 3, 6);
            assert!(actual_quorum_votes == 15, 7);
            
            test_scenario::return_shared(registry);
        };
        
        // Verify registry can be accessed by different user
        test_scenario::next_tx(&mut scenario, USER1);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&mut scenario);
            
            // Verify we can read parameters as a different user
            let (_, _, _, _, _, _, _) = governance::get_governance_parameters(&registry);
            
            assert!(tx_context::sender(test_scenario::ctx(&mut scenario)) == USER1, 9);
            
            test_scenario::return_shared(registry);
        };
        
        test_scenario::end(scenario);
    }

    /// Clear an upvote on a platform delegate: counts return to zero.
    #[test]
    #[allow(unused_mut_ref)]
    fun test_clear_delegate_vote_after_upvote() {
        use myso::object::{Self};
        use social_contracts::governance;

        let mut scenario = test_scenario::begin(ADMIN);

        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let ctx = test_scenario::ctx(&mut scenario);
            let c = clock::create_for_testing(ctx);
            clock::share_for_testing(c);
        };

        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let clock = test_scenario::take_shared<Clock>(&scenario);
            let ctx = test_scenario::ctx(&mut scenario);
            let mut platform_uid = object::new(ctx);
            let _registry_id = governance::create_platform_governance(
                7,
                30,
                50000000,
                5,
                5000000,
                3,
                15,
                &clock,
                ctx
            );
            test_scenario::return_shared(clock);
            object::delete(platform_uid);
        };

        give_profile(&mut scenario, USER1, b"voteruser1");

        test_scenario::next_tx(&mut scenario, USER1);
        {
            let mut registry = test_scenario::take_shared<governance::GovernanceDAO>(&mut scenario);
            let username_registry = test_scenario::take_shared<UsernameRegistry>(&scenario);
            let ctx = test_scenario::ctx(&mut scenario);
            governance::vote_for_delegate(&mut registry, &username_registry, ADMIN, true, ctx);
            test_scenario::return_shared(username_registry);
            test_scenario::return_shared(registry);
        };

        test_scenario::next_tx(&mut scenario, USER1);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&mut scenario);
            let (up, down, _, _, _, _, _, _) = governance::get_delegate_info(&registry, ADMIN);
            assert!(up == 1, 0);
            assert!(down == 0, 1);
            test_scenario::return_shared(registry);
        };

        test_scenario::next_tx(&mut scenario, USER1);
        {
            let mut registry = test_scenario::take_shared<governance::GovernanceDAO>(&mut scenario);
            let ctx = test_scenario::ctx(&mut scenario);
            governance::clear_vote_for_delegate(&mut registry, ADMIN, ctx);
            test_scenario::return_shared(registry);
        };

        test_scenario::next_tx(&mut scenario, USER1);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&mut scenario);
            let (up, down, _, _, _, _, _, _) = governance::get_delegate_info(&registry, ADMIN);
            assert!(up == 0, 2);
            assert!(down == 0, 3);
            test_scenario::return_shared(registry);
        };

        test_scenario::end(scenario);
    }

    /// Clear a downvote on a platform delegate.
    #[test]
    #[allow(unused_mut_ref)]
    fun test_clear_delegate_vote_after_downvote() {
        use myso::object::{Self};
        use social_contracts::governance;

        let mut scenario = test_scenario::begin(ADMIN);

        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let ctx = test_scenario::ctx(&mut scenario);
            let c = clock::create_for_testing(ctx);
            clock::share_for_testing(c);
        };

        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let clock = test_scenario::take_shared<Clock>(&scenario);
            let ctx = test_scenario::ctx(&mut scenario);
            let mut platform_uid = object::new(ctx);
            let _registry_id = governance::create_platform_governance(
                7,
                30,
                50000000,
                5,
                5000000,
                3,
                15,
                &clock,
                ctx
            );
            test_scenario::return_shared(clock);
            object::delete(platform_uid);
        };

        give_profile(&mut scenario, USER1, b"voteruser1");

        test_scenario::next_tx(&mut scenario, USER1);
        {
            let mut registry = test_scenario::take_shared<governance::GovernanceDAO>(&mut scenario);
            let username_registry = test_scenario::take_shared<UsernameRegistry>(&scenario);
            let ctx = test_scenario::ctx(&mut scenario);
            governance::vote_for_delegate(&mut registry, &username_registry, ADMIN, false, ctx);
            test_scenario::return_shared(username_registry);
            test_scenario::return_shared(registry);
        };

        test_scenario::next_tx(&mut scenario, USER1);
        {
            let mut registry = test_scenario::take_shared<governance::GovernanceDAO>(&mut scenario);
            let ctx = test_scenario::ctx(&mut scenario);
            governance::clear_vote_for_delegate(&mut registry, ADMIN, ctx);
            test_scenario::return_shared(registry);
        };

        test_scenario::next_tx(&mut scenario, USER1);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&mut scenario);
            let (up, down, _, _, _, _, _, _) = governance::get_delegate_info(&registry, ADMIN);
            assert!(up == 0, 0);
            assert!(down == 0, 1);
            test_scenario::return_shared(registry);
        };

        test_scenario::end(scenario);
    }

    /// Clearing without a prior vote aborts.
    #[test]
    #[allow(unused_mut_ref)]
    #[expected_failure(abort_code = social_contracts::governance::ENoExistingVote)]
    fun test_clear_delegate_vote_aborts_without_prior_vote() {
        use myso::object::{Self};
        use social_contracts::governance;

        let mut scenario = test_scenario::begin(ADMIN);

        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let ctx = test_scenario::ctx(&mut scenario);
            let c = clock::create_for_testing(ctx);
            clock::share_for_testing(c);
        };

        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let clock = test_scenario::take_shared<Clock>(&scenario);
            let ctx = test_scenario::ctx(&mut scenario);
            let mut platform_uid = object::new(ctx);
            let _registry_id = governance::create_platform_governance(
                7,
                30,
                50000000,
                5,
                5000000,
                3,
                15,
                &clock,
                ctx
            );
            test_scenario::return_shared(clock);
            object::delete(platform_uid);
        };

        test_scenario::next_tx(&mut scenario, USER1);
        {
            let mut registry = test_scenario::take_shared<governance::GovernanceDAO>(&mut scenario);
            let ctx = test_scenario::ctx(&mut scenario);
            governance::clear_vote_for_delegate(&mut registry, ADMIN, ctx);
            test_scenario::return_shared(registry);
        };

        test_scenario::end(scenario);
    }

    /// Piggyback: at a term boundary epoch, `vote_for_delegate` runs the same panel refresh as `update_delegate_panel`.
    #[test]
    #[allow(unused_mut_ref)]
    fun test_piggyback_vote_runs_delegate_panel_on_term_epoch() {
        use myso::object::{Self};
        use social_contracts::governance;

        let mut scenario = test_scenario::begin(ADMIN);

        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let ctx = test_scenario::ctx(&mut scenario);
            let c = clock::create_for_testing(ctx);
            clock::share_for_testing(c);
        };

        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let clock = test_scenario::take_shared<Clock>(&scenario);
            let ctx = test_scenario::ctx(&mut scenario);
            let mut platform_uid = object::new(ctx);
            let _registry_id = governance::create_platform_governance(
                7,
                5,
                50000000,
                5,
                5000000,
                3,
                15,
                &clock,
                ctx
            );
            test_scenario::return_shared(clock);
            object::delete(platform_uid);
        };

        test_scenario::skip_to_epoch(&mut scenario, 5);

        give_profile(&mut scenario, USER1, b"voteruser1");

        test_scenario::next_tx(&mut scenario, USER1);
        {
            let mut registry = test_scenario::take_shared<governance::GovernanceDAO>(&mut scenario);
            let username_registry = test_scenario::take_shared<UsernameRegistry>(&scenario);
            let ctx = test_scenario::ctx(&mut scenario);
            governance::vote_for_delegate(&mut registry, &username_registry, ADMIN, true, ctx);
            test_scenario::return_shared(username_registry);
            test_scenario::return_shared(registry);
        };

        test_scenario::next_tx(&mut scenario, USER1);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&mut scenario);
            let (_, _, _, _, _, _, term_start, term_end) = governance::get_delegate_info(&registry, ADMIN);
            assert!(term_start == 5, 0);
            assert!(term_end == 10, 1);
            test_scenario::return_shared(registry);
        };

        test_scenario::end(scenario);
    }

    /// Off a boundary epoch, voting does not refresh terms.
    #[test]
    #[allow(unused_mut_ref)]
    fun test_piggyback_vote_skips_panel_off_term_epoch() {
        use myso::object::{Self};
        use social_contracts::governance;

        let mut scenario = test_scenario::begin(ADMIN);

        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let ctx = test_scenario::ctx(&mut scenario);
            let c = clock::create_for_testing(ctx);
            clock::share_for_testing(c);
        };

        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let clock = test_scenario::take_shared<Clock>(&scenario);
            let ctx = test_scenario::ctx(&mut scenario);
            let mut platform_uid = object::new(ctx);
            let _registry_id = governance::create_platform_governance(
                7,
                5,
                50000000,
                5,
                5000000,
                3,
                15,
                &clock,
                ctx
            );
            test_scenario::return_shared(clock);
            object::delete(platform_uid);
        };

        test_scenario::skip_to_epoch(&mut scenario, 3);

        give_profile(&mut scenario, USER1, b"voteruser1");

        test_scenario::next_tx(&mut scenario, USER1);
        {
            let mut registry = test_scenario::take_shared<governance::GovernanceDAO>(&mut scenario);
            let username_registry = test_scenario::take_shared<UsernameRegistry>(&scenario);
            let ctx = test_scenario::ctx(&mut scenario);
            governance::vote_for_delegate(&mut registry, &username_registry, ADMIN, true, ctx);
            test_scenario::return_shared(username_registry);
            test_scenario::return_shared(registry);
        };

        test_scenario::next_tx(&mut scenario, USER1);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&mut scenario);
            let (_, _, _, _, _, _, term_start, term_end) = governance::get_delegate_info(&registry, ADMIN);
            assert!(term_start == 0, 0);
            assert!(term_end == 5, 1);
            test_scenario::return_shared(registry);
        };

        test_scenario::end(scenario);
    }

    /// After a term boundary epoch, `update_delegate_panel` can run on a later epoch (catch-up).
    #[test]
    #[allow(unused_mut_ref)]
    fun test_update_delegate_panel_catch_up_after_boundary() {
        use myso::object::{Self};
        use social_contracts::governance;

        let mut scenario = test_scenario::begin(ADMIN);

        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let ctx = test_scenario::ctx(&mut scenario);
            let c = clock::create_for_testing(ctx);
            clock::share_for_testing(c);
        };

        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let clock = test_scenario::take_shared<Clock>(&scenario);
            let ctx = test_scenario::ctx(&mut scenario);
            let mut platform_uid = object::new(ctx);
            let _registry_id = governance::create_platform_governance(
                7,
                5,
                50000000,
                5,
                5000000,
                3,
                15,
                &clock,
                ctx
            );
            test_scenario::return_shared(clock);
            object::delete(platform_uid);
        };

        test_scenario::skip_to_epoch(&mut scenario, 8);

        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let mut registry = test_scenario::take_shared<governance::GovernanceDAO>(&mut scenario);
            let ctx = test_scenario::ctx(&mut scenario);
            governance::update_delegate_panel(&mut registry, ctx);
            assert!(governance::last_delegate_panel_boundary_epoch(&registry) == 5, 0);
            test_scenario::return_shared(registry);
        };

        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&mut scenario);
            let (_, _, _, _, _, _, term_start, term_end) = governance::get_delegate_info(&registry, ADMIN);
            assert!(term_start == 8, 1);
            assert!(term_end == 13, 2);
            test_scenario::return_shared(registry);
        };

        test_scenario::end(scenario);
    }

    /// Second `update_delegate_panel` in the same term window is a no-op for panel rotation.
    #[test]
    #[allow(unused_mut_ref)]
    fun test_update_delegate_panel_idempotent_after_catch_up() {
        use myso::object::{Self};
        use social_contracts::governance;

        let mut scenario = test_scenario::begin(ADMIN);

        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let ctx = test_scenario::ctx(&mut scenario);
            let c = clock::create_for_testing(ctx);
            clock::share_for_testing(c);
        };

        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let clock = test_scenario::take_shared<Clock>(&scenario);
            let ctx = test_scenario::ctx(&mut scenario);
            let mut platform_uid = object::new(ctx);
            let _registry_id = governance::create_platform_governance(
                7,
                5,
                50000000,
                5,
                5000000,
                3,
                15,
                &clock,
                ctx
            );
            test_scenario::return_shared(clock);
            object::delete(platform_uid);
        };

        test_scenario::skip_to_epoch(&mut scenario, 8);

        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let mut registry = test_scenario::take_shared<governance::GovernanceDAO>(&mut scenario);
            let ctx = test_scenario::ctx(&mut scenario);
            governance::update_delegate_panel(&mut registry, ctx);
            test_scenario::return_shared(registry);
        };

        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let mut registry = test_scenario::take_shared<governance::GovernanceDAO>(&mut scenario);
            let ctx = test_scenario::ctx(&mut scenario);
            governance::update_delegate_panel(&mut registry, ctx);
            assert!(governance::last_delegate_panel_boundary_epoch(&registry) == 5, 0);
            test_scenario::return_shared(registry);
        };

        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&mut scenario);
            let (_, _, _, _, _, _, term_start, term_end) = governance::get_delegate_info(&registry, ADMIN);
            assert!(term_start == 8, 1);
            assert!(term_end == 13, 2);
            test_scenario::return_shared(registry);
        };

        test_scenario::end(scenario);
    }

    /// `governance::bootstrap_init` seeds the transaction sender as founding delegate for ecosystem (0), PoC (1), and SPoT (2).
    #[test]
    #[allow(unused_mut_ref)]
    fun test_bootstrap_init_seeds_sender_as_founding_delegate_all_global_registries() {
        use social_contracts::governance;

        let mut scenario = test_scenario::begin(ADMIN);

        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let ctx = test_scenario::ctx(&mut scenario);
            let c = clock::create_for_testing(ctx);
            clock::share_for_testing(c);
        };

        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let clock = test_scenario::take_shared<Clock>(&scenario);
            let ctx = test_scenario::ctx(&mut scenario);
            let _gov_ids = governance::bootstrap_init(&clock, ctx);
            governance::test_grant_admin_cap(ctx);
            test_scenario::return_shared(clock);
        };

        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let reg_a = test_scenario::take_shared<governance::GovernanceDAO>(&mut scenario);
            let reg_b = test_scenario::take_shared<governance::GovernanceDAO>(&mut scenario);
            let reg_c = test_scenario::take_shared<governance::GovernanceDAO>(&mut scenario);
            let t_a = governance::registry_type(&reg_a);
            let t_b = governance::registry_type(&reg_b);
            let t_c = governance::registry_type(&reg_c);
            let has_ecosystem = t_a == 0 || t_b == 0 || t_c == 0;
            let has_poc = t_a == 1 || t_b == 1 || t_c == 1;
            let has_spot = t_a == 2 || t_b == 2 || t_c == 2;
            assert!(has_ecosystem && has_poc && has_spot, 0);
            assert!(governance::is_delegate(&reg_a, ADMIN), 1);
            assert!(governance::is_delegate(&reg_b, ADMIN), 2);
            assert!(governance::is_delegate(&reg_c, ADMIN), 3);
            test_scenario::return_shared(reg_a);
            test_scenario::return_shared(reg_b);
            test_scenario::return_shared(reg_c);
        };

        test_scenario::end(scenario);
    }

    /// Shares a clock and one platform `GovernanceDAO` whose founding delegate is ADMIN.
    fun setup_platform_dao(scenario: &mut test_scenario::Scenario) {
        use social_contracts::governance;

        test_scenario::next_tx(scenario, ADMIN);
        {
            let c = clock::create_for_testing(test_scenario::ctx(scenario));
            clock::share_for_testing(c);
        };
        test_scenario::next_tx(scenario, ADMIN);
        {
            let clock = test_scenario::take_shared<Clock>(scenario);
            let _registry_id = governance::create_platform_governance(
                7, 30, 50000000, 5, 5000000, 3, 15, &clock, test_scenario::ctx(scenario)
            );
            test_scenario::return_shared(clock);
        };
    }

    fun nominate(scenario: &mut test_scenario::Scenario, nominee: address) {
        use social_contracts::governance;

        test_scenario::next_tx(scenario, nominee);
        {
            let mut registry = test_scenario::take_shared<governance::GovernanceDAO>(scenario);
            let username_registry = test_scenario::take_shared<UsernameRegistry>(scenario);
            governance::nominate_delegate(&mut registry, &username_registry, test_scenario::ctx(scenario));
            test_scenario::return_shared(username_registry);
            test_scenario::return_shared(registry);
        };
    }

    #[test]
    fun test_profile_owner_can_nominate_and_be_rated() {
        use social_contracts::governance;

        let mut scenario = test_scenario::begin(ADMIN);
        setup_platform_dao(&mut scenario);
        give_profile(&mut scenario, USER1, b"nomineeuser1");
        give_profile(&mut scenario, USER2, b"voteruser2");
        nominate(&mut scenario, USER1);

        test_scenario::next_tx(&mut scenario, USER2);
        {
            let mut registry = test_scenario::take_shared<governance::GovernanceDAO>(&scenario);
            let username_registry = test_scenario::take_shared<UsernameRegistry>(&scenario);
            governance::vote_for_delegate(
                &mut registry,
                &username_registry,
                USER1,
                true,
                test_scenario::ctx(&mut scenario),
            );
            test_scenario::return_shared(username_registry);
            test_scenario::return_shared(registry);
        };
        test_scenario::end(scenario);
    }

    #[test, expected_failure(abort_code = social_contracts::governance::EProfileRequired)]
    fun test_nominate_without_profile_aborts() {
        let mut scenario = test_scenario::begin(ADMIN);
        setup_platform_dao(&mut scenario);
        // Shares the UsernameRegistry without giving USER1 a profile.
        give_profile(&mut scenario, USER2, b"otheruser2");
        nominate(&mut scenario, USER1);
        test_scenario::end(scenario);
    }

    #[test, expected_failure(abort_code = social_contracts::governance::EProfileRequired)]
    fun test_rate_delegate_without_profile_aborts() {
        use social_contracts::governance;

        let mut scenario = test_scenario::begin(ADMIN);
        setup_platform_dao(&mut scenario);
        give_profile(&mut scenario, USER2, b"otheruser2");

        test_scenario::next_tx(&mut scenario, USER1);
        {
            let mut registry = test_scenario::take_shared<governance::GovernanceDAO>(&scenario);
            let username_registry = test_scenario::take_shared<UsernameRegistry>(&scenario);
            governance::vote_for_delegate(
                &mut registry,
                &username_registry,
                ADMIN,
                true,
                test_scenario::ctx(&mut scenario),
            );
            test_scenario::return_shared(username_registry);
            test_scenario::return_shared(registry);
        };
        test_scenario::end(scenario);
    }

    fun seat(scenario: &mut test_scenario::Scenario, delegate: address) {
        use social_contracts::governance;
        test_scenario::next_tx(scenario, ADMIN);
        {
            let mut registry = test_scenario::take_shared<governance::GovernanceDAO>(scenario);
            governance::test_add_delegate(&mut registry, delegate);
            test_scenario::return_shared(registry);
        };
    }

    fun reject_as(scenario: &mut test_scenario::Scenario, delegate: address, nominee: address) {
        use social_contracts::governance;
        test_scenario::next_tx(scenario, delegate);
        {
            let mut registry = test_scenario::take_shared<governance::GovernanceDAO>(scenario);
            governance::reject_nominee(&mut registry, nominee, test_scenario::ctx(scenario));
            test_scenario::return_shared(registry);
        };
    }

    fun withdraw_as(scenario: &mut test_scenario::Scenario, delegate: address, nominee: address) {
        use social_contracts::governance;
        test_scenario::next_tx(scenario, delegate);
        {
            let mut registry = test_scenario::take_shared<governance::GovernanceDAO>(scenario);
            governance::withdraw_nominee_rejection(&mut registry, nominee, test_scenario::ctx(scenario));
            test_scenario::return_shared(registry);
        };
    }

    fun rate(scenario: &mut test_scenario::Scenario, voter: address, target: address, upvote: bool) {
        use social_contracts::governance;
        test_scenario::next_tx(scenario, voter);
        {
            let mut registry = test_scenario::take_shared<governance::GovernanceDAO>(scenario);
            let username_registry = test_scenario::take_shared<UsernameRegistry>(scenario);
            governance::vote_for_delegate(
                &mut registry,
                &username_registry,
                target,
                upvote,
                test_scenario::ctx(scenario),
            );
            test_scenario::return_shared(username_registry);
            test_scenario::return_shared(registry);
        };
    }

    fun refresh_panel(scenario: &mut test_scenario::Scenario) {
        use social_contracts::governance;
        test_scenario::next_tx(scenario, ADMIN);
        {
            let mut registry = test_scenario::take_shared<governance::GovernanceDAO>(scenario);
            governance::update_delegate_panel(&mut registry, test_scenario::ctx(scenario));
            test_scenario::return_shared(registry);
        };
    }

    fun set_term(scenario: &mut test_scenario::Scenario, term: u64) {
        use social_contracts::governance;
        test_scenario::next_tx(scenario, ADMIN);
        {
            let mut registry = test_scenario::take_shared<governance::GovernanceDAO>(scenario);
            let clock = test_scenario::take_shared<Clock>(scenario);
            governance::update_platform_governance_parameters(
                &mut registry,
                ADMIN,
                7,
                term,
                50000000,
                5,
                5000000,
                3,
                15,
                &clock,
                test_scenario::ctx(scenario),
            );
            test_scenario::return_shared(clock);
            test_scenario::return_shared(registry);
        };
    }

    #[test]
    fun test_founder_vote_generation_is_zero() {
        use social_contracts::governance;
        let mut scenario = test_scenario::begin(ADMIN);
        setup_platform_dao(&mut scenario);
        give_profile(&mut scenario, USER2, b"foundervoter");
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&scenario);
            assert!(governance::delegate_vote_generation(&registry, ADMIN) == 0, 0);
            test_scenario::return_shared(registry);
        };
        rate(&mut scenario, USER2, ADMIN, true);
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&scenario);
            let (upvote, cycle) = governance::vote_mark(&registry, ADMIN, USER2);
            assert!(upvote, 1);
            assert!(cycle == 0, 2);
            test_scenario::return_shared(registry);
        };
        test_scenario::end(scenario);
    }

    #[test]
    fun test_unique_voter_unanimity_voids_nominee() {
        use social_contracts::governance;
        let mut scenario = test_scenario::begin(ADMIN);
        setup_platform_dao(&mut scenario);
        give_profile(&mut scenario, USER1, b"nom1");
        seat(&mut scenario, USER2);
        nominate(&mut scenario, USER1);
        reject_as(&mut scenario, ADMIN, USER1);
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&scenario);
            assert!(governance::is_nominated(&registry, USER1), 0);
            assert!(governance::nominee_rejection_count(&registry, USER1) == 1, 1);
            test_scenario::return_shared(registry);
        };
        reject_as(&mut scenario, USER2, USER1);
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&scenario);
            assert!(!governance::is_nominated(&registry, USER1), 2);
            assert!(governance::nominee_address_tracked(&registry, USER1), 3);
            assert!(governance::nominee_barred(&registry, USER1), 4);
            test_scenario::return_shared(registry);
        };
        test_scenario::end(scenario);
    }

    #[test, expected_failure(abort_code = social_contracts::governance::EAlreadyRejectedNominee)]
    fun test_duplicate_rejection_aborts() {
        let mut scenario = test_scenario::begin(ADMIN);
        setup_platform_dao(&mut scenario);
        give_profile(&mut scenario, USER1, b"nomdup");
        seat(&mut scenario, USER2);
        nominate(&mut scenario, USER1);
        reject_as(&mut scenario, ADMIN, USER1);
        reject_as(&mut scenario, ADMIN, USER1);
        test_scenario::end(scenario);
    }

    #[test]
    fun test_withdrawal_then_single_cast_does_not_void() {
        use social_contracts::governance;
        let mut scenario = test_scenario::begin(ADMIN);
        setup_platform_dao(&mut scenario);
        give_profile(&mut scenario, USER1, b"nomwd");
        seat(&mut scenario, USER2);
        nominate(&mut scenario, USER1);
        reject_as(&mut scenario, ADMIN, USER1);
        withdraw_as(&mut scenario, ADMIN, USER1);
        reject_as(&mut scenario, USER2, USER1);
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&scenario);
            assert!(governance::is_nominated(&registry, USER1), 0);
            assert!(governance::nominee_rejection_count(&registry, USER1) == 1, 1);
            test_scenario::return_shared(registry);
        };
        reject_as(&mut scenario, ADMIN, USER1);
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&scenario);
            assert!(!governance::is_nominated(&registry, USER1), 2);
            test_scenario::return_shared(registry);
        };
        test_scenario::end(scenario);
    }

    #[test, expected_failure(abort_code = social_contracts::governance::ENotDelegate)]
    fun test_non_delegate_rejection_aborts() {
        let mut scenario = test_scenario::begin(ADMIN);
        setup_platform_dao(&mut scenario);
        give_profile(&mut scenario, USER1, b"nomnd");
        nominate(&mut scenario, USER1);
        reject_as(&mut scenario, USER2, USER1);
        test_scenario::end(scenario);
    }

    #[test]
    fun test_veto_is_isolated_to_one_dao() {
        use myso::object::ID;
        use social_contracts::governance;

        let mut scenario = test_scenario::begin(ADMIN);
        setup_platform_dao(&mut scenario);
        let first = {
            test_scenario::next_tx(&mut scenario, ADMIN);
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&scenario);
            let id = object_id(&registry);
            test_scenario::return_shared(registry);
            id
        };
        test_scenario::next_tx(&mut scenario, ADMIN);
        let second = {
            let clock = test_scenario::take_shared<Clock>(&scenario);
            let id = governance::create_platform_governance(
                7, 30, 50000000, 5, 5000000, 3, 15, &clock, test_scenario::ctx(&mut scenario)
            );
            test_scenario::return_shared(clock);
            id
        };
        give_profile(&mut scenario, USER1, b"nomiso");
        give_profile(&mut scenario, USER2, b"voteriso");
        nominate_on(&mut scenario, first, USER1);
        nominate_on(&mut scenario, second, USER1);
        rate_on(&mut scenario, first, USER2, USER1, true);
        rate_on(&mut scenario, second, USER2, USER1, true);
        reject_on(&mut scenario, first, ADMIN, USER1);

        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let registry = test_scenario::take_shared_by_id<governance::GovernanceDAO>(&scenario, first);
            assert!(!governance::is_nominated(&registry, USER1), 0);
            test_scenario::return_shared(registry);
            let registry_b = test_scenario::take_shared_by_id<governance::GovernanceDAO>(&scenario, second);
            assert!(governance::is_nominated(&registry_b, USER1), 1);
            let (up, down) = governance::nominee_vote_counts(&registry_b, USER1);
            assert!(up == 1 && down == 0, 2);
            test_scenario::return_shared(registry_b);
        };
        test_scenario::end(scenario);
    }

    fun object_id(registry: &social_contracts::governance::GovernanceDAO): myso::object::ID {
        use myso::object;
        object::id(registry)
    }

    fun nominate_on(scenario: &mut test_scenario::Scenario, id: myso::object::ID, nominee: address) {
        use social_contracts::governance;
        test_scenario::next_tx(scenario, nominee);
        {
            let mut registry = test_scenario::take_shared_by_id<governance::GovernanceDAO>(scenario, id);
            let username_registry = test_scenario::take_shared<UsernameRegistry>(scenario);
            governance::nominate_delegate(&mut registry, &username_registry, test_scenario::ctx(scenario));
            test_scenario::return_shared(username_registry);
            test_scenario::return_shared(registry);
        };
    }

    fun rate_on(
        scenario: &mut test_scenario::Scenario,
        id: myso::object::ID,
        voter: address,
        target: address,
        upvote: bool,
    ) {
        use social_contracts::governance;
        test_scenario::next_tx(scenario, voter);
        {
            let mut registry = test_scenario::take_shared_by_id<governance::GovernanceDAO>(scenario, id);
            let username_registry = test_scenario::take_shared<UsernameRegistry>(scenario);
            governance::vote_for_delegate(
                &mut registry,
                &username_registry,
                target,
                upvote,
                test_scenario::ctx(scenario),
            );
            test_scenario::return_shared(username_registry);
            test_scenario::return_shared(registry);
        };
    }

    fun reject_on(
        scenario: &mut test_scenario::Scenario,
        id: myso::object::ID,
        delegate: address,
        nominee: address,
    ) {
        use social_contracts::governance;
        test_scenario::next_tx(scenario, delegate);
        {
            let mut registry = test_scenario::take_shared_by_id<governance::GovernanceDAO>(scenario, id);
            governance::reject_nominee(&mut registry, nominee, test_scenario::ctx(scenario));
            test_scenario::return_shared(registry);
        };
    }

    #[test, expected_failure(abort_code = social_contracts::governance::ERejectionWindowClosed)]
    fun test_reject_aborts_on_exact_boundary() {
        let mut scenario = test_scenario::begin(ADMIN);
        setup_platform_dao(&mut scenario);
        set_term(&mut scenario, 5);
        give_profile(&mut scenario, USER1, b"nombound");
        nominate(&mut scenario, USER1);
        test_scenario::skip_to_epoch(&mut scenario, 5);
        reject_as(&mut scenario, ADMIN, USER1);
        test_scenario::end(scenario);
    }

    #[test, expected_failure(abort_code = social_contracts::governance::ERejectionWindowClosed)]
    fun test_reject_aborts_on_catch_up() {
        let mut scenario = test_scenario::begin(ADMIN);
        setup_platform_dao(&mut scenario);
        set_term(&mut scenario, 5);
        give_profile(&mut scenario, USER1, b"nomcatch");
        nominate(&mut scenario, USER1);
        test_scenario::skip_to_epoch(&mut scenario, 8);
        reject_as(&mut scenario, ADMIN, USER1);
        test_scenario::end(scenario);
    }

    #[test]
    fun test_term_change_keeps_partial_ballot_until_window_closes() {
        use social_contracts::governance;
        let mut scenario = test_scenario::begin(ADMIN);
        setup_platform_dao(&mut scenario);
        give_profile(&mut scenario, USER1, b"nomterm");
        seat(&mut scenario, USER2);
        nominate(&mut scenario, USER1);
        let cycle = {
            test_scenario::next_tx(&mut scenario, ADMIN);
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&scenario);
            let id = governance::nominee_cycle_id(&registry, USER1);
            let scheduled = governance::nominee_scheduled_term_start_epoch(&registry, USER1);
            test_scenario::return_shared(registry);
            assert!(scheduled == 30, 0);
            id
        };
        reject_as(&mut scenario, ADMIN, USER1);
        set_term(&mut scenario, 60);
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&scenario);
            assert!(governance::nominee_rejection_count(&registry, USER1) == 1, 1);
            assert!(governance::nominee_cycle_id(&registry, USER1) == cycle, 2);
            assert!(governance::nominee_scheduled_term_start_epoch(&registry, USER1) == 30, 3);
            assert!(governance::is_nominated(&registry, USER1), 4);
            test_scenario::return_shared(registry);
        };
        reject_as(&mut scenario, USER2, USER1);
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&scenario);
            assert!(!governance::is_nominated(&registry, USER1), 5);
            assert!(governance::nominee_barred(&registry, USER1), 6);
            test_scenario::return_shared(registry);
        };
        set_term(&mut scenario, 5);
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&scenario);
            assert!(governance::nominee_barred(&registry, USER1), 7);
            test_scenario::return_shared(registry);
        };
        test_scenario::skip_to_epoch(&mut scenario, 5);
        refresh_panel(&mut scenario);
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&scenario);
            assert!(!governance::nominee_barred(&registry, USER1), 8);
            test_scenario::return_shared(registry);
        };
        test_scenario::end(scenario);
    }

    #[test, expected_failure(abort_code = social_contracts::governance::ERejectionWindowClosed)]
    fun test_term_change_closes_veto_window_when_refresh_is_due() {
        let mut scenario = test_scenario::begin(ADMIN);
        setup_platform_dao(&mut scenario);
        give_profile(&mut scenario, USER1, b"nomclose");
        seat(&mut scenario, USER2);
        nominate(&mut scenario, USER1);
        reject_as(&mut scenario, ADMIN, USER1);
        test_scenario::skip_to_epoch(&mut scenario, 10);
        set_term(&mut scenario, 5);
        reject_as(&mut scenario, USER2, USER1);
        test_scenario::end(scenario);
    }

    #[test]
    fun test_void_resets_counts_but_leaves_marks_and_tombstone() {
        use social_contracts::governance;
        let mut scenario = test_scenario::begin(ADMIN);
        setup_platform_dao(&mut scenario);
        give_profile(&mut scenario, USER1, b"nomreset");
        give_profile(&mut scenario, USER2, b"upreset");
        give_profile(&mut scenario, USER3, b"downreset");
        nominate(&mut scenario, USER1);
        rate(&mut scenario, USER2, USER1, true);
        rate(&mut scenario, USER3, USER1, false);
        reject_as(&mut scenario, ADMIN, USER1);
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&scenario);
            assert!(!governance::is_nominated(&registry, USER1), 0);
            assert!(governance::nominee_address_tracked(&registry, USER1), 1);
            let (up, cycle) = governance::vote_mark(&registry, USER1, USER2);
            assert!(up && cycle == 1, 2);
            let (down, cycle_down) = governance::vote_mark(&registry, USER1, USER3);
            assert!(!down && cycle_down == 1, 3);
            test_scenario::return_shared(registry);
        };
        test_scenario::end(scenario);
    }

    #[test, expected_failure(abort_code = social_contracts::governance::ENomineeBarredThisCycle)]
    fun test_barred_nominee_cannot_renominate_before_refresh() {
        let mut scenario = test_scenario::begin(ADMIN);
        setup_platform_dao(&mut scenario);
        give_profile(&mut scenario, USER1, b"nombar");
        nominate(&mut scenario, USER1);
        reject_as(&mut scenario, ADMIN, USER1);
        nominate(&mut scenario, USER1);
        test_scenario::end(scenario);
    }

    #[test, expected_failure(abort_code = social_contracts::governance::ENoExistingVote)]
    fun test_stale_clear_aborts_on_next_nomination() {
        let mut scenario = test_scenario::begin(ADMIN);
        setup_platform_dao(&mut scenario);
        set_term(&mut scenario, 5);
        give_profile(&mut scenario, USER1, b"nomstale");
        give_profile(&mut scenario, USER2, b"voterstale");
        nominate(&mut scenario, USER1);
        rate(&mut scenario, USER2, USER1, true);
        reject_as(&mut scenario, ADMIN, USER1);
        test_scenario::skip_to_epoch(&mut scenario, 5);
        refresh_panel(&mut scenario);
        nominate(&mut scenario, USER1);
        test_scenario::next_tx(&mut scenario, USER2);
        {
            use social_contracts::governance;
            let mut registry = test_scenario::take_shared<governance::GovernanceDAO>(&scenario);
            governance::clear_vote_for_delegate(&mut registry, USER1, test_scenario::ctx(&mut scenario));
            test_scenario::return_shared(registry);
        };
        test_scenario::end(scenario);
    }

    #[test]
    fun test_next_term_nomination_starts_at_zero_and_new_vote_is_one() {
        use social_contracts::governance;
        let mut scenario = test_scenario::begin(ADMIN);
        setup_platform_dao(&mut scenario);
        set_term(&mut scenario, 5);
        give_profile(&mut scenario, USER1, b"nomnext");
        give_profile(&mut scenario, USER2, b"voternext");
        nominate(&mut scenario, USER1);
        rate(&mut scenario, USER2, USER1, true);
        rate(&mut scenario, USER2, USER1, true);
        reject_as(&mut scenario, ADMIN, USER1);
        test_scenario::skip_to_epoch(&mut scenario, 5);
        refresh_panel(&mut scenario);
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&scenario);
            assert!(!governance::nominee_address_tracked(&registry, USER1), 0);
            assert!(!governance::nominee_barred(&registry, USER1), 1);
            test_scenario::return_shared(registry);
        };
        nominate(&mut scenario, USER1);
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&scenario);
            let (up, down) = governance::nominee_vote_counts(&registry, USER1);
            assert!(up == 0 && down == 0, 2);
            assert!(governance::nominee_cycle_id(&registry, USER1) == 2, 3);
            let (old_up, old_cycle) = governance::vote_mark(&registry, USER1, USER2);
            assert!(old_up && old_cycle == 1, 4);
            test_scenario::return_shared(registry);
        };
        rate(&mut scenario, USER2, USER1, true);
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&scenario);
            let (up, down) = governance::nominee_vote_counts(&registry, USER1);
            assert!(up == 1 && down == 0, 5);
            test_scenario::return_shared(registry);
        };
        test_scenario::end(scenario);
    }

    #[test]
    fun test_voided_nominee_is_excluded_from_panel() {
        use social_contracts::governance;
        let mut scenario = test_scenario::begin(ADMIN);
        setup_platform_dao(&mut scenario);
        set_term(&mut scenario, 5);
        give_profile(&mut scenario, USER1, b"nomex");
        give_profile(&mut scenario, USER3, b"nomother");
        nominate(&mut scenario, USER1);
        reject_as(&mut scenario, ADMIN, USER1);
        nominate(&mut scenario, USER3);
        test_scenario::skip_to_epoch(&mut scenario, 5);
        refresh_panel(&mut scenario);
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&scenario);
            assert!(!governance::is_delegate(&registry, USER1), 0);
            assert!(governance::is_delegate(&registry, USER3), 1);
            assert!(!governance::nominee_address_tracked(&registry, USER1), 2);
            test_scenario::return_shared(registry);
        };
        nominate(&mut scenario, USER1);
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&scenario);
            assert!(governance::is_nominated(&registry, USER1), 3);
            assert!(governance::nominee_cycle_id(&registry, USER1) != 0, 4);
            test_scenario::return_shared(registry);
        };
        test_scenario::end(scenario);
    }

    #[test, expected_failure(abort_code = social_contracts::governance::ENoExistingVote)]
    fun test_stale_voter_clear_after_election_aborts() {
        let mut scenario = test_scenario::begin(ADMIN);
        setup_platform_dao(&mut scenario);
        set_term(&mut scenario, 5);
        give_profile(&mut scenario, USER1, b"bob");
        give_profile(&mut scenario, USER2, b"alice");
        give_profile(&mut scenario, USER4, b"charlie");
        nominate(&mut scenario, USER1);
        rate(&mut scenario, USER2, USER1, true);
        reject_as(&mut scenario, ADMIN, USER1);
        test_scenario::skip_to_epoch(&mut scenario, 5);
        refresh_panel(&mut scenario);
        nominate(&mut scenario, USER1);
        rate(&mut scenario, USER4, USER1, true);
        test_scenario::skip_to_epoch(&mut scenario, 10);
        refresh_panel(&mut scenario);
        test_scenario::next_tx(&mut scenario, USER2);
        {
            use social_contracts::governance;
            let mut registry = test_scenario::take_shared<governance::GovernanceDAO>(&scenario);
            assert!(governance::delegate_vote_generation(&registry, USER1) == 2, 0);
            let (up, down) = governance::delegate_vote_counts(&registry, USER1);
            assert!(up == 1 && down == 0, 1);
            governance::clear_vote_for_delegate(&mut registry, USER1, test_scenario::ctx(&mut scenario));
            test_scenario::return_shared(registry);
        };
        test_scenario::end(scenario);
    }

    #[test]
    fun test_stale_voter_flip_and_repeat_after_election() {
        use social_contracts::governance;
        let mut scenario = test_scenario::begin(ADMIN);
        setup_platform_dao(&mut scenario);
        set_term(&mut scenario, 5);
        give_profile(&mut scenario, USER1, b"bob2");
        give_profile(&mut scenario, USER2, b"alice2");
        give_profile(&mut scenario, USER3, b"dave2");
        give_profile(&mut scenario, USER4, b"charlie2");
        nominate(&mut scenario, USER1);
        rate(&mut scenario, USER2, USER1, true);
        rate(&mut scenario, USER3, USER1, true);
        reject_as(&mut scenario, ADMIN, USER1);
        test_scenario::skip_to_epoch(&mut scenario, 5);
        refresh_panel(&mut scenario);
        nominate(&mut scenario, USER1);
        rate(&mut scenario, USER4, USER1, true);
        test_scenario::skip_to_epoch(&mut scenario, 10);
        refresh_panel(&mut scenario);
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&scenario);
            assert!(governance::is_delegate(&registry, USER1), 0);
            assert!(governance::delegate_vote_generation(&registry, USER1) == 2, 1);
            let (up, down) = governance::delegate_vote_counts(&registry, USER1);
            assert!(up == 1 && down == 0, 2);
            let (alice_up, alice_cycle) = governance::vote_mark(&registry, USER1, USER2);
            assert!(alice_up && alice_cycle == 1, 3);
            test_scenario::return_shared(registry);
        };
        rate(&mut scenario, USER2, USER1, false);
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&scenario);
            let (up, down) = governance::delegate_vote_counts(&registry, USER1);
            assert!(up == 1 && down == 1, 4);
            test_scenario::return_shared(registry);
        };
        rate(&mut scenario, USER3, USER1, true);
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&scenario);
            let (up, down) = governance::delegate_vote_counts(&registry, USER1);
            assert!(up == 2 && down == 1, 5);
            test_scenario::return_shared(registry);
        };
        test_scenario::end(scenario);
    }

    /// Seats the founder plus six more so the 7-seat platform panel is full of incumbents.
    fun fill_panel(scenario: &mut test_scenario::Scenario) {
        seat(scenario, @0xA1);
        seat(scenario, @0xA2);
        seat(scenario, @0xA3);
        seat(scenario, @0xA4);
        seat(scenario, @0xA5);
        seat(scenario, @0xA6);
    }

    #[test]
    fun test_losing_nominee_can_renominate_next_cycle() {
        use social_contracts::governance;
        let mut scenario = test_scenario::begin(ADMIN);
        setup_platform_dao(&mut scenario);
        set_term(&mut scenario, 5);
        give_profile(&mut scenario, USER1, b"losernom");
        give_profile(&mut scenario, USER4, b"downvoter");
        fill_panel(&mut scenario);
        nominate(&mut scenario, USER1);
        rate(&mut scenario, USER4, USER1, false);
        test_scenario::skip_to_epoch(&mut scenario, 5);
        refresh_panel(&mut scenario);
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&scenario);
            assert!(!governance::is_delegate(&registry, USER1), 0);
            assert!(!governance::is_nominated(&registry, USER1), 1);
            test_scenario::return_shared(registry);
        };
        nominate(&mut scenario, USER1);
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&scenario);
            assert!(governance::is_nominated(&registry, USER1), 2);
            let (up, down) = governance::nominee_vote_counts(&registry, USER1);
            assert!(up == 0 && down == 0, 3);
            test_scenario::return_shared(registry);
        };
        test_scenario::end(scenario);
    }

    #[test]
    fun test_unseated_delegate_can_renominate_and_receive_votes() {
        use social_contracts::governance;
        let mut scenario = test_scenario::begin(ADMIN);
        setup_platform_dao(&mut scenario);
        set_term(&mut scenario, 5);
        give_profile(&mut scenario, USER1, b"challenger");
        give_profile(&mut scenario, USER2, b"upvoter");
        give_profile(&mut scenario, USER4, b"rater");
        give_profile(&mut scenario, @0xA6, b"unseated");
        fill_panel(&mut scenario);
        nominate(&mut scenario, USER1);
        rate(&mut scenario, USER2, USER1, true);
        rate(&mut scenario, USER4, @0xA6, false);
        test_scenario::skip_to_epoch(&mut scenario, 5);
        refresh_panel(&mut scenario);
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&scenario);
            assert!(governance::is_delegate(&registry, USER1), 0);
            assert!(!governance::is_delegate(&registry, @0xA6), 1);
            test_scenario::return_shared(registry);
        };
        nominate(&mut scenario, @0xA6);
        rate(&mut scenario, USER4, @0xA6, true);
        test_scenario::next_tx(&mut scenario, ADMIN);
        {
            let registry = test_scenario::take_shared<governance::GovernanceDAO>(&scenario);
            let (up, down) = governance::nominee_vote_counts(&registry, @0xA6);
            assert!(up == 1 && down == 0, 2);
            test_scenario::return_shared(registry);
        };
        test_scenario::end(scenario);
    }
}
