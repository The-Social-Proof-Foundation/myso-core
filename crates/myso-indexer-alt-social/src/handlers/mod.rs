// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

//! Social events pipeline: processes myso-social events from checkpoints into social tables.
//!
//! Filters events by MYSO_SOCIAL_PACKAGE_ID, routes by module/event name, and inserts into
//! profiles, social_graph_relationships, social_graph_events, etc.

mod access;
mod agent_task_handler;
mod ai_credit;
mod ai_credit_handler;
mod blocking;
mod blocking_handler;
mod common;
mod events;
mod governance;
mod governance_handler;
mod insurance;
mod insurance_handler;
mod jury_handler;
mod media_asset;
mod media_asset_graph;
mod media_asset_rights;
mod memory;
mod memory_handler;
mod messaging;
mod messaging_handler;
mod mydata;
mod mydata_handler;
mod mydata_object;
mod organization_stats;
pub mod organization_stats_rollup;
mod platform;
mod platform_handler;
mod poc;
mod post;
mod post_enforcement;
mod post_mydata;
mod posts_handler;
mod profile;
mod profiles_handler;
mod social_graph;
mod social_graph_handler;
mod spot;
mod spot_handler;
mod spt;
mod spt_handler;
mod sub_agent_registry_handler;
mod subscription;
mod subscription_handler;
mod subscription_object;
mod upgrade;
mod upgrade_handler;

use myso_indexer_alt_framework::FieldCount;
use myso_indexer_alt_social_schema::models::{
    GovernanceRegistryPanelBoundaryUpdate, GovernanceRegistryUpdate, NewAgentMemoryVault,
    NewAgentRoom, NewAgentRoomTaskBind, NewAgenticOrganization, NewAiCreditAgentBudget,
    NewAiCreditBalance, NewAiCreditConfig, NewAiCreditEvent, NewAiCreditSpendApproval,
    NewAiSpendReservation, NewAnonymousVote, NewAuditLog, NewBlockedEvent, NewBlockedProfile,
    NewComment, NewCommunityVote, NewCompositionAnalysisRecord, NewDelegate, NewDelegateRating,
    NewDelegateVote, NewDeletionEvent, NewEcosystemTreasury, NewFingerprintObservation,
    NewGovernanceEvent, NewGovernanceRegistry, NewInsuranceCoverageRoute, NewInsuranceEventLog,
    NewInsuranceMarketExposure, NewInsurancePolicy, NewInsurancePolicyEvent, NewInsuranceRouteFill,
    NewInsuranceRouterConfig, NewInsuranceUserExposure, NewInsuranceVault,
    NewInsuranceVaultTransaction, NewLicenseInstance, NewLicenseTemplateVersion, NewMediaAsset,
    NewMediaAssetAncestrySnapshot, NewMediaAssetDerivativeEdge, NewMediaAssetGovernanceLink,
    NewMediaAssetLicenseOfferDisable, NewMediaAssetResolvedObligation, NewMediaAssetResolvedPolicy,
    NewMediaAssetRightsUpdate, NewMediaAssetUsage, NewMemoryAccount, NewMemoryConfig,
    NewMessageDigest, NewMessagingAgentGroup, NewMessagingConfig, NewModerationEvent,
    NewMyDataAccessLog, NewMyDataBroadPool, NewMyDataClaim, NewMyDataConfig, NewMyDataData,
    NewMyDataDistributionRound, NewMyDataListingSubPool, NewMyDataMerkleRoot, NewMyDataPurchase,
    NewMyDataRegistry, NewMyDataRevenue, NewMyDataSnapshotAnchor, NewMyDataSubPool,
    NewMyDataSubscription, NewNominatedDelegate, NewObjectMigratedEvent, NewOrgInvitation,
    NewOrgMemoryPermission, NewOrgRole, NewOrgRoleAssignment, NewOrgTreasuryAccess,
    NewOrgTreasuryBalance, NewOrgTreasuryEvent, NewOrganizationEvent, NewPaidMessageEscrow,
    NewPlatform, NewPlatformBlockedProfile, NewPlatformConfig, NewPlatformEvent,
    NewPlatformMembership, NewPlatformModerator, NewPlatformModeratorPermission,
    NewPlatformTreasuryWithdrawal, NewPocAnalysisResult, NewPocConfiguration,
    NewPocCreatorIdentityLink, NewPocDispute, NewPocDisputeVote, NewPocRevenueRedirection,
    NewPocUsernameBeneficiary, NewPocUsernameBeneficiaryEvent, NewPost, NewPostAccessPurchase,
    NewPostTransfer, NewPostUsageDecisionEvent, NewProfile, NewProfileBadge, NewProfileConfig,
    NewProfileEvent, NewProfileSubscription, NewProfileSubscriptionPlan,
    NewProfileSubscriptionService, NewProposal, NewReaction, NewReport, NewRepost,
    NewRevenueManifestRecord, NewRewardDistribution, NewSocialGraphEvent,
    NewSocialGraphRelationship, NewSocialProofTokensEvent, NewSpotBet, NewSpotBetWithdrawal,
    NewSpotClaim, NewSpotClaimVerdict, NewSpotConfig, NewSpotCreatorPayout, NewSpotEventLog,
    NewSpotMarket, NewSpotPayout, NewSpotPostLink, NewSpotRecord, NewSpotRefund, NewSpotResolution,
    NewSpotWithdrawalRequest,
    NewSptConfigEvent, NewSptHolding, NewSptPool, NewSptPriceHistory, NewSptReservation,
    NewSptReservationPool, NewSptSwap, NewSptTransaction, NewSptTransfer, NewSubAgentEvent,
    NewSubscriptionAccessLog, NewSubscriptionConfig, NewSubscriptionEvent, NewTip,
    NewUnifiedRevenue, NewUpgradeEvent, NewUsernameListing, NewUsernameOffer, NewUsernameRegistry,
    NewUsernameReservation, NewUsernameSaleFee, NewVestingEvent, NewVestingWallet,
    NewVoteDecryptionFailure, NewWalletBadgeSelection, ProposalUpdateSet,
};

pub use agent_task_handler::TaskMarketHandler;
pub use ai_credit_handler::AiCreditHandler;
pub use blocking_handler::BlockingHandler;
pub use governance_handler::GovernanceHandler;
pub use insurance_handler::InsuranceHandler;
pub use jury_handler::JuryHandler;
pub use memory_handler::MemoryHandler;
pub use messaging_handler::MessagingHandler;
pub use mydata_handler::MyDataHandler;
pub use platform_handler::PlatformHandler;
pub use posts_handler::PostsHandler;
pub use profiles_handler::ProfilesHandler;
pub use social_graph_handler::SocialGraphHandler;
pub use spot_handler::SpotHandler;
pub use spt_handler::SptHandler;
pub use sub_agent_registry_handler::SubAgentRegistryHandler;
pub use subscription_handler::SubscriptionHandler;
pub use upgrade_handler::UpgradeHandler;

#[derive(Debug, Clone)]
pub enum SocialEventRow {
    Profile(NewProfile),
    ProfileUpdate(ProfileUpdate),
    ProfileDeleted {
        profile_id: String,
        owner_address: String,
        username: String,
        deleted_at: i64,
    },
    /// Verified X handle for a wallet (from the soulbound Verified X ecosystem badge).
    WalletXUsernameUpdate {
        owner_address: String,
        x_username: Option<String>,
    },
    UsernameRegistryUpsert(NewUsernameRegistry),
    UsernameRegistryDelete {
        username: String,
    },
    UsernameRegistryReassign {
        username: String,
        new_profile_id: String,
        transaction_id: String,
    },
    UsernameReservation(NewUsernameReservation),
    UsernameReservationRelease {
        username: String,
        reason: i16,
        released_by: String,
        released_at: i64,
        release_transaction_id: String,
    },
    ProfileUsernameSet {
        profile_id: String,
        username: String,
        owner_address: Option<String>,
    },
    /// Owner rotation moved the profile to a new wallet.
    ProfileOwnerRotate {
        profile_id: String,
        previous_owner: String,
        new_owner: String,
        updated_at: chrono::NaiveDateTime,
    },
    EcosystemTreasury(NewEcosystemTreasury),
    ProfileConfig(NewProfileConfig),
    SocialGraphRelationship(NewSocialGraphRelationship),
    SocialGraphEvent(NewSocialGraphEvent),
    SocialGraphUnfollow {
        follower_address: String,
        following_address: String,
    },
    BlockedEvent(NewBlockedEvent),
    BlockedProfile(NewBlockedProfile),
    BlockedProfileDelete {
        blocker_address: String,
        blocked_address: String,
    },
    ProfileEvent(NewProfileEvent),
    UsernameListing(NewUsernameListing),
    UsernameListingStatusUpdate {
        username: String,
        status: String,
        cancelled_at: Option<i64>,
        transaction_id: String,
    },
    UsernameOffer(NewUsernameOffer),
    UsernameSaleFee(NewUsernameSaleFee),
    ProfileBadge(NewProfileBadge),
    /// Holder burned a soulbound ecosystem badge object.
    EcosystemBadgeBurn {
        badge_object_id: String,
        burned_at: i64,
        owner_address: String,
    },
    ProfileBadgeWalletRevoke {
        wallet_address: String,
        badge_id: String,
        revoked_at: i64,
        revoked_by: String,
    },
    PlatformBadgeExtend {
        wallet_address: String,
        badge_id: String,
        expires_at: Option<i64>,
    },
    WalletBadgeSelection(NewWalletBadgeSelection),
    WalletEcosystemBadgeSelection {
        wallet_address: String,
        ecosystem_badge_id: Option<String>,
        ecosystem_selected_at: i64,
    },
    GovernanceRegistry(NewGovernanceRegistry),
    GovernanceRegistryUpdate(GovernanceRegistryUpdate),
    GovernanceRegistryPanelBoundary(GovernanceRegistryPanelBoundaryUpdate),
    NominatedDelegate(NewNominatedDelegate),
    Delegate(NewDelegate),
    Proposal(NewProposal),
    ProposalUpdate {
        proposal_id: String,
        set: ProposalUpdateSet,
        governance_event: Option<(String, serde_json::Value, String)>,
        submitter_filter: Option<String>,
    },
    DelegateRating(NewDelegateRating),
    DelegateVote(NewDelegateVote),
    CommunityVote(NewCommunityVote),
    RewardDistribution(NewRewardDistribution),
    GovernanceEvent(NewGovernanceEvent),
    GovernanceEventFromProposal {
        proposal_id: String,
        event_type: String,
        event_data: serde_json::Value,
        event_id: String,
        anonymous_voting_related: Option<bool>,
    },
    AnonymousVote(NewAnonymousVote),
    VoteDecryptionFailure(NewVoteDecryptionFailure),
    Post(Box<NewPost>),
    Comment(NewComment),
    Reaction(NewReaction),
    RemoveReaction {
        object_id: String,
        user_address: String,
        reaction_text: String,
        is_post: bool,
    },
    Repost(NewRepost),
    PostAccessPurchase(NewPostAccessPurchase),
    RepostRemoved {
        repost_id: String,
        original_id: String,
        is_original_post: bool,
    },
    Tip(NewTip),
    ModerationEvent(NewModerationEvent),
    Report(NewReport),
    DeletionEvent(NewDeletionEvent),
    PostCommentCountIncrement {
        post_id: String,
        delta: i64,
    },
    PostCommentCountDecrementByComment {
        comment_id: String,
        owner: String,
    },
    ProfilePostCountIncrement {
        owner_address: String,
    },
    ProfilePostCountDecrement {
        owner_address: String,
    },
    PostRepostCountIncrement {
        original_id: String,
        is_original_post: bool,
    },
    PostTipsReceivedIncrement {
        object_id: String,
        /// Tip recipient; must match `posts.owner` or `comments.owner` for the row
        /// updated by on-chain `tips_received` (excludes PoC redirect to `original_creator`).
        recipient: String,
        amount: i64,
        is_post: bool,
    },
    PostModerationUpdate {
        object_id: String,
        removed: bool,
        moderated_by: String,
    },
    PostDeletedAtUpdate {
        object_id: String,
        owner: String,
        deleted_at: i64,
    },
    CommentDeletedAtUpdate {
        object_id: String,
        owner: String,
        deleted_at: i64,
    },
    PostContentUpdate {
        object_id: String,
        content: String,
        media_urls: Option<serde_json::Value>,
        mentions: Option<serde_json::Value>,
        metadata_json: Option<serde_json::Value>,
        is_post: bool,
        updated_at: i64,
    },
    PostOwnerUpdate {
        object_id: String,
        new_owner: String,
        is_post: bool,
    },
    PostTransfer(NewPostTransfer),
    PostConfig {
        updated_by: String,
        max_content_length: i64,
        max_media_urls: i64,
        max_mentions: i64,
        max_metadata_size: i64,
        max_description_length: i64,
        max_reaction_length: i64,
        commenter_tip_percentage: i64,
        repost_tip_percentage: i64,
        min_promotion_amount: i64,
        max_promotion_amount: i64,
        min_view_duration_ms: i64,
        platform_fee_bps: i64,
        ecosystem_fee_bps: i64,
        version: Option<i64>,
        updated_at: i64,
        transaction_id: String,
    },
    PromotedPost {
        post_id: String,
        owner: String,
        profile_id: String,
        payment_per_view: i64,
        total_budget: i64,
        created_at: i64,
        transaction_id: String,
    },
    PromotionView {
        post_id: String,
        promotion_id: String,
        viewer: String,
        payment_amount: i64,
        platform_fee: i64,
        ecosystem_fee: i64,
        recipient_amount: i64,
        view_duration: i64,
        platform_id: String,
        timestamp: i64,
        transaction_id: String,
    },
    PromotionStatusEvent {
        promotion_id: String,
        toggled_by: String,
        new_status: bool,
        timestamp: i64,
        transaction_id: String,
    },
    PromotionBudgetEvent {
        promotion_id: String,
        owner: String,
        withdrawn_amount: i64,
        timestamp: i64,
        transaction_id: String,
    },
    Platform(Box<NewPlatform>),
    PlatformConfig(NewPlatformConfig),
    PlatformUpdate {
        platform_id: String,
        name: String,
        tagline: String,
        description: Option<String>,
        logo: Option<String>,
        terms_of_service: Option<String>,
        privacy_policy: Option<String>,
        platform_names: Option<serde_json::Value>,
        links: Option<serde_json::Value>,
        cover_photo: Option<String>,
        media_previews: Option<serde_json::Value>,
        redirect_uri: Option<String>,
        status: i16,
        release_date: Option<String>,
        shutdown_date: Option<String>,
        updated_at: chrono::NaiveDateTime,
        primary_category: String,
        secondary_category: Option<String>,
    },
    PlatformApprovalChange {
        platform_id: String,
        is_approved: bool,
        approved_by: String,
        changed_at: chrono::NaiveDateTime,
    },
    PlatformDeveloperChange {
        platform_id: String,
        new_developer: String,
        changed_at: chrono::NaiveDateTime,
    },
    PlatformModerator(NewPlatformModerator),
    PlatformModeratorRemove {
        platform_id: String,
        moderator_address: String,
    },
    PlatformModeratorPermissionGrant(NewPlatformModeratorPermission),
    PlatformModeratorPermissionRevoke {
        platform_id: String,
        moderator_address: String,
        permission_type: String,
        revoked_at: chrono::NaiveDateTime,
    },
    PlatformModeratorPermissionRevokeAll {
        platform_id: String,
        moderator_address: String,
        revoked_at: chrono::NaiveDateTime,
    },
    PlatformBlockedProfile(NewPlatformBlockedProfile),
    PlatformBlockedProfileRemove {
        platform_id: String,
        wallet_address: String,
    },
    PlatformMembership(NewPlatformMembership),
    /// Soft leave: stamp `left_at` on the membership row (row is retained).
    PlatformMembershipLeave {
        platform_id: String,
        wallet_address: String,
        left_at: chrono::NaiveDateTime,
    },
    PlatformTreasuryWithdrawal(NewPlatformTreasuryWithdrawal),
    PlatformTreasuryBalanceUpsert {
        platform_id: String,
        coin_type: String,
        balance: i64,
        funded_at: i64,
        updated_at: chrono::NaiveDateTime,
    },
    PlatformTreasuryBalanceDecrement {
        platform_id: String,
        coin_type: String,
        amount: i64,
        withdrawn_at: i64,
        updated_at: chrono::NaiveDateTime,
    },
    PlatformEvent(NewPlatformEvent),
    PlatformDeleted {
        platform_id: String,
        deleted_at: chrono::NaiveDateTime,
    },
    PocAnalysisResult(NewPocAnalysisResult),
    PocRevenueRedirection(NewPocRevenueRedirection),
    PocDispute(NewPocDispute),
    PostPocDisputesSubmitted {
        post_id: String,
        poc_disputes_submitted: i16,
    },
    PocDisputeVote(NewPocDisputeVote),
    PocConfiguration(NewPocConfiguration),
    PostPocUpdate {
        post_id: String,
        poc_reasoning: Option<String>,
        poc_evidence_urls: Option<serde_json::Value>,
        poc_similarity_score: Option<i64>,
        poc_media_type: Option<i16>,
        poc_oracle_address: Option<String>,
        poc_analyzed_at: Option<i64>,
    },
    PostPocResultApplied {
        post_id: String,
        poc_outcome: i16,
        poc_redirection_kind: i16,
        similarity_detected: bool,
        timestamp_ms: i64,
    },
    MediaAsset(NewMediaAsset),
    FingerprintObservation(NewFingerprintObservation),
    MediaAssetUsage(NewMediaAssetUsage),
    CompositionAnalysisRecord(NewCompositionAnalysisRecord),
    RevenueManifestRecord(NewRevenueManifestRecord),
    MediaAssetDerivativeEdge(NewMediaAssetDerivativeEdge),
    MediaAssetAncestrySnapshot(NewMediaAssetAncestrySnapshot),
    LicenseTemplateVersion(NewLicenseTemplateVersion),
    LicenseInstance(NewLicenseInstance),
    MediaAssetResolvedPolicy(NewMediaAssetResolvedPolicy),
    MediaAssetResolvedObligation(NewMediaAssetResolvedObligation),
    PostUsageDecisionEvent(NewPostUsageDecisionEvent),
    PostEnforcementUpdate {
        post_id: String,
        embedded_bindings: Option<serde_json::Value>,
        usage_decisions: Option<serde_json::Value>,
        usage_denials: Option<serde_json::Value>,
    },
    PostEnforcementUpdateDenialLift {
        post_id: String,
        binding_id: i64,
    },
    MediaAssetGovernanceLink(NewMediaAssetGovernanceLink),
    MediaAssetGovernanceLinkStatusUpdate {
        media_asset_id: String,
        proposal_id: String,
        status: i16,
        transaction_id: String,
        time: chrono::DateTime<chrono::Utc>,
    },
    MediaAssetRightsUpdate(NewMediaAssetRightsUpdate),
    MediaAssetAuthorizationUpdate {
        media_asset_id: String,
        authorization_version: i64,
        future_usage_paused: Option<bool>,
        rights_version: Option<i64>,
    },
    PostCompositionUpdate {
        post_id: String,
        composition_status: i16,
        monetization_status: i16,
        analyzed_at: i64,
    },
    PostMediaAssetsReplace {
        post_id: String,
        media_asset_ids: Vec<String>,
    },
    MediaAssetEconomicsUpdate {
        media_asset_id: String,
        economics_version: i64,
        beneficiary_splits: serde_json::Value,
    },
    MediaAssetLicenseOfferDisable(NewMediaAssetLicenseOfferDisable),
    /// Pending-keyed lineage rows superseded by the finalized asset's own edges/ancestry.
    MediaAssetPendingGraphCleared {
        pending_id: String,
    },
    PocUsernameBeneficiaryTransfer {
        beneficiary_id: String,
        recipient: String,
        status: i16,
        evidence_hash: Option<String>,
        proposed_by: Option<String>,
        proposed_at_ms: Option<i64>,
        accepted_at_ms: Option<i64>,
        transaction_id: String,
    },
    PocBeneficiaryVaultDeposit {
        vault_id: String,
        vault_routing_key: String,
        coin_type: String,
        amount: i64,
        source_post_id: Option<String>,
        timestamp_ms: i64,
        transaction_id: String,
    },
    PocBeneficiaryVaultClaimed {
        vault_id: String,
        vault_routing_key: String,
        coin_type: String,
        referrer_address: Option<String>,
        treasury_amount: i64,
        referrer_amount: i64,
        beneficiary_amount: i64,
        join_referral_applied: bool,
        claim_kind: Option<String>,
        timestamp_ms: i64,
        transaction_id: String,
    },
    PocUsernameBeneficiary(NewPocUsernameBeneficiary),
    PocUsernameBeneficiaryClaimed {
        beneficiary_id: String,
        username: String,
        /// Set when the claim created the creator's profile.
        profile_id: Option<String>,
        /// The PoC oracle that sent the claim.
        claimed_by: String,
        /// Creator recipient wallet (vault access keys off this).
        linked_wallet: String,
        /// Wallet the username is reserved for when it already had a profile.
        reserved_for: Option<String>,
        oracle_evidence_hash: String,
        claimed_at_ms: i64,
        transaction_id: String,
    },
    PocReservedUsernameAdopted {
        beneficiary_id: String,
        profile_id: String,
        transaction_id: String,
    },
    PocReservedUsernameReleased {
        beneficiary_id: String,
        transaction_id: String,
    },
    PocUsernameBeneficiaryEnded {
        beneficiary_id: String,
        username: String,
        ended_by: String,
        end_reason_code: i16,
        swept_mys_amount: i64,
        ended_at_ms: i64,
        transaction_id: String,
    },
    PocUsernameBeneficiaryJoinReferralPaid {
        vault_id: String,
        join_referrer: Option<String>,
        join_referral_paid_at_ms: i64,
        transaction_id: String,
    },
    PocCreatorIdentityLink(NewPocCreatorIdentityLink),
    PocUsernameBeneficiaryEvent(NewPocUsernameBeneficiaryEvent),
    PostRevenueRedirectUpdate {
        post_id: String,
        revenue_redirect_to: String,
        revenue_redirect_percentage: i64,
        poc_redirection_kind: i16,
    },
    PocDisputeResolved {
        dispute_id: String,
        post_id: String,
        resolution: i16,
        winning_side: i16,
        total_winning_stake: i64,
        total_losing_stake: i64,
        resolved_at: i64,
        badge_revoked: bool,
        redirection_removed: bool,
        quorum_met: bool,
    },
    PocVoteRewardClaimed {
        dispute_id: String,
        voter: String,
        reward_amount: i64,
    },
    MyDataData(NewMyDataData),
    MyDataPurchase(NewMyDataPurchase),
    MyDataSubscription(NewMyDataSubscription),
    MyDataRevenue(NewMyDataRevenue),
    MyDataAccessLog(NewMyDataAccessLog),
    MyDataRegistry(NewMyDataRegistry),
    MyDataRegistryUpdate {
        mydata_id: String,
        owner: String,
        unregistered_at: i64,
        transaction_id: String,
    },
    MyDataConfig(NewMyDataConfig),
    MyDataContentUpdate {
        mydata_id: String,
        last_updated: i64,
        transaction_id: String,
    },
    MyDataAccessRevoke {
        mydata_id: String,
        user: String,
        access_type: String,
        revoked_at: i64,
        revoked_by: String,
        transaction_id: String,
    },
    MyDataBroadPool(NewMyDataBroadPool),
    MyDataSubPool(NewMyDataSubPool),
    MyDataListingSubPoolsReplace {
        listing_id: String,
        rows: Vec<NewMyDataListingSubPool>,
    },
    MyDataSnapshotAnchor(NewMyDataSnapshotAnchor),
    MyDataDistributionRound(NewMyDataDistributionRound),
    MyDataMerkleRoot(NewMyDataMerkleRoot),
    MyDataClaim(NewMyDataClaim),
    MyDataEscrowCreated {
        snapshot_id: String,
        amount: i64,
        updated_at_ms: i64,
        transaction_id: String,
    },
    MyDataEscrowFunded {
        snapshot_id: String,
        amount: i64,
        total_funded: i64,
        updated_at_ms: i64,
        transaction_id: String,
    },
    MyDataEscrowPublished {
        snapshot_id: String,
        claim_deadline_ms: i64,
        updated_at_ms: i64,
        transaction_id: String,
    },
    MyDataEscrowClaimed {
        snapshot_id: String,
        amount: i64,
        updated_at_ms: i64,
        transaction_id: String,
    },
    MyDataEscrowReclaimed {
        snapshot_id: String,
        amount: i64,
        reclaimed_at_ms: i64,
        transaction_id: String,
    },
    InsuranceConfig(insurance::InsuranceConfigSnapshot),
    InsuranceRouterConfig(NewInsuranceRouterConfig),
    InsuranceVault(NewInsuranceVault),
    InsuranceVaultTransaction(NewInsuranceVaultTransaction),
    InsuranceVaultBalanceUpdate {
        vault_id: String,
        new_balance: i64,
    },
    InsurancePolicy(NewInsurancePolicy),
    InsurancePolicyEvent(NewInsurancePolicyEvent),
    InsuranceMarketExposure(NewInsuranceMarketExposure),
    InsuranceUserExposure(NewInsuranceUserExposure),
    InsuranceEventLog(NewInsuranceEventLog),
    InsuranceCoverageRoute(NewInsuranceCoverageRoute),
    InsuranceRouteFill(NewInsuranceRouteFill),
    InsuranceVaultOperationalUpdate {
        vault_id: String,
        max_exposure_per_option: i64,
        enabled: bool,
        paused: bool,
        max_exposure_per_market: i64,
        max_exposure_per_user: i64,
        base_rate_bps_per_day: i64,
        utilization_multiplier_bps: i64,
    },
    InsurancePolicyStatusUpdate {
        policy_id: String,
        status: i16,
    },
    /// `Some` while a cancel is held; `None` when it was reversed and the policy is active again.
    InsurancePolicyCancelUpdate {
        policy_id: String,
        payable_at_ms: Option<i64>,
    },
    InsurancePolicyEventFromPolicy {
        policy_id: String,
        event_type: String,
        refunded_amount: Option<i64>,
        fee_paid: Option<i64>,
        payout: Option<i64>,
        reserve_released: Option<i64>,
        timestamp_ms: i64,
        transaction_id: String,
    },
    NominatedDelegateStatusUpdate {
        address: String,
        registry_type: i16,
        status: i16,
        governance_registry_id: String,
        cycle_id: i64,
    },
    DelegateVoteCountsUpdate {
        target_address: String,
        registry_type: i16,
        is_active_delegate: bool,
        upvotes: i64,
        downvotes: i64,
        governance_registry_id: String,
        cycle_id: i64,
    },
    NomineeRejectionVote(myso_indexer_alt_social_schema::models::NewNomineeRejectionVote),
    NomineeVoided {
        address: String,
        registry_type: i16,
        cycle_id: i64,
        governance_registry_id: String,
        status: i16,
    },
    ProposalDelegateVoteIncrement {
        proposal_id: String,
        approve: bool,
    },
    DelegateProposalsReviewedIncrement {
        proposal_id: String,
        delegate_address: String,
    },
    ProposalCommunityVoteUpdate {
        proposal_id: String,
        votes_for_delta: i64,
        votes_against_delta: i64,
        reward_pool_delta: i64,
    },
    ProposalOutcomeApplyDelegateSidedUpdates {
        proposal_id: String,
        approvers_win: bool,
    },
    DelegateProposalsSubmittedIncrement {
        proposal_id: String,
        submitter: String,
    },
    ProposalAnonymousVotersIncrement {
        proposal_id: String,
    },
    SpotBet(NewSpotBet),
    SpotResolution(NewSpotResolution),
    SpotPayout(NewSpotPayout),
    SpotRefund(NewSpotRefund),
    SpotEventLog(NewSpotEventLog),
    SpotConfig(NewSpotConfig),
    SpotBetWithdrawal(NewSpotBetWithdrawal),
    SpotWithdrawalRequest(NewSpotWithdrawalRequest),
    SpotWithdrawalRequestStatusUpdate {
        market_object_id: String,
        withdrawal_id: i64,
        status: String,
        updated_at_ms: i64,
    },
    SpotRecordUpsert(NewSpotRecord),
    SpotRecordUpdate {
        post_id: String,
        status: i16,
        outcome: Option<i16>,
        last_resolution_at_ms: i64,
        claim_object_id: Option<String>,
        market_object_id: Option<String>,
        creator_fee_total: Option<i64>,
    },
    SpotRecordGovernanceUpdate {
        spot_record_id: String,
        post_id: String,
        active_proposal_id: Option<String>,
        oracle_proposed_outcome: Option<i16>,
        proposed_outcome: Option<i16>,
        dao_escalated_at_ms: Option<i64>,
        status: Option<i16>,
    },
    SpotClaimUpsert(NewSpotClaim),
    SpotMarketUpsert(NewSpotMarket),
    SpotPostLinkUpsert(NewSpotPostLink),
    /// Atomic batch-finalize projection: rewrites the `posts` analysis denorm and upserts the
    /// `spot_post_analyses` sidecar.
    SpotFinalize(Box<SpotFinalizeProjection>),
    SpotClaimVerdictUpsert(NewSpotClaimVerdict),
    SpotCreatorPayoutUpsert(NewSpotCreatorPayout),
    SpotCreatorPayoutStatusUpdate {
        market_object_id: String,
        payout_id: i64,
        status: String,
        claimed_at_ms: Option<i64>,
        reclaimed_at_ms: Option<i64>,
        ecosystem_amount: Option<i64>,
        platform_amount: Option<i64>,
    },
    SpotCreatorEarningsDailyUpsert {
        creator_address: String,
        day: chrono::NaiveDate,
        amount: i64,
    },
    /// `oracle_close_market_early` moved the market's cutoff back.
    SpotMarketClosedEarly {
        market_object_id: String,
        resolution_at_ms: i64,
    },
    SpotMarketUpdate {
        market_object_id: String,
        status: i16,
        outcome: Option<i16>,
        last_resolution_at_ms: Option<i64>,
        resolution_timestamp_ms: Option<i64>,
        creator_fee_total: Option<i64>,
    },
    SptPool(NewSptPool),
    SptTransaction(NewSptTransaction),
    /// Atomic SPT→SPT swap summary. SUMMARY ONLY: inserts one `spt_swaps` row and marks
    /// its two `spt_transactions` legs; never mutates holdings/supply/price/revenue.
    SptSwap(NewSptSwap),
    /// P2P SPT transfer summary (`spt_transfers`). Holdings deltas are separate `SptHolding` rows.
    SptTransfer(NewSptTransfer),
    SptHolding(NewSptHolding),
    SptPoolSupplyUpdate {
        pool_id: String,
        delta: i64,
    },
    SptPriceHistory(NewSptPriceHistory),
    SptLaunchHoldingsFromReservations {
        pool_id: String,
        associated_id: String,
        owner: String,
        circulating_supply: i64,
        total_reserved_at_launch: i64,
        created_at: i64,
        time: chrono::DateTime<chrono::Utc>,
        transaction_id: String,
    },
    SptReservationPool(NewSptReservationPool),
    SptReservation {
        associated_id: String,
        reservation: NewSptReservation,
        token_type: i16,
        total_reserved: i64,
        threshold_met: bool,
        created_at: i64,
    },
    SptReservationPoolUpdate {
        pool_id: String,
        associated_id: String,
        total_reserved: i64,
        status: Option<String>,
        required_threshold: Option<i64>,
    },
    SptConfig(NewSptConfigEvent),
    SocialProofTokensEvent(NewSocialProofTokensEvent),
    UnifiedRevenue(NewUnifiedRevenue),
    SptBuySellRevenueData {
        pool_id: String,
        associated_id: String,
        token_type: i16,
        trader: String,
        transaction_type: String,
        creator_fee: i64,
        platform_fee: i64,
        treasury_fee: i64,
        amount: i64,
        myso_amount: i64,
        token_price: i64,
        revenue_time: i64,
        transaction_id: String,
    },
    UpgradeEvent(NewUpgradeEvent),
    ObjectMigratedEvent(NewObjectMigratedEvent),
    VestingWallet(NewVestingWallet),
    VestingEvent(NewVestingEvent),
    VestingWalletClaimUpdate {
        wallet_id: String,
        claimed_amount: i64,
        remaining_balance: i64,
    },
    VestingWalletDelete {
        wallet_id: String,
    },
    ProfileSubscriptionService(NewProfileSubscriptionService),
    ProfileSubscription(NewProfileSubscription),
    ProfileSubscriptionPlan(NewProfileSubscriptionPlan),
    SubscriptionEvent(NewSubscriptionEvent),
    SubscriptionConfig(NewSubscriptionConfig),
    ProfileSubscriptionServiceSubscriberIncrement {
        service_id: String,
    },
    ProfileSubscriptionServicePlanCountIncrement {
        service_id: String,
    },
    ProfileSubscriptionPlanUpdate {
        plan_id: String,
        title: String,
        description: Option<String>,
        price: i64,
        duration_ms: i64,
        tier_level: Option<i64>,
        platform_id: Option<String>,
        coin_type: String,
        active: bool,
        updated_at: i64,
    },
    ProfileSubscriptionPlanDeactivate {
        plan_id: String,
        updated_at: i64,
    },
    ProfileSubscriptionUpdate {
        subscription_id: String,
        expires_at: i64,
        renewal_count: i64,
        plan_id: Option<String>,
        tier_level: Option<i64>,
        platform_id: Option<String>,
        price: Option<i64>,
        duration_ms: Option<i64>,
    },
    ProfileSubscriptionCancel {
        subscription_id: String,
    },
    ProfileSubscriptionRenewalBalanceUpdate {
        subscription_id: String,
        new_balance: i64,
    },
    ProfileSubscriptionServicePaymentRecipientUpdate {
        service_id: String,
        payment_recipient: String,
        updated_at: i64,
    },
    ProfileSubscriptionAutoRenewUpdate {
        subscription_id: String,
        auto_renew: bool,
    },
    ProfileSubscriptionServiceDeactivate {
        service_id: String,
        updated_at: i64,
    },
    ProfileSubscriptionServiceSubscriberDecrementBySubscription {
        subscription_id: String,
    },
    SubscriptionAccessLog(NewSubscriptionAccessLog),
    SubscriptionRevenueFromCreated {
        service_id: String,
        subscription_id: String,
        from_address: String,
        amount: i64,
        platform_fee: i64,
        ecosystem_fee: i64,
        creator_amount: i64,
        platform_address: Option<String>,
        revenue_type: String,
        coin_type: String,
        payment_time: i64,
        transaction_id: String,
    },
    SubscriptionRevenueFromRefund {
        subscription_id: String,
        subscriber: String,
        refunded_amount: i64,
        transaction_id: String,
    },
    SubscriptionRevenueFromRenewal {
        subscription_id: String,
        subscriber: String,
        new_expires_at: i64,
        renewal_count: i64,
        auto_renewed: bool,
        price: i64,
        duration_ms: i64,
        platform_fee: i64,
        ecosystem_fee: i64,
        creator_amount: i64,
        platform_address: Option<String>,
        coin_type: String,
        transaction_id: String,
    },
    MemoryAccount(NewMemoryAccount),
    MemoryConfig(NewMemoryConfig),
    OrgTreasuryBalance(NewOrgTreasuryBalance),
    OrgTreasuryAccess(NewOrgTreasuryAccess),
    OrgTreasuryEvent(NewOrgTreasuryEvent),
    ProfileMemoryAccountLink {
        profile_id: String,
        memory_account_id: String,
    },
    MemoryAccountActiveUpdate {
        account_id: String,
        active: bool,
    },
    AgentMemoryVault(NewAgentMemoryVault),
    SubAgentEvent(NewSubAgentEvent),
    AgenticOrganizationUpsert(NewAgenticOrganization),
    AgenticOrganizationMetadataUpdate {
        organization_id: String,
        name: Option<String>,
        description: Option<String>,
    },
    AgenticOrganizationCategoryUpdate {
        organization_id: String,
        org_type: i16,
        previous_org_type: i16,
        updated_at_ms: i64,
    },
    AgenticOrganizationDeactivate {
        organization_id: String,
        deactivated_at_ms: i64,
    },
    AgenticOrganizationMemoryGroupSet {
        organization_id: String,
        group_id: String,
    },
    OrganizationEvent(NewOrganizationEvent),
    OrganizationStatsInit {
        organization_id: String,
        activity_at_ms: i64,
    },
    OrganizationAgentRegistered {
        organization_id: String,
        active: bool,
        depth: i16,
        parent_object_id: Option<String>,
        agent_object_id: String,
        activity_at_ms: i64,
    },
    OrganizationAgentActiveDelta {
        agent_object_id: String,
        active_delta: i32,
        activity_at_ms: i64,
    },
    AiCreditBalanceUpsert(NewAiCreditBalance),
    AiCreditBalanceBalanceUpdate {
        balance_id: String,
        balance_mist: i64,
        updated_at_ms: i64,
        event_id: String,
        transaction_id: String,
    },
    AiCreditBalanceCapsUpdate {
        balance_id: String,
        daily_cap_mist: Option<i64>,
        monthly_cap_mist: Option<i64>,
        updated_at_ms: i64,
        event_id: String,
        transaction_id: String,
    },
    AiCreditBalanceSettlementUpdate {
        balance_id: String,
        settlement_nonce: i64,
        spent_increment_mist: i64,
        updated_at_ms: i64,
        event_id: String,
        transaction_id: String,
    },
    AiCreditBalanceActiveUpdate {
        balance_id: String,
        active: bool,
        updated_at_ms: i64,
        event_id: String,
        transaction_id: String,
    },
    AiCreditAgentBudgetUpsert(NewAiCreditAgentBudget),
    AiCreditAgentBudgetDisable {
        balance_id: String,
        agent_object_id: String,
        updated_at_ms: i64,
        event_id: String,
        transaction_id: String,
    },
    AiCreditAgentBudgetSpendUpdate {
        balance_id: String,
        agent_object_id: String,
        spent_increment_mist: i64,
        updated_at_ms: i64,
        event_id: String,
        transaction_id: String,
    },
    AiCreditUsageLineSettle {
        receipt_id: String,
        settlement_tx: String,
        updated_at_ms: i64,
        event_id: String,
        transaction_id: String,
    },
    AiSpendReservationReserved(NewAiSpendReservation),
    AiSpendReservationCaptured {
        balance_id: String,
        agent_object_id: String,
        reservation_nonce: i64,
        reserved_mist: i64,
        captured_mist: i64,
        released_mist: i64,
        provider_cost_usd_micros: i64,
        provider_generation_hash_hex: String,
        captured_at_ms: i64,
        remaining_mist: i64,
        available_mist: i64,
        event_id: String,
        transaction_id: String,
    },
    AiSpendReservationReleased {
        balance_id: String,
        agent_object_id: String,
        reservation_nonce: i64,
        released_mist: i64,
        status: String,
        terminal_at_ms: i64,
        available_mist: i64,
        event_id: String,
        transaction_id: String,
    },
    ProfileAiCreditBalanceLink {
        profile_id: String,
        ai_credit_balance_id: String,
    },
    AiCreditConfigUpsert(NewAiCreditConfig),
    AiCreditConfigLimitsUpdate {
        updated_by: String,
        max_single_settlement_mist: i64,
        receipt_ttl_ms: i64,
        updated_at: i64,
        time: chrono::DateTime<chrono::Utc>,
        transaction_id: String,
    },
    AiCreditConfigPubkeyUpdate {
        updated_by: String,
        oracle_pubkey_hex: String,
        updated_at: i64,
        time: chrono::DateTime<chrono::Utc>,
        transaction_id: String,
    },
    AiCreditConfigMarkupUpdate {
        updated_by: String,
        oracle_markup_bps: i64,
        updated_at: i64,
        time: chrono::DateTime<chrono::Utc>,
        transaction_id: String,
    },
    AiCreditConfigMinDepositUpdate {
        updated_by: String,
        min_deposit_mist: i64,
        updated_at: i64,
        time: chrono::DateTime<chrono::Utc>,
        transaction_id: String,
    },
    AiCreditEvent(NewAiCreditEvent),
    // ==== Enterprise workforce foundation rows ====
    /// Upsert one org memory permission bit (handlers expand event masks per bit).
    OrgMemoryPermissionUpsert(NewOrgMemoryPermission),
    OrgRoleUpsert(NewOrgRole),
    OrgRoleAssignmentUpsert(NewOrgRoleAssignment),
    OrgRoleAssignmentRevoke {
        organization_id: String,
        member_address: String,
        role_name: String,
        revoked_at_ms: i64,
        event_id: String,
        transaction_id: String,
    },
    OrgInvitationUpsert(NewOrgInvitation),
    OrgInvitationRespond {
        organization_id: String,
        invitee_address: String,
        status: String,
        responded_at_ms: i64,
        responded_by: String,
        granted_mask: Option<i64>,
        event_id: String,
        transaction_id: String,
    },
    /// Unified audit-log row (written in the same commit as the domain update).
    AuditLog(NewAuditLog),
    /// Approved-state upsert from `AiCreditSpendApproved` (overwrites requested rows).
    AiCreditSpendApprovalUpsert(NewAiCreditSpendApproval),
    /// Status transition (consumed / revoked / expired) keyed by (balance, agent).
    AiCreditSpendApprovalStatus {
        balance_id: String,
        agent_object_id: String,
        status: String,
        consumed_amount_mist: Option<i64>,
        event_id: String,
    },
    /// Tier 1 org AI-credit spend increment; the handler resolves the org via
    /// `sub_agents.organization_id` and backfills the usage line's org attribution.
    AiCreditOrgSpendFromAgent {
        agent_object_id: String,
        amount_mist: i64,
        receipt_id: Option<String>,
        activity_at_ms: i64,
    },
    MessagingConfig(NewMessagingConfig),
    PaidMessageEscrow(NewPaidMessageEscrow),
    MessageDigest(NewMessageDigest),
    MessagingAgentGroup(NewMessagingAgentGroup),
    AgentRoom(NewAgentRoom),
    AgentRoomTaskBind(NewAgentRoomTaskBind),
    MessagingOrgOutboundSpend {
        payer: String,
        amount: i64,
        counterparty: Option<String>,
        activity_at_ms: i64,
    },
    MessagingOrgInboundRevenue {
        recipient: String,
        amount: i64,
        counterparty: Option<String>,
        activity_at_ms: i64,
    },
    MessagingAgentGroupOrgActivity {
        organization_id: Option<String>,
        activity_at_ms: i64,
    },
}

/// Transport for the atomic multi-claim finalize projection: `posts` analysis denorm + the
/// `spot_post_analyses` sidecar row (past verdicts are emitted as separate rows). Future-link
/// policy hashes are authoritative on `spot_post_links`, so the denorm array stays empty.
#[derive(Debug, Clone)]
pub struct SpotFinalizeProjection {
    pub post_id: String,
    pub status: i16,
    pub detected_claim_count: i64,
    pub rejected_claim_count: i64,
    pub truncated_claim_count: i64,
    pub future_accepted_count: i64,
    pub past_verified_count: i64,
    pub max_claim_per_post_applied: i64,
    pub claim_indexes: serde_json::Value,
    pub claim_ids: serde_json::Value,
    pub market_ids: serde_json::Value,
    pub claim_manifest_hash: Option<String>,
    pub veracity_manifest_hash: Option<String>,
    pub finalize_tx_digest: Option<String>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone)]
pub struct ProfileUpdate {
    pub profile_id: String,
    pub owner_address: String,
    pub display_name: Option<String>,
    pub bio: Option<String>,
    pub profile_photo: Option<String>,
    pub cover_photo: Option<String>,
    pub website: Option<String>,
    pub birthdate: Option<String>,
    pub location: Option<String>,
    pub x_username: Option<String>,
    pub username: Option<String>,
    pub selected_badge_id: Option<Option<String>>,
    pub selected_ecosystem_badge_id: Option<Option<String>>,
    pub reservation_pool_address: Option<Option<String>>,
    pub social_proof_token_address: Option<Option<String>>,
}

impl FieldCount for SocialEventRow {
    const FIELD_COUNT: usize = 165;
}

// SocialEvents pipeline removed: profile and post events now handled by ProfilesHandler and PostsHandler.
// SocialEventRow is retained for use by domain handlers (profile::handle_profile_event, post::handle_post_event)
// and from_social conversion in ProfilesHandler and PostsHandler.
