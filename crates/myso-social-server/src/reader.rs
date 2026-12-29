// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

pub mod agent_task;
pub mod ai_credit;
pub mod automation_outbox;
pub mod enterprise;
mod governance;
mod insurance;
pub mod jury;
mod jury_outbox;
pub mod memory;
mod messaging;
mod mydata;
pub mod organization;
mod platform;
mod poc;
mod poc_username_beneficiary;
mod post;
pub mod profile;
mod promotion;
mod revenue;
mod search;
mod social_graph;
mod spot;
mod spt;
mod subscription;
mod system;
mod types;
mod upgrade;
mod vesting;

pub use types::*;

/// `myso start` puts the orderbook indexer in a sibling database named `orderbook`.
async fn open_orderbook_db(social_database_url: &Url, db_args: &DbArgs) -> Option<Db> {
    let url = if let Ok(explicit) = std::env::var("ORDERBOOK_DATABASE_URL") {
        Url::parse(&explicit).ok()?
    } else if social_database_url.path().trim_matches('/') == "social" {
        let mut derived = social_database_url.clone();
        derived.set_path("/orderbook");
        derived
    } else {
        return None;
    };
    let db = Db::for_read(url, db_args.clone()).await.ok()?;
    db.connect().await.ok()?;
    Some(db)
}

use diesel::sql_types::{BigInt, Nullable, Text};
use diesel::ExpressionMethods;
use diesel::QueryDsl;
use diesel_async::RunQueryDsl;
use myso_indexer_alt_social_schema::models::{MemoryAccountRow, Profile, SubAgentRow};
use myso_indexer_alt_social_schema::schema::{
    profile_subscription_services, profile_subscriptions, subscription_events, subscription_revenue,
};
use myso_pg_db::{Db, DbArgs};
use url::Url;

// All type definitions are in the types module and re-exported via pub use types::*

#[derive(Clone)]
pub struct Reader {
    db: Db,
    write_db: Db,
    orderbook_db: Option<Db>,
}

impl Reader {
    pub async fn new(
        database_url: Url,
        write_database_url: Option<Url>,
        db_args: DbArgs,
    ) -> Result<Self, anyhow::Error> {
        let db = Db::for_read(database_url.clone(), db_args.clone()).await?;
        let _ = db.connect().await?;
        let orderbook_db = open_orderbook_db(&database_url, &db_args).await;
        let write_url = write_database_url.unwrap_or(database_url);
        let write_db = Db::for_write(write_url, db_args).await?;
        let _ = write_db.connect().await?;
        Ok(Self {
            db,
            write_db,
            orderbook_db,
        })
    }

    pub async fn get_profiles(
        &self,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<Profile>, crate::error::SocialError> {
        profile::get_profiles(&self.db, limit, offset).await
    }

    pub async fn get_profiles_enriched(
        &self,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<crate::reader::UniversalUserResult>, crate::error::SocialError> {
        profile::get_profiles_enriched(&self.db, limit, offset).await
    }

    pub async fn get_profile_count(&self) -> Result<i64, crate::error::SocialError> {
        profile::get_profile_count(&self.db).await
    }

    pub async fn get_platform_post_count(
        &self,
        address: &str,
        platform: &str,
    ) -> Result<i32, crate::error::SocialError> {
        let mut conn = self.db.connect().await?;
        Ok(
            myso_indexer_alt_social_reader::profile::get_platform_post_count(
                &mut conn, address, platform,
            )
            .await?,
        )
    }

    pub async fn get_profile_by_address(
        &self,
        address: &str,
    ) -> Result<Option<Profile>, crate::error::SocialError> {
        profile::get_profile_by_address(&self.db, address).await
    }

    pub async fn get_profile_or_wallet_by_address(
        &self,
        address: &str,
    ) -> Result<ProfileByAddressResponse, crate::error::SocialError> {
        profile::get_profile_or_wallet_by_address(&self.db, address).await
    }

    pub async fn get_wallet_messaging_policy(
        &self,
        address: &str,
    ) -> Result<Option<WalletMessagingPolicyResponse>, crate::error::SocialError> {
        messaging::get_wallet_messaging_policy(&self.db, address).await
    }

    pub async fn get_profile_by_username(
        &self,
        username: &str,
    ) -> Result<Option<Profile>, crate::error::SocialError> {
        profile::get_profile_by_username(&self.db, username).await
    }

    pub async fn get_profile_daily_stats_chart(
        &self,
        query: &SocialGraphChartQuery,
    ) -> Result<ProfileDailyStatsChartData, crate::error::SocialError> {
        profile::get_profile_daily_stats_chart(&self.db, query).await
    }

    pub async fn list_username_offers_by_username(
        &self,
        username: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<UsernameOffer>, crate::error::SocialError> {
        profile::list_username_offers_by_username(&self.db, username, limit, offset).await
    }

    pub async fn list_username_offers_by_profile(
        &self,
        address: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<UsernameOffer>, crate::error::SocialError> {
        profile::list_username_offers_by_profile(&self.db, address, limit, offset).await
    }

    pub async fn list_username_sale_fees(
        &self,
        address: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<UsernameSaleFee>, crate::error::SocialError> {
        profile::list_username_sale_fees(&self.db, address, limit, offset).await
    }

    pub async fn list_post_transfers(
        &self,
        post_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<PostTransfer>, crate::error::SocialError> {
        post::list_post_transfers(&self.db, post_id, limit, offset).await
    }

    pub async fn list_post_reports(
        &self,
        post_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<PostReport>, crate::error::SocialError> {
        post::list_post_reports(&self.db, post_id, limit, offset).await
    }

    pub async fn list_post_moderation_events(
        &self,
        post_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<PostModerationEventRow>, crate::error::SocialError> {
        post::list_post_moderation_events(&self.db, post_id, limit, offset).await
    }

    pub async fn list_post_deletion_events(
        &self,
        post_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<PostDeletionEventRow>, crate::error::SocialError> {
        post::list_post_deletion_events(&self.db, post_id, limit, offset).await
    }

    pub async fn get_mydata_by_id(
        &self,
        mydata_id: &str,
    ) -> Result<Option<MyDataBasic>, crate::error::SocialError> {
        mydata::get_mydata_by_id(&self.db, mydata_id).await
    }

    pub async fn get_mydata_overview(
        &self,
        now_ms: i64,
    ) -> Result<MyDataOverview, crate::error::SocialError> {
        mydata::get_mydata_overview(&self.db, now_ms).await
    }

    pub async fn list_mydata(
        &self,
        limit: i64,
        offset: i64,
        creator: Option<&str>,
        media_type: Option<&str>,
        platform_id: Option<&str>,
        sort_by: Option<&str>,
    ) -> Result<Vec<MyDataBasic>, crate::error::SocialError> {
        mydata::list_mydata(
            &self.db,
            limit,
            offset,
            creator,
            media_type,
            platform_id,
            sort_by,
        )
        .await
    }

    pub async fn get_mydata_configuration(
        &self,
    ) -> Result<Option<MyDataConfigInfo>, crate::error::SocialError> {
        mydata::get_mydata_configuration(&self.db).await
    }

    pub async fn get_popular_mydata(
        &self,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<MyDataBasic>, crate::error::SocialError> {
        mydata::get_popular_mydata(&self.db, limit, offset).await
    }

    pub async fn get_mydata_purchases(
        &self,
        mydata_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<PurchaseInfo>, crate::error::SocialError> {
        mydata::get_mydata_purchases(&self.db, mydata_id, limit, offset).await
    }

    pub async fn get_mydata_purchases_by_buyer(
        &self,
        buyer: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<PurchaseInfo>, crate::error::SocialError> {
        mydata::get_mydata_purchases_by_buyer(&self.db, buyer, limit, offset).await
    }

    pub async fn get_mydata_subscriptions(
        &self,
        mydata_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<SubscriptionInfo>, crate::error::SocialError> {
        mydata::get_mydata_subscriptions(&self.db, mydata_id, limit, offset).await
    }

    pub async fn get_mydata_revenue(
        &self,
        mydata_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<RevenueInfo>, crate::error::SocialError> {
        mydata::get_mydata_revenue(&self.db, mydata_id, limit, offset).await
    }

    pub async fn get_mydata_access_logs(
        &self,
        mydata_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<AccessLogInfo>, crate::error::SocialError> {
        mydata::get_mydata_access_logs(&self.db, mydata_id, limit, offset).await
    }

    pub async fn check_mydata_has_access(
        &self,
        mydata_id: &str,
        user_address: &str,
    ) -> Result<crate::reader::MyDataHasAccessResponse, crate::error::SocialError> {
        mydata::check_mydata_has_access(&self.db, mydata_id, user_address).await
    }

    pub async fn get_creator_mydata(
        &self,
        creator: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<MyDataBasic>, crate::error::SocialError> {
        mydata::get_creator_mydata(&self.db, creator, limit, offset).await
    }

    pub async fn get_mydata_stats(
        &self,
        mydata_id: &str,
    ) -> Result<Option<MyDataStatsResponse>, crate::error::SocialError> {
        mydata::get_mydata_stats(&self.db, mydata_id).await
    }

    pub async fn get_mydata_revenue_timeline(
        &self,
        mydata_id: &str,
    ) -> Result<Vec<DailyRevenue>, crate::error::SocialError> {
        mydata::get_mydata_revenue_timeline(&self.db, mydata_id).await
    }

    pub async fn get_mydata_access_analytics(
        &self,
        mydata_id: &str,
    ) -> Result<Vec<AccessAnalytics>, crate::error::SocialError> {
        mydata::get_mydata_access_analytics(&self.db, mydata_id).await
    }

    pub async fn list_mydata_broad_pools(
        &self,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<MyDataBroadPoolInfo>, crate::error::SocialError> {
        mydata::list_mydata_broad_pools(&self.db, limit, offset).await
    }

    pub async fn list_mydata_sub_pools_for_broad_pool(
        &self,
        broad_pool_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<MyDataSubPoolInfo>, crate::error::SocialError> {
        mydata::list_mydata_sub_pools_for_broad_pool(&self.db, broad_pool_id, limit, offset).await
    }

    pub async fn list_mydata_sub_pools_for_listing(
        &self,
        listing_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<MyDataSubPoolInfo>, crate::error::SocialError> {
        mydata::list_mydata_sub_pools_for_listing(&self.db, listing_id, limit, offset).await
    }

    pub async fn list_mydata_listings_for_sub_pool(
        &self,
        sub_pool_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<MyDataListingSubPoolInfo>, crate::error::SocialError> {
        mydata::list_mydata_listings_for_sub_pool(&self.db, sub_pool_id, limit, offset).await
    }

    pub async fn get_mydata_snapshot_anchor(
        &self,
        snapshot_id: &str,
    ) -> Result<Option<MyDataSnapshotAnchorInfo>, crate::error::SocialError> {
        mydata::get_mydata_snapshot_anchor(&self.db, snapshot_id).await
    }

    pub async fn get_mydata_distribution_round(
        &self,
        snapshot_id: &str,
    ) -> Result<Option<MyDataDistributionRoundInfo>, crate::error::SocialError> {
        mydata::get_mydata_distribution_round(&self.db, snapshot_id).await
    }

    pub async fn list_mydata_distribution_rounds(
        &self,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<MyDataDistributionRoundInfo>, crate::error::SocialError> {
        mydata::list_mydata_distribution_rounds(&self.db, limit, offset).await
    }

    pub async fn get_mydata_merkle_root(
        &self,
        snapshot_id: &str,
    ) -> Result<Option<MyDataMerkleRootInfo>, crate::error::SocialError> {
        mydata::get_mydata_merkle_root(&self.db, snapshot_id).await
    }

    pub async fn get_mydata_snapshot_escrow(
        &self,
        snapshot_id: &str,
    ) -> Result<Option<MyDataSnapshotEscrowInfo>, crate::error::SocialError> {
        mydata::get_mydata_snapshot_escrow(&self.db, snapshot_id).await
    }

    pub async fn list_mydata_claims_for_snapshot(
        &self,
        snapshot_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<MyDataClaimInfo>, crate::error::SocialError> {
        mydata::list_mydata_claims_for_snapshot(&self.db, snapshot_id, limit, offset).await
    }

    pub async fn get_insurance_configuration(
        &self,
    ) -> Result<Option<InsuranceConfigurationResponse>, crate::error::SocialError> {
        insurance::get_insurance_configuration(&self.db).await
    }

    pub async fn get_insurance_overview(
        &self,
    ) -> Result<InsuranceOverview, crate::error::SocialError> {
        insurance::get_insurance_overview(&self.db).await
    }

    pub async fn list_insurance_vaults(
        &self,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<InsuranceVaultRow>, crate::error::SocialError> {
        insurance::list_insurance_vaults(&self.db, limit, offset).await
    }

    pub async fn get_insurance_vault(
        &self,
        vault_id: &str,
    ) -> Result<Option<InsuranceVaultInfo>, crate::error::SocialError> {
        insurance::get_insurance_vault(&self.db, vault_id).await
    }

    pub async fn list_insurance_vault_transactions(
        &self,
        vault_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<InsuranceVaultTransactionRow>, crate::error::SocialError> {
        insurance::list_insurance_vault_transactions(&self.db, vault_id, limit, offset).await
    }

    pub async fn get_insurance_vault_exposures(
        &self,
        vault_id: &str,
    ) -> Result<Vec<InsuranceVaultExposureRow>, crate::error::SocialError> {
        insurance::get_insurance_vault_exposures(&self.db, vault_id).await
    }

    pub async fn list_insurance_policies(
        &self,
        insured: Option<&str>,
        market_id: Option<&str>,
        vault_id: Option<&str>,
        status: Option<i16>,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<InsurancePolicyRow>, crate::error::SocialError> {
        insurance::list_insurance_policies(
            &self.db, insured, market_id, vault_id, status, limit, offset,
        )
        .await
    }

    pub async fn get_insurance_policy(
        &self,
        policy_id: &str,
    ) -> Result<Option<InsurancePolicyInfo>, crate::error::SocialError> {
        insurance::get_insurance_policy(&self.db, policy_id).await
    }

    pub async fn list_insurance_market_policies(
        &self,
        market_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<InsurancePolicyRow>, crate::error::SocialError> {
        insurance::list_insurance_market_policies(&self.db, market_id, limit, offset).await
    }

    pub async fn get_spot_record(
        &self,
        post_id: &str,
    ) -> Result<Option<SpotRecordResponse>, crate::error::SocialError> {
        spot::get_spot_record(&self.db, post_id).await
    }

    pub async fn list_spot_bets(
        &self,
        post_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<SpotBetRow>, crate::error::SocialError> {
        spot::list_spot_bets(&self.db, post_id, limit, offset).await
    }

    pub async fn list_spot_payouts(
        &self,
        post_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<SpotTransferRow>, crate::error::SocialError> {
        spot::list_spot_payouts(&self.db, post_id, limit, offset).await
    }

    pub async fn list_spot_refunds(
        &self,
        post_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<SpotTransferRow>, crate::error::SocialError> {
        spot::list_spot_refunds(&self.db, post_id, limit, offset).await
    }

    pub async fn get_spot_configuration(
        &self,
    ) -> Result<Option<SpotConfigInfo>, crate::error::SocialError> {
        spot::get_spot_configuration(&self.db).await
    }

    pub async fn get_spot_overview(&self) -> Result<SpotOverview, crate::error::SocialError> {
        spot::get_spot_overview(&self.db).await
    }

    pub async fn list_spot_markets(
        &self,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<SpotMarketListRow>, crate::error::SocialError> {
        spot::list_spot_markets(&self.db, limit, offset).await
    }

    pub async fn list_contested_spot_records(
        &self,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<SpotRecordResponse>, crate::error::SocialError> {
        spot::list_contested_spot_records(&self.db, limit, offset).await
    }

    /// Pending SPoT posts for oracle ingestion (secret-gated endpoint).
    pub async fn list_pending_spot_posts(
        &self,
        limit: i64,
        cursor_ms: Option<i64>,
    ) -> Result<Vec<PendingSpotPostRow>, crate::error::SocialError> {
        spot::list_pending_spot_posts(&self.db, limit, cursor_ms).await
    }

    pub async fn get_spot_route(
        &self,
        post_id: &str,
    ) -> Result<Option<SpotRouteResponse>, crate::error::SocialError> {
        spot::get_spot_route(&self.db, post_id).await
    }

    pub async fn list_spot_pending_creator_payouts(
        &self,
        creator: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<SpotPendingCreatorPayoutRow>, crate::error::SocialError> {
        spot::list_pending_creator_payouts(&self.db, creator, limit, offset).await
    }

    pub async fn get_spot_creator_stats(
        &self,
        creator: &str,
    ) -> Result<SpotCreatorStatsResponse, crate::error::SocialError> {
        spot::get_spot_creator_stats(&self.db, creator).await
    }

    pub async fn list_expired_spot_creator_payouts(
        &self,
        market_object_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<SpotPendingCreatorPayoutRow>, crate::error::SocialError> {
        spot::list_expired_creator_payouts(&self.db, market_object_id, limit, offset).await
    }

    pub async fn list_proposals(
        &self,
        limit: i64,
        offset: i64,
        status: Option<i16>,
        proposal_type: Option<i16>,
        platform_id: Option<&str>,
        submitter: Option<&str>,
    ) -> Result<Vec<ProposalRow>, crate::error::SocialError> {
        governance::list_proposals(
            &self.db,
            limit,
            offset,
            status,
            proposal_type,
            platform_id,
            submitter,
        )
        .await
    }

    pub async fn get_proposal_by_id(
        &self,
        id: &str,
    ) -> Result<Option<ProposalRow>, crate::error::SocialError> {
        governance::get_proposal_by_id(&self.db, id).await
    }

    pub async fn get_proposal_delegate_votes(
        &self,
        proposal_id: &str,
    ) -> Result<Vec<DelegateVoteRow>, crate::error::SocialError> {
        governance::get_proposal_delegate_votes(&self.db, proposal_id).await
    }

    pub async fn get_proposal_community_votes_count(
        &self,
        proposal_id: &str,
    ) -> Result<i64, crate::error::SocialError> {
        governance::get_proposal_community_votes_count(&self.db, proposal_id).await
    }

    pub async fn get_proposal_community_votes(
        &self,
        proposal_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<CommunityVoteRow>, crate::error::SocialError> {
        governance::get_proposal_community_votes(&self.db, proposal_id, limit, offset).await
    }

    pub async fn get_proposal_reward_distributions(
        &self,
        proposal_id: &str,
    ) -> Result<Vec<RewardDistributionRow>, crate::error::SocialError> {
        governance::get_proposal_reward_distributions(&self.db, proposal_id).await
    }

    pub async fn list_delegates(
        &self,
        limit: i64,
        offset: i64,
        registry_type: Option<i16>,
        is_active: Option<bool>,
    ) -> Result<Vec<DelegateRow>, crate::error::SocialError> {
        governance::list_delegates(&self.db, limit, offset, registry_type, is_active).await
    }

    pub async fn get_delegate_by_address(
        &self,
        address: &str,
        registry_type: Option<i16>,
        governance_registry_id: Option<&str>,
    ) -> Result<Option<DelegateRow>, crate::error::SocialError> {
        governance::get_delegate_by_address(
            &self.db,
            address,
            registry_type,
            governance_registry_id,
        )
        .await
    }

    pub async fn get_delegate_proposals(
        &self,
        address: &str,
    ) -> Result<Vec<ProposalRow>, crate::error::SocialError> {
        governance::get_delegate_proposals(&self.db, address).await
    }

    pub async fn get_delegate_ratings(
        &self,
        address: &str,
        governance_registry_id: &str,
        vote_generation: i64,
    ) -> Result<Vec<DelegateRatingRow>, crate::error::SocialError> {
        governance::get_delegate_ratings(&self.db, address, governance_registry_id, vote_generation)
            .await
    }

    pub async fn list_live_nominee_rejections(
        &self,
        governance_registry_id: &str,
        nominee_address: &str,
    ) -> Result<Vec<NomineeRejectionVoteRow>, crate::error::SocialError> {
        governance::list_live_nominee_rejections(&self.db, governance_registry_id, nominee_address)
            .await
    }

    pub async fn list_nominees(
        &self,
        limit: i64,
        offset: i64,
        platform_id: Option<&str>,
        registry_type: Option<i16>,
        status: Option<i16>,
    ) -> Result<Vec<NominatedDelegateRow>, crate::error::SocialError> {
        governance::list_nominees(&self.db, limit, offset, platform_id, registry_type, status).await
    }

    pub async fn list_governance_registries(
        &self,
    ) -> Result<Vec<GovernanceRegistryRow>, crate::error::SocialError> {
        governance::list_governance_registries(&self.db).await
    }

    pub async fn get_governance_registry_by_type(
        &self,
        registry_type: i16,
    ) -> Result<Option<GovernanceRegistryRow>, crate::error::SocialError> {
        governance::get_governance_registry_by_type(&self.db, registry_type).await
    }

    pub async fn get_governance_registry_by_platform_id(
        &self,
        platform_id: &str,
    ) -> Result<Option<GovernanceRegistryRow>, crate::error::SocialError> {
        governance::get_governance_registry_by_platform_id(&self.db, platform_id).await
    }

    pub async fn list_governance_events(
        &self,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<GovernanceEventRow>, crate::error::SocialError> {
        governance::list_governance_events(&self.db, limit, offset).await
    }

    pub async fn get_proposal_anonymous_stats(
        &self,
        proposal_id: &str,
    ) -> Result<Option<AnonymousVotingStatsRow>, crate::error::SocialError> {
        governance::get_proposal_anonymous_stats(&self.db, proposal_id).await
    }

    pub async fn get_proposal_anonymous_votes(
        &self,
        proposal_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<AnonymousVoteRow>, crate::error::SocialError> {
        governance::get_proposal_anonymous_votes(&self.db, proposal_id, limit, offset).await
    }

    pub async fn get_proposal_decryption_failures(
        &self,
        proposal_id: &str,
    ) -> Result<Vec<VoteDecryptionFailureRow>, crate::error::SocialError> {
        governance::get_proposal_decryption_failures(&self.db, proposal_id).await
    }

    pub async fn get_anonymous_voting_trends(
        &self,
        limit: i64,
    ) -> Result<Vec<AnonymousVotingTrendRow>, crate::error::SocialError> {
        governance::get_anonymous_voting_trends(&self.db, limit).await
    }

    pub async fn get_spt_pool(
        &self,
        pool_id: &str,
    ) -> Result<Option<SptPoolRow>, crate::error::SocialError> {
        spt::get_spt_pool(&self.db, pool_id).await
    }

    pub async fn list_spt_pools(
        &self,
        limit: i64,
        offset: i64,
        owner: Option<&str>,
        token_type: Option<i16>,
    ) -> Result<Vec<SptPoolRow>, crate::error::SocialError> {
        spt::list_spt_pools(&self.db, limit, offset, owner, token_type).await
    }

    pub async fn get_spt_transactions(
        &self,
        pool_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<SptTransactionRow>, crate::error::SocialError> {
        spt::get_spt_transactions(&self.db, pool_id, limit, offset).await
    }

    pub async fn get_spt_swaps(
        &self,
        pool_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<SptSwapRow>, crate::error::SocialError> {
        spt::get_spt_swaps(&self.db, pool_id, limit, offset).await
    }

    pub async fn get_spt_transfers(
        &self,
        pool_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<SptTransferRow>, crate::error::SocialError> {
        spt::get_spt_transfers(&self.db, pool_id, limit, offset).await
    }

    pub async fn get_spt_holdings(
        &self,
        pool_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<SptHoldingRow>, crate::error::SocialError> {
        spt::get_spt_holdings(&self.db, pool_id, limit, offset).await
    }

    pub async fn get_spt_price_history(
        &self,
        pool_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<SptPriceHistoryRow>, crate::error::SocialError> {
        spt::get_spt_price_history(&self.db, pool_id, limit, offset).await
    }

    pub async fn get_spt_exchange_config(
        &self,
    ) -> Result<Option<SptExchangeConfigRow>, crate::error::SocialError> {
        spt::get_spt_exchange_config(&self.db).await
    }

    pub async fn get_spt_reservation_pool(
        &self,
        pool_id: &str,
    ) -> Result<Option<SptReservationPoolRow>, crate::error::SocialError> {
        spt::get_spt_reservation_pool(&self.db, pool_id).await
    }

    pub async fn list_spt_reservation_pools(
        &self,
        limit: i64,
        offset: i64,
    ) -> Result<(Vec<SptReservationPoolWithDisplayRow>, i64), crate::error::SocialError> {
        spt::list_spt_reservation_pools(&self.db, limit, offset).await
    }

    pub async fn get_spt_analytics_top_performers(
        &self,
    ) -> Result<Vec<serde_json::Value>, crate::error::SocialError> {
        spt::get_spt_analytics_top_performers(&self.db).await
    }

    pub async fn get_spt_portfolio_performance(
        &self,
        address: &str,
    ) -> Result<serde_json::Value, crate::error::SocialError> {
        let metrics = myso_indexer_alt_social_reader::standalone_reader_metrics();
        let mut conn = self.db.connect().await?;
        let portfolio = myso_indexer_alt_social_reader::returns::get_user_spt_portfolio(
            &mut conn, address, metrics,
        )
        .await
        .map_err(|e| crate::error::SocialError::internal(e.to_string()))?;
        serde_json::to_value(portfolio)
            .map_err(|e| crate::error::SocialError::internal(e.to_string()))
    }

    pub async fn get_user_spt_position_metrics(
        &self,
        address: &str,
        limit: i64,
        offset: i64,
    ) -> Result<serde_json::Value, crate::error::SocialError> {
        let metrics = myso_indexer_alt_social_reader::standalone_reader_metrics();
        let mut conn = self.db.connect().await?;
        let rows = myso_indexer_alt_social_reader::returns::get_user_spt_positions(
            &mut conn, address, limit, offset, metrics,
        )
        .await
        .map_err(|e| crate::error::SocialError::internal(e.to_string()))?;
        serde_json::to_value(rows).map_err(|e| crate::error::SocialError::internal(e.to_string()))
    }

    pub async fn get_user_spt_position_timeseries(
        &self,
        address: &str,
        pool_id: &str,
        window: &str,
    ) -> Result<serde_json::Value, crate::error::SocialError> {
        let w = myso_indexer_alt_social_reader::SptReturnWindow::parse(window)
            .unwrap_or(myso_indexer_alt_social_reader::SptReturnWindow::Days7);
        let metrics = myso_indexer_alt_social_reader::standalone_reader_metrics();
        let mut conn = self.db.connect().await?;
        let rows = myso_indexer_alt_social_reader::returns::get_user_spt_position_timeseries(
            &mut conn, address, pool_id, w, metrics,
        )
        .await
        .map_err(|e| crate::error::SocialError::internal(e.to_string()))?;
        serde_json::to_value(rows).map_err(|e| crate::error::SocialError::internal(e.to_string()))
    }

    pub async fn get_trader_return_leaderboard(
        &self,
        window: &str,
        sort: &str,
        limit: i64,
        offset: i64,
    ) -> Result<serde_json::Value, crate::error::SocialError> {
        let w = myso_indexer_alt_social_reader::SptReturnWindow::parse(window)
            .unwrap_or(myso_indexer_alt_social_reader::SptReturnWindow::Days7);
        let s = myso_indexer_alt_social_reader::TraderReturnSort::parse(sort)
            .unwrap_or(myso_indexer_alt_social_reader::TraderReturnSort::HighestWindowReturnPct);
        let metrics = myso_indexer_alt_social_reader::standalone_reader_metrics();
        let mut conn = self.db.connect().await?;
        let rows = myso_indexer_alt_social_reader::returns::get_trader_return_leaderboard(
            &mut conn,
            w,
            s,
            limit,
            offset,
            myso_indexer_alt_social_reader::MIN_LEADERBOARD_CAPITAL_MYSO,
            metrics,
        )
        .await
        .map_err(|e| crate::error::SocialError::internal(e.to_string()))?;
        serde_json::to_value(rows).map_err(|e| crate::error::SocialError::internal(e.to_string()))
    }

    pub async fn get_spt_creator_revenue_streams(
        &self,
        address: &str,
        from_ts: chrono::DateTime<chrono::Utc>,
        to_ts: chrono::DateTime<chrono::Utc>,
    ) -> Result<serde_json::Value, crate::error::SocialError> {
        spt::get_spt_creator_revenue_streams(&self.db, address, from_ts, to_ts).await
    }

    pub async fn get_spt_market_sentiment(
        &self,
    ) -> Result<serde_json::Value, crate::error::SocialError> {
        spt::get_spt_market_sentiment(&self.db).await
    }

    pub async fn get_spt_liquidity_profile(
        &self,
        pool_id: &str,
    ) -> Result<serde_json::Value, crate::error::SocialError> {
        spt::get_spt_liquidity_profile(&self.db, pool_id).await
    }

    pub async fn list_spt_reservations(
        &self,
        pool_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<SptReservationRow>, crate::error::SocialError> {
        spt::list_spt_reservations(&self.db, pool_id, limit, offset).await
    }

    pub async fn get_spt_reservation_volume_history(
        &self,
        pool_id: &str,
        trunc: &str,
        limit: i64,
        from: Option<chrono::DateTime<chrono::Utc>>,
        to: Option<chrono::DateTime<chrono::Utc>>,
    ) -> Result<Vec<SptReservationVolumeBucketRow>, crate::error::SocialError> {
        spt::get_spt_reservation_volume_history(&self.db, pool_id, trunc, limit, from, to).await
    }

    pub async fn get_spt_revenue(
        &self,
        pool_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<SptRevenueRow>, crate::error::SocialError> {
        spt::get_spt_revenue(&self.db, pool_id, limit, offset).await
    }

    pub async fn get_revenue_dashboard(
        &self,
    ) -> Result<serde_json::Value, crate::error::SocialError> {
        revenue::get_revenue_dashboard(&self.db, self.orderbook_db.as_ref()).await
    }

    pub async fn get_revenue_leaderboard(
        &self,
        limit: i64,
        min_revenue: i64,
        revenue_source: Option<&str>,
    ) -> Result<Vec<serde_json::Value>, crate::error::SocialError> {
        revenue::get_revenue_leaderboard(&self.db, limit, min_revenue, revenue_source).await
    }

    pub async fn get_revenue_chart_data(
        &self,
        creator_address: Option<&str>,
        period: &str,
        start_date: chrono::NaiveDateTime,
        end_date: chrono::NaiveDateTime,
        _points: i64,
    ) -> Result<Vec<serde_json::Value>, crate::error::SocialError> {
        revenue::get_revenue_chart_data(
            &self.db,
            creator_address,
            period,
            start_date,
            end_date,
            _points,
        )
        .await
    }

    pub async fn get_unified_revenue(
        &self,
        creator_address: Option<&str>,
        platform_address: Option<&str>,
        revenue_source: Option<&str>,
        revenue_type: Option<&str>,
        content_id: Option<&str>,
        content_type: Option<&str>,
        start_date: Option<chrono::NaiveDateTime>,
        end_date: Option<chrono::NaiveDateTime>,
        limit: i64,
        offset: i64,
    ) -> Result<(Vec<UnifiedRevenue>, i64, i64), crate::error::SocialError> {
        revenue::get_unified_revenue(
            &self.db,
            creator_address,
            platform_address,
            revenue_source,
            revenue_type,
            content_id,
            content_type,
            start_date,
            end_date,
            limit,
            offset,
        )
        .await
    }

    pub async fn get_creator_revenue_stats(
        &self,
        creator_address: &str,
    ) -> Result<Option<serde_json::Value>, crate::error::SocialError> {
        revenue::get_creator_revenue_stats(&self.db, creator_address).await
    }

    pub async fn get_platform_revenue_stats(
        &self,
        platform_address: &str,
    ) -> Result<serde_json::Value, crate::error::SocialError> {
        revenue::get_platform_revenue_stats(&self.db, platform_address).await
    }

    pub async fn get_current_treasury(
        &self,
    ) -> Result<Option<serde_json::Value>, crate::error::SocialError> {
        revenue::get_current_treasury(&self.db).await
    }

    pub async fn get_subscription_analytics(
        &self,
        service_id: Option<&str>,
        _profile_owner: Option<&str>,
        start_date: chrono::NaiveDateTime,
        end_date: chrono::NaiveDateTime,
    ) -> Result<serde_json::Value, crate::error::SocialError> {
        let mut conn = self.db.connect().await?;
        let start_dt =
            chrono::DateTime::<chrono::Utc>::from_naive_utc_and_offset(start_date, chrono::Utc);
        let end_dt =
            chrono::DateTime::<chrono::Utc>::from_naive_utc_and_offset(end_date, chrono::Utc);

        let total_subscriptions: i64 = {
            let mut q = profile_subscriptions::table.into_boxed();
            q = q.filter(profile_subscriptions::time.between(start_dt, end_dt));
            if let Some(sid) = service_id {
                q = q.filter(profile_subscriptions::service_id.eq(sid));
            }
            q.count().get_result(&mut conn).await?
        };
        let active_subscriptions: i64 = {
            let mut q = profile_subscriptions::table.into_boxed();
            q = q.filter(profile_subscriptions::time.between(start_dt, end_dt));
            if let Some(sid) = service_id {
                q = q.filter(profile_subscriptions::service_id.eq(sid));
            }
            q.filter(profile_subscriptions::cancelled_at.is_null())
                .count()
                .get_result(&mut conn)
                .await?
        };
        let cancelled_subscriptions: i64 = {
            let mut q = profile_subscriptions::table.into_boxed();
            q = q.filter(profile_subscriptions::time.between(start_dt, end_dt));
            if let Some(sid) = service_id {
                q = q.filter(profile_subscriptions::service_id.eq(sid));
            }
            q.filter(profile_subscriptions::cancelled_at.is_not_null())
                .count()
                .get_result(&mut conn)
                .await?
        };

        let churn_rate = if total_subscriptions > 0 {
            cancelled_subscriptions as f64 / total_subscriptions as f64
        } else {
            0.0
        };

        let mut rev_query = subscription_revenue::table.into_boxed();
        rev_query = rev_query.filter(subscription_revenue::time.between(start_dt, end_dt));
        if let Some(sid) = service_id {
            rev_query = rev_query.filter(subscription_revenue::service_id.eq(sid));
        }
        let total_revenue: Option<bigdecimal::BigDecimal> = rev_query
            .select(diesel::dsl::sum(subscription_revenue::amount))
            .get_result(&mut conn)
            .await?;
        let total_revenue: i64 = total_revenue
            .and_then(|bd| bigdecimal::ToPrimitive::to_i64(&bd))
            .unwrap_or(0);
        let monthly_recurring_revenue = if total_revenue > 0 {
            total_revenue / 30
        } else {
            0
        };

        let total_renewals: i64 = {
            let mut q = subscription_events::table.into_boxed();
            q = q.filter(subscription_events::time.between(start_dt, end_dt));
            q = q.filter(subscription_events::event_type.eq("ProfileSubscriptionRenewedEvent"));
            if let Some(sid) = service_id {
                q = q.filter(subscription_events::service_id.eq(sid));
            }
            q.count().get_result(&mut conn).await?
        };

        let auto_renewed_renewals: i64 = {
            use diesel::sql_query;
            use diesel::QueryableByName;
            #[derive(QueryableByName)]
            struct CountRow {
                #[diesel(sql_type = BigInt)]
                count: i64,
            }
            let sql = if service_id.is_some() {
                "SELECT COUNT(*) AS count FROM subscription_events \
                 WHERE time BETWEEN $1 AND $2 \
                 AND event_type = 'ProfileSubscriptionRenewedEvent' \
                 AND service_id = $3 \
                 AND COALESCE((event_data->>'auto_renewed')::boolean, false) = true"
            } else {
                "SELECT COUNT(*) AS count FROM subscription_events \
                 WHERE time BETWEEN $1 AND $2 \
                 AND event_type = 'ProfileSubscriptionRenewedEvent' \
                 AND COALESCE((event_data->>'auto_renewed')::boolean, false) = true"
            };
            let row: CountRow = if let Some(sid) = service_id {
                sql_query(sql)
                    .bind::<diesel::sql_types::Timestamptz, _>(start_dt)
                    .bind::<diesel::sql_types::Timestamptz, _>(end_dt)
                    .bind::<Text, _>(sid)
                    .get_result(&mut conn)
                    .await?
            } else {
                sql_query(sql)
                    .bind::<diesel::sql_types::Timestamptz, _>(start_dt)
                    .bind::<diesel::sql_types::Timestamptz, _>(end_dt)
                    .get_result(&mut conn)
                    .await?
            };
            row.count
        };
        let auto_renewal_rate = if total_renewals > 0 {
            auto_renewed_renewals as f64 / total_renewals as f64
        } else {
            0.0
        };

        let total_cancels: i64 = {
            let mut q = subscription_events::table.into_boxed();
            q = q.filter(subscription_events::time.between(start_dt, end_dt));
            q = q.filter(subscription_events::event_type.eq("ProfileSubscriptionCancelledEvent"));
            if let Some(sid) = service_id {
                q = q.filter(subscription_events::service_id.eq(sid));
            }
            q.count().get_result(&mut conn).await?
        };
        let refunded_cancels: i64 = {
            use diesel::sql_query;
            use diesel::QueryableByName;
            #[derive(QueryableByName)]
            struct CountRow {
                #[diesel(sql_type = BigInt)]
                count: i64,
            }
            let sql = if service_id.is_some() {
                "SELECT COUNT(*) AS count FROM subscription_events \
                 WHERE time BETWEEN $1 AND $2 \
                 AND event_type = 'ProfileSubscriptionCancelledEvent' \
                 AND service_id = $3 \
                 AND COALESCE((event_data->>'refunded_amount')::bigint, 0) > 0"
            } else {
                "SELECT COUNT(*) AS count FROM subscription_events \
                 WHERE time BETWEEN $1 AND $2 \
                 AND event_type = 'ProfileSubscriptionCancelledEvent' \
                 AND COALESCE((event_data->>'refunded_amount')::bigint, 0) > 0"
            };
            let row: CountRow = if let Some(sid) = service_id {
                sql_query(sql)
                    .bind::<diesel::sql_types::Timestamptz, _>(start_dt)
                    .bind::<diesel::sql_types::Timestamptz, _>(end_dt)
                    .bind::<Text, _>(sid)
                    .get_result(&mut conn)
                    .await?
            } else {
                sql_query(sql)
                    .bind::<diesel::sql_types::Timestamptz, _>(start_dt)
                    .bind::<diesel::sql_types::Timestamptz, _>(end_dt)
                    .get_result(&mut conn)
                    .await?
            };
            row.count
        };
        let refund_rate = if total_cancels > 0 {
            refunded_cancels as f64 / total_cancels as f64
        } else {
            0.0
        };

        let average_subscription_duration: f64 = {
            use diesel::sql_query;
            use diesel::QueryableByName;
            #[derive(QueryableByName)]
            struct AvgRow {
                #[diesel(sql_type = Nullable<BigInt>)]
                avg_ms: Option<i64>,
            }
            let sql = if service_id.is_some() {
                "SELECT AVG(expires_at - created_at) AS avg_ms FROM (
                    SELECT DISTINCT ON (subscription_id) subscription_id, created_at, expires_at
                    FROM profile_subscriptions
                    WHERE time BETWEEN $1 AND $2 AND service_id = $3
                    ORDER BY subscription_id, time DESC
                ) sub"
            } else {
                "SELECT AVG(expires_at - created_at) AS avg_ms FROM (
                    SELECT DISTINCT ON (subscription_id) subscription_id, created_at, expires_at
                    FROM profile_subscriptions
                    WHERE time BETWEEN $1 AND $2
                    ORDER BY subscription_id, time DESC
                ) sub"
            };
            let row: AvgRow = if let Some(sid) = service_id {
                sql_query(sql)
                    .bind::<diesel::sql_types::Timestamptz, _>(start_dt)
                    .bind::<diesel::sql_types::Timestamptz, _>(end_dt)
                    .bind::<Text, _>(sid)
                    .get_result(&mut conn)
                    .await?
            } else {
                sql_query(sql)
                    .bind::<diesel::sql_types::Timestamptz, _>(start_dt)
                    .bind::<diesel::sql_types::Timestamptz, _>(end_dt)
                    .get_result(&mut conn)
                    .await?
            };
            row.avg_ms
                .map(|ms| ms as f64 / (24.0 * 60.0 * 60.0 * 1000.0))
                .unwrap_or(0.0)
        };

        let service_id_str = service_id.unwrap_or("all").to_string();
        Ok(serde_json::json!({
            "service_id": service_id_str,
            "total_revenue": total_revenue,
            "active_subscriptions": active_subscriptions,
            "cancelled_subscriptions": cancelled_subscriptions,
            "monthly_recurring_revenue": monthly_recurring_revenue,
            "churn_rate": churn_rate,
            "average_subscription_duration": average_subscription_duration,
            "total_renewals": total_renewals,
            "auto_renewal_rate": auto_renewal_rate,
            "refund_rate": refund_rate,
            "growth_metrics": []
        }))
    }

    pub async fn get_service_performance(
        &self,
        profile_owner: Option<&str>,
    ) -> Result<Vec<serde_json::Value>, crate::error::SocialError> {
        let mut conn = self.db.connect().await?;
        let mut query = profile_subscription_services::table.into_boxed();
        if let Some(owner) = profile_owner {
            query = query.filter(profile_subscription_services::profile_owner.eq(owner));
        }
        let rows: Vec<(String, String, String, i64, bool, i64, i64)> = query
            .select((
                profile_subscription_services::service_id,
                profile_subscription_services::profile_owner,
                profile_subscription_services::profile_id,
                profile_subscription_services::plan_count,
                profile_subscription_services::active,
                profile_subscription_services::subscriber_count,
                profile_subscription_services::created_at,
            ))
            .load(&mut conn)
            .await?;
        let now_ms = chrono::Utc::now().timestamp_millis();
        let services: Vec<(String, String, String, i64, bool, i64, i64)> = rows
            .into_iter()
            .map(
                |(
                    service_id,
                    profile_owner,
                    profile_id,
                    plan_count,
                    active,
                    subscriber_count,
                    _created_at,
                )| {
                    (
                        service_id,
                        profile_owner,
                        profile_id,
                        plan_count,
                        active,
                        subscriber_count,
                        subscriber_count,
                    )
                },
            )
            .collect();
        let mut out = Vec::with_capacity(services.len());
        for (
            service_id,
            profile_owner,
            profile_id,
            plan_count,
            active,
            subscriber_count,
            _mrr_placeholder,
        ) in services
        {
            use diesel::sql_query;
            use diesel::QueryableByName;
            #[derive(QueryableByName)]
            struct ActiveRow {
                #[diesel(sql_type = BigInt)]
                count: i64,
            }
            #[derive(QueryableByName)]
            struct RevenueRow {
                #[diesel(sql_type = Nullable<BigInt>)]
                total: Option<i64>,
            }
            #[derive(QueryableByName)]
            struct MrrRow {
                #[diesel(sql_type = Nullable<BigInt>)]
                mrr: Option<i64>,
            }
            let active_subscribers: i64 = sql_query(
                "SELECT COUNT(*) AS count FROM (
                    SELECT DISTINCT ON (subscription_id) subscription_id, expires_at, cancelled_at
                    FROM profile_subscriptions
                    WHERE service_id = $1
                    ORDER BY subscription_id, time DESC
                ) sub WHERE sub.cancelled_at IS NULL AND sub.expires_at > $2",
            )
            .bind::<Text, _>(&service_id)
            .bind::<BigInt, _>(now_ms)
            .get_result::<ActiveRow>(&mut conn)
            .await
            .map(|r| r.count)
            .unwrap_or(0);
            let total_revenue: i64 = sql_query(
                "SELECT SUM(amount) AS total FROM subscription_revenue WHERE service_id = $1",
            )
            .bind::<Text, _>(&service_id)
            .get_result::<RevenueRow>(&mut conn)
            .await
            .ok()
            .and_then(|r| r.total)
            .unwrap_or(0);
            let mrr: i64 = sql_query(
                "SELECT COALESCE(SUM(sub.price), 0) AS mrr FROM (
                    SELECT DISTINCT ON (subscription_id) subscription_id, price, expires_at, cancelled_at
                    FROM profile_subscriptions
                    WHERE service_id = $1
                    ORDER BY subscription_id, time DESC
                ) sub WHERE sub.cancelled_at IS NULL AND sub.expires_at > $2",
            )
            .bind::<Text, _>(&service_id)
            .bind::<BigInt, _>(now_ms)
            .get_result::<MrrRow>(&mut conn)
            .await
            .ok()
            .and_then(|r| r.mrr)
            .unwrap_or(0);
            let churn_rate = if subscriber_count > 0 {
                (subscriber_count - active_subscribers).max(0) as f64 / subscriber_count as f64
            } else {
                0.0
            };
            out.push(serde_json::json!({
                "service_id": service_id,
                "profile_owner": profile_owner,
                "profile_id": profile_id,
                "plan_count": plan_count,
                "active": active,
                "total_subscribers": subscriber_count,
                "active_subscribers": active_subscribers,
                "total_revenue": total_revenue,
                "monthly_recurring_revenue": mrr,
                "churn_rate": churn_rate,
                "average_lifetime_value": if active_subscribers > 0 {
                    total_revenue as f64 / active_subscribers as f64
                } else {
                    0.0
                },
                "conversion_rate": serde_json::Value::Null
            }));
        }
        Ok(out)
    }

    pub async fn get_treasury_history(
        &self,
        limit: i64,
    ) -> Result<Vec<serde_json::Value>, crate::error::SocialError> {
        revenue::get_treasury_history(&self.db, limit).await
    }

    pub async fn get_upgrade_events(
        &self,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<UpgradeEventRow>, crate::error::SocialError> {
        upgrade::get_upgrade_events(&self.db, limit, offset).await
    }

    pub async fn get_object_migrated_events(
        &self,
        limit: i64,
        offset: i64,
        object_id_filter: Option<&str>,
    ) -> Result<Vec<ObjectMigratedEventRow>, crate::error::SocialError> {
        upgrade::get_object_migrated_events(&self.db, limit, offset, object_id_filter).await
    }

    pub async fn get_profile_subscription_service(
        &self,
        service_id: &str,
    ) -> Result<Option<ProfileSubscriptionServiceInfo>, crate::error::SocialError> {
        subscription::get_profile_subscription_service(&self.db, service_id).await
    }

    pub async fn get_profile_subscription_services_by_owner(
        &self,
        profile_owner: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<ProfileSubscriptionServiceInfo>, crate::error::SocialError> {
        subscription::get_profile_subscription_services_by_owner(
            &self.db,
            profile_owner,
            limit,
            offset,
        )
        .await
    }

    pub async fn get_active_subscriptions_by_subscriber(
        &self,
        subscriber: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<ProfileSubscriptionInfo>, crate::error::SocialError> {
        subscription::get_active_subscriptions_by_subscriber(&self.db, subscriber, limit, offset)
            .await
    }

    pub async fn get_subscription_by_id(
        &self,
        subscription_id: &str,
    ) -> Result<Option<ProfileSubscriptionInfo>, crate::error::SocialError> {
        subscription::get_subscription_by_id(&self.db, subscription_id).await
    }

    pub async fn get_subscription_revenue_by_service(
        &self,
        service_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<ProfileSubscriptionRevenueRow>, crate::error::SocialError> {
        subscription::get_subscription_revenue_by_service(&self.db, service_id, limit, offset).await
    }

    pub async fn check_subscription_access(
        &self,
        subscriber: &str,
        service_id: &str,
        min_tier_level: Option<i64>,
    ) -> Result<bool, crate::error::SocialError> {
        subscription::check_subscription_access(&self.db, subscriber, service_id, min_tier_level)
            .await
    }

    pub async fn get_system_stats(&self) -> Result<SystemStatsResponse, crate::error::SocialError> {
        system::get_system_stats(&self.db).await
    }

    pub async fn check_username_availability(
        &self,
        username: &str,
        exclude_address: Option<&str>,
    ) -> Result<myso_indexer_alt_social_reader::UsernameAvailabilityDetail, crate::error::SocialError>
    {
        system::check_username_availability(&self.db, username, exclude_address).await
    }

    pub async fn list_poc_username_beneficiaries(
        &self,
        status: Option<i16>,
        limit: i64,
        offset: i64,
    ) -> Result<
        Vec<myso_indexer_alt_social_schema::models::PocUsernameBeneficiaryRow>,
        crate::error::SocialError,
    > {
        poc_username_beneficiary::list_poc_username_beneficiaries(&self.db, status, limit, offset)
            .await
    }

    pub async fn get_poc_username_beneficiary_by_username(
        &self,
        username: &str,
    ) -> Result<
        Option<myso_indexer_alt_social_schema::models::PocUsernameBeneficiaryRow>,
        crate::error::SocialError,
    > {
        poc_username_beneficiary::get_poc_username_beneficiary_by_username(&self.db, username).await
    }

    pub async fn get_poc_username_beneficiary_by_id(
        &self,
        beneficiary_id: &str,
    ) -> Result<
        Option<myso_indexer_alt_social_schema::models::PocUsernameBeneficiaryRow>,
        crate::error::SocialError,
    > {
        poc_username_beneficiary::get_poc_username_beneficiary_by_id(&self.db, beneficiary_id).await
    }

    pub async fn get_profile_posts(
        &self,
        address: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<myso_indexer_alt_social_reader::PostRow>, crate::error::SocialError> {
        social_graph::get_profile_posts(&self.db, address, limit, offset).await
    }

    pub async fn get_profile_pnl(
        &self,
        address: &str,
        windows: &[myso_indexer_alt_social_reader::ProfilePnLWindow],
    ) -> Result<
        Vec<myso_indexer_alt_social_reader::ProfilePnLWindowResult>,
        crate::error::SocialError,
    > {
        let mut conn = self.db.connect().await?;
        myso_indexer_alt_social_reader::get_profile_pnl_for_windows(&mut conn, address, windows)
            .await
            .map_err(|e| crate::error::SocialError::internal(e.to_string()))
    }

    pub async fn get_sub_agent_pnl(
        &self,
        agent_object_id: &str,
        windows: &[myso_indexer_alt_social_reader::ProfilePnLWindow],
    ) -> Result<Option<myso_indexer_alt_social_reader::SubAgentPnl>, crate::error::SocialError>
    {
        let metrics = myso_indexer_alt_social_reader::standalone_reader_metrics();
        let mut conn = self.db.connect().await?;
        myso_indexer_alt_social_reader::agent_pnl::get_sub_agent_pnl(
            &mut conn,
            agent_object_id,
            windows,
            metrics,
        )
        .await
        .map_err(|e| crate::error::SocialError::internal(e.to_string()))
    }

    pub async fn list_sub_agent_pnl(
        &self,
        principal_owner: &str,
        active_only: bool,
        windows: &[myso_indexer_alt_social_reader::ProfilePnLWindow],
        limit: i64,
        offset: i64,
    ) -> Result<myso_indexer_alt_social_reader::SubAgentPnlSummary, crate::error::SocialError> {
        let metrics = myso_indexer_alt_social_reader::standalone_reader_metrics();
        let mut conn = self.db.connect().await?;
        myso_indexer_alt_social_reader::agent_pnl::list_sub_agent_pnl(
            &mut conn,
            principal_owner,
            active_only,
            windows,
            limit,
            offset,
            metrics,
        )
        .await
        .map_err(|e| crate::error::SocialError::internal(e.to_string()))
    }

    pub async fn get_profile_events(
        &self,
        address: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<ProfileEventRow>, crate::error::SocialError> {
        social_graph::get_profile_events(&self.db, address, limit, offset).await
    }

    pub async fn get_profile_platform_memberships(
        &self,
        address: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<ProfilePlatformMembershipRow>, crate::error::SocialError> {
        social_graph::get_profile_platform_memberships(&self.db, address, limit, offset).await
    }

    pub async fn get_profile_platform_events(
        &self,
        address: &str,
        limit: i64,
        offset: i64,
    ) -> Result<(Vec<ProfilePlatformEventRow>, i64), crate::error::SocialError> {
        social_graph::get_profile_platform_events(&self.db, address, limit, offset).await
    }

    pub async fn get_blocking_history(
        &self,
        address: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<BlockedEventRow>, crate::error::SocialError> {
        social_graph::get_blocking_history(&self.db, address, limit, offset).await
    }

    pub async fn get_profile_badges(
        &self,
        address: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<ProfileBadgeRow>, crate::error::SocialError> {
        social_graph::get_profile_badges(&self.db, address, limit, offset).await
    }

    pub async fn get_following(
        &self,
        address: &str,
        query: &FollowsQuery,
    ) -> Result<(Vec<FollowDetail>, PaginationInfo), crate::error::SocialError> {
        social_graph::get_following(&self.db, address, query).await
    }

    pub async fn get_followers(
        &self,
        address: &str,
        query: &FollowsQuery,
    ) -> Result<(Vec<FollowDetail>, PaginationInfo), crate::error::SocialError> {
        social_graph::get_followers(&self.db, address, query).await
    }

    pub async fn get_follow_recommendations(
        &self,
        address: &str,
        query: &FollowsQuery,
    ) -> Result<(Vec<RecommendationDetail>, PaginationInfo), crate::error::SocialError> {
        social_graph::get_follow_recommendations(&self.db, address, query).await
    }

    pub async fn get_social_stats(
        &self,
        address: &str,
    ) -> Result<FollowStatsRow, crate::error::SocialError> {
        social_graph::get_social_stats(&self.db, address).await
    }

    pub async fn get_blocked_profiles(
        &self,
        address: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<BlockedProfileRow>, crate::error::SocialError> {
        social_graph::get_blocked_profiles(&self.db, address, limit, offset).await
    }

    pub async fn get_blocked_platforms(
        &self,
        address: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<BlockedPlatformRow>, crate::error::SocialError> {
        social_graph::get_blocked_platforms(&self.db, address, limit, offset).await
    }

    pub async fn check_following(
        &self,
        follower: &str,
        following: &str,
    ) -> Result<(bool, bool), crate::error::SocialError> {
        social_graph::check_following(&self.db, follower, following).await
    }

    pub async fn get_social_graph_chart_data(
        &self,
        query: &SocialGraphChartQuery,
    ) -> Result<SocialGraphChartData, crate::error::SocialError> {
        social_graph::get_social_graph_chart_data(&self.db, query).await
    }

    pub async fn check_profile_blocked(
        &self,
        blocker: &str,
        blocked: &str,
    ) -> Result<bool, crate::error::SocialError> {
        social_graph::check_profile_blocked(&self.db, blocker, blocked).await
    }

    pub async fn check_either_profile_blocked(
        &self,
        a: &str,
        b: &str,
    ) -> Result<bool, crate::error::SocialError> {
        social_graph::check_either_profile_blocked(&self.db, a, b).await
    }

    pub async fn check_platform_blocked(
        &self,
        profile_address: &str,
        platform_id: &str,
    ) -> Result<bool, crate::error::SocialError> {
        social_graph::check_platform_blocked(&self.db, profile_address, platform_id).await
    }

    pub async fn list_badges(
        &self,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<ProfileBadgeRow>, crate::error::SocialError> {
        social_graph::list_badges(&self.db, limit, offset).await
    }

    pub async fn get_badge_by_id(
        &self,
        badge_id: &str,
    ) -> Result<Option<ProfileBadgeRow>, crate::error::SocialError> {
        social_graph::get_badge_by_id(&self.db, badge_id).await
    }

    pub async fn list_platforms(
        &self,
        approved_only: bool,
        governance: Option<bool>,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<PlatformRow>, crate::error::SocialError> {
        platform::list_platforms(&self.db, approved_only, governance, limit, offset).await
    }

    pub async fn get_platform_by_id(
        &self,
        platform_id: &str,
    ) -> Result<Option<PlatformRow>, crate::error::SocialError> {
        platform::get_platform_by_id(&self.db, platform_id).await
    }

    pub async fn get_platform_moderators(
        &self,
        platform_id: &str,
        permission_filter: Option<&str>,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<PlatformModeratorRow>, crate::error::SocialError> {
        platform::get_platform_moderators(&self.db, platform_id, permission_filter, limit, offset)
            .await
    }

    pub async fn get_platform_user_access(
        &self,
        platform_id: &str,
        user_address: &str,
    ) -> Result<PlatformUserAccessRow, crate::error::SocialError> {
        platform::get_platform_user_access(&self.db, platform_id, user_address).await
    }

    pub async fn get_platform_approval(
        &self,
        platform_id: &str,
    ) -> Result<Option<PlatformApprovalRow>, crate::error::SocialError> {
        platform::get_platform_approval(&self.db, platform_id).await
    }

    pub async fn get_platform_blocked_profiles(
        &self,
        platform_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<PlatformBlockedProfileRow>, crate::error::SocialError> {
        platform::get_platform_blocked_profiles(&self.db, platform_id, limit, offset).await
    }

    pub async fn get_platform_members(
        &self,
        platform_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<PlatformMemberRow>, crate::error::SocialError> {
        platform::get_platform_members(&self.db, platform_id, limit, offset).await
    }

    pub async fn check_platform_membership(
        &self,
        platform_id: &str,
        profile_address: &str,
    ) -> Result<bool, crate::error::SocialError> {
        platform::check_platform_membership(&self.db, platform_id, profile_address).await
    }

    pub async fn get_platform_events(
        &self,
        platform_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<(Vec<PlatformEventRow>, i64), crate::error::SocialError> {
        platform::get_platform_events(&self.db, platform_id, limit, offset).await
    }

    pub async fn get_platform_treasury(
        &self,
        platform_id: &str,
    ) -> Result<PlatformTreasuryInfo, crate::error::SocialError> {
        platform::get_platform_treasury(&self.db, platform_id).await
    }

    pub async fn list_platform_treasury_withdrawals(
        &self,
        platform_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<PlatformTreasuryWithdrawalRow>, crate::error::SocialError> {
        platform::list_platform_treasury_withdrawals(&self.db, platform_id, limit, offset).await
    }

    pub async fn list_posts(
        &self,
        owner: Option<&str>,
        post_type: Option<&str>,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<PostBasicRow>, crate::error::SocialError> {
        post::list_posts(&self.db, owner, post_type, limit, offset).await
    }

    pub async fn get_memory_account_by_owner(
        &self,
        owner: &str,
    ) -> Result<Option<MemoryAccountRow>, crate::error::SocialError> {
        memory::get_memory_account_by_owner(&self.db, owner).await
    }

    pub async fn list_sub_agents(
        &self,
        principal_owner: &str,
        active_only: bool,
        limit: i64,
        offset: i64,
    ) -> Result<memory::SubAgentListResponse, crate::error::SocialError> {
        memory::list_sub_agents(&self.db, principal_owner, active_only, limit, offset).await
    }

    pub async fn get_sub_agent(
        &self,
        derived_address: &str,
    ) -> Result<Option<SubAgentRow>, crate::error::SocialError> {
        memory::get_sub_agent(&self.db, derived_address).await
    }

    pub async fn get_sub_agent_owner(
        &self,
        derived_address: &str,
    ) -> Result<Option<memory::SubAgentOwner>, crate::error::SocialError> {
        memory::get_sub_agent_owner(&self.db, derived_address).await
    }

    pub async fn get_sub_agent_by_object_id(
        &self,
        agent_object_id: &str,
    ) -> Result<Option<SubAgentRow>, crate::error::SocialError> {
        memory::get_sub_agent_by_object_id(&self.db, agent_object_id).await
    }

    pub async fn get_ai_credit_balance_by_owner(
        &self,
        owner: &str,
    ) -> Result<
        Option<myso_indexer_alt_social_schema::models::AiCreditBalanceRow>,
        crate::error::SocialError,
    > {
        ai_credit::get_ai_credit_balance_by_owner(&self.db, owner).await
    }

    pub async fn list_ai_credit_agent_budgets(
        &self,
        balance_id: &str,
    ) -> Result<
        Vec<myso_indexer_alt_social_schema::models::AiCreditAgentBudgetRow>,
        crate::error::SocialError,
    > {
        ai_credit::list_agent_budgets(&self.db, balance_id).await
    }

    pub async fn list_ai_credit_usage_lines(
        &self,
        balance_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<
        Vec<myso_indexer_alt_social_schema::models::AiCreditUsageLineRow>,
        crate::error::SocialError,
    > {
        ai_credit::list_usage_lines(&self.db, balance_id, limit, offset).await
    }

    pub async fn list_ai_spend_reservations(
        &self,
        balance_id: &str,
        status: Option<&str>,
        limit: i64,
        offset: i64,
    ) -> Result<
        Vec<myso_indexer_alt_social_schema::models::AiSpendReservationRow>,
        crate::error::SocialError,
    > {
        ai_credit::list_reservations(&self.db, balance_id, status, limit, offset).await
    }

    pub async fn list_live_ai_spend_reservations(
        &self,
        balance_id: &str,
    ) -> Result<
        Vec<myso_indexer_alt_social_schema::models::AiSpendReservationRow>,
        crate::error::SocialError,
    > {
        ai_credit::list_live_reservations(&self.db, balance_id).await
    }

    pub async fn get_ai_spend_reservation(
        &self,
        balance_id: &str,
        reservation_nonce: i64,
    ) -> Result<
        Option<myso_indexer_alt_social_schema::models::AiSpendReservationRow>,
        crate::error::SocialError,
    > {
        ai_credit::get_reservation(&self.db, balance_id, reservation_nonce).await
    }

    pub async fn get_ai_credit_config(
        &self,
    ) -> Result<
        Option<myso_indexer_alt_social_schema::models::AiCreditConfigRow>,
        crate::error::SocialError,
    > {
        ai_credit::get_ai_credit_config(&self.db).await
    }

    pub async fn ingest_ai_credit_usage_line(
        &self,
        req: ai_credit::IngestUsageLineRequest,
    ) -> Result<(), crate::error::SocialError> {
        ai_credit::ingest_usage_line(&self.write_db, req).await
    }

    // ==== Automation event outbox (task market events for the automation engine) ====

    pub async fn claim_automation_events(
        &self,
        limit: i64,
        lease_secs: i64,
        include_jury: bool,
    ) -> Result<Vec<automation_outbox::ClaimedEvent>, crate::error::SocialError> {
        automation_outbox::claim_batch(&self.write_db, limit, lease_secs, include_jury).await
    }

    pub async fn automation_enrichment(
        &self,
        payload: &serde_json::Value,
    ) -> Result<myso_indexer_alt_social_schema::models::Enrichment, crate::error::SocialError> {
        automation_outbox::enrichment_for(&self.db, payload).await
    }

    pub async fn mark_automation_event_sent(
        &self,
        id: i64,
    ) -> Result<(), crate::error::SocialError> {
        automation_outbox::mark_sent(&self.write_db, id).await
    }

    pub async fn mark_automation_event_failed(
        &self,
        id: i64,
        error: &str,
        retry_in_secs: i64,
    ) -> Result<(), crate::error::SocialError> {
        automation_outbox::mark_failed(&self.write_db, id, error, retry_in_secs).await
    }

    /// Queues the jury's scan-driven events (operator cranks, juror duty polls, fee claims, refund
    /// reminders).
    pub async fn enqueue_due_jury_events(
        &self,
        now_ms: i64,
        batch: i64,
        operator_id: Option<&str>,
    ) -> Result<usize, crate::error::SocialError> {
        jury_outbox::enqueue_jury_events(&self.write_db, now_ms, batch, operator_id).await
    }

    /// Everything anyone could crank right now.
    pub async fn list_jury_cranks(
        &self,
        now_ms: i64,
        limit: i64,
    ) -> Result<Vec<CrankInfo>, crate::error::SocialError> {
        Ok(jury_outbox::list_cranks(&self.db, now_ms, limit)
            .await?
            .into_iter()
            .map(CrankInfo::from)
            .collect())
    }

    pub async fn enqueue_due_automation_events(
        &self,
        now_ms: i64,
        batch: i64,
    ) -> Result<usize, crate::error::SocialError> {
        automation_outbox::enqueue_due_events(&self.write_db, now_ms, batch).await
    }

    // ==== Enterprise workforce foundation ====

    pub async fn list_org_memory_permissions(
        &self,
        organization_id: &str,
        member: Option<&str>,
        active_only: bool,
        limit: i64,
        offset: i64,
    ) -> Result<
        Vec<myso_indexer_alt_social_schema::models::OrgMemoryPermissionRow>,
        crate::error::SocialError,
    > {
        enterprise::list_org_memory_permissions(
            &self.db,
            organization_id,
            member,
            active_only,
            limit,
            offset,
        )
        .await
    }

    pub async fn list_org_roles(
        &self,
        organization_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<myso_indexer_alt_social_schema::models::OrgRoleRow>, crate::error::SocialError>
    {
        enterprise::list_org_roles(&self.db, organization_id, limit, offset).await
    }

    pub async fn list_org_role_assignments(
        &self,
        organization_id: &str,
        member: Option<&str>,
        active_only: bool,
        limit: i64,
        offset: i64,
    ) -> Result<
        Vec<myso_indexer_alt_social_schema::models::OrgRoleAssignmentRow>,
        crate::error::SocialError,
    > {
        enterprise::list_org_role_assignments(
            &self.db,
            organization_id,
            member,
            active_only,
            limit,
            offset,
        )
        .await
    }

    pub async fn list_org_invitations(
        &self,
        organization_id: &str,
        invitee: Option<&str>,
        status: Option<&str>,
        limit: i64,
        offset: i64,
    ) -> Result<
        Vec<myso_indexer_alt_social_schema::models::OrgInvitationRow>,
        crate::error::SocialError,
    > {
        enterprise::list_org_invitations(&self.db, organization_id, invitee, status, limit, offset)
            .await
    }

    pub async fn list_org_invitations_for_invitee(
        &self,
        invitee: &str,
        limit: i64,
        offset: i64,
    ) -> Result<
        Vec<myso_indexer_alt_social_schema::models::OrgInvitationRow>,
        crate::error::SocialError,
    > {
        enterprise::list_org_invitations_for_invitee(&self.db, invitee, limit, offset).await
    }

    pub async fn list_spend_approvals_by_owner(
        &self,
        owner: &str,
        status: Option<&str>,
        agent_object_id: Option<&str>,
        limit: i64,
        offset: i64,
    ) -> Result<
        Vec<myso_indexer_alt_social_schema::models::AiCreditSpendApprovalRow>,
        crate::error::SocialError,
    > {
        enterprise::list_spend_approvals_by_owner(
            &self.db,
            owner,
            status,
            agent_object_id,
            limit,
            offset,
        )
        .await
    }

    pub async fn list_spend_approvals_by_org(
        &self,
        organization_id: &str,
        status: Option<&str>,
        agent_object_id: Option<&str>,
        limit: i64,
        offset: i64,
    ) -> Result<
        Vec<myso_indexer_alt_social_schema::models::AiCreditSpendApprovalRow>,
        crate::error::SocialError,
    > {
        myso_indexer_alt_social_reader::list_spend_approvals_by_org_for_db(
            &self.db,
            organization_id,
            status,
            agent_object_id,
            limit,
            offset,
        )
        .await
        .map_err(Into::into)
    }

    pub async fn list_agent_spend_breakdown(
        &self,
        organization_id: &str,
        window: myso_indexer_alt_social_reader::OrganizationStatsWindow,
        limit: i64,
        offset: i64,
    ) -> Result<
        Vec<myso_indexer_alt_social_reader::AgentSpendBreakdownEntry>,
        crate::error::SocialError,
    > {
        myso_indexer_alt_social_reader::list_agent_spend_breakdown_for_db(
            &self.db,
            organization_id,
            window,
            limit,
            offset,
        )
        .await
        .map_err(Into::into)
    }

    pub async fn ingest_requested_approval(
        &self,
        req: enterprise::IngestApprovalRequest,
    ) -> Result<(), crate::error::SocialError> {
        enterprise::ingest_requested_approval(&self.write_db, req).await
    }

    pub async fn list_audit_logs_for_org(
        &self,
        organization_id: &str,
        filter: &enterprise::AuditLogFilter,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<myso_indexer_alt_social_schema::models::AuditLogRow>, crate::error::SocialError>
    {
        enterprise::list_audit_logs_for_org(&self.db, organization_id, filter, limit, offset).await
    }

    pub async fn list_audit_logs_for_actor(
        &self,
        actor: &str,
        filter: &enterprise::AuditLogFilter,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<myso_indexer_alt_social_schema::models::AuditLogRow>, crate::error::SocialError>
    {
        enterprise::list_audit_logs_for_actor(&self.db, actor, filter, limit, offset).await
    }

    pub async fn ingest_audit_logs(
        &self,
        req: enterprise::IngestAuditLogsRequest,
    ) -> Result<usize, crate::error::SocialError> {
        enterprise::ingest_audit_logs(&self.write_db, req).await
    }

    pub async fn ingest_memory_usage_stats(
        &self,
        req: enterprise::IngestMemoryUsageStatsRequest,
    ) -> Result<usize, crate::error::SocialError> {
        enterprise::ingest_memory_usage_stats(&self.write_db, req).await
    }

    pub async fn list_memory_usage_for_account(
        &self,
        account_id: &str,
    ) -> Result<
        Vec<myso_indexer_alt_social_schema::models::MemoryUsageStatsRow>,
        crate::error::SocialError,
    > {
        enterprise::list_memory_usage_for_account(&self.db, account_id).await
    }

    pub async fn list_sub_agent_children(
        &self,
        parent_object_id: &str,
        active_only: bool,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<SubAgentRow>, crate::error::SocialError> {
        memory::list_sub_agent_children(&self.db, parent_object_id, active_only, limit, offset)
            .await
    }

    pub async fn get_agentic_organization(
        &self,
        organization_id: &str,
    ) -> Result<
        Option<myso_indexer_alt_social_schema::models::AgenticOrganizationRow>,
        crate::error::SocialError,
    > {
        organization::get_agentic_organization(&self.db, organization_id).await
    }

    pub async fn list_agentic_organizations_by_owner(
        &self,
        principal_owner: &str,
        org_type: Option<i16>,
        active_only: bool,
        limit: i64,
        offset: i64,
    ) -> Result<organization::AgenticOrganizationListResponse, crate::error::SocialError> {
        organization::list_agentic_organizations_by_owner(
            &self.db,
            principal_owner,
            org_type,
            active_only,
            limit,
            offset,
        )
        .await
    }

    pub async fn get_organization_statistics(
        &self,
        organization_id: &str,
        window: myso_indexer_alt_social_reader::OrganizationStatsWindow,
    ) -> Result<
        Option<myso_indexer_alt_social_reader::OrganizationStatistics>,
        crate::error::SocialError,
    > {
        organization::get_organization_statistics(&self.db, organization_id, window).await
    }

    pub async fn get_organization_leaderboard(
        &self,
        sort: myso_indexer_alt_social_reader::OrganizationLeaderboardSort,
        org_type: i16,
        window: myso_indexer_alt_social_reader::OrganizationStatsWindow,
        limit: i64,
        offset: i64,
    ) -> Result<
        myso_indexer_alt_social_reader::OrganizationLeaderboardResult,
        crate::error::SocialError,
    > {
        organization::get_organization_leaderboard(&self.db, sort, org_type, window, limit, offset)
            .await
    }

    pub fn organization_categories(
        &self,
    ) -> Vec<myso_indexer_alt_social_reader::OrganizationCategoryInfo> {
        organization::list_organization_categories()
    }

    pub async fn get_post_config(
        &self,
    ) -> Result<Option<PostConfigRow>, crate::error::SocialError> {
        post::get_post_config(&self.db).await
    }

    pub async fn get_trending_posts(
        &self,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<PostBasicRow>, crate::error::SocialError> {
        post::get_trending_posts(&self.db, limit, offset).await
    }

    pub async fn get_post_by_id(
        &self,
        post_id: &str,
    ) -> Result<Option<PostBasicRow>, crate::error::SocialError> {
        post::get_post_by_id(&self.db, post_id).await
    }

    pub async fn get_post_comments(
        &self,
        post_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<CommentRow>, crate::error::SocialError> {
        post::get_post_comments(&self.db, post_id, limit, offset).await
    }

    pub async fn get_post_reactions(
        &self,
        post_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<ReactionRow>, crate::error::SocialError> {
        post::get_post_reactions(&self.db, post_id, limit, offset).await
    }

    pub async fn get_post_reposts(
        &self,
        post_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<RepostRow>, crate::error::SocialError> {
        post::get_post_reposts(&self.db, post_id, limit, offset).await
    }

    /// Campaigns matching `query`, each with aggregated views, spend, and remaining budget.
    pub async fn list_campaigns(
        &self,
        query: &PromotionListQuery,
    ) -> Result<Vec<PromotedPostSummaryRow>, crate::error::SocialError> {
        promotion::list_campaigns(&self.db, query).await
    }

    /// Advertiser-level rollup over the campaign set matching `query`.
    ///
    /// Its `campaign_count` is the pagination total for [`Self::list_campaigns`], since
    /// both apply the same filters.
    pub async fn get_promotion_rollup(
        &self,
        query: &PromotionListQuery,
    ) -> Result<PromotionRollupRow, crate::error::SocialError> {
        promotion::get_promotion_rollup(&self.db, query).await
    }

    /// Full campaign detail including the budget reconciliation check.
    pub async fn get_promotion_detail(
        &self,
        promotion_id: &str,
    ) -> Result<Option<PromotionDetailRow>, crate::error::SocialError> {
        promotion::get_promotion_detail(&self.db, promotion_id).await
    }

    /// Budget ledger for a campaign plus its reconciliation check.
    pub async fn get_promotion_budget_history(
        &self,
        promotion_id: &str,
        query: &PromotionAnalyticsQuery,
    ) -> Result<PromotionBudgetHistoryResponse, crate::error::SocialError> {
        promotion::get_promotion_budget_history(&self.db, promotion_id, query).await
    }

    /// Activation and deactivation history for a campaign.
    pub async fn get_promotion_status_history(
        &self,
        promotion_id: &str,
        query: &PromotionAnalyticsQuery,
    ) -> Result<PromotionStatusHistoryResponse, crate::error::SocialError> {
        promotion::get_promotion_status_history(&self.db, promotion_id, query).await
    }

    /// Confirmed views for a campaign split by platform.
    pub async fn get_promotion_platform_breakdown(
        &self,
        promotion_id: &str,
        query: &PromotionAnalyticsQuery,
    ) -> Result<PromotionPlatformBreakdownResponse, crate::error::SocialError> {
        promotion::get_promotion_platform_breakdown(&self.db, promotion_id, query).await
    }

    pub async fn get_promotion_by_post_id(
        &self,
        post_id: &str,
    ) -> Result<Option<PromotedPostSummaryRow>, crate::error::SocialError> {
        promotion::get_promotion_by_post_id(&self.db, post_id).await
    }

    pub async fn get_promotion_views(
        &self,
        promotion_id: &str,
        query: &PromotionAnalyticsQuery,
    ) -> Result<Vec<PromotionViewRow>, crate::error::SocialError> {
        promotion::get_promotion_views(&self.db, promotion_id, query).await
    }

    pub async fn get_promotion_stats(
        &self,
        promotion_id: &str,
    ) -> Result<Option<PromotionStatsRow>, crate::error::SocialError> {
        promotion::get_promotion_stats(&self.db, promotion_id).await
    }

    pub async fn get_promotion_time_series(
        &self,
        promotion_id: &str,
        query: &PromotionAnalyticsQuery,
    ) -> Result<Vec<PromotionTimeSeriesRow>, crate::error::SocialError> {
        promotion::get_promotion_time_series(&self.db, promotion_id, query).await
    }

    pub async fn get_promotion_hourly(
        &self,
        promotion_id: &str,
        query: &PromotionAnalyticsQuery,
    ) -> Result<Vec<PromotionHourlyRow>, crate::error::SocialError> {
        promotion::get_promotion_hourly(&self.db, promotion_id, query).await
    }

    pub async fn get_top_performing_promotions(
        &self,
        limit: i64,
    ) -> Result<Vec<PromotedPostSummaryRow>, crate::error::SocialError> {
        promotion::get_top_performing_promotions(&self.db, limit).await
    }

    pub async fn get_spending_trends(
        &self,
        query: &PromotionAnalyticsQuery,
    ) -> Result<Vec<PromotionTimeSeriesRow>, crate::error::SocialError> {
        promotion::get_spending_trends(&self.db, query).await
    }

    pub async fn list_poc_badges(
        &self,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<PocBadgeRow>, crate::error::SocialError> {
        poc::list_poc_badges(&self.db, limit, offset).await
    }

    pub async fn get_poc_badge_by_id(
        &self,
        badge_id: &str,
    ) -> Result<Option<PocBadgeRow>, crate::error::SocialError> {
        poc::get_poc_badge_by_id(&self.db, badge_id).await
    }

    pub async fn list_poc_revenue_redirections(
        &self,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<PocRevenueRedirectionRow>, crate::error::SocialError> {
        poc::list_poc_revenue_redirections(&self.db, limit, offset).await
    }

    pub async fn list_poc_analysis_results(
        &self,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<PocAnalysisResultRow>, crate::error::SocialError> {
        poc::list_poc_analysis_results(&self.db, limit, offset).await
    }

    pub async fn list_poc_disputes(
        &self,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<PocDisputeRow>, crate::error::SocialError> {
        poc::list_poc_disputes(&self.db, limit, offset).await
    }

    pub async fn get_poc_dispute_by_id(
        &self,
        dispute_id: &str,
    ) -> Result<Option<PocDisputeRow>, crate::error::SocialError> {
        poc::get_poc_dispute_by_id(&self.db, dispute_id).await
    }

    pub async fn get_poc_dispute_votes(
        &self,
        dispute_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<PocDisputeVoteRow>, crate::error::SocialError> {
        poc::get_poc_dispute_votes(&self.db, dispute_id, limit, offset).await
    }

    pub async fn get_poc_analytics(&self) -> Result<serde_json::Value, crate::error::SocialError> {
        poc::get_poc_analytics(&self.db).await
    }

    pub async fn get_poc_configuration(
        &self,
    ) -> Result<Option<PocConfigRow>, crate::error::SocialError> {
        poc::get_poc_configuration(&self.db).await
    }

    pub async fn get_subscription_configuration(
        &self,
    ) -> Result<Option<SubscriptionConfigInfo>, crate::error::SocialError> {
        subscription::get_subscription_configuration(&self.db).await
    }

    pub async fn get_profile_configuration(
        &self,
    ) -> Result<Option<ProfileConfigInfo>, crate::error::SocialError> {
        profile::get_profile_configuration(&self.db).await
    }

    pub async fn get_memory_configuration(
        &self,
    ) -> Result<Option<MemoryConfigInfo>, crate::error::SocialError> {
        memory::get_memory_configuration(&self.db).await
    }

    pub async fn get_platform_configuration(
        &self,
    ) -> Result<Option<PlatformConfigInfo>, crate::error::SocialError> {
        platform::get_platform_configuration(&self.db).await
    }

    pub async fn get_messaging_configuration(
        &self,
    ) -> Result<Option<MessagingConfigInfo>, crate::error::SocialError> {
        messaging::get_messaging_configuration(&self.db).await
    }

    pub async fn get_paid_message_escrows(
        &self,
        address: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<PaidMessageEscrowInfo>, crate::error::SocialError> {
        messaging::get_paid_message_escrows(&self.db, address, limit, offset).await
    }

    pub async fn list_tasks(
        &self,
        filter: &agent_task::TaskFilter,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<AgentTaskInfo>, crate::error::SocialError> {
        agent_task::list_tasks(&self.db, filter, limit, offset).await
    }

    pub async fn get_task(
        &self,
        task_id: &str,
    ) -> Result<Option<TaskDetailInfo>, crate::error::SocialError> {
        agent_task::get_task(&self.db, task_id).await
    }

    pub async fn get_task_receipt(
        &self,
        task_id: &str,
    ) -> Result<Option<TaskReceiptInfo>, crate::error::SocialError> {
        agent_task::get_task_receipt(&self.db, task_id).await
    }

    pub async fn list_task_history(
        &self,
        task_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<TaskHistoryInfo>, crate::error::SocialError> {
        agent_task::list_task_history(&self.db, task_id, limit, offset).await
    }

    pub async fn list_agent_receipts(
        &self,
        agent_object_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<TaskReceiptInfo>, crate::error::SocialError> {
        agent_task::list_agent_receipts(&self.db, agent_object_id, limit, offset).await
    }

    pub async fn get_task_config(
        &self,
    ) -> Result<Option<TaskConfigInfo>, crate::error::SocialError> {
        agent_task::get_task_config(&self.db).await
    }

    pub async fn get_task_stats(
        &self,
        now_ms: i64,
    ) -> Result<TaskStatsInfo, crate::error::SocialError> {
        agent_task::get_task_stats(&self.db, now_ms).await
    }

    pub async fn list_top_agents(
        &self,
        sort: agent_task::TopAgentSort,
        min_reviews: i64,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<TopAgentInfo>, crate::error::SocialError> {
        agent_task::list_top_agents(&self.db, sort, min_reviews, limit, offset).await
    }

    pub async fn get_agent_reputation(
        &self,
        agent_object_id: &str,
    ) -> Result<Option<AgentReputationInfo>, crate::error::SocialError> {
        agent_task::get_agent_reputation(&self.db, agent_object_id).await
    }

    pub async fn get_principal_reputation(
        &self,
        principal: &str,
    ) -> Result<PrincipalReputationInfo, crate::error::SocialError> {
        agent_task::get_principal_reputation(&self.db, principal).await
    }

    pub async fn list_jury_cases(
        &self,
        filter: &jury::CaseFilter,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<JuryCaseInfo>, crate::error::SocialError> {
        jury::list_cases(&self.db, filter, limit, offset).await
    }

    pub async fn get_jury_case(
        &self,
        case_id: &str,
    ) -> Result<Option<JuryCaseDetailInfo>, crate::error::SocialError> {
        jury::get_case(&self.db, case_id).await
    }

    pub async fn jury_health(
        &self,
        min_roster: i64,
    ) -> Result<JuryHealthInfo, crate::error::SocialError> {
        jury_outbox::health(&self.db, chrono::Utc::now().timestamp_millis(), min_roster).await
    }

    pub async fn list_jury_rationales(
        &self,
        case_id: &str,
    ) -> Result<Vec<JuryRationaleInfo>, crate::error::SocialError> {
        jury::list_rationales(&self.db, case_id).await
    }

    pub async fn store_jury_rationale(
        &self,
        req: &StoreRationaleRequest,
    ) -> Result<RationaleOutcome, crate::error::SocialError> {
        jury::store_rationale(&self.write_db, req, chrono::Utc::now().timestamp_millis()).await
    }

    pub async fn get_task_dispute(
        &self,
        task_id: &str,
    ) -> Result<Option<TaskDisputeDetailInfo>, crate::error::SocialError> {
        jury::get_task_dispute(&self.db, task_id).await
    }

    pub async fn list_jury_roster(
        &self,
        owner: Option<&str>,
        statuses: &[i16],
        limit: i64,
        offset: i64,
    ) -> Result<Vec<JurorRosterInfo>, crate::error::SocialError> {
        jury::list_roster(&self.db, owner, statuses, limit, offset).await
    }

    pub async fn get_proposal_jury(
        &self,
        proposal_id: &str,
    ) -> Result<ProposalJuryInfo, crate::error::SocialError> {
        jury::get_proposal_jury(&self.db, proposal_id).await
    }

    pub async fn get_proposal_vote_refunds(
        &self,
        proposal_id: &str,
    ) -> Result<crate::reader::types::ProposalVoteRefundsInfo, crate::error::SocialError> {
        jury::get_proposal_vote_refunds(&self.db, proposal_id).await
    }

    pub async fn get_registry_jury_policy(
        &self,
        registry_id: &str,
    ) -> Result<Option<RegistryJuryPolicyView>, crate::error::SocialError> {
        jury::get_registry_jury_policy(&self.db, registry_id).await
    }

    pub async fn get_juror(
        &self,
        agent_id: &str,
    ) -> Result<Option<JurorRosterInfo>, crate::error::SocialError> {
        jury::get_juror(&self.db, agent_id).await
    }

    pub async fn list_juror_assignments(
        &self,
        agent_id: &str,
        statuses: &[i16],
        limit: i64,
        offset: i64,
    ) -> Result<Vec<JurorAssignmentInfo>, crate::error::SocialError> {
        jury::list_assignments(&self.db, agent_id, statuses, limit, offset).await
    }

    pub async fn get_message_digests(
        &self,
        address: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<MessageDigestInfo>, crate::error::SocialError> {
        messaging::get_message_digests(&self.db, address, limit, offset).await
    }

    pub async fn get_messaging_agent_groups(
        &self,
        organization_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<MessagingAgentGroupInfo>, crate::error::SocialError> {
        messaging::get_messaging_agent_groups(&self.db, organization_id, limit, offset).await
    }

    pub async fn get_agent_rooms(
        &self,
        principal: Option<&str>,
        organization_id: Option<&str>,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<AgentRoomInfo>, crate::error::SocialError> {
        messaging::get_agent_rooms(&self.db, principal, organization_id, limit, offset).await
    }

    pub async fn get_task_room(
        &self,
        task_id: &str,
    ) -> Result<Option<AgentRoomInfo>, crate::error::SocialError> {
        messaging::get_task_room(&self.db, task_id).await
    }

    pub async fn get_agent_room_by_group(
        &self,
        group_id: &str,
    ) -> Result<Option<AgentRoomInfo>, crate::error::SocialError> {
        messaging::get_agent_room_by_group(&self.db, group_id).await
    }

    pub async fn get_group_digests(
        &self,
        group_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<MessageDigestInfo>, crate::error::SocialError> {
        messaging::get_group_digests(&self.db, group_id, limit, offset).await
    }

    pub async fn get_messaging_revenue_summary(
        &self,
        address: &str,
    ) -> Result<MessagingRevenueSummaryInfo, crate::error::SocialError> {
        messaging::get_messaging_revenue_summary(&self.db, address).await
    }

    pub async fn get_poc_beneficiary_vault_by_vault_id(
        &self,
        vault_id: &str,
    ) -> Result<Option<PocBeneficiaryVaultRow>, crate::error::SocialError> {
        let mut conn = self.db.connect().await?;
        myso_indexer_alt_social_reader::get_poc_beneficiary_vault_by_vault_id_for_conn(
            &mut conn, vault_id,
        )
        .await
        .map_err(|e| crate::error::SocialError::internal(e.to_string()))
    }

    pub async fn get_poc_beneficiary_vault_by_beneficiary_address(
        &self,
        beneficiary_address: &str,
    ) -> Result<Option<PocBeneficiaryVaultRow>, crate::error::SocialError> {
        let mut conn = self.db.connect().await?;
        myso_indexer_alt_social_reader::get_poc_beneficiary_vault_by_beneficiary_address_for_conn(
            &mut conn,
            beneficiary_address,
        )
        .await
        .map_err(|e| crate::error::SocialError::internal(e.to_string()))
    }

    pub async fn list_poc_beneficiary_vault_coin_balances(
        &self,
        vault_id: &str,
    ) -> Result<Vec<PocVaultCoinBalanceRow>, crate::error::SocialError> {
        let mut conn = self.db.connect().await?;
        myso_indexer_alt_social_reader::list_poc_vault_coin_balances_for_vault_for_conn(
            &mut conn, vault_id,
        )
        .await
        .map_err(|e| crate::error::SocialError::internal(e.to_string()))
    }

    pub async fn list_poc_vault_deposits_for_vault(
        &self,
        vault_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<PocVaultDepositRow>, crate::error::SocialError> {
        let mut conn = self.db.connect().await?;
        myso_indexer_alt_social_reader::list_poc_vault_deposits_for_vault_for_conn(
            &mut conn, vault_id, limit, offset,
        )
        .await
        .map_err(|e| crate::error::SocialError::internal(e.to_string()))
    }

    pub async fn list_poc_vault_claims_for_vault(
        &self,
        vault_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<PocVaultClaimRow>, crate::error::SocialError> {
        let mut conn = self.db.connect().await?;
        myso_indexer_alt_social_reader::list_poc_vault_claims_for_vault_for_conn(
            &mut conn, vault_id, limit, offset,
        )
        .await
        .map_err(|e| crate::error::SocialError::internal(e.to_string()))
    }

    pub async fn get_post_poc_badges(
        &self,
        post_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<PocBadgeRow>, crate::error::SocialError> {
        let mut conn = self.db.connect().await?;
        let query = "
            SELECT badge_id, post_id, media_type, issued_by, issued_at,
                   COALESCE(revoked, false) AS revoked,
                   beneficiary_address, matched_anchor_id, media_index
            FROM (
                SELECT DISTINCT ON (badge_id) *
                FROM poc_badges
                WHERE post_id = $1
                ORDER BY badge_id, time DESC
            ) sub
            WHERE COALESCE(revoked, false) = false
            ORDER BY issued_at DESC
            LIMIT $2 OFFSET $3
        ";
        diesel::sql_query(query)
            .bind::<diesel::sql_types::Text, _>(post_id)
            .bind::<diesel::sql_types::BigInt, _>(limit)
            .bind::<diesel::sql_types::BigInt, _>(offset)
            .load::<PocBadgeRow>(&mut conn)
            .await
            .map_err(|e| crate::error::SocialError::internal(e.to_string()))
    }

    pub async fn get_post_revenue_redirections(
        &self,
        post_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<PocRevenueRedirectionRow>, crate::error::SocialError> {
        let mut conn = self.db.connect().await?;
        let query = "
            SELECT redirection_id, accused_post_id, original_post_id, redirect_percentage,
                   similarity_score, created_at, removed
            FROM (
                SELECT DISTINCT ON (redirection_id) *
                FROM poc_revenue_redirections
                WHERE accused_post_id = $1 OR original_post_id = $1
                ORDER BY redirection_id, time DESC
            ) sub
            WHERE COALESCE(removed, false) = false
            ORDER BY created_at DESC
            LIMIT $2 OFFSET $3
        ";
        diesel::sql_query(query)
            .bind::<diesel::sql_types::Text, _>(post_id)
            .bind::<diesel::sql_types::BigInt, _>(limit)
            .bind::<diesel::sql_types::BigInt, _>(offset)
            .load::<PocRevenueRedirectionRow>(&mut conn)
            .await
            .map_err(|e| crate::error::SocialError::internal(e.to_string()))
    }
    pub async fn list_subscriptions(
        &self,
        subscriber: Option<&str>,
        service_id: Option<&str>,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<ProfileSubscriptionInfo>, crate::error::SocialError> {
        let mut conn = self.db.connect().await?;
        let query = "
            SELECT sub.subscription_id, sub.service_id, sub.plan_id, sub.tier_level, sub.platform_id,
                   sub.price, sub.duration_ms, sub.subscriber, sub.created_at,
                   sub.expires_at, sub.auto_renew, sub.renewal_balance, sub.renewal_count,
                   sub.cancelled_at, s.profile_owner,
                   p.username, p.display_name
            FROM (
                SELECT DISTINCT ON (subscription_id) *
                FROM profile_subscriptions
                WHERE ($1::text IS NULL OR subscriber = $1)
                  AND ($2::text IS NULL OR service_id = $2)
                ORDER BY subscription_id, time DESC
            ) sub
            JOIN profile_subscription_services s ON s.service_id = sub.service_id
            LEFT JOIN profiles p ON p.owner_address = s.profile_owner
            ORDER BY sub.expires_at DESC
            LIMIT $3 OFFSET $4
        ";
        let results = diesel::sql_query(query)
            .bind::<Nullable<Text>, _>(subscriber)
            .bind::<Nullable<Text>, _>(service_id)
            .bind::<BigInt, _>(limit)
            .bind::<BigInt, _>(offset)
            .load::<ProfileSubscriptionInfo>(&mut conn)
            .await?;
        Ok(results)
    }

    pub async fn list_subscription_plans_by_service(
        &self,
        service_id: &str,
        active_only: bool,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<ProfileSubscriptionPlanInfo>, crate::error::SocialError> {
        subscription::get_profile_subscription_plans_by_service(
            &self.db,
            service_id,
            active_only,
            limit,
            offset,
        )
        .await
    }

    pub async fn list_subscription_services(
        &self,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<ProfileSubscriptionServiceInfo>, crate::error::SocialError> {
        subscription::list_subscription_services(&self.db, limit, offset).await
    }

    pub async fn list_subscription_revenue(
        &self,
        service_id: Option<&str>,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<ProfileSubscriptionRevenueRow>, crate::error::SocialError> {
        subscription::list_subscription_revenue(&self.db, service_id, limit, offset).await
    }

    pub async fn get_subscriber_summary(
        &self,
        address: &str,
    ) -> Result<SubscriberSummaryRow, crate::error::SocialError> {
        subscription::get_subscriber_summary(&self.db, address).await
    }

    pub async fn list_vesting_wallets(
        &self,
        active_only: bool,
        owner: Option<&str>,
        coin_type: Option<&str>,
        limit: i64,
        offset: i64,
        page: i64,
    ) -> Result<VestingWalletsResponse, crate::error::SocialError> {
        vesting::list_vesting_wallets(&self.db, active_only, owner, coin_type, limit, offset, page)
            .await
    }

    pub async fn get_vesting_wallet_by_id(
        &self,
        wallet_id: &str,
    ) -> Result<Option<VestingWalletWithStatus>, crate::error::SocialError> {
        vesting::get_vesting_wallet_by_id(&self.db, wallet_id).await
    }

    pub async fn get_vesting_wallet_events(
        &self,
        wallet_id: &str,
        limit: i64,
        offset: i64,
        page: i64,
    ) -> Result<VestingEventsResponse, crate::error::SocialError> {
        vesting::get_vesting_wallet_events(&self.db, wallet_id, limit, offset, page).await
    }

    pub async fn get_vesting_claimable(
        &self,
        wallet_id: &str,
    ) -> Result<Option<ClaimableResponse>, crate::error::SocialError> {
        vesting::get_vesting_claimable(&self.db, wallet_id).await
    }

    pub async fn get_user_vesting_wallets(
        &self,
        address: &str,
        coin_type: Option<&str>,
        limit: i64,
        offset: i64,
        page: i64,
    ) -> Result<VestingWalletsResponse, crate::error::SocialError> {
        vesting::get_user_vesting_wallets(&self.db, address, coin_type, limit, offset, page).await
    }

    pub async fn list_vesting_events(
        &self,
        limit: i64,
        offset: i64,
        page: i64,
        owner_address: Option<&str>,
    ) -> Result<VestingEventsResponse, crate::error::SocialError> {
        vesting::list_vesting_events(&self.db, limit, offset, page, owner_address).await
    }

    pub async fn get_vesting_analytics(
        &self,
        coin_type: Option<&str>,
    ) -> Result<VestingAnalyticsResponse, crate::error::SocialError> {
        vesting::get_vesting_analytics(&self.db, coin_type).await
    }

    pub async fn get_vesting_leaderboard(
        &self,
        coin_type: Option<&str>,
        limit: i64,
        offset: i64,
        page: i64,
    ) -> Result<VestingLeaderboardResponse, crate::error::SocialError> {
        vesting::get_vesting_leaderboard(&self.db, coin_type, limit, offset, page).await
    }

    pub async fn get_spt_pool_by_associated_id(
        &self,
        associated_id: &str,
    ) -> Result<Option<SptPoolRow>, crate::error::SocialError> {
        spt::get_spt_pool_by_associated_id(&self.db, associated_id).await
    }

    pub async fn get_spt_popular(
        &self,
        limit: i64,
    ) -> Result<Vec<SptPoolRow>, crate::error::SocialError> {
        spt::get_spt_popular(&self.db, limit).await
    }

    pub async fn get_spt_user_holdings(
        &self,
        address: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<SptUserHoldingItem>, crate::error::SocialError> {
        spt::get_spt_user_holdings(&self.db, address, limit, offset).await
    }

    pub async fn get_spt_user_holdings_with_reservations(
        &self,
        address: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<SptUserHoldingItem>, crate::error::SocialError> {
        spt::get_spt_user_holdings_with_reservations(&self.db, address, limit, offset).await
    }

    pub async fn get_spt_user_reservations(
        &self,
        address: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<SptUserHoldingItem>, crate::error::SocialError> {
        spt::get_spt_user_reservations(&self.db, address, limit, offset).await
    }

    pub async fn get_spt_user_position_history(
        &self,
        address: &str,
        start_ms: i64,
        step_ms: i64,
    ) -> Result<SptPositionHistory, crate::error::SocialError> {
        spt::get_spt_user_position_history(&self.db, address, start_ms, step_ms).await
    }

    pub async fn search(
        &self,
        q: &str,
        limit: i64,
    ) -> Result<serde_json::Value, crate::error::SocialError> {
        search::search(&self.db, q, limit, 0).await
    }

    pub async fn search_page(
        &self,
        q: &str,
        limit: i64,
        offset: i64,
    ) -> Result<serde_json::Value, crate::error::SocialError> {
        search::search(&self.db, q, limit, offset).await
    }

    pub async fn search_profiles(
        &self,
        q: &str,
        limit: i64,
    ) -> Result<Vec<Profile>, crate::error::SocialError> {
        search::search_profiles(&self.db, q, limit).await
    }

    pub async fn search_posts(
        &self,
        q: &str,
        limit: i64,
    ) -> Result<Vec<PostBasicRow>, crate::error::SocialError> {
        search::search_posts(&self.db, q, limit).await
    }
}
