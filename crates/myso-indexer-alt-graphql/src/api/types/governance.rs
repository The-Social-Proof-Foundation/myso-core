// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

use std::str::FromStr;
use std::sync::Arc;

use async_graphql::Context;
use async_graphql::Enum;
use async_graphql::Object;
use async_graphql::Value;
use myso_indexer_alt_social_reader::{
    DelegateRow, GovernanceRegistryRow, GovernanceStatsRow, PlatformRevenueSummaryRow, ProposalRow,
    SocialPgReader, ViewerSocialContext,
};
use myso_indexer_alt_social_schema::models::{
    AnonymousVoteRow, AnonymousVotingStatsRow, AnonymousVotingTrendRow, CommunityVoteRow,
    DelegateRatingRow, DelegateVoteRow, GovernanceEventRow, NominatedDelegateRow,
    RewardDistributionRow, VoteDecryptionFailureRow,
};
use myso_indexer_alt_social_schema::{
    PROPOSAL_TYPE_PLATFORM, PROPOSAL_TYPE_PROOF_OF_CREATIVITY, PROPOSAL_TYPE_SPOT,
};

use crate::api::resolve_profile::resolve_profile_summary;
use crate::api::scalars::json::Json;
use crate::api::scalars::myso_address::MySoAddress;
use crate::api::types::jury::{ProposalJuryReferral, ProposalJuryReview, RegistryJuryPolicy};
use crate::api::types::media_asset::MediaAsset;
use crate::api::types::media_asset_enums::GovernanceProposalStatus;
use crate::api::types::platform::{Platform, resolve_platform_by_id};
use crate::api::types::profile_summary::ProfileSummary;
use crate::api::types::spot::SpotRecord;

#[derive(Enum, Copy, Clone, Eq, PartialEq)]
#[graphql(rename_items = "SCREAMING_SNAKE_CASE")]
pub(crate) enum DelegateRatingVoteKind {
    Down,
    Up,
    Cleared,
}

impl From<i16> for DelegateRatingVoteKind {
    fn from(v: i16) -> Self {
        match v {
            0 => Self::Down,
            1 => Self::Up,
            2 => Self::Cleared,
            _ => Self::Down,
        }
    }
}

/// Governance registry config (voting params) for GraphQL.
#[derive(Clone)]
pub(crate) struct GovernanceRegistryConfig {
    pub delegate_term_epochs: i64,
    pub proposal_submission_cost: i64,
    pub max_votes_per_user: i64,
    pub quadratic_base_cost: i64,
    pub voting_period_ms: i64,
    pub quorum_votes: i64,
}

#[derive(Clone)]
pub(crate) struct Proposal {
    inner: ProposalRow,
}

impl Proposal {
    pub(crate) fn from_row(inner: ProposalRow) -> Self {
        Self { inner }
    }
}

#[derive(Clone)]
pub(crate) struct ProposalVotes {
    delegate_for: i64,
    delegate_against: i64,
    community_for: i64,
    community_against: i64,
}

#[Object]
impl Proposal {
    /// Unique proposal identifier (object ID on-chain).
    async fn proposal_id(&self) -> &str {
        &self.inner.id
    }

    /// Governance registry / proposal bucket (0=ecosystem, 1=proof of creativity, 2=SPoT, 3=platform). Same numeric space as chain `proposal_type`; not proposal lifecycle status.
    async fn registry_type(&self) -> i16 {
        self.inner.proposal_type
    }

    /// On-chain `GovernanceDAO` object id for this proposal's registry instance.
    async fn governance_registry_id(&self) -> &str {
        self.inner.governance_registry_id.as_str()
    }

    /// Proposal lifecycle status (0=submitted, 1=delegate_review, 2=community_voting, 3=approved, 4=rejected, 5=implemented, 6=rescinded). New proposals created on chain enter delegate review (1); `0` is not used for newly submitted work.
    async fn status(&self) -> GovernanceProposalStatus {
        GovernanceProposalStatus::from(self.inner.status)
    }

    /// Vote counts (delegate and community).
    async fn votes(&self) -> ProposalVotes {
        ProposalVotes {
            delegate_for: self.inner.delegate_approval_count,
            delegate_against: self.inner.delegate_rejection_count,
            community_for: self.inner.community_votes_for,
            community_against: self.inner.community_votes_against,
        }
    }

    /// Proposal title.
    async fn title(&self) -> &str {
        &self.inner.title
    }

    /// Proposal description.
    async fn description(&self) -> &str {
        &self.inner.description
    }

    /// Submitter address.
    async fn submitter(&self) -> MySoAddress {
        MySoAddress::from_str(&self.inner.submitter)
            .unwrap_or_else(|_| MySoAddress::from(myso_types::base_types::MySoAddress::ZERO))
    }

    /// Profile of the proposal submitter.
    async fn submitter_profile(&self, ctx: &Context<'_>) -> Option<ProfileSummary> {
        resolve_profile_summary(ctx, &self.inner.submitter).await
    }

    /// Submission time (epoch ms).
    async fn submission_time(&self) -> i64 {
        self.inner.submission_time
    }

    /// Voting start time (epoch ms, when in community voting).
    async fn voting_start_time(&self) -> Option<i64> {
        self.inner.voting_start_time
    }

    /// Voting end time (epoch ms).
    async fn voting_end_time(&self) -> Option<i64> {
        self.inner.voting_end_time
    }

    /// MYSO held in the proposal reward pool (submission stake plus quadratic vote fees). Drained on treasury forfeiture, implementation reward to submitter, or owner rescind.
    async fn reward_pool(&self) -> i64 {
        self.inner.reward_pool
    }

    /// Reference ID (e.g. linked post or object).
    async fn reference_id(&self) -> Option<&str> {
        self.inner.reference_id.as_deref()
    }

    /// Linked SPoT record for SPoT resolution proposals (registry_type=2).
    async fn spot_record(&self, ctx: &Context<'_>) -> Option<SpotRecord> {
        if self.inner.proposal_type != PROPOSAL_TYPE_SPOT {
            return None;
        }
        let reader_opt = ctx.data_opt::<Arc<Option<SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        if let Ok(Some(row)) = reader
            .get_spot_record_by_active_proposal_id(&self.inner.id)
            .await
        {
            return Some(SpotRecord::from_row(row));
        }
        let reference_id = self.inner.reference_id.as_deref()?;
        reader
            .get_spot_record_by_object_id(reference_id)
            .await
            .ok()?
            .map(SpotRecord::from_row)
    }

    /// Linked media asset for PoC media-asset rights governance proposals (registry_type=1).
    async fn media_asset(&self, ctx: &Context<'_>) -> Option<MediaAsset> {
        if self.inner.proposal_type != PROPOSAL_TYPE_PROOF_OF_CREATIVITY {
            return None;
        }
        let reader_opt = ctx.data_opt::<Arc<Option<SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        if let Ok(Some(asset_id)) = reader
            .get_media_asset_id_for_rights_proposal(&self.inner.id)
            .await
        {
            if let Ok(Some(row)) = reader.get_media_asset_by_id(&asset_id).await {
                return Some(MediaAsset::from_row(row));
            }
        }
        let reference_id = self.inner.reference_id.as_deref()?;
        reader
            .get_media_asset_by_id(reference_id)
            .await
            .ok()?
            .map(MediaAsset::from_row)
    }

    /// Implemented description (when status=implemented).
    async fn implemented_description(&self) -> Option<&str> {
        self.inner.implemented_description.as_deref()
    }

    /// Implementation time (epoch ms).
    async fn implementation_time(&self) -> Option<i64> {
        self.inner.implementation_time
    }

    /// Rescind time (epoch ms, when rescinded).
    async fn rescind_time(&self) -> Option<i64> {
        self.inner.rescind_time
    }

    /// Time the delegate council rejected the proposal (epoch ms), when status=rejected from council review.
    async fn rejection_time(&self) -> Option<i64> {
        self.inner.rejection_time
    }

    /// Anonymous voters count (when anonymous voting enabled).
    async fn anonymous_voters_count(&self) -> Option<i64> {
        self.inner.anonymous_voters_count
    }

    /// Metadata JSON (arbitrary structured data).
    async fn metadata_json(&self) -> Option<Json> {
        self.inner
            .metadata_json
            .as_ref()
            .and_then(|v| Json::try_from(v.clone()).ok())
    }

    /// Delegate votes on this proposal (paginated).
    async fn delegate_votes(
        &self,
        ctx: &Context<'_>,
        limit: Option<u64>,
        offset: Option<u64>,
    ) -> Option<Vec<DelegateVote>> {
        let reader_opt = ctx.data_opt::<Arc<Option<SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        let limit = limit.unwrap_or(50).min(100) as i64;
        let offset = offset.unwrap_or(0) as i64;
        let rows = reader
            .get_proposal_delegate_votes(&self.inner.id, limit, offset)
            .await
            .ok()?;
        Some(rows.into_iter().map(DelegateVote::from_row).collect())
    }

    /// Where the AI Jury stands on each human step of this proposal (council, community). Empty
    /// when the jury has not been involved.
    async fn jury_reviews(&self, ctx: &Context<'_>) -> Option<Vec<ProposalJuryReview>> {
        let reader_opt = ctx.data_opt::<Arc<Option<SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        let rows = reader
            .get_proposal_jury_reviews(&self.inner.id)
            .await
            .ok()?;
        Some(rows.into_iter().map(ProposalJuryReview::from_row).collect())
    }

    /// Delegates who asked the AI Jury to take over this proposal's council review.
    async fn jury_referrals(&self, ctx: &Context<'_>) -> Option<Vec<ProposalJuryReferral>> {
        let reader_opt = ctx.data_opt::<Arc<Option<SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        let rows = reader
            .get_proposal_jury_referrals(&self.inner.id)
            .await
            .ok()?;
        Some(
            rows.into_iter()
                .map(ProposalJuryReferral::from_row)
                .collect(),
        )
    }

    /// Count of community votes on this proposal.
    async fn community_votes_count(&self, ctx: &Context<'_>) -> Option<i64> {
        let reader_opt = ctx.data_opt::<Arc<Option<SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        reader
            .get_proposal_community_votes_count(&self.inner.id)
            .await
            .ok()
    }

    /// Community votes on this proposal (paginated).
    async fn community_votes(
        &self,
        ctx: &Context<'_>,
        limit: Option<u64>,
        offset: Option<u64>,
    ) -> Option<Vec<CommunityVote>> {
        let reader_opt = ctx.data_opt::<Arc<Option<SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        let limit = limit.unwrap_or(50).min(100) as i64;
        let offset = offset.unwrap_or(0) as i64;
        let rows = reader
            .get_proposal_community_votes(&self.inner.id, limit, offset)
            .await
            .ok()?;
        Some(rows.into_iter().map(CommunityVote::from_row).collect())
    }

    /// On-chain-observed pool movements: forfeits to ecosystem or platform-governance treasuries, implementation reward to submitter, rescind refund, etc. See `distributionType` on each row.
    async fn reward_distributions(&self, ctx: &Context<'_>) -> Option<Vec<RewardDistribution>> {
        let reader_opt = ctx.data_opt::<Arc<Option<SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        let rows = reader
            .get_proposal_reward_distributions(&self.inner.id)
            .await
            .ok()?;
        Some(rows.into_iter().map(RewardDistribution::from_row).collect())
    }

    /// Anonymous voting stats for this proposal.
    async fn anonymous_stats(&self, ctx: &Context<'_>) -> Option<AnonymousVotingStats> {
        let reader_opt = ctx.data_opt::<Arc<Option<SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        let row = reader
            .get_proposal_anonymous_stats(&self.inner.id)
            .await
            .ok()??;
        Some(AnonymousVotingStats { inner: row })
    }

    /// Anonymous votes on this proposal (paginated).
    async fn anonymous_votes(
        &self,
        ctx: &Context<'_>,
        limit: Option<u64>,
        offset: Option<u64>,
    ) -> Option<Vec<AnonymousVote>> {
        let reader_opt = ctx.data_opt::<Arc<Option<SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        let limit = limit.unwrap_or(50).min(100) as i64;
        let offset = offset.unwrap_or(0) as i64;
        let rows = reader
            .get_proposal_anonymous_votes(&self.inner.id, limit, offset)
            .await
            .ok()?;
        Some(rows.into_iter().map(AnonymousVote::from_row).collect())
    }

    /// Vote decryption failures for this proposal.
    async fn decryption_failures(&self, ctx: &Context<'_>) -> Option<Vec<VoteDecryptionFailure>> {
        let reader_opt = ctx.data_opt::<Arc<Option<SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        let rows = reader
            .get_proposal_decryption_failures(&self.inner.id)
            .await
            .ok()?;
        Some(
            rows.into_iter()
                .map(VoteDecryptionFailure::from_row)
                .collect(),
        )
    }

    /// Whether `address` may cast a community vote under the on-chain voter rules. Every registry
    /// requires the voter to own a profile; platform proposals (registry_type=3) also require an
    /// active platform membership and no platform block. Does not check lifecycle status or whether
    /// `address` already voted. Returns null when the social DB is not configured.
    async fn community_vote_eligibility(
        &self,
        ctx: &Context<'_>,
        address: MySoAddress,
    ) -> Option<CommunityVoteEligibility> {
        let reader_opt = ctx.data_opt::<Arc<Option<SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        let address = address.to_string();
        if reader
            .get_profile_by_address(&address)
            .await
            .ok()?
            .is_none()
        {
            return Some(CommunityVoteEligibility::denied(
                CommunityVoteIneligibleReason::NoProfile,
            ));
        }
        if self.inner.proposal_type != PROPOSAL_TYPE_PLATFORM {
            return Some(CommunityVoteEligibility::allowed());
        }
        let Some(platform) = reader
            .get_platform_by_registry_id(&self.inner.governance_registry_id)
            .await
            .ok()?
        else {
            return Some(CommunityVoteEligibility::denied(
                CommunityVoteIneligibleReason::PlatformNotFound,
            ));
        };
        let access = reader
            .get_platform_user_access(&platform.platform_id, &address)
            .await
            .ok()?;
        Some(if access.is_blocked {
            CommunityVoteEligibility::denied(CommunityVoteIneligibleReason::Blocked)
        } else if !access.is_member {
            CommunityVoteEligibility::denied(CommunityVoteIneligibleReason::NotMember)
        } else {
            CommunityVoteEligibility::allowed()
        })
    }
}

#[derive(Enum, Copy, Clone, Eq, PartialEq)]
#[graphql(rename_items = "SCREAMING_SNAKE_CASE")]
pub(crate) enum CommunityVoteIneligibleReason {
    /// Wallet does not own a MySocial profile.
    NoProfile,
    /// Wallet has not joined (or has left) the platform that owns the registry.
    NotMember,
    /// The platform has blocked this wallet.
    Blocked,
    /// No indexed platform owns this platform registry.
    PlatformNotFound,
}

#[derive(Clone)]
pub(crate) struct CommunityVoteEligibility {
    reason: Option<CommunityVoteIneligibleReason>,
}

impl CommunityVoteEligibility {
    fn allowed() -> Self {
        Self { reason: None }
    }

    fn denied(reason: CommunityVoteIneligibleReason) -> Self {
        Self {
            reason: Some(reason),
        }
    }
}

#[Object]
impl CommunityVoteEligibility {
    /// True when the chain would accept a community vote from this wallet on this registry.
    async fn eligible(&self) -> bool {
        self.reason.is_none()
    }

    /// Why the wallet cannot vote; null when eligible.
    async fn reason(&self) -> Option<CommunityVoteIneligibleReason> {
        self.reason
    }
}

#[Object]
impl ProposalVotes {
    /// Delegate votes for (approve).
    async fn delegate_for(&self) -> i64 {
        self.delegate_for
    }

    /// Delegate votes against (reject).
    async fn delegate_against(&self) -> i64 {
        self.delegate_against
    }

    /// Community votes for (approve).
    async fn community_for(&self) -> i64 {
        self.community_for
    }

    /// Community votes against (reject).
    async fn community_against(&self) -> i64 {
        self.community_against
    }
}

#[derive(Clone)]
pub(crate) struct DelegateVote {
    inner: DelegateVoteRow,
}

impl DelegateVote {
    pub(crate) fn from_row(inner: DelegateVoteRow) -> Self {
        Self { inner }
    }
}

#[derive(Clone)]
pub(crate) struct CommunityVote {
    inner: CommunityVoteRow,
}

impl CommunityVote {
    pub(crate) fn from_row(inner: CommunityVoteRow) -> Self {
        Self { inner }
    }
}

#[derive(Clone)]
pub(crate) struct DelegateRating {
    inner: DelegateRatingRow,
}

impl DelegateRating {
    pub(crate) fn from_row(inner: DelegateRatingRow) -> Self {
        Self { inner }
    }
}

#[derive(Clone)]
pub(crate) struct RewardDistribution {
    inner: RewardDistributionRow,
}

impl RewardDistribution {
    pub(crate) fn from_row(inner: RewardDistributionRow) -> Self {
        Self { inner }
    }
}

#[derive(Clone)]
pub(crate) struct GovernanceEvent {
    inner: GovernanceEventRow,
}

impl GovernanceEvent {
    pub(crate) fn from_row(inner: GovernanceEventRow) -> Self {
        Self { inner }
    }
}

#[derive(Clone)]
pub(crate) struct AnonymousVote {
    inner: AnonymousVoteRow,
}

impl AnonymousVote {
    pub(crate) fn from_row(inner: AnonymousVoteRow) -> Self {
        Self { inner }
    }
}

#[derive(Clone)]
pub(crate) struct VoteDecryptionFailure {
    inner: VoteDecryptionFailureRow,
}

impl VoteDecryptionFailure {
    pub(crate) fn from_row(inner: VoteDecryptionFailureRow) -> Self {
        Self { inner }
    }
}

#[derive(Clone)]
pub(crate) struct AnonymousVotingStats {
    inner: AnonymousVotingStatsRow,
}

#[derive(Clone)]
pub(crate) struct AnonymousVotingTrend {
    inner: AnonymousVotingTrendRow,
}

impl AnonymousVotingTrend {
    pub(crate) fn from_row(inner: AnonymousVotingTrendRow) -> Self {
        Self { inner }
    }
}

#[Object]
impl DelegateVote {
    async fn proposal_id(&self) -> &str {
        &self.inner.proposal_id
    }

    async fn delegate_address(&self) -> MySoAddress {
        MySoAddress::from_str(&self.inner.delegate_address)
            .unwrap_or_else(|_| MySoAddress::from(myso_types::base_types::MySoAddress::ZERO))
    }

    async fn approve(&self) -> bool {
        self.inner.approve
    }

    async fn vote_time(&self) -> i64 {
        self.inner.vote_time
    }

    async fn reason(&self) -> Option<&str> {
        self.inner.reason.as_deref()
    }
}

#[Object]
impl CommunityVote {
    async fn proposal_id(&self) -> &str {
        &self.inner.proposal_id
    }

    async fn voter_address(&self) -> MySoAddress {
        MySoAddress::from_str(&self.inner.voter_address)
            .unwrap_or_else(|_| MySoAddress::from(myso_types::base_types::MySoAddress::ZERO))
    }

    async fn vote_weight(&self) -> i64 {
        self.inner.vote_weight
    }

    async fn approve(&self) -> bool {
        self.inner.approve
    }

    async fn vote_time(&self) -> i64 {
        self.inner.vote_time
    }

    async fn vote_cost(&self) -> i64 {
        self.inner.vote_cost
    }
}

#[Object]
impl DelegateRating {
    async fn target_address(&self) -> MySoAddress {
        MySoAddress::from_str(&self.inner.target_address)
            .unwrap_or_else(|_| MySoAddress::from(myso_types::base_types::MySoAddress::ZERO))
    }

    async fn voter_address(&self) -> MySoAddress {
        MySoAddress::from_str(&self.inner.voter_address)
            .unwrap_or_else(|_| MySoAddress::from(myso_types::base_types::MySoAddress::ZERO))
    }

    async fn registry_type(&self) -> i16 {
        self.inner.registry_type
    }

    async fn governance_registry_id(&self) -> &str {
        self.inner.governance_registry_id.as_str()
    }

    async fn is_active_delegate(&self) -> bool {
        self.inner.is_active_delegate
    }

    async fn vote_kind(&self) -> DelegateRatingVoteKind {
        DelegateRatingVoteKind::from(self.inner.vote_kind)
    }

    async fn rated_at(&self) -> i64 {
        self.inner.rated_at
    }
}

#[Object]
impl RewardDistribution {
    async fn proposal_id(&self) -> &str {
        &self.inner.proposal_id
    }

    async fn recipient_address(&self) -> MySoAddress {
        MySoAddress::from_str(&self.inner.recipient_address)
            .unwrap_or_else(|_| MySoAddress::from(myso_types::base_types::MySoAddress::ZERO))
    }

    async fn amount(&self) -> i64 {
        self.inner.amount
    }

    async fn distribution_time(&self) -> i64 {
        self.inner.distribution_time
    }

    async fn distribution_type(&self) -> Option<&str> {
        self.inner.distribution_type.as_deref()
    }
}

#[Object]
impl GovernanceEvent {
    async fn id(&self) -> i32 {
        self.inner.id
    }

    async fn event_type(&self) -> &str {
        &self.inner.event_type
    }

    async fn registry_type(&self) -> i16 {
        self.inner.registry_type
    }

    async fn governance_registry_id(&self) -> Option<&str> {
        self.inner.governance_registry_id.as_deref()
    }

    async fn proposal_id(&self) -> Option<&str> {
        self.inner.proposal_id.as_deref()
    }

    async fn event_data(&self) -> Json {
        Json::try_from(self.inner.event_data.clone()).unwrap_or_else(|_| Json::from(Value::Null))
    }

    async fn event_id(&self) -> &str {
        &self.inner.event_id
    }

    async fn created_at(&self) -> i64 {
        self.inner.created_at.timestamp_millis()
    }
}

#[Object]
impl AnonymousVote {
    async fn proposal_id(&self) -> &str {
        &self.inner.proposal_id
    }

    async fn voter_address(&self) -> MySoAddress {
        MySoAddress::from_str(&self.inner.voter_address)
            .unwrap_or_else(|_| MySoAddress::from(myso_types::base_types::MySoAddress::ZERO))
    }

    async fn submitted_at(&self) -> i64 {
        self.inner.submitted_at
    }

    async fn decryption_status(&self) -> i16 {
        self.inner.decryption_status
    }

    async fn processing_success(&self) -> bool {
        self.inner.processing_success
    }
}

#[Object]
impl VoteDecryptionFailure {
    async fn proposal_id(&self) -> &str {
        &self.inner.proposal_id
    }

    async fn voter_address(&self) -> MySoAddress {
        MySoAddress::from_str(&self.inner.voter_address)
            .unwrap_or_else(|_| MySoAddress::from(myso_types::base_types::MySoAddress::ZERO))
    }

    async fn failure_reason(&self) -> &str {
        &self.inner.failure_reason
    }

    async fn attempted_at(&self) -> i64 {
        self.inner.attempted_at
    }
}

#[Object]
impl AnonymousVotingStats {
    async fn total_anonymous_votes(&self) -> i64 {
        self.inner.total_anonymous_votes
    }

    async fn successfully_decrypted(&self) -> i64 {
        self.inner.successfully_decrypted
    }

    async fn failed_decryptions(&self) -> i64 {
        self.inner.failed_decryptions
    }

    async fn anonymous_votes_for(&self) -> i64 {
        self.inner.anonymous_votes_for
    }

    async fn anonymous_votes_against(&self) -> i64 {
        self.inner.anonymous_votes_against
    }

    async fn pending_decryption(&self) -> i64 {
        self.inner.pending_decryption
    }
}

#[Object]
impl AnonymousVotingTrend {
    async fn day(&self) -> String {
        self.inner.day.format("%Y-%m-%d").to_string()
    }

    async fn total_votes(&self) -> i64 {
        self.inner.total_votes
    }

    async fn successful_decryptions(&self) -> i64 {
        self.inner.successful_decryptions
    }

    async fn failed_decryptions(&self) -> i64 {
        self.inner.failed_decryptions
    }
}

#[derive(Clone)]
pub(crate) struct Delegate {
    inner: DelegateRow,
    viewer_ctx: Option<ViewerSocialContext>,
    viewer_rating_vote_kind: Option<i16>,
}

impl Delegate {
    pub(crate) fn with_viewer(
        inner: DelegateRow,
        viewer_ctx: Option<ViewerSocialContext>,
        viewer_rating_vote_kind: Option<i16>,
    ) -> Self {
        Self {
            inner,
            viewer_ctx,
            viewer_rating_vote_kind,
        }
    }
}

#[Object]
impl Delegate {
    /// Delegate address.
    async fn address(&self) -> MySoAddress {
        MySoAddress::from_str(&self.inner.address)
            .unwrap_or_else(|_| MySoAddress::from(myso_types::base_types::MySoAddress::ZERO))
    }

    /// Registry type (0=ecosystem, 1=proof of creativity, 2=SPoT, 3=platform).
    async fn registry_type(&self) -> i16 {
        self.inner.registry_type
    }

    /// On-chain `GovernanceDAO` object id for this delegate row's registry instance.
    async fn governance_registry_id(&self) -> &str {
        self.inner.governance_registry_id.as_str()
    }

    /// Upvotes (delegate ratings).
    async fn upvotes(&self) -> i64 {
        self.inner.upvotes
    }

    /// Downvotes (delegate ratings).
    async fn downvotes(&self) -> i64 {
        self.inner.downvotes
    }

    /// Proposals reviewed.
    async fn proposals_reviewed(&self) -> i64 {
        self.inner.proposals_reviewed
    }

    /// Proposals submitted.
    async fn proposals_submitted(&self) -> i64 {
        self.inner.proposals_submitted
    }

    /// Term start (epoch).
    async fn term_start(&self) -> i64 {
        self.inner.term_start
    }

    /// Term end (epoch).
    async fn term_end(&self) -> i64 {
        self.inner.term_end
    }

    /// Whether the delegate is currently active.
    async fn is_active(&self) -> bool {
        self.inner.is_active
    }

    /// Generation whose community vote counters are live. `0` is the founding generation.
    async fn vote_generation(&self) -> i64 {
        self.inner.vote_generation
    }

    /// Proposals on which the delegate sided with the winning outcome.
    async fn sided_winning_proposals(&self) -> i64 {
        self.inner.sided_winning_proposals
    }

    /// Proposals on which the delegate sided with the losing outcome.
    async fn sided_losing_proposals(&self) -> i64 {
        self.inner.sided_losing_proposals
    }

    /// Social profile for this delegate's address.
    async fn profile(&self, ctx: &Context<'_>) -> Option<ProfileSummary> {
        resolve_profile_summary(ctx, &self.inner.address).await
    }

    /// Proposals on which this delegate has voted.
    async fn proposals(&self, ctx: &Context<'_>) -> Option<Vec<Proposal>> {
        let reader_opt = ctx.data_opt::<Arc<Option<SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        let rows = reader
            .get_delegate_proposals(&self.inner.address)
            .await
            .ok()?;
        Some(rows.into_iter().map(Proposal::from_row).collect())
    }

    /// Delegate ratings (upvotes/downvotes) for this delegate (paginated).
    async fn ratings(
        &self,
        ctx: &Context<'_>,
        limit: Option<u64>,
        offset: Option<u64>,
    ) -> Option<Vec<DelegateRating>> {
        let reader_opt = ctx.data_opt::<Arc<Option<SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        let rows = reader
            .get_delegate_ratings(
                &self.inner.address,
                &self.inner.governance_registry_id,
                self.inner.vote_generation,
            )
            .await
            .ok()?;
        let limit = limit.unwrap_or(50).min(100) as usize;
        let offset = offset.unwrap_or(0) as usize;
        Some(
            rows.into_iter()
                .skip(offset)
                .take(limit)
                .map(DelegateRating::from_row)
                .collect(),
        )
    }

    async fn viewer_is_following(&self) -> Option<bool> {
        self.viewer_ctx.map(|c| c.is_following)
    }

    async fn viewer_follows_viewer(&self) -> Option<bool> {
        self.viewer_ctx.map(|c| c.follows_viewer)
    }

    async fn blocked_by_viewer(&self) -> Option<bool> {
        self.viewer_ctx.map(|c| c.blocked_by_viewer)
    }

    async fn blocked_by_subject(&self) -> Option<bool> {
        self.viewer_ctx.map(|c| c.blocked_by_subject)
    }

    /// The viewer's latest delegate rating (up / down / cleared) when `viewer` was set on `delegates` or `delegate`.
    /// `CLEARED` means the viewer removed their vote; aggregate counts may still reflect prior activity.
    async fn viewer_rating_vote_kind(&self) -> Option<DelegateRatingVoteKind> {
        self.viewer_rating_vote_kind
            .map(DelegateRatingVoteKind::from)
    }
}

#[derive(Clone)]
pub(crate) struct NomineeRejectionVote {
    delegate_address: String,
    cycle_id: i64,
}

impl NomineeRejectionVote {
    fn from_row(row: myso_indexer_alt_social_reader::NomineeRejectionVoteRow) -> Self {
        Self {
            delegate_address: row.delegate_address,
            cycle_id: row.cycle_id,
        }
    }
}

#[Object]
impl NomineeRejectionVote {
    async fn delegate_address(&self) -> &str {
        &self.delegate_address
    }

    async fn cycle_id(&self) -> i64 {
        self.cycle_id
    }
}

#[derive(Clone)]
pub(crate) struct NominatedDelegate {
    inner: NominatedDelegateRow,
    viewer_ctx: Option<ViewerSocialContext>,
    viewer_rating_vote_kind: Option<i16>,
}

impl NominatedDelegate {
    pub(crate) fn with_viewer(
        inner: NominatedDelegateRow,
        viewer_ctx: Option<ViewerSocialContext>,
        viewer_rating_vote_kind: Option<i16>,
    ) -> Self {
        Self {
            inner,
            viewer_ctx,
            viewer_rating_vote_kind,
        }
    }
}

#[Object]
impl NominatedDelegate {
    /// Nominee address.
    async fn address(&self) -> MySoAddress {
        MySoAddress::from_str(&self.inner.address)
            .unwrap_or_else(|_| MySoAddress::from(myso_types::base_types::MySoAddress::ZERO))
    }

    /// Registry type (0=ecosystem, 1=proof of creativity, 2=SPoT, 3=platform).
    async fn registry_type(&self) -> i16 {
        self.inner.registry_type
    }

    /// On-chain `GovernanceDAO` object id for this nominee row's registry instance.
    async fn governance_registry_id(&self) -> &str {
        self.inner.governance_registry_id.as_str()
    }

    /// Upvotes (nominee ratings).
    async fn upvotes(&self) -> i64 {
        self.inner.upvotes
    }

    /// Downvotes (nominee ratings).
    async fn downvotes(&self) -> i64 {
        self.inner.downvotes
    }

    /// Scheduled term start epoch (when elected).
    async fn scheduled_term_start_epoch(&self) -> i64 {
        self.inner.scheduled_term_start_epoch
    }

    /// Nomination time (epoch ms).
    async fn nomination_time(&self) -> i64 {
        self.inner.nomination_time
    }

    /// Status (0=Pending, 1=Elected, 2=Rejected).
    async fn status(&self) -> i16 {
        self.inner.status
    }

    /// Nomination cycle. Ratings and rejection ballots from another cycle are not current.
    async fn cycle_id(&self) -> i64 {
        self.inner.cycle_id
    }

    /// Seated delegates who currently reject this nominee for this registry and cycle.
    async fn rejection_votes(&self, ctx: &Context<'_>) -> Option<Vec<NomineeRejectionVote>> {
        let reader_opt = ctx.data_opt::<Arc<Option<SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        let rows = reader
            .list_live_nominee_rejections(
                &self.inner.governance_registry_id,
                &self.inner.address,
                self.inner.cycle_id,
            )
            .await
            .ok()?;
        Some(
            rows.into_iter()
                .map(NomineeRejectionVote::from_row)
                .collect(),
        )
    }

    /// Profile of the nominee.
    async fn submitter_profile(&self, ctx: &Context<'_>) -> Option<ProfileSummary> {
        resolve_profile_summary(ctx, &self.inner.address).await
    }

    async fn viewer_is_following(&self) -> Option<bool> {
        self.viewer_ctx.map(|c| c.is_following)
    }

    async fn viewer_follows_viewer(&self) -> Option<bool> {
        self.viewer_ctx.map(|c| c.follows_viewer)
    }

    async fn blocked_by_viewer(&self) -> Option<bool> {
        self.viewer_ctx.map(|c| c.blocked_by_viewer)
    }

    async fn blocked_by_subject(&self) -> Option<bool> {
        self.viewer_ctx.map(|c| c.blocked_by_subject)
    }

    /// The viewer's latest nominee rating when `viewer` was set on `nominatedDelegates`.
    /// `CLEARED` means the viewer removed their vote; aggregate counts may still reflect prior activity.
    async fn viewer_rating_vote_kind(&self) -> Option<DelegateRatingVoteKind> {
        self.viewer_rating_vote_kind
            .map(DelegateRatingVoteKind::from)
    }
}

#[derive(Clone)]
pub(crate) struct GovernanceRegistry {
    inner: GovernanceRegistryRow,
    platform_id: Option<String>,
}

impl GovernanceRegistry {
    pub(crate) fn from_row(inner: GovernanceRegistryRow) -> Self {
        Self {
            inner,
            platform_id: None,
        }
    }

    pub(crate) fn from_row_with_platform(
        inner: GovernanceRegistryRow,
        platform_id: Option<String>,
    ) -> Self {
        Self { inner, platform_id }
    }
}

#[derive(Clone)]
pub(crate) struct GovernanceStats {
    inner: GovernanceStatsRow,
}

#[derive(Clone)]
pub(crate) struct PlatformRevenueSummary {
    inner: PlatformRevenueSummaryRow,
}

#[Object]
impl GovernanceRegistry {
    /// Registry type (0=ecosystem, 1=proof of creativity, 2=SPoT, 3=platform).
    async fn registry_type(&self) -> i16 {
        self.inner.registry_type
    }

    /// Registry object ID on-chain.
    async fn registry_id(&self) -> &str {
        &self.inner.registry_id
    }

    /// Number of delegates.
    async fn delegate_count(&self) -> i64 {
        self.inner.delegate_count
    }

    /// Voting configuration (term, costs, quorum, etc.).
    async fn config(&self) -> GovernanceRegistryConfig {
        GovernanceRegistryConfig {
            delegate_term_epochs: self.inner.delegate_term_epochs,
            proposal_submission_cost: self.inner.proposal_submission_cost,
            max_votes_per_user: self.inner.max_votes_per_user,
            quadratic_base_cost: self.inner.quadratic_base_cost,
            voting_period_ms: self.inner.voting_period_ms,
            quorum_votes: self.inner.quorum_votes,
        }
    }

    /// Whether, and how, the AI Jury can take over this registry's proposals. Null when the
    /// registry has never turned the jury on, in which case governance behaves as it always has.
    async fn jury_policy(&self, ctx: &Context<'_>) -> Option<RegistryJuryPolicy> {
        let reader_opt = ctx.data_opt::<Arc<Option<SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        let row = reader
            .get_registry_jury_policy(&self.inner.registry_id)
            .await
            .ok()??;
        Some(RegistryJuryPolicy::from_row(row))
    }

    /// Largest completed delegate-term boundary epoch applied by a panel refresh on chain (`None` if unknown or pre-indexer).
    async fn last_delegate_panel_boundary_epoch(&self) -> Option<i64> {
        self.inner.last_delegate_panel_boundary_epoch
    }

    /// Governance stats (delegate/proposal counts by registry type).
    async fn stats(&self, ctx: &Context<'_>) -> Option<GovernanceStats> {
        let reader_opt = ctx.data_opt::<Arc<Option<SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        let row = reader
            .get_governance_stats_by_registry_id(&self.inner.registry_id)
            .await
            .ok()??;
        Some(GovernanceStats { inner: row })
    }

    /// Platform revenue summary (12-month metrics). Only when registry fetched via governanceRegistry(platformId).
    async fn revenue(&self, ctx: &Context<'_>) -> Option<PlatformRevenueSummary> {
        let platform_id = self.platform_id.as_ref()?;
        let reader_opt = ctx.data_opt::<Arc<Option<SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        let row = reader
            .get_platform_revenue_summary(platform_id)
            .await
            .ok()??;
        Some(PlatformRevenueSummary { inner: row })
    }

    /// Platform details (when registry_type=3). Resolved by platform_id when from governanceRegistry(platformId), else by registry_id.
    async fn platform(&self, ctx: &Context<'_>) -> Option<Platform> {
        if let Some(pid) = &self.platform_id {
            return resolve_platform_by_id(ctx, pid).await;
        }
        if self.inner.registry_type != PROPOSAL_TYPE_PLATFORM {
            return None;
        }
        let reader_opt = ctx.data_opt::<Arc<Option<SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        let row = reader
            .get_platform_by_registry_id(&self.inner.registry_id)
            .await
            .ok()?;
        row.map(Platform::from_db)
    }
}

#[Object]
impl GovernanceStats {
    /// On-chain governance registry object id this row summarizes.
    async fn registry_id(&self) -> &str {
        &self.inner.registry_id
    }

    /// Registry type (0=ecosystem, 1=proof of creativity, 2=SPoT, 3=platform).
    async fn registry_type(&self) -> i16 {
        self.inner.registry_type
    }

    /// Active delegates count.
    async fn active_delegates(&self) -> i64 {
        self.inner.active_delegates
    }

    /// Pending nominees count.
    async fn pending_nominees(&self) -> i64 {
        self.inner.pending_nominees
    }

    /// Submitted proposals count.
    async fn submitted_proposals(&self) -> i64 {
        self.inner.submitted_proposals
    }

    /// In-review proposals count.
    async fn in_review_proposals(&self) -> i64 {
        self.inner.in_review_proposals
    }

    /// Voting proposals count.
    async fn voting_proposals(&self) -> i64 {
        self.inner.voting_proposals
    }

    /// Approved proposals count.
    async fn approved_proposals(&self) -> i64 {
        self.inner.approved_proposals
    }

    /// Rejected proposals count.
    async fn rejected_proposals(&self) -> i64 {
        self.inner.rejected_proposals
    }

    /// Implemented proposals count.
    async fn implemented_proposals(&self) -> i64 {
        self.inner.implemented_proposals
    }

    /// Rescinded proposals count.
    async fn rescinded_proposals(&self) -> i64 {
        self.inner.rescinded_proposals
    }
}

#[Object]
impl PlatformRevenueSummary {
    /// Platform address (object ID).
    async fn platform_address(&self) -> &str {
        &self.inner.platform_address
    }

    /// Total revenue (12-month).
    async fn total_revenue(&self) -> i64 {
        self.inner.total_revenue
    }

    /// Subscription revenue (12-month).
    async fn total_subscription_revenue(&self) -> i64 {
        self.inner.total_subscription_revenue
    }

    /// MyData revenue (12-month).
    async fn total_mydata_revenue(&self) -> i64 {
        self.inner.total_mydata_revenue
    }

    /// SPT revenue (12-month).
    async fn total_spt_revenue(&self) -> i64 {
        self.inner.total_spt_revenue
    }

    /// Paid messaging revenue (12-month).
    async fn total_messaging_revenue(&self) -> i64 {
        self.inner.total_messaging_revenue
    }

    /// Total transactions (12-month).
    async fn total_transactions(&self) -> i64 {
        self.inner.total_transactions
    }

    /// Total creators count.
    async fn total_creators(&self) -> i64 {
        self.inner.total_creators
    }

    /// Total payers count.
    async fn total_payers(&self) -> i64 {
        self.inner.total_payers
    }

    /// Average transaction amount.
    async fn avg_transaction_amount(&self) -> f64 {
        self.inner.avg_transaction_amount
    }

    /// Active months count.
    async fn active_months(&self) -> i64 {
        self.inner.active_months
    }

    /// Last active month (ISO date string).
    async fn last_active_month(&self) -> Option<String> {
        self.inner
            .last_active_month
            .map(|d| d.format("%Y-%m-%d").to_string())
    }
}

#[Object]
impl GovernanceRegistryConfig {
    /// Delegate term length in epochs.
    async fn delegate_term_epochs(&self) -> i64 {
        self.delegate_term_epochs
    }

    /// Cost to submit a proposal.
    async fn proposal_submission_cost(&self) -> i64 {
        self.proposal_submission_cost
    }

    /// Max votes per user in community voting.
    async fn max_votes_per_user(&self) -> i64 {
        self.max_votes_per_user
    }

    /// Quadratic base cost for additional votes.
    async fn quadratic_base_cost(&self) -> i64 {
        self.quadratic_base_cost
    }

    /// Voting period in milliseconds.
    async fn voting_period_ms(&self) -> i64 {
        self.voting_period_ms
    }

    /// Quorum votes required.
    async fn quorum_votes(&self) -> i64 {
        self.quorum_votes
    }
}
