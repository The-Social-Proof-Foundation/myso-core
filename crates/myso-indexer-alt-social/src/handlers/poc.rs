// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

//! **`poc_vault` module:** `PoCBeneficiaryVaultDepositEvent`, `PoCBeneficiaryVaultClaimedEvent`.
//!
//! **Chain ↔ indexer map (see also `handlers/post.rs` for `post.move` social events):**
//! - `AnalysisSubmittedEvent` → `poc_analysis_results` + `posts` PoC columns
//! - `RevenueRedirectionActivatedEvent` → `poc_revenue_redirections`
//! - `PoCResultAppliedEvent` → `posts.poc_outcome` / `poc_redirection_kind` (via `posts_handler`)
//! - `PoCDisputeSubmittedEvent` → `poc_disputes`
//! - `DisputeVoteCastEvent` → `poc_dispute_votes`
//! - `PoCDisputeResolvedEvent` → updates `poc_disputes`, may clear `posts` / `poc_badges` / `poc_revenue_redirections`
//! - `VotingRewardClaimedEvent` → `poc_dispute_votes.reward_claimed` / `reward_amount`
//! - `PoCConfigUpdatedEvent` → `poc_config`
//! - `PoCBeneficiaryVaultDepositEvent` / `PoCBeneficiaryVaultClaimedEvent` → vault tables + balance materialization
//!
//! **`PostCreatedEvent` omission:** on-chain `Post` stores `platform_id` and `permissions`; the social indexer
//! populates `posts.platform_id` / `posts.permissions` from **`PostCreatedEvent`** after the contract includes those fields.

use serde::Deserialize;

use super::common;
use super::SocialEventRow;
use myso_indexer_alt_social_schema::models::{
    NewPocAnalysisResult, NewPocConfiguration, NewPocCreatorIdentityLink, NewPocDispute,
    NewPocDisputeVote, NewPocRevenueRedirection, NewPocUsernameBeneficiary,
    NewPocUsernameBeneficiaryEvent, NewTip, NewUnifiedRevenue, CONTENT_TYPE_POST, CURRENCY_MYSO,
    DISPUTE_STATUS_VOTING, EVENT_TYPE_CLAIMED, EVENT_TYPE_CONFLICT, EVENT_TYPE_TRANSFER_ACCEPTED,
    EVENT_TYPE_TRANSFER_PROPOSED,
    EVENT_TYPE_CREATOR_IDENTITY_WALLET_LINKED, EVENT_TYPE_ENDED, EVENT_TYPE_PROVISIONED,
    EVENT_TYPE_RESERVED_USERNAME_ADOPTED, EVENT_TYPE_RESERVED_USERNAME_RELEASED,
    REVENUE_TYPE_TIPS_POST, USERNAME_BENEFICIARY_STATUS_ACTIVE, VAULT_CLAIM_KIND_JOIN_REFERRAL,
    VAULT_CLAIM_KIND_STANDARD,
};

fn transaction_id_from_event_id(event_id: &str) -> String {
    event_id.split(':').next().unwrap_or(event_id).to_string()
}

/// Matches Move `DEFAULT_*_THRESHOLD` (95 on a 0–100 scale) when no `poc_config` row exists.
pub(crate) const DEFAULT_POC_SIMILARITY_THRESHOLD: i64 = 95;

#[derive(Debug, Clone, Copy)]
pub(crate) struct PocThresholds {
    pub image_threshold: i64,
    pub video_threshold: i64,
    pub audio_threshold: i64,
}

impl Default for PocThresholds {
    fn default() -> Self {
        Self {
            image_threshold: DEFAULT_POC_SIMILARITY_THRESHOLD,
            video_threshold: DEFAULT_POC_SIMILARITY_THRESHOLD,
            audio_threshold: DEFAULT_POC_SIMILARITY_THRESHOLD,
        }
    }
}

/// GraphQL-facing semantics: similarity detected when oracle score meets the media-type threshold.
pub(crate) fn poc_similarity_detected(
    media_type: i16,
    highest_similarity_score: i64,
    thresholds: &PocThresholds,
) -> bool {
    let threshold = match media_type {
        1 => thresholds.image_threshold,
        2 => thresholds.video_threshold,
        3 => thresholds.audio_threshold,
        _ => return false,
    };
    highest_similarity_score >= threshold
}

#[derive(Debug, Deserialize)]
struct AnalysisSubmittedEvent {
    post_id: String,
    media_type: u8,
    #[serde(deserialize_with = "deserialize_u64")]
    highest_similarity_score: u64,
    oracle_address: String,
    #[serde(deserialize_with = "deserialize_u64")]
    timestamp: u64,
    #[serde(default)]
    reasoning: Option<String>,
    #[serde(default)]
    evidence_urls: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
struct RevenueRedirectionActivatedEvent {
    redirection_id: String,
    accused_post_id: String,
    original_post_id: String,
    #[serde(deserialize_with = "deserialize_u64")]
    redirect_percentage: u64,
    #[serde(deserialize_with = "deserialize_u64")]
    similarity_score: u64,
    #[serde(deserialize_with = "deserialize_u64")]
    timestamp: u64,
}

#[derive(Debug, Deserialize)]
struct PocDisputeSubmittedEvent {
    dispute_id: String,
    post_id: String,
    disputer: String,
    dispute_type: u8,
    #[serde(deserialize_with = "deserialize_u64")]
    stake_amount: u64,
    #[serde(default)]
    dispute_round: Option<u8>,
    #[serde(default)]
    effective_fee: Option<u64>,
    #[serde(default)]
    required_total_stake_quorum: Option<u64>,
    #[serde(default)]
    post_poc_disputes_submitted_after: Option<u8>,
    #[serde(deserialize_with = "deserialize_u64")]
    voting_start_ms: u64,
    #[serde(deserialize_with = "deserialize_u64")]
    voting_end_ms: u64,
    #[serde(default)]
    evidence: String,
    #[serde(deserialize_with = "deserialize_u64")]
    timestamp: u64,
}

#[derive(Debug, Deserialize)]
struct DisputeVoteCastEvent {
    dispute_id: String,
    voter: String,
    vote_choice: u8,
    #[serde(deserialize_with = "deserialize_u64")]
    stake_amount: u64,
    #[serde(deserialize_with = "deserialize_u64")]
    timestamp: u64,
}

#[derive(Debug, Deserialize)]
struct PocDisputeResolvedEvent {
    dispute_id: String,
    post_id: String,
    resolution: u8,
    winning_side: u8,
    #[serde(deserialize_with = "deserialize_u64")]
    total_winning_stake: u64,
    #[serde(deserialize_with = "deserialize_u64")]
    total_losing_stake: u64,
    badge_revoked: bool,
    redirection_removed: bool,
    #[serde(default)]
    quorum_met: Option<bool>,
    #[serde(deserialize_with = "deserialize_u64")]
    timestamp: u64,
}

#[derive(Debug, Deserialize)]
struct VotingRewardClaimedEvent {
    dispute_id: String,
    voter: String,
    #[serde(deserialize_with = "deserialize_u64")]
    reward_amount: u64,
}

#[derive(Debug, Deserialize)]
struct PocConfigUpdatedEvent {
    updated_by: String,
    oracle_address: String,
    #[serde(deserialize_with = "deserialize_u64")]
    image_threshold: u64,
    #[serde(deserialize_with = "deserialize_u64")]
    video_threshold: u64,
    #[serde(deserialize_with = "deserialize_u64")]
    audio_threshold: u64,
    #[serde(deserialize_with = "deserialize_u64")]
    revenue_redirect_percentage: u64,
    #[serde(deserialize_with = "deserialize_u64")]
    dispute_cost: u64,
    #[serde(deserialize_with = "deserialize_u64")]
    min_vote_stake: u64,
    #[serde(deserialize_with = "deserialize_u64")]
    max_vote_stake: u64,
    #[serde(deserialize_with = "deserialize_u64")]
    voting_duration_ms: u64,
    #[serde(deserialize_with = "deserialize_u64")]
    max_reasoning_length: u64,
    #[serde(deserialize_with = "deserialize_u64")]
    max_evidence_urls: u64,
    #[serde(default, deserialize_with = "deserialize_u64")]
    max_votes_per_dispute: u64,
    #[serde(default)]
    dispute_governance_registry_id: Option<String>,
    #[serde(default = "default_claim_treasury_fee_bps")]
    claim_treasury_fee_bps: u64,
    #[serde(default = "default_max_referral_bps")]
    max_referral_bps: u64,
    #[serde(default = "default_video_embedded_audio_redirect_bps")]
    video_embedded_audio_redirect_bps: u64,
    #[serde(default)]
    dispute_quorum_base_stake: u64,
    #[serde(default = "default_second_round_mult_bps")]
    dispute_second_round_fee_multiplier_bps: u64,
    #[serde(default = "default_second_round_mult_bps")]
    dispute_second_round_quorum_multiplier_bps: u64,
    #[serde(default = "default_username_beneficiary_join_referral_bps")]
    username_beneficiary_join_referral_bps: u64,
    #[serde(default, deserialize_with = "deserialize_u64")]
    max_disputes_per_post: u64,
    #[serde(default, deserialize_with = "deserialize_u64")]
    min_vault_deposit_amount: u64,
    #[serde(
        default = "default_media_asset_dispute_cost",
        deserialize_with = "deserialize_u64"
    )]
    media_asset_dispute_cost: u64,
    #[serde(
        default = "default_max_disputes_per_media_asset",
        deserialize_with = "deserialize_u64"
    )]
    max_disputes_per_media_asset: u64,
    #[serde(
        default = "default_max_embedded_asset_redirect_bps",
        deserialize_with = "deserialize_u64"
    )]
    max_embedded_asset_redirect_bps: u64,
    #[serde(deserialize_with = "deserialize_u64")]
    timestamp: u64,
}

fn default_max_embedded_asset_redirect_bps() -> u64 {
    5000
}

fn default_media_asset_dispute_cost() -> u64 {
    10_000_000_000
}

fn default_max_disputes_per_media_asset() -> u64 {
    2
}

fn default_username_beneficiary_join_referral_bps() -> u64 {
    500
}

fn default_second_round_mult_bps() -> u64 {
    10000
}

fn default_video_embedded_audio_redirect_bps() -> u64 {
    3000
}

fn default_claim_treasury_fee_bps() -> u64 {
    100
}

fn default_max_referral_bps() -> u64 {
    500
}

#[derive(Debug, Deserialize)]
struct PoCResultAppliedEventJson {
    post_id: String,
    poc_outcome: u8,
    poc_redirection_kind: u8,
    similarity_detected: bool,
    #[serde(deserialize_with = "deserialize_u64")]
    timestamp: u64,
}

pub(crate) fn deserialize_u64<'de, D>(deserializer: D) -> Result<u64, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::Error;
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum U64OrStr {
        U64(u64),
        Str(String),
    }
    match U64OrStr::deserialize(deserializer)? {
        U64OrStr::U64(n) => Ok(n),
        U64OrStr::Str(s) => s.parse().map_err(D::Error::custom),
    }
}

pub fn handle_poc_event(
    event_name: &str,
    data: &serde_json::Value,
    event_id: &str,
    tx_sender: Option<&str>,
) -> Option<Vec<SocialEventRow>> {
    let tx_id = transaction_id_from_event_id(event_id);
    match event_name {
        "PoCResultAppliedEvent" | "PocResultAppliedEvent" => {
            process_poc_result_applied_event(data, event_id)
        }
        "AnalysisSubmittedEvent" => process_analysis_submitted_event(data, event_id, &tx_id),
        "RevenueRedirectionActivatedEvent" => {
            process_revenue_redirection_activated_event(data, event_id, &tx_id)
        }
        "PoCDisputeSubmittedEvent" | "PocDisputeSubmittedEvent" | "DisputeSubmittedEvent" => {
            process_poc_dispute_submitted_event(data, event_id, &tx_id)
        }
        "DisputeVoteCastEvent" | "VoteCastEvent" => {
            process_dispute_vote_cast_event(data, event_id, &tx_id)
        }
        "PoCDisputeResolvedEvent" | "PocDisputeResolvedEvent" | "DisputeResolvedEvent" => {
            process_poc_dispute_resolved_event(data, event_id)
        }
        "VotingRewardClaimedEvent" | "RewardClaimedEvent" => {
            process_voting_reward_claimed_event(data, event_id)
        }
        "PoCConfigUpdatedEvent" | "PocConfigUpdatedEvent" | "ConfigUpdatedEvent" => {
            process_poc_config_updated_event(data, event_id, &tx_id)
        }
        "PoCBeneficiaryVaultDepositEvent" => {
            process_poc_vault_deposit_event(data, event_id, &tx_id, tx_sender)
        }
        "PoCBeneficiaryVaultSptDepositEvent" => {
            // Materialize the vault balance, but do not invent a tip or count the
            // creator fee again: the SPT buy/sell event owns revenue accounting.
            process_poc_vault_deposit_event(data, event_id, &tx_id, None)
        }
        "PoCBeneficiaryVaultClaimedEvent" => process_poc_vault_claim_event(data, event_id, &tx_id),
        "UsernameBeneficiaryProvisionedEvent" => {
            process_username_beneficiary_provisioned_event(data, event_id, &tx_id)
        }
        "UsernameBeneficiaryClaimedEvent" => {
            process_username_beneficiary_claimed_event(data, event_id, &tx_id)
        }
        "UsernameBeneficiaryEndedEvent" => {
            process_username_beneficiary_ended_event(data, event_id, &tx_id)
        }
        "UsernameBeneficiaryConflictEvent" => {
            process_username_beneficiary_conflict_event(data, event_id, &tx_id)
        }
        "UsernameBeneficiaryTransferProposedEvent" => {
            process_username_beneficiary_transfer_proposed_event(data, event_id, &tx_id)
        }
        "UsernameBeneficiaryTransferAcceptedEvent" => {
            process_username_beneficiary_transfer_accepted_event(data, event_id, &tx_id)
        }
        "CreatorIdentityWalletLinkedEvent" => {
            process_creator_identity_wallet_linked_event(data, event_id, &tx_id)
        }
        "ReservedUsernameAdoptedEvent" => {
            process_reserved_username_adopted_event(data, event_id, &tx_id)
        }
        "ReservedUsernameReleasedEvent" => {
            process_reserved_username_released_event(data, event_id, &tx_id)
        }
        "MediaAssetRightsDisputeProposedEvent"
        | "MediaAssetGovernanceProposalLinkedEvent"
        | "MediaAssetGovernanceProposalClearedEvent" => {
            super::media_asset_rights::handle_media_asset_rights_poc_event(
                event_name, data, event_id,
            )
        }
        "PostCompositionAnalyzedEvent" => {
            super::media_asset::handle_media_asset_event(event_name, data, event_id, tx_sender)
        }
        _ => None,
    }
}

fn process_poc_result_applied_event(
    data: &serde_json::Value,
    event_id: &str,
) -> Option<Vec<SocialEventRow>> {
    let ev: PoCResultAppliedEventJson = common::deserialize_social_event_json(
        "poc",
        "PoCResultAppliedEvent",
        event_id,
        data,
        "poc PoCResultAppliedEvent JSON did not match PoCResultAppliedEvent",
    )?;
    if ev.post_id.is_empty() {
        return None;
    }
    Some(vec![SocialEventRow::PostPocResultApplied {
        post_id: ev.post_id,
        poc_outcome: i16::from(ev.poc_outcome),
        poc_redirection_kind: i16::from(ev.poc_redirection_kind),
        similarity_detected: ev.similarity_detected,
        timestamp_ms: ev.timestamp as i64,
    }])
}

fn process_analysis_submitted_event(
    data: &serde_json::Value,
    event_id: &str,
    tx_id: &str,
) -> Option<Vec<SocialEventRow>> {
    let ev: AnalysisSubmittedEvent = common::deserialize_social_event_json(
        "poc",
        "AnalysisSubmittedEvent",
        event_id,
        data,
        "poc AnalysisSubmittedEvent JSON did not match AnalysisSubmittedEvent",
    )?;
    if ev.post_id.is_empty() || ev.oracle_address.is_empty() {
        return None;
    }
    if ev.media_type != 1 && ev.media_type != 2 && ev.media_type != 3 {
        tracing::warn!(
            post_id = %ev.post_id,
            media_type = ev.media_type,
            "AnalysisSubmittedEvent ignored: media_type must be 1 (image), 2 (video), or 3 (audio)"
        );
        return None;
    }
    let evidence_urls_json = ev
        .evidence_urls
        .as_ref()
        .map(|urls| serde_json::to_value(urls).unwrap_or(serde_json::Value::Null));

    let analysis = NewPocAnalysisResult {
        post_id: ev.post_id.clone(),
        media_type: ev.media_type as i16,
        similarity_detected: poc_similarity_detected(
            ev.media_type as i16,
            ev.highest_similarity_score as i64,
            &PocThresholds::default(),
        ),
        highest_similarity_score: ev.highest_similarity_score as i64,
        oracle_address: ev.oracle_address.clone(),
        original_creator: None,
        analysis_timestamp: ev.timestamp as i64,
        transaction_id: tx_id.to_string(),
        reasoning: ev.reasoning.clone(),
        evidence_urls: evidence_urls_json.clone(),
    };

    let post_update = SocialEventRow::PostPocUpdate {
        post_id: ev.post_id,
        poc_reasoning: ev.reasoning,
        poc_evidence_urls: evidence_urls_json,
        poc_similarity_score: Some(ev.highest_similarity_score as i64),
        poc_media_type: Some(ev.media_type as i16),
        poc_oracle_address: Some(ev.oracle_address),
        poc_analyzed_at: Some(ev.timestamp as i64),
    };

    Some(vec![
        SocialEventRow::PocAnalysisResult(analysis),
        post_update,
    ])
}

fn process_revenue_redirection_activated_event(
    data: &serde_json::Value,
    event_id: &str,
    tx_id: &str,
) -> Option<Vec<SocialEventRow>> {
    let ev: RevenueRedirectionActivatedEvent = common::deserialize_social_event_json(
        "poc",
        "RevenueRedirectionActivatedEvent",
        event_id,
        data,
        "poc RevenueRedirectionActivatedEvent JSON did not match RevenueRedirectionActivatedEvent",
    )?;
    if ev.redirection_id.is_empty()
        || ev.accused_post_id.is_empty()
        || ev.original_post_id.is_empty()
    {
        return None;
    }
    if ev.redirect_percentage > 100 || ev.similarity_score > 100 {
        return None;
    }
    let redirection = NewPocRevenueRedirection {
        redirection_id: ev.redirection_id.clone(),
        accused_post_id: ev.accused_post_id.clone(),
        original_post_id: ev.original_post_id.clone(),
        redirect_percentage: ev.redirect_percentage as i64,
        similarity_score: ev.similarity_score as i64,
        created_at: ev.timestamp as i64,
        removed: false,
        removed_at: None,
        transaction_id: tx_id.to_string(),
    };

    let post_update = SocialEventRow::PostRevenueRedirectUpdate {
        post_id: ev.accused_post_id,
        revenue_redirect_to: ev.original_post_id,
        revenue_redirect_percentage: ev.redirect_percentage as i64,
        poc_redirection_kind: 1,
    };

    Some(vec![
        SocialEventRow::PocRevenueRedirection(redirection),
        post_update,
    ])
}

fn process_poc_dispute_submitted_event(
    data: &serde_json::Value,
    event_id: &str,
    tx_id: &str,
) -> Option<Vec<SocialEventRow>> {
    let ev: PocDisputeSubmittedEvent = common::deserialize_social_event_json(
        "poc",
        "PoCDisputeSubmittedEvent",
        event_id,
        data,
        "poc PoCDisputeSubmittedEvent JSON did not match PocDisputeSubmittedEvent",
    )?;
    if ev.dispute_id.is_empty() || ev.post_id.is_empty() || ev.disputer.is_empty() {
        return None;
    }
    if ev.voting_start_ms >= ev.voting_end_ms {
        return None;
    }

    let dispute_round = i16::from(ev.dispute_round.unwrap_or(1));
    let effective_fee_u64 = ev.effective_fee.unwrap_or(ev.stake_amount);
    let effective_fee = i64::try_from(effective_fee_u64).ok()?;
    let required_quorum = i64::try_from(ev.required_total_stake_quorum.unwrap_or(0)).ok()?;
    let stake_amount = i64::try_from(ev.stake_amount).ok()?;

    let post_after = ev
        .post_poc_disputes_submitted_after
        .unwrap_or(ev.dispute_round.unwrap_or(1));
    let post_after_i16 = i16::from(post_after);

    let dispute = NewPocDispute {
        dispute_id: ev.dispute_id.clone(),
        post_id: ev.post_id.clone(),
        disputer: ev.disputer,
        dispute_type: ev.dispute_type as i16,
        evidence: ev.evidence,
        status: DISPUTE_STATUS_VOTING,
        stake_amount,
        voting_start_ms: ev.voting_start_ms as i64,
        voting_end_ms: ev.voting_end_ms as i64,
        resolution: None,
        winning_side: None,
        total_winning_stake: None,
        total_losing_stake: None,
        submitted_at: ev.timestamp as i64,
        resolved_at: None,
        transaction_id: tx_id.to_string(),
        dispute_round,
        effective_dispute_fee: effective_fee,
        required_total_stake_quorum: required_quorum,
        quorum_met: None,
    };
    Some(vec![
        SocialEventRow::PocDispute(dispute),
        SocialEventRow::PostPocDisputesSubmitted {
            post_id: ev.post_id,
            poc_disputes_submitted: post_after_i16,
        },
    ])
}

fn process_dispute_vote_cast_event(
    data: &serde_json::Value,
    event_id: &str,
    tx_id: &str,
) -> Option<Vec<SocialEventRow>> {
    let ev: DisputeVoteCastEvent = common::deserialize_social_event_json(
        "poc",
        "DisputeVoteCastEvent",
        event_id,
        data,
        "poc DisputeVoteCastEvent JSON did not match DisputeVoteCastEvent",
    )?;
    if ev.dispute_id.is_empty() || ev.voter.is_empty() {
        return None;
    }
    if ev.vote_choice != 1 && ev.vote_choice != 2 {
        return None;
    }
    if ev.stake_amount == 0 {
        return None;
    }
    let vote = NewPocDisputeVote {
        dispute_id: ev.dispute_id,
        voter: ev.voter,
        vote_choice: ev.vote_choice as i16,
        stake_amount: ev.stake_amount as i64,
        voted_at: ev.timestamp as i64,
        reward_claimed: false,
        reward_amount: None,
        transaction_id: tx_id.to_string(),
    };
    Some(vec![SocialEventRow::PocDisputeVote(vote)])
}

fn process_poc_dispute_resolved_event(
    data: &serde_json::Value,
    event_id: &str,
) -> Option<Vec<SocialEventRow>> {
    let ev: PocDisputeResolvedEvent = common::deserialize_social_event_json(
        "poc",
        "PoCDisputeResolvedEvent",
        event_id,
        data,
        "poc PoCDisputeResolvedEvent JSON did not match PocDisputeResolvedEvent",
    )?;
    if ev.dispute_id.is_empty() || ev.post_id.is_empty() {
        return None;
    }
    let quorum_met = ev.quorum_met.unwrap_or(true);
    Some(vec![SocialEventRow::PocDisputeResolved {
        dispute_id: ev.dispute_id,
        post_id: ev.post_id,
        resolution: ev.resolution as i16,
        winning_side: ev.winning_side as i16,
        total_winning_stake: ev.total_winning_stake as i64,
        total_losing_stake: ev.total_losing_stake as i64,
        resolved_at: ev.timestamp as i64,
        badge_revoked: ev.badge_revoked,
        redirection_removed: ev.redirection_removed,
        quorum_met,
    }])
}

fn process_voting_reward_claimed_event(
    data: &serde_json::Value,
    event_id: &str,
) -> Option<Vec<SocialEventRow>> {
    let ev: VotingRewardClaimedEvent = common::deserialize_social_event_json(
        "poc",
        "VotingRewardClaimedEvent",
        event_id,
        data,
        "poc VotingRewardClaimedEvent JSON did not match VotingRewardClaimedEvent",
    )?;
    if ev.dispute_id.is_empty() || ev.voter.is_empty() {
        return None;
    }
    Some(vec![SocialEventRow::PocVoteRewardClaimed {
        dispute_id: ev.dispute_id,
        voter: ev.voter,
        reward_amount: ev.reward_amount as i64,
    }])
}

fn process_poc_config_updated_event(
    data: &serde_json::Value,
    event_id: &str,
    tx_id: &str,
) -> Option<Vec<SocialEventRow>> {
    let ev: PocConfigUpdatedEvent = common::deserialize_social_event_json(
        "poc",
        "PoCConfigUpdatedEvent",
        event_id,
        data,
        "poc PoCConfigUpdatedEvent JSON did not match PocConfigUpdatedEvent",
    )?;
    if ev.updated_by.is_empty() {
        return None;
    }
    if ev.min_vote_stake > ev.max_vote_stake {
        return None;
    }
    let config = NewPocConfiguration {
        image_threshold: ev.image_threshold as i64,
        video_threshold: ev.video_threshold as i64,
        audio_threshold: ev.audio_threshold as i64,
        revenue_redirect_percentage: ev.revenue_redirect_percentage as i64,
        dispute_cost: ev.dispute_cost as i64,
        min_vote_stake: ev.min_vote_stake as i64,
        max_vote_stake: ev.max_vote_stake as i64,
        voting_duration_ms: ev.voting_duration_ms as i64,
        max_reasoning_length: ev.max_reasoning_length as i64,
        max_evidence_urls: ev.max_evidence_urls as i64,
        max_votes_per_dispute: ev.max_votes_per_dispute as i64,
        dispute_governance_registry_id: ev.dispute_governance_registry_id.filter(|s| !s.is_empty()),
        oracle_address: Some(ev.oracle_address),
        claim_treasury_fee_bps: ev.claim_treasury_fee_bps as i64,
        max_referral_bps: ev.max_referral_bps as i64,
        video_embedded_audio_redirect_bps: ev.video_embedded_audio_redirect_bps as i64,
        dispute_quorum_base_stake: ev.dispute_quorum_base_stake as i64,
        dispute_second_round_fee_multiplier_bps: ev.dispute_second_round_fee_multiplier_bps as i64,
        dispute_second_round_quorum_multiplier_bps: ev.dispute_second_round_quorum_multiplier_bps
            as i64,
        username_beneficiary_join_referral_bps: ev.username_beneficiary_join_referral_bps as i64,
        max_disputes_per_post: ev.max_disputes_per_post as i16,
        min_vault_deposit_amount: ev.min_vault_deposit_amount as i64,
        media_asset_dispute_cost: ev.media_asset_dispute_cost as i64,
        max_disputes_per_media_asset: ev.max_disputes_per_media_asset as i16,
        max_embedded_asset_redirect_bps: ev.max_embedded_asset_redirect_bps as i64,
        updated_by: ev.updated_by,
        updated_at: ev.timestamp as i64,
        transaction_id: tx_id.to_string(),
        version: 0,
    };
    Some(vec![SocialEventRow::PocConfiguration(config)])
}

fn process_poc_vault_deposit_event(
    data: &serde_json::Value,
    event_id: &str,
    tx_id: &str,
    tx_sender: Option<&str>,
) -> Option<Vec<SocialEventRow>> {
    #[derive(Deserialize)]
    struct VaultDepositJson {
        vault_id: String,
        beneficiary: String,
        coin_type: String,
        #[serde(deserialize_with = "deserialize_u64")]
        amount: u64,
        #[serde(default)]
        source_post_id: Option<String>,
        #[serde(deserialize_with = "deserialize_u64")]
        timestamp: u64,
    }
    let ev: VaultDepositJson = common::deserialize_social_event_json(
        "poc_vault",
        "PoCBeneficiaryVaultDepositEvent",
        event_id,
        data,
        "poc_vault PoCBeneficiaryVaultDepositEvent JSON did not match VaultDepositJson",
    )?;
    if ev.vault_id.is_empty() || ev.beneficiary.is_empty() {
        return None;
    }
    let amount = i64::try_from(ev.amount).ok()?;
    let source_post_id = ev.source_post_id.filter(|s| !s.is_empty());
    let mut rows = vec![SocialEventRow::PocBeneficiaryVaultDeposit {
        vault_id: ev.vault_id,
        vault_routing_key: ev.beneficiary.clone(),
        coin_type: ev.coin_type.clone(),
        amount,
        source_post_id: source_post_id.clone(),
        timestamp_ms: ev.timestamp as i64,
        transaction_id: tx_id.to_string(),
    }];
    if let (Some(post_id), Some(tipper)) = (source_post_id, tx_sender.filter(|s| !s.is_empty())) {
        let created_at = ev.timestamp as i64;
        let time = common::chain_time_from_ms(created_at);
        let coin_type = if ev.coin_type.is_empty() {
            CURRENCY_MYSO.to_string()
        } else {
            ev.coin_type.clone()
        };
        rows.push(SocialEventRow::Tip(NewTip {
            tipper: tipper.to_string(),
            recipient: ev.beneficiary.clone(),
            object_id: post_id.clone(),
            amount,
            is_post: true,
            coin_type: coin_type.clone(),
            created_at,
            time,
            transaction_id: tx_id.to_string(),
            organization_id: None,
        }));
        rows.push(SocialEventRow::UnifiedRevenue(NewUnifiedRevenue::from_tip(
            REVENUE_TYPE_TIPS_POST.to_string(),
            ev.beneficiary.clone(),
            amount,
            coin_type,
            post_id,
            CONTENT_TYPE_POST.to_string(),
            tipper.to_string(),
            created_at,
            tx_id.to_string(),
        )));
    }
    Some(rows)
}

fn process_poc_vault_claim_event(
    data: &serde_json::Value,
    event_id: &str,
    tx_id: &str,
) -> Option<Vec<SocialEventRow>> {
    #[derive(Deserialize)]
    struct VaultClaimJson {
        vault_id: String,
        beneficiary: String,
        coin_type: String,
        #[serde(default)]
        referrer: Option<String>,
        #[serde(deserialize_with = "deserialize_u64")]
        treasury_amount: u64,
        #[serde(deserialize_with = "deserialize_u64")]
        referrer_amount: u64,
        #[serde(deserialize_with = "deserialize_u64")]
        beneficiary_amount: u64,
        #[serde(default)]
        join_referral_applied: bool,
        #[serde(deserialize_with = "deserialize_u64")]
        timestamp: u64,
    }
    let ev: VaultClaimJson = common::deserialize_social_event_json(
        "poc_vault",
        "PoCBeneficiaryVaultClaimedEvent",
        event_id,
        data,
        "poc_vault PoCBeneficiaryVaultClaimedEvent JSON did not match VaultClaimJson",
    )?;
    if ev.vault_id.is_empty() || ev.beneficiary.is_empty() {
        return None;
    }
    let claim_kind = if ev.join_referral_applied {
        Some(VAULT_CLAIM_KIND_JOIN_REFERRAL.to_string())
    } else {
        Some(VAULT_CLAIM_KIND_STANDARD.to_string())
    };
    let referrer_address = ev.referrer.as_ref().filter(|s| !s.is_empty()).cloned();
    let vault_id_for_referral = ev.vault_id.clone();
    let mut rows = vec![SocialEventRow::PocBeneficiaryVaultClaimed {
        vault_id: ev.vault_id,
        vault_routing_key: ev.beneficiary.clone(),
        coin_type: ev.coin_type,
        referrer_address: referrer_address.clone(),
        treasury_amount: ev.treasury_amount as i64,
        referrer_amount: ev.referrer_amount as i64,
        beneficiary_amount: ev.beneficiary_amount as i64,
        join_referral_applied: ev.join_referral_applied,
        claim_kind,
        timestamp_ms: ev.timestamp as i64,
        transaction_id: tx_id.to_string(),
    }];
    if ev.join_referral_applied {
        rows.push(SocialEventRow::PocUsernameBeneficiaryJoinReferralPaid {
            vault_id: vault_id_for_referral,
            join_referrer: referrer_address,
            join_referral_paid_at_ms: ev.timestamp as i64,
            transaction_id: tx_id.to_string(),
        });
    }
    Some(rows)
}

fn username_beneficiary_audit_row(
    event_type: &str,
    beneficiary_id: Option<String>,
    username: Option<String>,
    payload: serde_json::Value,
    tx_id: &str,
    event_id: &str,
) -> SocialEventRow {
    SocialEventRow::PocUsernameBeneficiaryEvent(NewPocUsernameBeneficiaryEvent {
        event_type: event_type.to_string(),
        beneficiary_id,
        username,
        payload_json: payload,
        transaction_id: tx_id.to_string(),
        event_id: event_id.to_string(),
        time: chrono::Utc::now(),
    })
}

#[derive(Debug, Deserialize)]
struct UsernameBeneficiaryProvisionedEvent {
    beneficiary_id: String,
    username: String,
    #[serde(deserialize_with = "deserialize_u64")]
    creator_identity_source: u64,
    creator_identity_hash: String,
    required_x_handle: String,
    #[serde(rename = "beneficiary_address")]
    vault_routing_key: String,
    vault_id: String,
    provisioned_by: String,
    #[serde(deserialize_with = "deserialize_u64")]
    provisioned_at: u64,
}

fn process_username_beneficiary_provisioned_event(
    data: &serde_json::Value,
    event_id: &str,
    tx_id: &str,
) -> Option<Vec<SocialEventRow>> {
    let ev: UsernameBeneficiaryProvisionedEvent = common::deserialize_social_event_json(
        "poc_username_beneficiary",
        "UsernameBeneficiaryProvisionedEvent",
        event_id,
        data,
        "poc_username_beneficiary UsernameBeneficiaryProvisionedEvent JSON did not match",
    )?;
    if ev.beneficiary_id.is_empty() || ev.username.is_empty() || ev.vault_routing_key.is_empty() {
        return None;
    }
    let row = NewPocUsernameBeneficiary {
        beneficiary_id: ev.beneficiary_id.clone(),
        username: ev.username.clone(),
        status: USERNAME_BENEFICIARY_STATUS_ACTIVE,
        creator_identity_source: ev.creator_identity_source as i16,
        creator_identity_hash: ev.creator_identity_hash,
        vault_routing_key: ev.vault_routing_key,
        vault_id: ev.vault_id,
        required_x_handle: ev.required_x_handle,
        oracle_evidence_hash: String::new(),
        provisioned_at_ms: ev.provisioned_at as i64,
        provisioned_by: ev.provisioned_by,
        claimed_profile_id: None,
        claimed_by: None,
        claimed_at_ms: None,
        ended_at_ms: None,
        ended_by: None,
        end_reason_code: None,
        join_referrer: None,
        join_referral_paid: false,
        join_referral_paid_at_ms: None,
        transaction_id: tx_id.to_string(),
        time: chrono::Utc::now(),
        linked_wallet: None,
        reserved_for: None,
    };
    Some(vec![
        SocialEventRow::PocUsernameBeneficiary(row),
        username_beneficiary_audit_row(
            EVENT_TYPE_PROVISIONED,
            Some(ev.beneficiary_id),
            Some(ev.username),
            data.clone(),
            tx_id,
            event_id,
        ),
    ])
}

#[derive(Debug, Deserialize)]
struct UsernameBeneficiaryClaimedEvent {
    beneficiary_id: String,
    username: String,
    #[serde(default)]
    profile_id: Option<String>,
    claimed_by: String,
    linked_wallet: String,
    #[serde(default)]
    reserved_for: Option<String>,
    oracle_evidence_hash: String,
    #[serde(deserialize_with = "deserialize_u64")]
    claimed_at: u64,
}

fn process_username_beneficiary_claimed_event(
    data: &serde_json::Value,
    event_id: &str,
    tx_id: &str,
) -> Option<Vec<SocialEventRow>> {
    let ev: UsernameBeneficiaryClaimedEvent = common::deserialize_social_event_json(
        "poc_username_beneficiary",
        "UsernameBeneficiaryClaimedEvent",
        event_id,
        data,
        "poc_username_beneficiary UsernameBeneficiaryClaimedEvent JSON did not match",
    )?;
    // A claim on a wallet that already has a profile has no `profile_id` (username reserved instead).
    if ev.beneficiary_id.is_empty() || ev.linked_wallet.is_empty() {
        return None;
    }
    Some(vec![
        SocialEventRow::PocUsernameBeneficiaryClaimed {
            beneficiary_id: ev.beneficiary_id.clone(),
            username: ev.username.clone(),
            profile_id: ev.profile_id.filter(|p| !p.is_empty()),
            claimed_by: ev.claimed_by,
            linked_wallet: ev.linked_wallet,
            reserved_for: ev.reserved_for.filter(|w| !w.is_empty()),
            oracle_evidence_hash: ev.oracle_evidence_hash,
            claimed_at_ms: ev.claimed_at as i64,
            transaction_id: tx_id.to_string(),
        },
        username_beneficiary_audit_row(
            EVENT_TYPE_CLAIMED,
            Some(ev.beneficiary_id),
            Some(ev.username),
            data.clone(),
            tx_id,
            event_id,
        ),
    ])
}

const USERNAME_TRANSFER_PROPOSED: i16 = 1;
const USERNAME_TRANSFER_ACCEPTED: i16 = 2;

#[derive(Debug, Deserialize)]
struct UsernameBeneficiaryTransferProposedEvent {
    beneficiary_id: String,
    recipient: String,
    evidence_hash: String,
    proposed_by: String,
    #[serde(deserialize_with = "deserialize_u64")]
    proposed_at: u64,
}

#[derive(Debug, Deserialize)]
struct UsernameBeneficiaryTransferAcceptedEvent {
    beneficiary_id: String,
    recipient: String,
    #[serde(deserialize_with = "deserialize_u64")]
    accepted_at: u64,
}

fn process_username_beneficiary_transfer_proposed_event(
    data: &serde_json::Value,
    event_id: &str,
    tx_id: &str,
) -> Option<Vec<SocialEventRow>> {
    let ev: UsernameBeneficiaryTransferProposedEvent = common::deserialize_social_event_json(
        "poc_username_beneficiary",
        "UsernameBeneficiaryTransferProposedEvent",
        event_id,
        data,
        "poc_username_beneficiary UsernameBeneficiaryTransferProposedEvent JSON did not match",
    )?;
    if ev.beneficiary_id.is_empty() || ev.recipient.is_empty() {
        return None;
    }
    Some(vec![
        SocialEventRow::PocUsernameBeneficiaryTransfer {
            beneficiary_id: ev.beneficiary_id.clone(),
            recipient: ev.recipient,
            status: USERNAME_TRANSFER_PROPOSED,
            evidence_hash: Some(ev.evidence_hash),
            proposed_by: Some(ev.proposed_by),
            proposed_at_ms: Some(ev.proposed_at as i64),
            accepted_at_ms: None,
            transaction_id: tx_id.to_string(),
        },
        username_beneficiary_audit_row(
            EVENT_TYPE_TRANSFER_PROPOSED,
            Some(ev.beneficiary_id),
            None,
            data.clone(),
            tx_id,
            event_id,
        ),
    ])
}

fn process_username_beneficiary_transfer_accepted_event(
    data: &serde_json::Value,
    event_id: &str,
    tx_id: &str,
) -> Option<Vec<SocialEventRow>> {
    let ev: UsernameBeneficiaryTransferAcceptedEvent = common::deserialize_social_event_json(
        "poc_username_beneficiary",
        "UsernameBeneficiaryTransferAcceptedEvent",
        event_id,
        data,
        "poc_username_beneficiary UsernameBeneficiaryTransferAcceptedEvent JSON did not match",
    )?;
    if ev.beneficiary_id.is_empty() || ev.recipient.is_empty() {
        return None;
    }
    Some(vec![
        SocialEventRow::PocUsernameBeneficiaryTransfer {
            beneficiary_id: ev.beneficiary_id.clone(),
            recipient: ev.recipient,
            status: USERNAME_TRANSFER_ACCEPTED,
            evidence_hash: None,
            proposed_by: None,
            proposed_at_ms: None,
            accepted_at_ms: Some(ev.accepted_at as i64),
            transaction_id: tx_id.to_string(),
        },
        username_beneficiary_audit_row(
            EVENT_TYPE_TRANSFER_ACCEPTED,
            Some(ev.beneficiary_id),
            None,
            data.clone(),
            tx_id,
            event_id,
        ),
    ])
}

#[derive(Debug, Deserialize)]
struct ReservedUsernameAdoptedEvent {
    beneficiary_id: String,
    username: String,
    profile_id: String,
}

fn process_reserved_username_adopted_event(
    data: &serde_json::Value,
    event_id: &str,
    tx_id: &str,
) -> Option<Vec<SocialEventRow>> {
    let ev: ReservedUsernameAdoptedEvent = common::deserialize_social_event_json(
        "poc_username_beneficiary",
        "ReservedUsernameAdoptedEvent",
        event_id,
        data,
        "poc_username_beneficiary ReservedUsernameAdoptedEvent JSON did not match",
    )?;
    Some(vec![
        SocialEventRow::PocReservedUsernameAdopted {
            beneficiary_id: ev.beneficiary_id.clone(),
            profile_id: ev.profile_id,
            transaction_id: tx_id.to_string(),
        },
        username_beneficiary_audit_row(
            EVENT_TYPE_RESERVED_USERNAME_ADOPTED,
            Some(ev.beneficiary_id),
            Some(ev.username),
            data.clone(),
            tx_id,
            event_id,
        ),
    ])
}

#[derive(Debug, Deserialize)]
struct ReservedUsernameReleasedEvent {
    beneficiary_id: String,
    username: String,
}

fn process_reserved_username_released_event(
    data: &serde_json::Value,
    event_id: &str,
    tx_id: &str,
) -> Option<Vec<SocialEventRow>> {
    let ev: ReservedUsernameReleasedEvent = common::deserialize_social_event_json(
        "poc_username_beneficiary",
        "ReservedUsernameReleasedEvent",
        event_id,
        data,
        "poc_username_beneficiary ReservedUsernameReleasedEvent JSON did not match",
    )?;
    Some(vec![
        SocialEventRow::PocReservedUsernameReleased {
            beneficiary_id: ev.beneficiary_id.clone(),
            transaction_id: tx_id.to_string(),
        },
        username_beneficiary_audit_row(
            EVENT_TYPE_RESERVED_USERNAME_RELEASED,
            Some(ev.beneficiary_id),
            Some(ev.username),
            data.clone(),
            tx_id,
            event_id,
        ),
    ])
}

#[derive(Debug, Deserialize)]
struct UsernameBeneficiaryEndedEvent {
    beneficiary_id: String,
    username: String,
    ended_by: String,
    #[serde(deserialize_with = "deserialize_u64")]
    end_reason_code: u64,
    #[serde(deserialize_with = "deserialize_u64")]
    swept_mys_amount: u64,
    #[serde(deserialize_with = "deserialize_u64")]
    ended_at: u64,
}

fn process_username_beneficiary_ended_event(
    data: &serde_json::Value,
    event_id: &str,
    tx_id: &str,
) -> Option<Vec<SocialEventRow>> {
    let ev: UsernameBeneficiaryEndedEvent = common::deserialize_social_event_json(
        "poc_username_beneficiary",
        "UsernameBeneficiaryEndedEvent",
        event_id,
        data,
        "poc_username_beneficiary UsernameBeneficiaryEndedEvent JSON did not match",
    )?;
    if ev.beneficiary_id.is_empty() {
        return None;
    }
    Some(vec![
        SocialEventRow::PocUsernameBeneficiaryEnded {
            beneficiary_id: ev.beneficiary_id.clone(),
            username: ev.username.clone(),
            ended_by: ev.ended_by,
            end_reason_code: ev.end_reason_code as i16,
            swept_mys_amount: ev.swept_mys_amount as i64,
            ended_at_ms: ev.ended_at as i64,
            transaction_id: tx_id.to_string(),
        },
        username_beneficiary_audit_row(
            EVENT_TYPE_ENDED,
            Some(ev.beneficiary_id),
            Some(ev.username),
            data.clone(),
            tx_id,
            event_id,
        ),
    ])
}

#[derive(Debug, Deserialize)]
struct UsernameBeneficiaryConflictEvent {
    username: String,
    existing_beneficiary_id: String,
    attempted_by: String,
}

fn process_username_beneficiary_conflict_event(
    data: &serde_json::Value,
    event_id: &str,
    tx_id: &str,
) -> Option<Vec<SocialEventRow>> {
    let ev: UsernameBeneficiaryConflictEvent = common::deserialize_social_event_json(
        "poc_username_beneficiary",
        "UsernameBeneficiaryConflictEvent",
        event_id,
        data,
        "poc_username_beneficiary UsernameBeneficiaryConflictEvent JSON did not match",
    )?;
    if ev.username.is_empty() || ev.existing_beneficiary_id.is_empty() || ev.attempted_by.is_empty()
    {
        return None;
    }
    Some(vec![username_beneficiary_audit_row(
        EVENT_TYPE_CONFLICT,
        Some(ev.existing_beneficiary_id),
        Some(ev.username),
        data.clone(),
        tx_id,
        event_id,
    )])
}

#[derive(Debug, Deserialize)]
struct CreatorIdentityWalletLinkedEvent {
    #[serde(deserialize_with = "deserialize_u64")]
    creator_identity_source: u64,
    creator_identity_hash: String,
    wallet: String,
    beneficiary_id: String,
    #[serde(deserialize_with = "deserialize_u64")]
    linked_at: u64,
}

fn process_creator_identity_wallet_linked_event(
    data: &serde_json::Value,
    event_id: &str,
    tx_id: &str,
) -> Option<Vec<SocialEventRow>> {
    let ev: CreatorIdentityWalletLinkedEvent = common::deserialize_social_event_json(
        "poc_username_beneficiary",
        "CreatorIdentityWalletLinkedEvent",
        event_id,
        data,
        "poc_username_beneficiary CreatorIdentityWalletLinkedEvent JSON did not match",
    )?;
    if ev.wallet.is_empty() || ev.beneficiary_id.is_empty() || ev.creator_identity_hash.is_empty() {
        return None;
    }
    let link = NewPocCreatorIdentityLink {
        creator_identity_source: ev.creator_identity_source as i16,
        creator_identity_hash: ev.creator_identity_hash,
        wallet_address: ev.wallet,
        beneficiary_id: ev.beneficiary_id.clone(),
        linked_at_ms: ev.linked_at as i64,
        transaction_id: tx_id.to_string(),
        time: chrono::Utc::now(),
    };
    Some(vec![
        SocialEventRow::PocCreatorIdentityLink(link),
        username_beneficiary_audit_row(
            EVENT_TYPE_CREATOR_IDENTITY_WALLET_LINKED,
            Some(ev.beneficiary_id),
            None,
            data.clone(),
            tx_id,
            event_id,
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn test_username_beneficiary_claimed_bcs_fixture() -> Vec<u8> {
        crate::handlers::events::username_beneficiary_claimed_bcs_fixture()
    }

    #[test]
    fn username_beneficiary_provisioned_json_to_rows() {
        let data = json!({
            "beneficiary_id": "0xb1",
            "username": "alice",
            "creator_identity_source": 1,
            "creator_identity_hash": "0xabc",
            "required_x_handle": "alice_x",
            "beneficiary_address": "0xba",
            "vault_id": "0xv1",
            "provisioned_by": "0xadmin",
            "provisioned_at": 1000
        });
        let rows =
            process_username_beneficiary_provisioned_event(&data, "tx:0", "tx").expect("rows");
        assert_eq!(rows.len(), 2);
        assert!(matches!(rows[0], SocialEventRow::PocUsernameBeneficiary(_)));
        assert!(matches!(
            rows[1],
            SocialEventRow::PocUsernameBeneficiaryEvent(_)
        ));
    }

    #[test]
    fn username_beneficiary_claimed_on_chain_bcs_to_rows() {
        let bytes = test_username_beneficiary_claimed_bcs_fixture();
        let json = crate::handlers::events::parse_event_contents(
            "poc_username_beneficiary",
            "UsernameBeneficiaryClaimedEvent",
            &bytes,
        )
        .expect("parse claim event BCS");
        assert_eq!(json["username"], "pocub1782775058");
        let rows = handle_poc_event(
            "UsernameBeneficiaryClaimedEvent",
            &json,
            "6eXytqXku9NP5yQWcmc5irAjpGKrYspqQ679tgFCT3zU:4",
            None,
        )
        .expect("handler rows");
        assert_eq!(rows.len(), 2);
        assert!(matches!(
            rows[0],
            SocialEventRow::PocUsernameBeneficiaryClaimed { .. }
        ));
        assert!(matches!(
            rows[1],
            SocialEventRow::PocUsernameBeneficiaryEvent(_)
        ));
    }

    #[test]
    fn username_beneficiary_claim_with_existing_profile_reserves_username() {
        let data = json!({
            "beneficiary_id": "0xbe",
            "username": "creator",
            "profile_id": serde_json::Value::Null,
            "claimed_by": "0x0racle",
            "linked_wallet": "0xc1",
            "reserved_for": "0xc1",
            "oracle_evidence_hash": "0x",
            "claimed_at": 7
        });
        let rows = handle_poc_event("UsernameBeneficiaryClaimedEvent", &data, "tx:9", None)
            .expect("claim without profile must not be dropped");
        match &rows[0] {
            SocialEventRow::PocUsernameBeneficiaryClaimed {
                profile_id,
                linked_wallet,
                reserved_for,
                claimed_by,
                ..
            } => {
                assert!(profile_id.is_none());
                assert_eq!(linked_wallet, "0xc1");
                assert_eq!(reserved_for.as_deref(), Some("0xc1"));
                assert_eq!(claimed_by, "0x0racle");
            }
            _ => panic!("expected PocUsernameBeneficiaryClaimed"),
        }
    }

    #[test]
    fn reserved_username_adopt_and_release_rows() {
        let adopted = handle_poc_event(
            "ReservedUsernameAdoptedEvent",
            &json!({
                "beneficiary_id": "0xbe", "username": "creator", "old_username": "mainname",
                "profile_id": "0xp1", "wallet": "0xc1", "adopted_at": 8
            }),
            "tx:10",
            None,
        )
        .expect("adopt rows");
        assert!(matches!(
            &adopted[0],
            SocialEventRow::PocReservedUsernameAdopted { profile_id, .. } if profile_id == "0xp1"
        ));
        let released = handle_poc_event(
            "ReservedUsernameReleasedEvent",
            &json!({ "beneficiary_id": "0xbe", "username": "creator", "wallet": "0xc1", "released_at": 9 }),
            "tx:11",
            None,
        )
        .expect("release rows");
        assert!(matches!(
            &released[0],
            SocialEventRow::PocReservedUsernameReleased { .. }
        ));
    }

    #[test]
    fn vault_deposit_with_source_post_emits_tip_row() {
        let data = json!({
            "vault_id": "0xv",
            "beneficiary": "0xba",
            "coin_type": "0x2::myso::MYSO",
            "amount": 1000,
            "source_post_id": "0xpost",
            "timestamp": 500
        });
        let rows =
            process_poc_vault_deposit_event(&data, "tx:1", "tx", Some("0xtipper")).expect("rows");
        assert_eq!(rows.len(), 3);
        assert!(matches!(
            rows[0],
            SocialEventRow::PocBeneficiaryVaultDeposit { .. }
        ));
        match &rows[1] {
            SocialEventRow::Tip(tip) => {
                assert_eq!(tip.tipper, "0xtipper");
                assert_eq!(tip.recipient, "0xba");
                assert_eq!(tip.object_id, "0xpost");
                assert_eq!(tip.amount, 1000);
                assert!(tip.is_post);
            }
            _ => panic!("expected Tip row for PoC escrow deposit"),
        }
        assert!(matches!(rows[2], SocialEventRow::UnifiedRevenue(_)));
    }

    #[test]
    fn vault_deposit_with_source_post_has_no_tips_received_increment() {
        let data = json!({
            "vault_id": "0xv",
            "beneficiary": "0xba",
            "coin_type": "0x2::myso::MYSO",
            "amount": 1000,
            "source_post_id": "0xpost",
            "timestamp": 500
        });
        let rows =
            process_poc_vault_deposit_event(&data, "tx:1", "tx", Some("0xtipper")).expect("rows");
        assert!(!rows
            .iter()
            .any(|r| matches!(r, SocialEventRow::PostTipsReceivedIncrement { .. })));
    }

    #[test]
    fn spt_vault_deposit_updates_vault_without_creating_a_tip() {
        let data = json!({
            "vault_id": "0xv", "beneficiary": "0xba", "coin_type": "0x2::myso::MYSO",
            "amount": 1000, "source_post_id": "0xpost", "timestamp": 500
        });
        let rows = handle_poc_event(
            "PoCBeneficiaryVaultSptDepositEvent",
            &data,
            "tx:1",
            Some("0xtrader"),
        )
        .expect("SPT vault deposit rows");
        assert_eq!(rows.len(), 1);
        assert!(matches!(
            rows[0],
            SocialEventRow::PocBeneficiaryVaultDeposit { .. }
        ));
    }

    #[test]
    fn vault_claim_join_referral_sets_kind() {
        let data = json!({
            "vault_id": "0xv",
            "beneficiary": "0xba",
            "coin_type": "0x2::myso::MYSO",
            "referrer": "0xref",
            "treasury_amount": 10,
            "referrer_amount": 20,
            "beneficiary_amount": 70,
            "join_referral_applied": true,
            "timestamp": 500
        });
        let rows = process_poc_vault_claim_event(&data, "tx:1", "tx").expect("rows");
        assert_eq!(rows.len(), 2);
        match &rows[0] {
            SocialEventRow::PocBeneficiaryVaultClaimed {
                treasury_amount,
                referrer_amount,
                beneficiary_amount,
                claim_kind,
                ..
            } => {
                assert_eq!(claim_kind.as_deref(), Some(VAULT_CLAIM_KIND_JOIN_REFERRAL));
                let gross: i64 = (*treasury_amount as i128
                    + *referrer_amount as i128
                    + *beneficiary_amount as i128)
                    .try_into()
                    .expect("gross fits i64");
                assert_eq!(gross, 100);
            }
            _ => panic!("expected vault claim row"),
        }
    }
}

#[cfg(test)]
mod similarity_detected_tests {
    use super::{poc_similarity_detected, PocThresholds};

    #[test]
    fn score_at_or_above_default_threshold_is_detected() {
        let thresholds = PocThresholds::default();
        assert!(poc_similarity_detected(1, 95, &thresholds));
        assert!(poc_similarity_detected(1, 100, &thresholds));
    }

    #[test]
    fn score_below_threshold_not_detected() {
        let thresholds = PocThresholds::default();
        assert!(!poc_similarity_detected(1, 50, &thresholds));
        assert!(!poc_similarity_detected(1, 94, &thresholds));
    }

    #[test]
    fn per_media_type_threshold_selection() {
        let thresholds = PocThresholds {
            image_threshold: 90,
            video_threshold: 80,
            audio_threshold: 70,
        };
        assert!(poc_similarity_detected(2, 80, &thresholds));
        assert!(!poc_similarity_detected(2, 79, &thresholds));
        assert!(poc_similarity_detected(3, 70, &thresholds));
        assert!(!poc_similarity_detected(4, 100, &thresholds));
    }
}
