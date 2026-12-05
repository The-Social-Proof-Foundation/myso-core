// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

/// Bootstrap service for MySocial - claims all admin capabilities in one call.
/// Uses the framework's centralized BootstrapKey for one-time initialization.

#[allow(duplicate_alias, unused_use, lint(public_entry))]
module social_contracts::bootstrap {
    use myso::{
        object::{Self, UID},
        tx_context::{Self, TxContext},
        clock::{Self, Clock},
        transfer,
        event,
        bootstrap_key::{Self, BootstrapKey}
    };
    use std::type_name::{Self, TypeName};
    
    // Import admin capability types and modules
    use social_contracts::upgrade::{Self, UpgradeAdminCap};
    use social_contracts::social_proof_tokens::{Self, SocialProofTokensAdminCap};
    use social_contracts::post::{Self, PostAdminCap};
    use social_contracts::proof_of_creativity::{Self, PoCAdminCap};
    use social_contracts::poc_username_beneficiary::PoCBeneficiaryAdminCap;
    use social_contracts::platform::{Self, PlatformAdminCap};
    use social_contracts::governance::{Self, GovernanceAdminCap};
    use social_contracts::mydata::{Self, MyDataAdminCap, MyDataPoolAdminCap};
    use social_contracts::social_proof_of_truth::{Self, SpotAdminCap, SpotOracleAdminCap};
    use social_contracts::insurance::{Self, InsuranceAdminCap};
    use social_contracts::profile::{Self, EcosystemTreasury, EcosystemTreasuryAdminCap, EcosystemBadgeAdminCap, UsernameAdminCap, ProfileAdminCap};
    use social_contracts::ai_credit::{Self, AiCreditOracleAdminCap};
    use social_contracts::subscription::{Self, SubscriptionAdminCap};
    use social_contracts::memory::{Self as memory_module, MemoryAdminCap};
    use social_contracts::agent_task::{Self, TaskMarketCap};
    use social_contracts::jury::{Self, JuryAdminCap};
    // Import framework coin module for coin creation admin cap
    use myso::coin::{Self, CoinCreationAdminCap};
    // Import framework package module for package publishing admin cap
    use myso::package::{Self, PackagePublishingAdminCap};
    use orderbook::registry::{Self as ob_registry, OrderbookAdminCap, Registry};

    /// Admin capability for updating `messaging::messaging_config::MessagingConfig`.
    public struct MessagingAdminCap has key, store {
        id: UID,
    }

    /// Create a [`MessagingAdminCap`] for genesis bootstrap.
    public(package) fun create_messaging_admin_cap(ctx: &mut TxContext): MessagingAdminCap {
        MessagingAdminCap {
            id: object::new(ctx),
        }
    }

    /// Claim all admin capabilities (one-time only)
    /// Creates and transfers all admin capabilities to caller, then seals the bootstrap key.
    public entry fun claim_all_admin_capabilities(
        registry: &mut ob_registry::Registry,
        bootstrap_key: &mut BootstrapKey,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        bootstrap_key::assert_not_used(bootstrap_key);
        let recipient = tx_context::sender(ctx);
        let admin = recipient;
        
        // Initialize shared objects
        social_contracts::platform::bootstrap_init(clock, ctx);
        social_contracts::social_graph::bootstrap_init(clock, ctx);
        let ecosystem_id = social_contracts::profile::bootstrap_init(recipient, clock, ctx);
        ob_registry::bind_ecosystem_treasury(registry, OrderbookFeeRoute {}, ecosystem_id);
        social_contracts::block_list::bootstrap_init(clock, ctx);
        social_contracts::mydata::bootstrap_init(clock, ctx);
        social_contracts::memory::bootstrap_init(clock, ctx);
        social_contracts::agent_task::bootstrap_init(admin, clock, ctx);
        social_contracts::jury::bootstrap_init(social_contracts::memory::default_reputation_params(), clock, ctx);
        let gov_ids = social_contracts::governance::bootstrap_init(clock, ctx);
        social_contracts::post::bootstrap_init(clock, ctx);
        social_contracts::subscription::bootstrap_init(clock, ctx);
        social_contracts::social_proof_tokens::bootstrap_init(clock, ctx);
        social_contracts::proof_of_creativity::bootstrap_init(
            clock,
            gov_ids.poc_governance_registry_id(),
            ctx,
        );
        social_contracts::social_proof_of_truth::bootstrap_init(
            clock,
            gov_ids.spot_governance_registry_id(),
            ctx,
        );
        social_contracts::insurance::bootstrap_init(clock, ctx);
        social_contracts::ai_credit::bootstrap_init(
            admin,
            x"0000000000000000000000000000000000000000000000000000000000000000",
            ctx,
        );
        
        // Create admin capabilities
        transfer::public_transfer(upgrade::create_upgrade_admin_cap(ctx), admin);
        transfer::public_transfer(social_proof_tokens::create_social_proof_tokens_admin_cap(ctx), admin);
        transfer::public_transfer(post::create_post_admin_cap(ctx), admin);
        transfer::public_transfer(proof_of_creativity::create_poc_admin_cap(ctx), admin);
        transfer::public_transfer(proof_of_creativity::create_poc_beneficiary_admin_cap(ctx), admin);
        transfer::public_transfer(platform::create_platform_admin_cap(ctx), admin);
        transfer::public_transfer(governance::create_governance_admin_cap(ctx), admin);
        transfer::public_transfer(mydata::create_mydata_admin_cap(ctx), admin);
        transfer::public_transfer(mydata::create_mydata_pool_admin_cap(ctx), admin);
        transfer::public_transfer(social_proof_of_truth::create_spot_admin_cap(ctx), admin);
        transfer::public_transfer(social_proof_of_truth::create_spot_oracle_admin_cap(ctx), admin);
        transfer::public_transfer(profile::create_ecosystem_treasury_admin_cap(ctx), admin);
        transfer::public_transfer(profile::create_ecosystem_badge_admin_cap(ctx), admin);
        transfer::public_transfer(profile::create_username_admin_cap(ctx), admin);
        transfer::public_transfer(profile::create_profile_admin_cap(ctx), admin);
        transfer::public_transfer(subscription::create_subscription_admin_cap(ctx), admin);
        transfer::public_transfer(memory_module::create_memory_admin_cap(ctx), admin);
        transfer::public_transfer(agent_task::create_task_market_cap(ctx), admin);
        transfer::public_transfer(jury::create_jury_admin_cap(ctx), admin);
        transfer::public_transfer(insurance::create_insurance_admin_cap(ctx), admin);
        transfer::public_transfer(ai_credit::create_oracle_admin_cap(ctx), admin);
        transfer::public_transfer(create_messaging_admin_cap(ctx), admin);
        transfer::public_transfer(coin::create_coin_creation_admin_cap_for_bootstrap(bootstrap_key, ctx), admin);
        transfer::public_transfer(package::create_package_publishing_admin_cap_for_bootstrap(bootstrap_key, ctx), admin);

        let orderbook_admin_cap = ob_registry::create_orderbook_admin_cap_for_bootstrap(bootstrap_key, ctx);
        ob_registry::init_balance_manager_map(registry, &orderbook_admin_cap, ctx);
        transfer::public_transfer(orderbook_admin_cap, admin);

        // Seal the bootstrap key permanently (prevents any future bootstrap attempts)
        bootstrap_key::finalize_bootstrap(bootstrap_key);
    }
    
    public fun is_bootstrap_used(key: &BootstrapKey): bool {
        bootstrap_key::is_used(key)
    }
    
    public fun bootstrap_version(key: &BootstrapKey): u64 {
        bootstrap_key::version(key)
    }

    #[test_only]
    public fun create_messaging_admin_cap_for_testing(ctx: &mut TxContext): MessagingAdminCap {
        create_messaging_admin_cap(ctx)
    }

    /// Proves to the orderbook registry that the treasury binding comes from this module.
    public struct OrderbookFeeRoute has drop {}

}
