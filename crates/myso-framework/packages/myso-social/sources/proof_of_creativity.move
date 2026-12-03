// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

/// Proof of Creativity module for the MySocial network
/// Manages content originality verification through oracle analysis,
/// MediaAsset resolution, revenue redirection, and community dispute voting
///
/// **Revenue hierarchy (tips vs fee-split flows):**
/// - Tips enter the post pool with no platform/ecosystem skim; manifest splits only.
/// - SPT/trading flows take platform + ecosystem fees off gross, then manifest splits the post pool.
/// - `max_embedded_asset_redirect_bps` (PoC admin config) caps any one embedded source asset's share.
/// - Rights holders set `compensation_bps` on licenses in `0..max`; on-chain clamp wins at composition.
/// - Container denials restrict playback only — tips are never gated by media rights.

#[allow(duplicate_alias, unused_use, unused_const, unused_variable, lint(public_entry))]
module social_contracts::proof_of_creativity {
    use std::string::{Self, String};
    use std::option::{Self, Option};
    use std::vector;

    use myso::{
        object::{Self, UID, ID},
        tx_context::{Self, TxContext},
        clock::{Self, Clock},
        transfer,
        event,
        dynamic_field,
        table::{Self, Table},
        coin::{Self, Coin},
        balance::{Self, Balance}
    };
    use myso::myso::MYSO;
    use social_contracts::upgrade::{Self, UpgradeAdminCap};
    use social_contracts::profile::{Self, Profile, ProfileConfig, UsernameRegistry, EcosystemTreasury};
    use social_contracts::poc_vault::{Self as poc_vault, PoCBeneficiaryVault, PoCVaultDirectory};
    use social_contracts::poc_username_beneficiary::{
        Self as poc_username_beneficiary,
        PoCBeneficiaryAdminCap,
        PoCUsernameBeneficiary,
        PoCUsernameBeneficiaryDirectory,
        PoCUsernameBeneficiaryShard,
    };
    use social_contracts::media_asset::{
        Self as media_asset,
        BeneficiarySplit,
        Claim,
        CompositionAnalysis,
        MediaResolutionRequest,
        RevenueManifest,
        UsageGrant,
        MediaAsset,
        PendingDerivativeAsset,
        RightsResolutionTarget,
    };
    use social_contracts::license_template::{Self as license_template, LicenseInstance, LicenseTemplateVersion};
    use social_contracts::derivative_graph;
    use social_contracts::governance::{Self, GovernanceDAO, Proposal};
    use std::hash;

    /// Error codes
    const EUnauthorized: u64 = 0;
    const EInvalidThreshold: u64 = 2;
    const EPostNotFound: u64 = 3;
    const EInvalidMediaType: u64 = 7;
    const EInsufficientFunds: u64 = 9;
    const EWrongVersion: u64 = 11;
    const ENotOracle: u64 = 12;
    const EInvalidStakeAmount: u64 = 14;
    const EVotingNotActive: u64 = 15;
    const EVotingEnded: u64 = 16;
    const EAlreadyVoted: u64 = 17;
    const ENoVotesToResolve: u64 = 18;
    const EInvalidReasoning: u64 = 19;
    const EInvalidEvidenceUrls: u64 = 20;
    const EDisabled: u64 = 21;
    const ETooManyVotes: u64 = 22;
    const EDuplicateVoteRewardClaim: u64 = 23;
    const ENoTokenPoolForPost: u64 = 24;
    const EDisputeCapReached: u64 = 25;
    const EActiveProposalExists: u64 = 26;
    const ENoActiveProposal: u64 = 27;
    const EWrongProposal: u64 = 28;
    const EClaimsCommitmentMismatch: u64 = 29;
    const EInvalidClaimsCommitment: u64 = 30;
    const EInvalidGovernanceRegistry: u64 = 31;
    const EProposalNotApproved: u64 = 32;
    const EInvalidRightsTarget: u64 = 33;
    const EDisputeInProgress: u64 = 34;

    /// PoC governance proposal kinds (metadata `poc_proposal_kind`).
    const POC_PROPOSAL_KIND_GENERAL: u8 = 0;
    const POC_PROPOSAL_KIND_MEDIA_ASSET_RIGHTS: u8 = 1;

    /// Governance link cleared outcomes.
    const GOV_CLEAR_OUTCOME_IMPLEMENTED: u8 = 1;
    const GOV_CLEAR_OUTCOME_REJECTED: u8 = 2;

    /// `derivative_redirection_target` in analyze_and_update_post (similarity path only)
    const DERIVATIVE_TARGET_WALLET: u8 = 0;
    const DERIVATIVE_TARGET_ESCROW: u8 = 1;

    /// Aligns with post::POC_OUTCOME_*
    const OUTCOME_ORIGINAL: u8 = 1;
    const OUTCOME_DERIVATIVE_WALLET: u8 = 2;
    const OUTCOME_DERIVATIVE_ESCROW: u8 = 3;
    const OUTCOME_ROYALTY_FREE: u8 = 4;

    /// Aligns with post::POC_REDIRECT_* (treasury redirect removed — fees route via beneficiary vault + claim-time treasury bps)
    const REDIRECT_WALLET: u8 = 1;
    const REDIRECT_ESCROW: u8 = 2;
    const MEDIA_TYPE_IMAGE: u8 = 1;
    const MEDIA_TYPE_VIDEO: u8 = 2;
    const MEDIA_TYPE_AUDIO: u8 = 3;

    /// Dispute status constants
    const DISPUTE_STATUS_VOTING: u8 = 1;
    const DISPUTE_STATUS_RESOLVED_UPHELD: u8 = 2;  // Badge keeper wins
    const DISPUTE_STATUS_RESOLVED_OVERTURNED: u8 = 3;  // Challenger wins

    /// Vote option constants
    const VOTE_UPHOLD: u8 = 1;  // Keep original PoC decision
    const VOTE_OVERTURN: u8 = 2; // Overturn original PoC decision

    /// Configuration constants (default values)
    const DEFAULT_IMAGE_THRESHOLD: u64 = 95; // 0.95 as percentage (95/100)
    const DEFAULT_VIDEO_THRESHOLD: u64 = 95; // 0.95 as percentage
    const DEFAULT_AUDIO_THRESHOLD: u64 = 95; // 0.95 as percentage
    const DEFAULT_REVENUE_REDIRECT_PERCENTAGE: u64 = 100; // 100%
    /// Single dispute submission fee (previously split across dispute_cost + protocol fee).
    const DEFAULT_DISPUTE_COST: u64 = 5_000_000_000; // 5 MYSO
    const DEFAULT_MEDIA_ASSET_DISPUTE_COST: u64 = 10_000_000_000; // 10 MYSO
    const DEFAULT_MIN_VOTE_STAKE: u64 = 1_000_000_000; // 1 MYSO minimum to vote
    const DEFAULT_MAX_VOTE_STAKE: u64 = 100_000_000_000; // 100 MYSO maximum per vote
    const DEFAULT_VOTING_DURATION_MS: u64 = 7 * 24 * 60 * 60 * 1000; // 7 days
    const DEFAULT_MAX_VOTES_PER_DISPUTE: u64 = 10000; // Default maximum votes allowed per dispute
    /// Default protocol slice at vault claim (basis points)
    const DEFAULT_CLAIM_TREASURY_FEE_BPS: u64 = 100;
    /// Default max referrer slice of amount after treasury fee (basis points), applied only when referrer is `Some` at claim
    const DEFAULT_MAX_REFERRAL_BPS: u64 = 500;
    /// Default max redirect (as bps of gross traded) for VIDEO when infringement is detected on embedded audio only;
    /// converted to an integer percent 0-100 and then multiplied by the usual similarity delta ramp.
    const DEFAULT_VIDEO_EMBEDDED_AUDIO_REDIRECT_BPS: u64 = 3000;
    /// Default minimum total voting stake for round-1 disputes (`0` = quorum check disabled).
    const DEFAULT_DISPUTE_QUORUM_BASE_STAKE: u64 = 0;
    /// Default second-round fee multiplier (10000 bps = same as `dispute_cost`).
    const DEFAULT_SECOND_ROUND_FEE_MULTIPLIER_BPS: u64 = 10000;
    /// Default second-round quorum multiplier (10000 bps = same as round-1 quorum base).
    const DEFAULT_SECOND_ROUND_QUORUM_MULTIPLIER_BPS: u64 = 10000;
    /// Default one-time join-referral fee on first username-beneficiary vault claim (5%).
    const DEFAULT_USERNAME_BENEFICIARY_JOIN_REFERRAL_BPS: u64 = 500;
    const DEFAULT_MAX_POC_DISPUTES_PER_POST: u8 = 2;
    const DEFAULT_MAX_DISPUTES_PER_MEDIA_ASSET: u8 = 2;
    const DEFAULT_MIN_VAULT_DEPOSIT_AMOUNT: u64 = 1;
    const DEFAULT_MAX_EMBEDDED_ASSET_REDIRECT_BPS: u64 = 5000;
    const CLAIMS_COMMITMENT_BYTES: u64 = 32;
    const DISPUTE_ROUND_FIRST: u8 = 1;
    const DISPUTE_ROUND_SECOND: u8 = 2;
    /// Validation constants
    const MAX_REASONING_LENGTH: u64 = 5000; // Max characters for reasoning
    const MAX_EVIDENCE_URLS: u64 = 10; // Max number of evidence URLs

    /// Admin capability for Proof of Creativity system management
    public struct PoCAdminCap has key, store {
        id: UID,
    }

    /// Global configuration for Proof of Creativity system
    public struct PoCConfig has key {
        id: UID,
        /// Oracle address authorized to submit analysis results
        oracle_address: address,
        /// Similarity thresholds for different media types (stored as percentages 0-100)
        image_threshold: u64,
        video_threshold: u64,
        audio_threshold: u64,
        /// Percentage of revenue to redirect when similarity detected (0-100)
        revenue_redirect_percentage: u64,
        /// Cost to submit a dispute (paid to ecosystem treasury)
        dispute_cost: u64,
        /// Minimum stake amount required to vote on disputes
        min_vote_stake: u64,
        /// Maximum stake amount allowed per vote
        max_vote_stake: u64,
        /// Voting period duration in milliseconds (on-chain clock)
        voting_duration_ms: u64,
        /// Maximum length for reasoning text
        max_reasoning_length: u64,
        /// Maximum number of evidence URLs allowed
        max_evidence_urls: u64,
        /// Maximum number of votes allowed per dispute
        max_votes_per_dispute: u64,
        /// Shared PoC GovernanceDAO object ID (registry_type = 1)
        dispute_governance_registry_id: ID,
        /// Treasury fee (bps of gross) taken at vault claim
        claim_treasury_fee_bps: u64,
        /// Max referral fee (bps of post-treasury gross) when beneficiary supplies `Some(referrer)` at claim
        max_referral_bps: u64,
        /// Max redirect ceiling for VIDEO posts when only embedded audio matches (`embedded_audio_only_derivative`), in bps (0-10000)
        video_embedded_audio_redirect_bps: u64,
        /// Minimum total voting stake (`uphold` + `overturn`) for round 1 to count as full participation (`0` disables).
        dispute_quorum_base_stake: u64,
        /// Round-2 fee multiplier in bps; applied as `dispute_cost * bps / 10000`. Must be >= 10000.
        dispute_second_round_fee_multiplier_bps: u64,
        /// Round-2 quorum multiplier in bps; applied as `dispute_quorum_base_stake * bps / 10000`. Must be >= 10000.
        dispute_second_round_quorum_multiplier_bps: u64,
        /// One-time join-referral fee (bps of post-treasury gross) on first username-beneficiary vault claim.
        username_beneficiary_join_referral_bps: u64,
        /// Max successful dispute submissions per post (lifetime).
        max_disputes_per_post: u8,
        /// Minimum amount (per asset) accepted into a beneficiary vault deposit.
        min_vault_deposit_amount: u64,
        /// Treasury fee for submitting a media-asset rights governance dispute.
        media_asset_dispute_cost: u64,
        /// Lifetime cap on media-asset rights governance disputes per asset.
        max_disputes_per_media_asset: u8,
        /// Max bps any single embedded source asset may redirect from a post revenue pool (0-10000).
        max_embedded_asset_redirect_bps: u64,
        /// Version for upgrades
        version: u64,
    }

    /// Individual vote record in a dispute
    public struct Vote has store, copy, drop {
        /// Voter's address
        voter: address,
        /// Vote choice (VOTE_UPHOLD or VOTE_OVERTURN)
        vote_choice: u8,
        /// Amount of MySo staked with this vote
        stake_amount: u64,
        /// Vote timestamp in milliseconds (on-chain clock)
        voted_at: u64,
    }

    /// Dispute challenging a PoC badge or revenue redirection with community voting
    public struct PoCDispute has key {
        id: UID,
        /// Post being disputed
        post_id: address,
        /// Address that submitted the dispute (post owner)
        disputer: address,
        /// Type of dispute (challenging badge or redirection)
        dispute_type: u8, // 1=challenge badge, 2=challenge redirection
        /// Current status of dispute
        status: u8,
        /// Evidence or reasoning provided by disputer
        evidence: String,
        /// Dispute submission timestamp
        submitted_at: u64,
        /// Wall-clock ms when voting starts (inclusive)
        voting_start_ms: u64,
        /// Wall-clock ms when voting ends (inclusive)
        voting_end_ms: u64,
        /// All votes cast on this dispute
        votes: vector<Vote>,
        /// Total stake on uphold side
        uphold_stake: u64,
        /// Total stake on overturn side
        overturn_stake: u64,
        /// Mapping of voter addresses to prevent double voting
        voter_records: Table<address, bool>,
        /// Prevents double-claim of voting rewards after resolution
        voting_rewards_claimed: Table<address, bool>,
        /// Total reward pool from losing side (set after resolution)
        reward_pool: Balance<MYSO>,
        /// 1 = first dispute on post, 2 = second (final allowed).
        dispute_round: u8,
        /// Fee charged when this dispute was opened.
        effective_dispute_fee: u64,
        /// Minimum `uphold_stake + overturn_stake` for stake-weighted outcome (else default uphold).
        required_total_stake_quorum: u64,
        /// Version for upgrades
        version: u64,
    }

    /// Simplified registry to track PoC statistics
    public struct PoCRegistry has key {
        id: UID,
        /// Total badges issued
        total_badges_issued: u64,
        /// Total redirections created
        total_redirections_created: u64,
        /// Total disputes submitted
        total_disputes_submitted: u64,
        /// Total votes cast across all disputes
        total_votes_cast: u64,
        /// Version for upgrades
        version: u64,
    }

    // === Events ===

    /// Event emitted when a PoC dispute is submitted
    public struct PoCDisputeSubmittedEvent has copy, drop {
        dispute_id: address,
        post_id: address,
        disputer: address,
        dispute_type: u8,
        /// Fee paid (same as `effective_fee`).
        stake_amount: u64,
        dispute_round: u8,
        effective_fee: u64,
        required_total_stake_quorum: u64,
        post_poc_disputes_submitted_after: u8,
        voting_start_ms: u64,
        voting_end_ms: u64,
        /// Disputer evidence (duplicate of shared `PoCDispute`; for indexers/RPC consumption).
        evidence: String,
        timestamp: u64,
    }

    /// Event emitted when a vote is cast on a dispute
    public struct DisputeVoteCastEvent has copy, drop {
        dispute_id: address,
        voter: address,
        vote_choice: u8,
        stake_amount: u64,
        total_uphold_stake: u64,
        total_overturn_stake: u64,
        timestamp: u64,
    }

    /// Event emitted when a dispute is resolved
    public struct PoCDisputeResolvedEvent has copy, drop {
        dispute_id: address,
        post_id: address,
        resolution: u8, // upheld or overturned
        winning_side: u8, // VOTE_UPHOLD or VOTE_OVERTURN
        total_winning_stake: u64,
        total_losing_stake: u64,
        badge_revoked: bool,
        redirection_removed: bool,
        quorum_met: bool,
        post_poc_disputes_submitted: u8,
        timestamp: u64,
    }

    /// Event emitted when voting rewards are claimed
    public struct VotingRewardClaimedEvent has copy, drop {
        dispute_id: address,
        voter: address,
        original_stake: u64,
        reward_amount: u64,
        total_payout: u64,
        timestamp: u64,
    }

    /// Event emitted when PoC configuration is updated
    public struct PoCConfigUpdatedEvent has copy, drop {
        updated_by: address,
        oracle_address: address,
        image_threshold: u64,
        video_threshold: u64,
        audio_threshold: u64,
        revenue_redirect_percentage: u64,
        dispute_cost: u64,
        min_vote_stake: u64,
        max_vote_stake: u64,
        voting_duration_ms: u64,
        max_reasoning_length: u64,
        max_evidence_urls: u64,
        max_votes_per_dispute: u64,
        dispute_governance_registry_id: ID,
        claim_treasury_fee_bps: u64,
        max_referral_bps: u64,
        video_embedded_audio_redirect_bps: u64,
        dispute_quorum_base_stake: u64,
        dispute_second_round_fee_multiplier_bps: u64,
        dispute_second_round_quorum_multiplier_bps: u64,
        username_beneficiary_join_referral_bps: u64,
        max_disputes_per_post: u8,
        min_vault_deposit_amount: u64,
        media_asset_dispute_cost: u64,
        max_disputes_per_media_asset: u8,
        max_embedded_asset_redirect_bps: u64,
        timestamp: u64,
    }

    public struct MediaAssetRightsDisputeProposedEvent has copy, drop {
        media_asset_id: ID,
        proposal_id: ID,
        submitter: address,
        claims_commitment: vector<u8>,
        timestamp: u64,
        target_kind: u8,
        beneficiary_address: address,
        vault_id: Option<address>,
        username: Option<String>,
        identity_source: Option<u8>,
        identity_hash: Option<vector<u8>>,
    }

    public struct MediaAssetGovernanceProposalLinkedEvent has copy, drop {
        media_asset_id: ID,
        proposal_id: ID,
        timestamp: u64,
    }

    public struct MediaAssetGovernanceProposalClearedEvent has copy, drop {
        media_asset_id: ID,
        proposal_id: ID,
        outcome: u8,
        timestamp: u64,
    }

    /// Create admin capability for username beneficiary provisioning (bootstrap only).
    public(package) fun create_poc_beneficiary_admin_cap(ctx: &mut TxContext): PoCBeneficiaryAdminCap {
        poc_username_beneficiary::create_beneficiary_admin_cap(ctx)
    }

    // === Utility Functions ===

    fun mul_div_u64_loose(a: u64, b: u64, divisor: u64): u64 {
        assert!(divisor > 0, EInvalidThreshold);
        (((a as u128) * (b as u128)) / (divisor as u128)) as u64
    }

    /// Bootstrap initialization function - creates the PoC configuration and registry
    public(package) fun bootstrap_init(
        clock: &Clock,
        dispute_governance_registry_id: ID,
        ctx: &mut TxContext,
    ) {
        let sender = tx_context::sender(ctx);

        let config = PoCConfig {
            id: object::new(ctx),
            oracle_address: sender, // Initially set to deployer, should be updated
            image_threshold: DEFAULT_IMAGE_THRESHOLD,
            video_threshold: DEFAULT_VIDEO_THRESHOLD,
            audio_threshold: DEFAULT_AUDIO_THRESHOLD,
            revenue_redirect_percentage: DEFAULT_REVENUE_REDIRECT_PERCENTAGE,
            dispute_cost: DEFAULT_DISPUTE_COST,
            min_vote_stake: DEFAULT_MIN_VOTE_STAKE,
            max_vote_stake: DEFAULT_MAX_VOTE_STAKE,
            voting_duration_ms: DEFAULT_VOTING_DURATION_MS,
            max_reasoning_length: MAX_REASONING_LENGTH,
            max_evidence_urls: MAX_EVIDENCE_URLS,
            max_votes_per_dispute: DEFAULT_MAX_VOTES_PER_DISPUTE,
            dispute_governance_registry_id,
            claim_treasury_fee_bps: DEFAULT_CLAIM_TREASURY_FEE_BPS,
            max_referral_bps: DEFAULT_MAX_REFERRAL_BPS,
            video_embedded_audio_redirect_bps: DEFAULT_VIDEO_EMBEDDED_AUDIO_REDIRECT_BPS,
            dispute_quorum_base_stake: DEFAULT_DISPUTE_QUORUM_BASE_STAKE,
            dispute_second_round_fee_multiplier_bps: DEFAULT_SECOND_ROUND_FEE_MULTIPLIER_BPS,
            dispute_second_round_quorum_multiplier_bps: DEFAULT_SECOND_ROUND_QUORUM_MULTIPLIER_BPS,
            username_beneficiary_join_referral_bps: DEFAULT_USERNAME_BENEFICIARY_JOIN_REFERRAL_BPS,
            max_disputes_per_post: DEFAULT_MAX_POC_DISPUTES_PER_POST,
            min_vault_deposit_amount: DEFAULT_MIN_VAULT_DEPOSIT_AMOUNT,
            media_asset_dispute_cost: DEFAULT_MEDIA_ASSET_DISPUTE_COST,
            max_disputes_per_media_asset: DEFAULT_MAX_DISPUTES_PER_MEDIA_ASSET,
            max_embedded_asset_redirect_bps: DEFAULT_MAX_EMBEDDED_ASSET_REDIRECT_BPS,
            version: upgrade::current_version(),
        };

        // Emit event so indexer can populate poc_config table
        event::emit(PoCConfigUpdatedEvent {
            updated_by: sender,
            oracle_address: sender,
            image_threshold: DEFAULT_IMAGE_THRESHOLD,
            video_threshold: DEFAULT_VIDEO_THRESHOLD,
            audio_threshold: DEFAULT_AUDIO_THRESHOLD,
            revenue_redirect_percentage: DEFAULT_REVENUE_REDIRECT_PERCENTAGE,
            dispute_cost: DEFAULT_DISPUTE_COST,
            min_vote_stake: DEFAULT_MIN_VOTE_STAKE,
            max_vote_stake: DEFAULT_MAX_VOTE_STAKE,
            voting_duration_ms: DEFAULT_VOTING_DURATION_MS,
            max_reasoning_length: MAX_REASONING_LENGTH,
            max_evidence_urls: MAX_EVIDENCE_URLS,
            max_votes_per_dispute: DEFAULT_MAX_VOTES_PER_DISPUTE,
            dispute_governance_registry_id,
            claim_treasury_fee_bps: DEFAULT_CLAIM_TREASURY_FEE_BPS,
            max_referral_bps: DEFAULT_MAX_REFERRAL_BPS,
            video_embedded_audio_redirect_bps: DEFAULT_VIDEO_EMBEDDED_AUDIO_REDIRECT_BPS,
            dispute_quorum_base_stake: DEFAULT_DISPUTE_QUORUM_BASE_STAKE,
            dispute_second_round_fee_multiplier_bps: DEFAULT_SECOND_ROUND_FEE_MULTIPLIER_BPS,
            dispute_second_round_quorum_multiplier_bps: DEFAULT_SECOND_ROUND_QUORUM_MULTIPLIER_BPS,
            username_beneficiary_join_referral_bps: DEFAULT_USERNAME_BENEFICIARY_JOIN_REFERRAL_BPS,
            max_disputes_per_post: DEFAULT_MAX_POC_DISPUTES_PER_POST,
            min_vault_deposit_amount: DEFAULT_MIN_VAULT_DEPOSIT_AMOUNT,
            media_asset_dispute_cost: DEFAULT_MEDIA_ASSET_DISPUTE_COST,
            max_disputes_per_media_asset: DEFAULT_MAX_DISPUTES_PER_MEDIA_ASSET,
            max_embedded_asset_redirect_bps: DEFAULT_MAX_EMBEDDED_ASSET_REDIRECT_BPS,
            timestamp: clock::timestamp_ms(clock),
        });

        // Create and share PoC configuration
        transfer::share_object(config);
        
        // Create and share PoC registry
        transfer::share_object(
            PoCRegistry {
                id: object::new(ctx),
                total_badges_issued: 0,
                total_redirections_created: 0,
                total_disputes_submitted: 0,
                total_votes_cast: 0,
                version: upgrade::current_version(),
            }
        );
        poc_vault::bootstrap_init_directory(ctx);
        poc_username_beneficiary::bootstrap_init_directory(ctx);
    }

    /// Update PoC configuration (admin only)
    public entry fun update_poc_config(
        _: &PoCAdminCap,
        config: &mut PoCConfig,
        oracle_address: address,
        image_threshold: u64,
        video_threshold: u64,
        audio_threshold: u64,
        revenue_redirect_percentage: u64,
        dispute_cost: u64,
        min_vote_stake: u64,
        max_vote_stake: u64,
        voting_duration_ms: u64,
        max_reasoning_length: u64,
        max_evidence_urls: u64,
        max_votes_per_dispute: u64,
        claim_treasury_fee_bps: u64,
        max_referral_bps: u64,
        video_embedded_audio_redirect_bps: u64,
        dispute_quorum_base_stake: u64,
        dispute_second_round_fee_multiplier_bps: u64,
        dispute_second_round_quorum_multiplier_bps: u64,
        username_beneficiary_join_referral_bps: u64,
        max_disputes_per_post: u8,
        min_vault_deposit_amount: u64,
        media_asset_dispute_cost: u64,
        max_disputes_per_media_asset: u8,
        max_embedded_asset_redirect_bps: u64,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        assert_poc_config_version(config);
        // Admin capability verification is handled by type system
        
        // Validate thresholds (0-100)
        assert!(image_threshold <= 100, EInvalidThreshold);
        assert!(video_threshold <= 100, EInvalidThreshold);
        assert!(audio_threshold <= 100, EInvalidThreshold);
        assert!(revenue_redirect_percentage <= 100, EInvalidThreshold);
        assert!(
            claim_treasury_fee_bps <= 10000 &&
                max_referral_bps <= 10000 &&
                video_embedded_audio_redirect_bps <= 10000 &&
                username_beneficiary_join_referral_bps <= 10000 &&
                max_embedded_asset_redirect_bps <= 10000,
            EInvalidThreshold
        );

        // Validate voting parameters
        assert!(min_vote_stake > 0 && min_vote_stake <= max_vote_stake, EInvalidStakeAmount);
        assert!(voting_duration_ms > 0, EInvalidThreshold);

        // Validate reasoning and evidence URL parameters
        assert!(max_reasoning_length > 0, EInvalidThreshold);
        assert!(max_evidence_urls > 0, EInvalidThreshold);
        assert!(max_votes_per_dispute > 0, EInvalidThreshold);
        assert!(dispute_second_round_fee_multiplier_bps >= 10000, EInvalidThreshold);
        assert!(dispute_second_round_quorum_multiplier_bps >= 10000, EInvalidThreshold);
        assert!(max_disputes_per_post > 0, EInvalidThreshold);
        assert!(max_disputes_per_media_asset > 0, EInvalidThreshold);
        assert!(media_asset_dispute_cost > 0, EInvalidThreshold);
        assert!(min_vault_deposit_amount > 0, EInvalidThreshold);

        // Update configuration
        config.oracle_address = oracle_address;
        config.image_threshold = image_threshold;
        config.video_threshold = video_threshold;
        config.audio_threshold = audio_threshold;
        config.revenue_redirect_percentage = revenue_redirect_percentage;
        config.dispute_cost = dispute_cost;
        config.min_vote_stake = min_vote_stake;
        config.max_vote_stake = max_vote_stake;
        config.voting_duration_ms = voting_duration_ms;
        config.max_reasoning_length = max_reasoning_length;
        config.max_evidence_urls = max_evidence_urls;
        config.max_votes_per_dispute = max_votes_per_dispute;
        config.claim_treasury_fee_bps = claim_treasury_fee_bps;
        config.max_referral_bps = max_referral_bps;
        config.video_embedded_audio_redirect_bps = video_embedded_audio_redirect_bps;
        config.dispute_quorum_base_stake = dispute_quorum_base_stake;
        config.dispute_second_round_fee_multiplier_bps = dispute_second_round_fee_multiplier_bps;
        config.dispute_second_round_quorum_multiplier_bps = dispute_second_round_quorum_multiplier_bps;
        config.username_beneficiary_join_referral_bps = username_beneficiary_join_referral_bps;
        config.max_disputes_per_post = max_disputes_per_post;
        config.min_vault_deposit_amount = min_vault_deposit_amount;
        config.media_asset_dispute_cost = media_asset_dispute_cost;
        config.max_disputes_per_media_asset = max_disputes_per_media_asset;
        config.max_embedded_asset_redirect_bps = max_embedded_asset_redirect_bps;

        // Emit configuration update event
        event::emit(PoCConfigUpdatedEvent {
            updated_by: tx_context::sender(ctx),
            oracle_address,
            image_threshold,
            video_threshold,
            audio_threshold,
            revenue_redirect_percentage,
            dispute_cost,
            min_vote_stake,
            max_vote_stake,
            voting_duration_ms,
            max_reasoning_length,
            max_evidence_urls,
            max_votes_per_dispute,
            dispute_governance_registry_id: config.dispute_governance_registry_id,
            claim_treasury_fee_bps,
            max_referral_bps,
            video_embedded_audio_redirect_bps,
            dispute_quorum_base_stake,
            dispute_second_round_fee_multiplier_bps,
            dispute_second_round_quorum_multiplier_bps,
            username_beneficiary_join_referral_bps,
            max_disputes_per_post,
            min_vault_deposit_amount,
            media_asset_dispute_cost,
            max_disputes_per_media_asset,
            max_embedded_asset_redirect_bps,
            timestamp: clock::timestamp_ms(clock),
        });
    }

    public fun max_embedded_asset_redirect_bps(config: &PoCConfig): u64 {
        config.max_embedded_asset_redirect_bps
    }

    public fun media_asset_dispute_cost(config: &PoCConfig): u64 {
        config.media_asset_dispute_cost
    }

    public fun max_disputes_per_media_asset(config: &PoCConfig): u8 {
        config.max_disputes_per_media_asset
    }

    public(package) fun max_disputes_per_media_asset_package(config: &PoCConfig): u8 {
        config.max_disputes_per_media_asset
    }

    public(package) fun max_disputes_per_post(config: &PoCConfig): u8 {
        config.max_disputes_per_post
    }

    public(package) fun min_vault_deposit_amount(config: &PoCConfig): u64 {
        config.min_vault_deposit_amount
    }

    /// Settle an SPT trade's creator-fee slices using the authoritative vault policy.
    /// Kept here to avoid the existing PoC -> SPT module dependency becoming cyclic.
    /// The caller cannot lower the configured deposit minimum or redirect a beneficiary.
    public fun settle_spt_creator_fee_vault(
        settlement: &mut social_contracts::social_proof_tokens::CreatorFeeSettlement,
        config: &PoCConfig,
        vault: &mut social_contracts::poc_vault::PoCBeneficiaryVault,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        assert!(config.version == upgrade::current_version(), EWrongVersion);
        social_contracts::social_proof_tokens::settle_creator_fee_vault(
            settlement, config.min_vault_deposit_amount, vault, clock, ctx
        );
    }

    public fun dispute_governance_registry_id(config: &PoCConfig): ID {
        config.dispute_governance_registry_id
    }

    fun assert_poc_config_version(config: &PoCConfig) {
        assert!(config.version == upgrade::current_version(), EWrongVersion);
    }

    fun assert_poc_registry_version(registry: &PoCRegistry) {
        assert!(registry.version == upgrade::current_version(), EWrongVersion);
    }

    fun assert_poc_dispute_version(dispute: &PoCDispute) {
        assert!(dispute.version == upgrade::current_version(), EWrongVersion);
    }

    /// Provision a username beneficiary vault for an off-platform creator (admin only).
    public entry fun create_username_beneficiary(
        _: &PoCBeneficiaryAdminCap,
        directory: &mut PoCUsernameBeneficiaryDirectory,
        shard: &mut PoCUsernameBeneficiaryShard,
        vault_directory: &mut PoCVaultDirectory,
        username_registry: &mut UsernameRegistry,
        username: vector<u8>,
        identity_source: u8,
        identity_hash: vector<u8>,
        required_x_handle: vector<u8>,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        poc_username_beneficiary::assert_directory_version(directory);
        poc_username_beneficiary::assert_shard_version(shard);
        poc_vault::assert_vault_directory_version(vault_directory);
        poc_username_beneficiary::create_username_beneficiary(
            directory,
            shard,
            vault_directory,
            username_registry,
            username,
            identity_source,
            identity_hash,
            required_x_handle,
            clock,
            ctx,
        );
    }

    /// End an active username beneficiary provision (admin only).
    public entry fun end_username_beneficiary(
        _: &PoCBeneficiaryAdminCap,
        directory: &mut PoCUsernameBeneficiaryDirectory,
        shard: &mut PoCUsernameBeneficiaryShard,
        username_registry: &mut UsernameRegistry,
        beneficiary: &mut PoCUsernameBeneficiary,
        vault: &mut PoCBeneficiaryVault,
        treasury: &EcosystemTreasury,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        poc_username_beneficiary::assert_directory_version(directory);
        poc_username_beneficiary::assert_shard_version(shard);
        poc_username_beneficiary::assert_beneficiary_version(beneficiary);
        poc_vault::assert_vault_version(vault);
        poc_username_beneficiary::end_username_beneficiary(
            directory,
            shard,
            username_registry,
            beneficiary,
            vault,
            treasury,
            clock,
            ctx,
        );
    }

    /// Oracle-verified claim of a provisioned username beneficiary.
    public entry fun claim_username_beneficiary(
        config: &PoCConfig,
        profile_config: &ProfileConfig,
        directory: &mut PoCUsernameBeneficiaryDirectory,
        shard: &mut PoCUsernameBeneficiaryShard,
        username_registry: &mut UsernameRegistry,
        memory_registry: &mut social_contracts::memory::MemoryRegistry,
        ai_credit_config: &mut social_contracts::ai_credit::AiCreditConfig,
        beneficiary: &mut PoCUsernameBeneficiary,
        evidence_hash: vector<u8>,
        attested_x_handle: vector<u8>,
        display_name: vector<u8>,
        bio: vector<u8>,
        profile_picture_url: vector<u8>,
        cover_photo_url: vector<u8>,
        wallet: address,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        assert_poc_config_version(config);
        poc_username_beneficiary::assert_directory_version(directory);
        poc_username_beneficiary::assert_shard_version(shard);
        poc_username_beneficiary::assert_beneficiary_version(beneficiary);
        assert!(is_authorized_oracle(config, tx_context::sender(ctx)), ENotOracle);
        poc_username_beneficiary::claim_username_beneficiary(
            directory,
            shard,
            username_registry,
            profile_config,
            memory_registry,
            ai_credit_config,
            beneficiary,
            evidence_hash,
            attested_x_handle,
            display_name,
            bio,
            profile_picture_url,
            cover_photo_url,
            wallet,
            clock,
            ctx,
        );
    }

    /// The creator wallet the username was reserved for (claim found an existing profile)
    /// moves it onto that profile. Signed by the creator; no oracle involvement.
    public entry fun adopt_reserved_username(
        shard: &mut PoCUsernameBeneficiaryShard,
        username_registry: &mut UsernameRegistry,
        beneficiary: &mut PoCUsernameBeneficiary,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        poc_username_beneficiary::adopt_reserved_username(
            shard, username_registry, beneficiary, clock, ctx,
        );
    }

    /// The reserved creator wallet keeps its current username and frees the reserved one.
    public entry fun release_reserved_username(
        shard: &mut PoCUsernameBeneficiaryShard,
        username_registry: &mut UsernameRegistry,
        beneficiary: &mut PoCUsernameBeneficiary,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        poc_username_beneficiary::release_reserved_username(
            shard, username_registry, beneficiary, clock, ctx,
        );
    }

    /// A trusted PoC oracle records a verified identity's requested beneficiary.
    /// The new wallet must separately accept before the oracle can complete a claim.
    public entry fun propose_username_beneficiary_transfer(
        config: &PoCConfig,
        beneficiary: &mut PoCUsernameBeneficiary,
        recipient: address,
        evidence_hash: vector<u8>,
        attested_x_handle: vector<u8>,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_poc_config_version(config);
        poc_username_beneficiary::assert_beneficiary_version(beneficiary);
        assert!(is_authorized_oracle(config, tx_context::sender(ctx)), ENotOracle);
        poc_username_beneficiary::propose_transfer(
            beneficiary, recipient, evidence_hash, attested_x_handle, clock, ctx,
        );
    }

    /// The proposed recipient accepts the verified identity transfer with their wallet.
    public entry fun accept_username_beneficiary_transfer(
        beneficiary: &mut PoCUsernameBeneficiary,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        poc_username_beneficiary::assert_beneficiary_version(beneficiary);
        poc_username_beneficiary::accept_transfer(beneficiary, clock, ctx);
    }

    /// Claim vault balance for a username-beneficiary-linked creator wallet (one-time join referral on first claim).
    public entry fun claim_username_beneficiary_vault_balance<T>(
        config: &PoCConfig,
        directory: &PoCUsernameBeneficiaryDirectory,
        beneficiary: &mut PoCUsernameBeneficiary,
        treasury: &EcosystemTreasury,
        vault: &mut PoCBeneficiaryVault,
        join_referrer: Option<address>,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        assert_poc_config_version(config);
        poc_username_beneficiary::assert_directory_version(directory);
        poc_username_beneficiary::assert_beneficiary_version(beneficiary);
        poc_vault::assert_vault_version(vault);
        poc_username_beneficiary::claim_username_beneficiary_vault_balance<T>(
            config.claim_treasury_fee_bps,
            config.username_beneficiary_join_referral_bps,
            directory,
            beneficiary,
            treasury,
            vault,
            join_referrer,
            clock,
            ctx,
        );
    }

    /// Poster reusing their own corpus match is not a derivative; skip redirect/vault paths.
    #[test_only]
    fun clear_self_match_original_creator(
        post_owner: address,
        mut original_creator: Option<address>,
    ): Option<address> {
        if (option::is_some(&original_creator)) {
            let oc = *option::borrow(&original_creator);
            if (oc == post_owner) {
                original_creator = option::none();
            };
        };
        original_creator
    }

    /// Oracle validates post composition, pins asset versions, and stores creator-attributable manifest.
    fun run_analyze_post_composition(
        config: &PoCConfig,
        registry: &mut PoCRegistry,
        vault_directory: &mut PoCVaultDirectory,
        post: &mut social_contracts::post::Post,
        composition_status: u8,
        _monetization_status: u8,
        analysis: CompositionAnalysis,
        mut manifest: Option<RevenueManifest>,
        reasoning: Option<String>,
        evidence_urls: Option<vector<String>>,
        contains_derivatives: bool,
        contains_unresolved_assets: bool,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        assert_poc_config_version(config);
        assert_poc_registry_version(registry);
        poc_vault::assert_vault_directory_version(vault_directory);
        let caller = tx_context::sender(ctx);
        assert!(caller == config.oracle_address, ENotOracle);
        // The result under a staked dispute must not change while people are voting on it.
        assert!(social_contracts::post::open_composition_disputes(post) == 0, EDisputeInProgress);
        let timestamp = clock::timestamp_ms(clock);
        let post_id = social_contracts::post::get_id_address(post);

        if (option::is_some(&reasoning)) {
            let reasoning_val = option::borrow(&reasoning);
            assert!(string::length(reasoning_val) <= config.max_reasoning_length, EInvalidReasoning);
        };
        if (option::is_some(&evidence_urls)) {
            let urls = option::borrow(&evidence_urls);
            assert!(vector::length(urls) <= config.max_evidence_urls, EInvalidEvidenceUrls);
        };

        assert!(
            media_asset::composition_analysis_matches_assets(
                &analysis,
                social_contracts::post::media_asset_ids(post),
            ),
            EPostNotFound,
        );

        if (option::is_some(&manifest)) {
            let unwrapped = option::extract(&mut manifest);
            let clamped = media_asset::clamp_manifest_embedded_redirect_cap(
                unwrapped,
                config.max_embedded_asset_redirect_bps,
            );
            media_asset::validate_revenue_manifest(&clamped);
            manifest = option::some(clamped);
            let entries = media_asset::manifest_entries(option::borrow(&manifest));
            let len = vector::length(entries);
            let mut i = 0;
            while (i < len) {
                let e = vector::borrow(entries, i);
                if (media_asset::manifest_entry_payout_mode(e) == media_asset::payout_escrow()) {
                    let _ = poc_vault::ensure_beneficiary_vault(
                        vault_directory,
                        media_asset::manifest_entry_beneficiary(e),
                        ctx,
                    );
                };
                i = i + 1;
            };
        };

        let derived_monetization =
            media_asset::derive_monetization_status_from_manifest(&manifest);

        let badge = media_asset::new_composition_badge_snapshot(
            timestamp,
            caller,
            reasoning,
            evidence_urls,
            contains_derivatives,
            contains_unresolved_assets,
        );

        // Re-runs (late clips, post-dispute retries) must not inflate registry stats.
        let first_result = option::is_none(social_contracts::post::composition_badge(post));

        social_contracts::post::set_composition_result(
            post,
            composition_status,
            derived_monetization,
            badge,
            analysis,
            manifest,
        );

        if (first_result) {
            if (derived_monetization == media_asset::monetization_enabled()) {
                registry.total_redirections_created = registry.total_redirections_created + 1;
            } else if (composition_status == media_asset::composition_verified()) {
                registry.total_badges_issued = registry.total_badges_issued + 1;
            };
        };

        media_asset::emit_post_composition_analyzed(
            post_id,
            composition_status,
            derived_monetization,
            contains_derivatives,
            contains_unresolved_assets,
            timestamp,
        );
    }

    /// Public wrapper: oracle mints or links a canonical MediaAsset after resolution.
    public fun finalize_media_asset(
        config: &PoCConfig,
        request: MediaResolutionRequest,
        link_to_existing_id: Option<ID>,
        originality_status: u8,
        lineage_parent_id: Option<ID>,
        asset_kind: u8,
        related_work_id: Option<ID>,
        claims: vector<Claim>,
        usage_grants: vector<UsageGrant>,
        beneficiary_splits: vector<BeneficiarySplit>,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        media_asset::finalize_media_asset(
            config.oracle_address,
            request,
            link_to_existing_id,
            originality_status,
            lineage_parent_id,
            asset_kind,
            related_work_id,
            claims,
            usage_grants,
            beneficiary_splits,
            config.max_embedded_asset_redirect_bps,
            clock,
            ctx,
        );
    }

    /// `finalize_media_asset` with claims, grants, and splits as parallel primitive vectors.
    public fun finalize_media_asset_from_parts(
        config: &PoCConfig,
        request: MediaResolutionRequest,
        link_to_existing_id: Option<ID>,
        originality_status: u8,
        lineage_parent_id: Option<ID>,
        asset_kind: u8,
        related_work_id: Option<ID>,
        claim_types: vector<u8>,
        claimants: vector<address>,
        claim_asset_ids: vector<Option<ID>>,
        rights_masks: vector<u64>,
        claim_scopes: vector<u8>,
        verification_statuses: vector<u8>,
        evidence_commitments: vector<Option<vector<u8>>>,
        usage_classes: vector<u8>,
        granted_rights: vector<u64>,
        license_types: vector<u8>,
        compensation_types: vector<u8>,
        compensation_bps: vector<u64>,
        attribution_required: vector<bool>,
        derivatives_permitted: vector<bool>,
        commercial_use_permitted: vector<bool>,
        effective_from: vector<u64>,
        expires_at: vector<Option<u64>>,
        revocable: vector<bool>,
        split_beneficiaries: vector<address>,
        split_share_bps: vector<u64>,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        let (claims, usage_grants) = rights_lists_from_parts(
            claim_types,
            claimants,
            claim_asset_ids,
            rights_masks,
            claim_scopes,
            verification_statuses,
            evidence_commitments,
            usage_classes,
            granted_rights,
            license_types,
            compensation_types,
            compensation_bps,
            attribution_required,
            derivatives_permitted,
            commercial_use_permitted,
            effective_from,
            expires_at,
            revocable,
        );
        finalize_media_asset(
            config,
            request,
            link_to_existing_id,
            originality_status,
            lineage_parent_id,
            asset_kind,
            related_work_id,
            claims,
            usage_grants,
            media_asset::beneficiary_splits_from_parts(split_beneficiaries, split_share_bps),
            clock,
            ctx,
        );
    }

    fun rights_lists_from_parts(
        claim_types: vector<u8>,
        claimants: vector<address>,
        claim_asset_ids: vector<Option<ID>>,
        rights_masks: vector<u64>,
        claim_scopes: vector<u8>,
        verification_statuses: vector<u8>,
        evidence_commitments: vector<Option<vector<u8>>>,
        usage_classes: vector<u8>,
        granted_rights: vector<u64>,
        license_types: vector<u8>,
        compensation_types: vector<u8>,
        compensation_bps: vector<u64>,
        attribution_required: vector<bool>,
        derivatives_permitted: vector<bool>,
        commercial_use_permitted: vector<bool>,
        effective_from: vector<u64>,
        expires_at: vector<Option<u64>>,
        revocable: vector<bool>,
    ): (vector<Claim>, vector<UsageGrant>) {
        (
            media_asset::claims_from_parts(
                claim_types,
                claimants,
                claim_asset_ids,
                rights_masks,
                claim_scopes,
                verification_statuses,
                evidence_commitments,
            ),
            media_asset::usage_grants_from_parts(
                usage_classes,
                granted_rights,
                license_types,
                compensation_types,
                compensation_bps,
                attribution_required,
                derivatives_permitted,
                commercial_use_permitted,
                effective_from,
                expires_at,
                revocable,
            ),
        )
    }

    /// Public wrapper: oracle replaces verified claims on an existing asset (dispute/provenance).
    public fun oracle_update_media_asset_claims(
        config: &PoCConfig,
        asset: &mut media_asset::MediaAsset,
        claims: vector<Claim>,
        usage_grants: vector<UsageGrant>,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        media_asset::oracle_update_media_asset_claims(
            config.oracle_address,
            asset,
            claims,
            usage_grants,
            config.max_embedded_asset_redirect_bps,
            clock,
            ctx,
        );
    }

    /// `oracle_update_media_asset_claims` with claims and grants as parallel primitive vectors.
    public fun oracle_update_media_asset_claims_from_parts(
        config: &PoCConfig,
        asset: &mut media_asset::MediaAsset,
        claim_types: vector<u8>,
        claimants: vector<address>,
        claim_asset_ids: vector<Option<ID>>,
        rights_masks: vector<u64>,
        claim_scopes: vector<u8>,
        verification_statuses: vector<u8>,
        evidence_commitments: vector<Option<vector<u8>>>,
        usage_classes: vector<u8>,
        granted_rights: vector<u64>,
        license_types: vector<u8>,
        compensation_types: vector<u8>,
        compensation_bps: vector<u64>,
        attribution_required: vector<bool>,
        derivatives_permitted: vector<bool>,
        commercial_use_permitted: vector<bool>,
        effective_from: vector<u64>,
        expires_at: vector<Option<u64>>,
        revocable: vector<bool>,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        let (claims, usage_grants) = rights_lists_from_parts(
            claim_types, claimants, claim_asset_ids, rights_masks, claim_scopes,
            verification_statuses, evidence_commitments, usage_classes, granted_rights,
            license_types, compensation_types, compensation_bps, attribution_required,
            derivatives_permitted, commercial_use_permitted, effective_from, expires_at, revocable,
        );
        oracle_update_media_asset_claims(config, asset, claims, usage_grants, clock, ctx);
    }

    fun assert_poc_governance_registry(config: &PoCConfig, registry: &GovernanceDAO) {
        assert!(
            governance::registry_type(registry) == governance::proposal_type_proof_of_creativity_value(),
            EInvalidGovernanceRegistry,
        );
        assert!(
            object::id(registry) == config.dispute_governance_registry_id,
            EInvalidGovernanceRegistry,
        );
    }

    fun assert_valid_claims_commitment(claims_commitment: &vector<u8>) {
        assert!(vector::length(claims_commitment) == CLAIMS_COMMITMENT_BYTES, EInvalidClaimsCommitment);
    }

    fun ensure_rights_dispute_metadata(metadata_json: Option<String>): Option<String> {
        if (option::is_some(&metadata_json)) {
            metadata_json
        } else {
            option::some(string::utf8(b"{\"poc_proposal_kind\":1}"))
        }
    }

    fun wallet_rights_target(beneficiary: address): RightsResolutionTarget {
        media_asset::new_rights_target(
            media_asset::rights_target_kind_wallet(),
            beneficiary,
            option::none(),
            option::none(),
            option::none(),
            option::none(),
        )
    }

    fun bind_claims_to_beneficiary(claims: &vector<Claim>, beneficiary: address) {
        media_asset::assert_economics_claimants_bound(claims, beneficiary);
    }

    fun finish_rights_dispute_submit(
        config: &PoCConfig,
        registry: &mut GovernanceDAO,
        treasury: &EcosystemTreasury,
        asset: &mut MediaAsset,
        title: String,
        description: String,
        claims_commitment: vector<u8>,
        target: RightsResolutionTarget,
        evidence_urls: Option<vector<String>>,
        metadata_json: Option<String>,
        payment: &mut Coin<MYSO>,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        assert_poc_config_version(config);
        assert_poc_governance_registry(config, registry);
        assert_valid_claims_commitment(&claims_commitment);
        media_asset::assert_registered_asset(asset);

        let total_fee = config.media_asset_dispute_cost + governance::proposal_submission_cost(registry);
        assert!(coin::value(payment) >= total_fee, EInsufficientFunds);

        if (option::is_some(&evidence_urls)) {
            assert!(
                vector::length(option::borrow(&evidence_urls)) <= config.max_evidence_urls,
                EInvalidEvidenceUrls,
            );
        };

        let dispute_fee = coin::split(payment, config.media_asset_dispute_cost, ctx);
        transfer::public_transfer(dispute_fee, profile::get_treasury_address(treasury));

        let asset_id = object::id(asset);
        let submitter = tx_context::sender(ctx);
        let metadata_json = ensure_rights_dispute_metadata(metadata_json);
        let proposal_id = governance::submit_poc_proposal_and_return_id(
            registry,
            title,
            description,
            asset_id,
            metadata_json,
            payment,
            clock,
            ctx,
        );

        media_asset::link_rights_proposal(
            asset,
            proposal_id,
            claims_commitment,
            config.max_disputes_per_media_asset,
            target,
        );

        let now = clock::timestamp_ms(clock);
        event::emit(MediaAssetRightsDisputeProposedEvent {
            media_asset_id: asset_id,
            proposal_id,
            submitter,
            claims_commitment,
            timestamp: now,
            target_kind: media_asset::rights_target_kind(&target),
            beneficiary_address: media_asset::rights_target_beneficiary(&target),
            vault_id: media_asset::rights_target_vault_id(&target),
            username: media_asset::rights_target_username(&target),
            identity_source: media_asset::rights_target_identity_source(&target),
            identity_hash: media_asset::rights_target_identity_hash(&target),
        });
        event::emit(MediaAssetGovernanceProposalLinkedEvent {
            media_asset_id: asset_id,
            proposal_id,
            timestamp: now,
        });
    }

    fun submit_resolved_rights_dispute(
        config: &PoCConfig,
        registry: &mut GovernanceDAO,
        treasury: &EcosystemTreasury,
        asset: &mut MediaAsset,
        title: String,
        description: String,
        claims: vector<Claim>,
        usage_grants: vector<UsageGrant>,
        target: RightsResolutionTarget,
        evidence_urls: Option<vector<String>>,
        metadata_json: Option<String>,
        payment: &mut Coin<MYSO>,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        bind_claims_to_beneficiary(&claims, media_asset::rights_target_beneficiary(&target));
        let commitment = media_asset::compute_rights_resolution_commitment(&claims, &usage_grants, &target);
        finish_rights_dispute_submit(
            config,
            registry,
            treasury,
            asset,
            title,
            description,
            commitment,
            target,
            evidence_urls,
            metadata_json,
            payment,
            clock,
            ctx,
        );
    }

    /// Submit a media-asset rights dispute to the PoC GovernanceDAO.
    /// Kind 0 (wallet). Commitment must be `RightsResolutionBundle` with `target_kind = 0`
    /// and `beneficiary_address` equal to the sole claim claimant. Claims are checked at implement.
    public entry fun submit_media_asset_rights_dispute_proposal(
        config: &PoCConfig,
        registry: &mut GovernanceDAO,
        treasury: &EcosystemTreasury,
        asset: &mut MediaAsset,
        title: String,
        description: String,
        claims_commitment: vector<u8>,
        evidence_urls: Option<vector<String>>,
        _related_post_id: Option<address>,
        metadata_json: Option<String>,
        payment: &mut Coin<MYSO>,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        let target = media_asset::new_rights_target(
            media_asset::rights_target_kind_wallet(),
            @0x0,
            option::none(),
            option::none(),
            option::none(),
            option::none(),
        );
        finish_rights_dispute_submit(
            config,
            registry,
            treasury,
            asset,
            title,
            description,
            claims_commitment,
            target,
            evidence_urls,
            metadata_json,
            payment,
            clock,
            ctx,
        );
    }

    /// Kind 1: existing `PoCBeneficiaryVault`. Claims must name `beneficiary_address(vault)`.
    public fun submit_media_asset_rights_dispute_for_beneficiary(
        config: &PoCConfig,
        registry: &mut GovernanceDAO,
        treasury: &EcosystemTreasury,
        asset: &mut MediaAsset,
        vault: &poc_vault::PoCBeneficiaryVault,
        title: String,
        description: String,
        claims: vector<Claim>,
        usage_grants: vector<UsageGrant>,
        evidence_urls: Option<vector<String>>,
        metadata_json: Option<String>,
        payment: &mut Coin<MYSO>,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        poc_vault::assert_vault_version(vault);
        let beneficiary = poc_vault::beneficiary_address(vault);
        let target = media_asset::new_rights_target(
            media_asset::rights_target_kind_vault(),
            beneficiary,
            option::some(object::id_to_address(&object::id(vault))),
            option::none(),
            option::none(),
            option::none(),
        );
        submit_resolved_rights_dispute(
            config, registry, treasury, asset, title, description,
            claims, usage_grants, target, evidence_urls, metadata_json, payment, clock, ctx,
        );
    }

    /// Kind 2 via an existing username-beneficiary. Does not lock the profile username.
    public fun submit_media_asset_rights_dispute_for_onchain_username(
        config: &PoCConfig,
        registry: &mut GovernanceDAO,
        treasury: &EcosystemTreasury,
        asset: &mut MediaAsset,
        directory: &PoCUsernameBeneficiaryDirectory,
        shard: &PoCUsernameBeneficiaryShard,
        beneficiary: &PoCUsernameBeneficiary,
        title: String,
        description: String,
        claims: vector<Claim>,
        usage_grants: vector<UsageGrant>,
        evidence_urls: Option<vector<String>>,
        metadata_json: Option<String>,
        payment: &mut Coin<MYSO>,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        poc_username_beneficiary::assert_directory_version(directory);
        poc_username_beneficiary::assert_shard_version(shard);
        poc_username_beneficiary::assert_beneficiary_version(beneficiary);
        let username = poc_username_beneficiary::username_beneficiary_username(beneficiary);
        poc_username_beneficiary::assert_shard_matches_username(shard, &username);
        let found = poc_username_beneficiary::lookup_beneficiary_id_by_username(shard, &username);
        assert!(option::is_some(&found), EInvalidRightsTarget);
        assert!(
            *option::borrow(&found) == object::id(beneficiary),
            EInvalidRightsTarget,
        );
        let target = media_asset::new_rights_target(
            media_asset::rights_target_kind_onchain_username(),
            poc_username_beneficiary::username_beneficiary_address(beneficiary),
            option::none(),
            option::some(username),
            option::none(),
            option::none(),
        );
        submit_resolved_rights_dispute(
            config, registry, treasury, asset, title, description,
            claims, usage_grants, target, evidence_urls, metadata_json, payment, clock, ctx,
        );
    }

    /// Kind 2 via a live profile when no username-beneficiary exists. Rejects if neither exists.
    public fun submit_media_asset_rights_dispute_for_profile_username(
        config: &PoCConfig,
        registry: &mut GovernanceDAO,
        treasury: &EcosystemTreasury,
        asset: &mut MediaAsset,
        shard: &PoCUsernameBeneficiaryShard,
        username_registry: &UsernameRegistry,
        profile: &Profile,
        username: vector<u8>,
        title: String,
        description: String,
        claims: vector<Claim>,
        usage_grants: vector<UsageGrant>,
        evidence_urls: Option<vector<String>>,
        metadata_json: Option<String>,
        payment: &mut Coin<MYSO>,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        poc_username_beneficiary::assert_shard_version(shard);
        let username = profile::canonical_registry_username_from_bytes(username);
        poc_username_beneficiary::assert_shard_matches_username(shard, &username);
        let existing = poc_username_beneficiary::lookup_beneficiary_id_by_username(shard, &username);
        assert!(option::is_none(&existing), EInvalidRightsTarget);
        let profile_id = profile::lookup_profile_by_username(username_registry, username);
        assert!(option::is_some(&profile_id), EInvalidRightsTarget);
        assert!(
            *option::borrow(&profile_id) == object::id_to_address(&object::id(profile)),
            EInvalidRightsTarget,
        );
        let target = media_asset::new_rights_target(
            media_asset::rights_target_kind_onchain_username(),
            profile::get_owner(profile),
            option::none(),
            option::some(username),
            option::none(),
            option::none(),
        );
        submit_resolved_rights_dispute(
            config, registry, treasury, asset, title, description,
            claims, usage_grants, target, evidence_urls, metadata_json, payment, clock, ctx,
        );
    }

    /// Kind 3. If the identity already has a username-beneficiary, commit that row.
    /// Otherwise commit `identity_beneficiary_address` and `x_{handle}` if that name is free.
    public fun submit_media_asset_rights_dispute_for_offchain_identity(
        config: &PoCConfig,
        registry: &mut GovernanceDAO,
        treasury: &EcosystemTreasury,
        asset: &mut MediaAsset,
        directory: &PoCUsernameBeneficiaryDirectory,
        shard: &PoCUsernameBeneficiaryShard,
        existing_beneficiary: &PoCUsernameBeneficiary,
        identity_source: u8,
        identity_hash: vector<u8>,
        _handle: vector<u8>,
        title: String,
        description: String,
        claims: vector<Claim>,
        usage_grants: vector<UsageGrant>,
        evidence_urls: Option<vector<String>>,
        metadata_json: Option<String>,
        payment: &mut Coin<MYSO>,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        poc_username_beneficiary::assert_directory_version(directory);
        poc_username_beneficiary::assert_shard_version(shard);
        let found = poc_username_beneficiary::lookup_beneficiary_id_by_identity(
            directory, identity_source, identity_hash,
        );
        assert!(option::is_some(&found), EInvalidRightsTarget);
        assert!(
            *option::borrow(&found) == object::id(existing_beneficiary),
            EInvalidRightsTarget,
        );
        let username = poc_username_beneficiary::username_beneficiary_username(existing_beneficiary);
        poc_username_beneficiary::assert_shard_matches_username(shard, &username);
        let target = media_asset::new_rights_target(
            media_asset::rights_target_kind_offchain(),
            poc_username_beneficiary::username_beneficiary_address(existing_beneficiary),
            option::none(),
            option::some(username),
            option::some(identity_source),
            option::some(identity_hash),
        );
        submit_resolved_rights_dispute(
            config, registry, treasury, asset, title, description,
            claims, usage_grants, target, evidence_urls, metadata_json, payment, clock, ctx,
        );
    }

    /// Kind 3 when `beneficiary_by_identity` has no row yet.
    public fun submit_media_asset_rights_dispute_for_new_offchain_identity(
        config: &PoCConfig,
        registry: &mut GovernanceDAO,
        treasury: &EcosystemTreasury,
        asset: &mut MediaAsset,
        directory: &PoCUsernameBeneficiaryDirectory,
        shard: &PoCUsernameBeneficiaryShard,
        username_registry: &UsernameRegistry,
        identity_source: u8,
        identity_hash: vector<u8>,
        handle: vector<u8>,
        title: String,
        description: String,
        claims: vector<Claim>,
        usage_grants: vector<UsageGrant>,
        evidence_urls: Option<vector<String>>,
        metadata_json: Option<String>,
        payment: &mut Coin<MYSO>,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        poc_username_beneficiary::assert_directory_version(directory);
        poc_username_beneficiary::assert_shard_version(shard);
        let found = poc_username_beneficiary::lookup_beneficiary_id_by_identity(
            directory, identity_source, identity_hash,
        );
        assert!(option::is_none(&found), EInvalidRightsTarget);
        let username = poc_username_beneficiary::namespaced_offchain_username(handle);
        poc_username_beneficiary::assert_shard_matches_username(shard, &username);
        assert!(
            profile::is_username_available(username_registry, username),
            EInvalidRightsTarget,
        );
        let beneficiary = poc_username_beneficiary::derived_identity_beneficiary_address(
            identity_source, identity_hash,
        );
        let target = media_asset::new_rights_target(
            media_asset::rights_target_kind_offchain(),
            beneficiary,
            option::none(),
            option::some(username),
            option::some(identity_source),
            option::some(identity_hash),
        );
        submit_resolved_rights_dispute(
            config, registry, treasury, asset, title, description,
            claims, usage_grants, target, evidence_urls, metadata_json, payment, clock, ctx,
        );
    }

    public entry fun clear_media_asset_rights_proposal_on_reject(
        config: &PoCConfig,
        registry: &GovernanceDAO,
        proposal: &Proposal,
        asset: &mut MediaAsset,
    ) {
        assert_poc_config_version(config);
        assert_poc_governance_registry(config, registry);
        assert!(
            governance::proposal_status(proposal) == governance::status_rejected_value(),
            EProposalNotApproved,
        );
        let proposal_id = object::id(proposal);
        media_asset::clear_rights_proposal_on_reject(asset, proposal_id);
    }

    public entry fun finalize_media_asset_rights_governance_proposal(
        config: &PoCConfig,
        registry: &mut GovernanceDAO,
        proposal: &mut Proposal,
        asset: &mut MediaAsset,
        ecosystem_treasury: &EcosystemTreasury,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        assert_poc_config_version(config);
        assert_poc_governance_registry(config, registry);
        governance::finalize_proposal(registry, proposal, ecosystem_treasury, clock, ctx);
        if (governance::proposal_status(proposal) == governance::status_rejected_value()) {
            clear_media_asset_rights_proposal_on_reject(config, registry, proposal, asset);
            let now = clock::timestamp_ms(clock);
            event::emit(MediaAssetGovernanceProposalClearedEvent {
                media_asset_id: object::id(asset),
                proposal_id: object::id(proposal),
                outcome: GOV_CLEAR_OUTCOME_REJECTED,
                timestamp: now,
            });
        };
    }

    fun assert_rights_resolution_commitment(
        asset: &MediaAsset,
        claims: &vector<Claim>,
        usage_grants: &vector<UsageGrant>,
        target: &RightsResolutionTarget,
    ) {
        let pending = media_asset::pending_claims_commitment(asset);
        let computed = media_asset::compute_rights_resolution_commitment(claims, usage_grants, target);
        assert!(pending == computed, EClaimsCommitmentMismatch);
    }

    fun apply_approved_rights_resolution(
        config: &PoCConfig,
        registry_gov: &mut GovernanceDAO,
        proposal: &mut Proposal,
        asset: &mut MediaAsset,
        beneficiary: address,
        claims: vector<Claim>,
        usage_grants: vector<UsageGrant>,
        reasoning: String,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        assert_poc_config_version(config);
        assert_poc_governance_registry(config, registry_gov);
        assert!(
            governance::proposal_status(proposal) == governance::status_approved_value(),
            EProposalNotApproved,
        );
        let reasoning_len = string::length(&reasoning);
        assert!(reasoning_len <= config.max_reasoning_length, EInvalidReasoning);
        bind_claims_to_beneficiary(&claims, beneficiary);

        let proposal_id = object::id(proposal);
        oracle_update_media_asset_claims(config, asset, claims, usage_grants, clock, ctx);
        media_asset::oracle_set_sole_beneficiary_split(
            config.oracle_address,
            asset,
            beneficiary,
            clock,
            ctx,
        );

        let submitter = governance::proposal_submitter(proposal);
        let bal = governance::mark_proposal_implemented_take_pool_poc_oracle(
            registry_gov,
            proposal,
            config.oracle_address,
            option::some(reasoning),
            clock,
            ctx,
        );
        let amount = balance::value(&bal);
        if (amount > 0) {
            transfer::public_transfer(coin::from_balance(bal, ctx), submitter);
        } else {
            balance::destroy_zero(bal);
        };

        media_asset::clear_rights_proposal_on_implement(asset, proposal_id);
        let now = clock::timestamp_ms(clock);
        event::emit(MediaAssetGovernanceProposalClearedEvent {
            media_asset_id: object::id(asset),
            proposal_id,
            outcome: GOV_CLEAR_OUTCOME_IMPLEMENTED,
            timestamp: now,
        });
    }

    /// Kind 0. Rebuilds the wallet target from the sole claimant and always writes splits.
    public fun implement_media_asset_rights_from_governance(
        config: &PoCConfig,
        registry_gov: &mut GovernanceDAO,
        proposal: &mut Proposal,
        asset: &mut MediaAsset,
        _treasury: &EcosystemTreasury,
        claims: vector<Claim>,
        usage_grants: vector<UsageGrant>,
        reasoning: String,
        _evidence_urls: Option<vector<String>>,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        let stored = media_asset::pending_rights_target(asset);
        assert!(
            media_asset::rights_target_kind(&stored) == media_asset::rights_target_kind_wallet(),
            EInvalidRightsTarget,
        );
        let beneficiary = media_asset::sole_economics_beneficiary(&claims);
        let target = wallet_rights_target(beneficiary);
        assert_rights_resolution_commitment(asset, &claims, &usage_grants, &target);
        apply_approved_rights_resolution(
            config, registry_gov, proposal, asset, beneficiary,
            claims, usage_grants, reasoning, clock, ctx,
        );
    }

    /// Kind 1. Verifies the vault object; does not rewrite claims.
    public fun implement_media_asset_rights_to_beneficiary(
        config: &PoCConfig,
        registry_gov: &mut GovernanceDAO,
        proposal: &mut Proposal,
        asset: &mut MediaAsset,
        vault: &poc_vault::PoCBeneficiaryVault,
        claims: vector<Claim>,
        usage_grants: vector<UsageGrant>,
        reasoning: String,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        poc_vault::assert_vault_version(vault);
        let stored = media_asset::pending_rights_target(asset);
        assert!(
            media_asset::rights_target_kind(&stored) == media_asset::rights_target_kind_vault(),
            EInvalidRightsTarget,
        );
        let vault_id = media_asset::rights_target_vault_id(&stored);
        assert!(option::is_some(&vault_id), EInvalidRightsTarget);
        assert!(
            *option::borrow(&vault_id) == object::id_to_address(&object::id(vault)),
            EInvalidRightsTarget,
        );
        let beneficiary = poc_vault::beneficiary_address(vault);
        assert!(
            beneficiary == media_asset::rights_target_beneficiary(&stored),
            EInvalidRightsTarget,
        );
        assert_rights_resolution_commitment(asset, &claims, &usage_grants, &stored);
        apply_approved_rights_resolution(
            config, registry_gov, proposal, asset, beneficiary,
            claims, usage_grants, reasoning, clock, ctx,
        );
    }

    /// Kind 2 when a username-beneficiary already exists. Looks the address up; does not create one.
    public fun implement_media_asset_rights_to_onchain_username(
        config: &PoCConfig,
        registry_gov: &mut GovernanceDAO,
        proposal: &mut Proposal,
        asset: &mut MediaAsset,
        directory: &PoCUsernameBeneficiaryDirectory,
        shard: &PoCUsernameBeneficiaryShard,
        beneficiary_obj: &PoCUsernameBeneficiary,
        claims: vector<Claim>,
        usage_grants: vector<UsageGrant>,
        reasoning: String,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        poc_username_beneficiary::assert_directory_version(directory);
        poc_username_beneficiary::assert_shard_version(shard);
        let stored = media_asset::pending_rights_target(asset);
        assert!(
            media_asset::rights_target_kind(&stored) == media_asset::rights_target_kind_onchain_username(),
            EInvalidRightsTarget,
        );
        let username = media_asset::rights_target_username(&stored);
        assert!(option::is_some(&username), EInvalidRightsTarget);
        let username = *option::borrow(&username);
        poc_username_beneficiary::assert_shard_matches_username(shard, &username);
        let found = poc_username_beneficiary::lookup_beneficiary_id_by_username(shard, &username);
        assert!(option::is_some(&found), EInvalidRightsTarget);
        assert!(*option::borrow(&found) == object::id(beneficiary_obj), EInvalidRightsTarget);
        let beneficiary = poc_username_beneficiary::username_beneficiary_address(beneficiary_obj);
        assert!(beneficiary == media_asset::rights_target_beneficiary(&stored), EInvalidRightsTarget);
        assert_rights_resolution_commitment(asset, &claims, &usage_grants, &stored);
        apply_approved_rights_resolution(
            config, registry_gov, proposal, asset, beneficiary,
            claims, usage_grants, reasoning, clock, ctx,
        );
    }

    /// Kind 2 profile-owner path. Aborts if a username-beneficiary now exists for that name.
    public fun implement_media_asset_rights_to_profile_username(
        config: &PoCConfig,
        registry_gov: &mut GovernanceDAO,
        proposal: &mut Proposal,
        asset: &mut MediaAsset,
        shard: &PoCUsernameBeneficiaryShard,
        username_registry: &UsernameRegistry,
        profile: &Profile,
        claims: vector<Claim>,
        usage_grants: vector<UsageGrant>,
        reasoning: String,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        poc_username_beneficiary::assert_shard_version(shard);
        let stored = media_asset::pending_rights_target(asset);
        assert!(
            media_asset::rights_target_kind(&stored) == media_asset::rights_target_kind_onchain_username(),
            EInvalidRightsTarget,
        );
        let username = media_asset::rights_target_username(&stored);
        assert!(option::is_some(&username), EInvalidRightsTarget);
        let username = *option::borrow(&username);
        poc_username_beneficiary::assert_shard_matches_username(shard, &username);
        let existing = poc_username_beneficiary::lookup_beneficiary_id_by_username(shard, &username);
        assert!(option::is_none(&existing), EInvalidRightsTarget);
        let profile_id = profile::lookup_profile_by_username(username_registry, username);
        assert!(option::is_some(&profile_id), EInvalidRightsTarget);
        assert!(
            *option::borrow(&profile_id) == object::id_to_address(&object::id(profile)),
            EInvalidRightsTarget,
        );
        let beneficiary = profile::get_owner(profile);
        assert!(beneficiary == media_asset::rights_target_beneficiary(&stored), EInvalidRightsTarget);
        assert_rights_resolution_commitment(asset, &claims, &usage_grants, &stored);
        apply_approved_rights_resolution(
            config, registry_gov, proposal, asset, beneficiary,
            claims, usage_grants, reasoning, clock, ctx,
        );
    }

    /// Kind 3. The username-beneficiary must already exist (oracle creates it, then retries).
    public fun implement_media_asset_rights_to_offchain_identity(
        config: &PoCConfig,
        registry_gov: &mut GovernanceDAO,
        proposal: &mut Proposal,
        asset: &mut MediaAsset,
        directory: &PoCUsernameBeneficiaryDirectory,
        shard: &PoCUsernameBeneficiaryShard,
        beneficiary_obj: &PoCUsernameBeneficiary,
        claims: vector<Claim>,
        usage_grants: vector<UsageGrant>,
        reasoning: String,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        poc_username_beneficiary::assert_directory_version(directory);
        poc_username_beneficiary::assert_shard_version(shard);
        let stored = media_asset::pending_rights_target(asset);
        assert!(
            media_asset::rights_target_kind(&stored) == media_asset::rights_target_kind_offchain(),
            EInvalidRightsTarget,
        );
        let source = media_asset::rights_target_identity_source(&stored);
        let hash = media_asset::rights_target_identity_hash(&stored);
        assert!(option::is_some(&source) && option::is_some(&hash), EInvalidRightsTarget);
        let found = poc_username_beneficiary::lookup_beneficiary_id_by_identity(
            directory,
            *option::borrow(&source),
            *option::borrow(&hash),
        );
        assert!(option::is_some(&found), EInvalidRightsTarget);
        assert!(*option::borrow(&found) == object::id(beneficiary_obj), EInvalidRightsTarget);
        let username = media_asset::rights_target_username(&stored);
        assert!(option::is_some(&username), EInvalidRightsTarget);
        let username = *option::borrow(&username);
        poc_username_beneficiary::assert_shard_matches_username(shard, &username);
        assert!(
            poc_username_beneficiary::username_beneficiary_username(beneficiary_obj) == username,
            EInvalidRightsTarget,
        );
        let beneficiary = poc_username_beneficiary::username_beneficiary_address(beneficiary_obj);
        assert!(beneficiary == media_asset::rights_target_beneficiary(&stored), EInvalidRightsTarget);
        assert_rights_resolution_commitment(asset, &claims, &usage_grants, &stored);
        apply_approved_rights_resolution(
            config, registry_gov, proposal, asset, beneficiary,
            claims, usage_grants, reasoning, clock, ctx,
        );
    }

    /// Kind 0 entry. Kinds 1–3 must use the matching `implement_media_asset_rights_to_*` function.
    public fun finalize_media_asset_rights_via_dao(
        config: &PoCConfig,
        registry_gov: &mut GovernanceDAO,
        proposal: &mut Proposal,
        asset: &mut MediaAsset,
        treasury: &EcosystemTreasury,
        claims: vector<Claim>,
        usage_grants: vector<UsageGrant>,
        mut reasoning: Option<String>,
        evidence_urls: Option<vector<String>>,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        let final_reasoning = if (option::is_some(&reasoning)) {
            option::extract(&mut reasoning)
        } else {
            string::utf8(b"DAO resolution of media asset rights dispute")
        };
        implement_media_asset_rights_from_governance(
            config,
            registry_gov,
            proposal,
            asset,
            treasury,
            claims,
            usage_grants,
            final_reasoning,
            evidence_urls,
            clock,
            ctx,
        );
    }

    /// `finalize_media_asset_rights_via_dao` with claims and grants as parallel primitive vectors.
    public fun finalize_media_asset_rights_via_dao_from_parts(
        config: &PoCConfig,
        registry_gov: &mut GovernanceDAO,
        proposal: &mut Proposal,
        asset: &mut MediaAsset,
        treasury: &EcosystemTreasury,
        claim_types: vector<u8>,
        claimants: vector<address>,
        claim_asset_ids: vector<Option<ID>>,
        rights_masks: vector<u64>,
        claim_scopes: vector<u8>,
        verification_statuses: vector<u8>,
        evidence_commitments: vector<Option<vector<u8>>>,
        usage_classes: vector<u8>,
        granted_rights: vector<u64>,
        license_types: vector<u8>,
        compensation_types: vector<u8>,
        compensation_bps: vector<u64>,
        attribution_required: vector<bool>,
        derivatives_permitted: vector<bool>,
        commercial_use_permitted: vector<bool>,
        effective_from: vector<u64>,
        expires_at: vector<Option<u64>>,
        revocable: vector<bool>,
        reasoning: Option<String>,
        evidence_urls: Option<vector<String>>,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        let (claims, usage_grants) = rights_lists_from_parts(
            claim_types, claimants, claim_asset_ids, rights_masks, claim_scopes,
            verification_statuses, evidence_commitments, usage_classes, granted_rights,
            license_types, compensation_types, compensation_bps, attribution_required,
            derivatives_permitted, commercial_use_permitted, effective_from, expires_at, revocable,
        );
        finalize_media_asset_rights_via_dao(
            config, registry_gov, proposal, asset, treasury,
            claims, usage_grants, reasoning, evidence_urls, clock, ctx,
        );
    }

    public fun implement_media_asset_rights_to_beneficiary_from_parts(
        config: &PoCConfig,
        registry_gov: &mut GovernanceDAO,
        proposal: &mut Proposal,
        asset: &mut MediaAsset,
        vault: &poc_vault::PoCBeneficiaryVault,
        claim_types: vector<u8>,
        claimants: vector<address>,
        claim_asset_ids: vector<Option<ID>>,
        rights_masks: vector<u64>,
        claim_scopes: vector<u8>,
        verification_statuses: vector<u8>,
        evidence_commitments: vector<Option<vector<u8>>>,
        usage_classes: vector<u8>,
        granted_rights: vector<u64>,
        license_types: vector<u8>,
        compensation_types: vector<u8>,
        compensation_bps: vector<u64>,
        attribution_required: vector<bool>,
        derivatives_permitted: vector<bool>,
        commercial_use_permitted: vector<bool>,
        effective_from: vector<u64>,
        expires_at: vector<Option<u64>>,
        revocable: vector<bool>,
        reasoning: String,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        let (claims, usage_grants) = rights_lists_from_parts(
            claim_types, claimants, claim_asset_ids, rights_masks, claim_scopes,
            verification_statuses, evidence_commitments, usage_classes, granted_rights,
            license_types, compensation_types, compensation_bps, attribution_required,
            derivatives_permitted, commercial_use_permitted, effective_from, expires_at, revocable,
        );
        implement_media_asset_rights_to_beneficiary(
            config, registry_gov, proposal, asset, vault, claims, usage_grants, reasoning, clock, ctx,
        );
    }

    public fun implement_media_asset_rights_to_onchain_username_from_parts(
        config: &PoCConfig,
        registry_gov: &mut GovernanceDAO,
        proposal: &mut Proposal,
        asset: &mut MediaAsset,
        directory: &PoCUsernameBeneficiaryDirectory,
        shard: &PoCUsernameBeneficiaryShard,
        beneficiary_obj: &PoCUsernameBeneficiary,
        claim_types: vector<u8>,
        claimants: vector<address>,
        claim_asset_ids: vector<Option<ID>>,
        rights_masks: vector<u64>,
        claim_scopes: vector<u8>,
        verification_statuses: vector<u8>,
        evidence_commitments: vector<Option<vector<u8>>>,
        usage_classes: vector<u8>,
        granted_rights: vector<u64>,
        license_types: vector<u8>,
        compensation_types: vector<u8>,
        compensation_bps: vector<u64>,
        attribution_required: vector<bool>,
        derivatives_permitted: vector<bool>,
        commercial_use_permitted: vector<bool>,
        effective_from: vector<u64>,
        expires_at: vector<Option<u64>>,
        revocable: vector<bool>,
        reasoning: String,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        let (claims, usage_grants) = rights_lists_from_parts(
            claim_types, claimants, claim_asset_ids, rights_masks, claim_scopes,
            verification_statuses, evidence_commitments, usage_classes, granted_rights,
            license_types, compensation_types, compensation_bps, attribution_required,
            derivatives_permitted, commercial_use_permitted, effective_from, expires_at, revocable,
        );
        implement_media_asset_rights_to_onchain_username(
            config, registry_gov, proposal, asset, directory, shard, beneficiary_obj,
            claims, usage_grants, reasoning, clock, ctx,
        );
    }

    public fun implement_media_asset_rights_to_profile_username_from_parts(
        config: &PoCConfig,
        registry_gov: &mut GovernanceDAO,
        proposal: &mut Proposal,
        asset: &mut MediaAsset,
        shard: &PoCUsernameBeneficiaryShard,
        username_registry: &UsernameRegistry,
        profile: &Profile,
        claim_types: vector<u8>,
        claimants: vector<address>,
        claim_asset_ids: vector<Option<ID>>,
        rights_masks: vector<u64>,
        claim_scopes: vector<u8>,
        verification_statuses: vector<u8>,
        evidence_commitments: vector<Option<vector<u8>>>,
        usage_classes: vector<u8>,
        granted_rights: vector<u64>,
        license_types: vector<u8>,
        compensation_types: vector<u8>,
        compensation_bps: vector<u64>,
        attribution_required: vector<bool>,
        derivatives_permitted: vector<bool>,
        commercial_use_permitted: vector<bool>,
        effective_from: vector<u64>,
        expires_at: vector<Option<u64>>,
        revocable: vector<bool>,
        reasoning: String,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        let (claims, usage_grants) = rights_lists_from_parts(
            claim_types, claimants, claim_asset_ids, rights_masks, claim_scopes,
            verification_statuses, evidence_commitments, usage_classes, granted_rights,
            license_types, compensation_types, compensation_bps, attribution_required,
            derivatives_permitted, commercial_use_permitted, effective_from, expires_at, revocable,
        );
        implement_media_asset_rights_to_profile_username(
            config, registry_gov, proposal, asset, shard, username_registry, profile,
            claims, usage_grants, reasoning, clock, ctx,
        );
    }

    public fun implement_media_asset_rights_to_offchain_identity_from_parts(
        config: &PoCConfig,
        registry_gov: &mut GovernanceDAO,
        proposal: &mut Proposal,
        asset: &mut MediaAsset,
        directory: &PoCUsernameBeneficiaryDirectory,
        shard: &PoCUsernameBeneficiaryShard,
        beneficiary_obj: &PoCUsernameBeneficiary,
        claim_types: vector<u8>,
        claimants: vector<address>,
        claim_asset_ids: vector<Option<ID>>,
        rights_masks: vector<u64>,
        claim_scopes: vector<u8>,
        verification_statuses: vector<u8>,
        evidence_commitments: vector<Option<vector<u8>>>,
        usage_classes: vector<u8>,
        granted_rights: vector<u64>,
        license_types: vector<u8>,
        compensation_types: vector<u8>,
        compensation_bps: vector<u64>,
        attribution_required: vector<bool>,
        derivatives_permitted: vector<bool>,
        commercial_use_permitted: vector<bool>,
        effective_from: vector<u64>,
        expires_at: vector<Option<u64>>,
        revocable: vector<bool>,
        reasoning: String,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        let (claims, usage_grants) = rights_lists_from_parts(
            claim_types, claimants, claim_asset_ids, rights_masks, claim_scopes,
            verification_statuses, evidence_commitments, usage_classes, granted_rights,
            license_types, compensation_types, compensation_bps, attribution_required,
            derivatives_permitted, commercial_use_permitted, effective_from, expires_at, revocable,
        );
        implement_media_asset_rights_to_offchain_identity(
            config, registry_gov, proposal, asset, directory, shard, beneficiary_obj,
            claims, usage_grants, reasoning, clock, ctx,
        );
    }

    public fun submit_media_asset_rights_dispute_for_beneficiary_from_parts(
        config: &PoCConfig,
        registry: &mut GovernanceDAO,
        treasury: &EcosystemTreasury,
        asset: &mut MediaAsset,
        vault: &poc_vault::PoCBeneficiaryVault,
        title: String,
        description: String,
        claim_types: vector<u8>,
        claimants: vector<address>,
        claim_asset_ids: vector<Option<ID>>,
        rights_masks: vector<u64>,
        claim_scopes: vector<u8>,
        verification_statuses: vector<u8>,
        evidence_commitments: vector<Option<vector<u8>>>,
        usage_classes: vector<u8>,
        granted_rights: vector<u64>,
        license_types: vector<u8>,
        compensation_types: vector<u8>,
        compensation_bps: vector<u64>,
        attribution_required: vector<bool>,
        derivatives_permitted: vector<bool>,
        commercial_use_permitted: vector<bool>,
        effective_from: vector<u64>,
        expires_at: vector<Option<u64>>,
        revocable: vector<bool>,
        evidence_urls: Option<vector<String>>,
        metadata_json: Option<String>,
        payment: &mut Coin<MYSO>,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        let (claims, usage_grants) = rights_lists_from_parts(
            claim_types, claimants, claim_asset_ids, rights_masks, claim_scopes,
            verification_statuses, evidence_commitments, usage_classes, granted_rights,
            license_types, compensation_types, compensation_bps, attribution_required,
            derivatives_permitted, commercial_use_permitted, effective_from, expires_at, revocable,
        );
        submit_media_asset_rights_dispute_for_beneficiary(
            config, registry, treasury, asset, vault, title, description,
            claims, usage_grants, evidence_urls, metadata_json, payment, clock, ctx,
        );
    }

    public fun submit_media_asset_rights_dispute_for_onchain_username_from_parts(
        config: &PoCConfig,
        registry: &mut GovernanceDAO,
        treasury: &EcosystemTreasury,
        asset: &mut MediaAsset,
        directory: &PoCUsernameBeneficiaryDirectory,
        shard: &PoCUsernameBeneficiaryShard,
        beneficiary: &PoCUsernameBeneficiary,
        title: String,
        description: String,
        claim_types: vector<u8>,
        claimants: vector<address>,
        claim_asset_ids: vector<Option<ID>>,
        rights_masks: vector<u64>,
        claim_scopes: vector<u8>,
        verification_statuses: vector<u8>,
        evidence_commitments: vector<Option<vector<u8>>>,
        usage_classes: vector<u8>,
        granted_rights: vector<u64>,
        license_types: vector<u8>,
        compensation_types: vector<u8>,
        compensation_bps: vector<u64>,
        attribution_required: vector<bool>,
        derivatives_permitted: vector<bool>,
        commercial_use_permitted: vector<bool>,
        effective_from: vector<u64>,
        expires_at: vector<Option<u64>>,
        revocable: vector<bool>,
        evidence_urls: Option<vector<String>>,
        metadata_json: Option<String>,
        payment: &mut Coin<MYSO>,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        let (claims, usage_grants) = rights_lists_from_parts(
            claim_types, claimants, claim_asset_ids, rights_masks, claim_scopes,
            verification_statuses, evidence_commitments, usage_classes, granted_rights,
            license_types, compensation_types, compensation_bps, attribution_required,
            derivatives_permitted, commercial_use_permitted, effective_from, expires_at, revocable,
        );
        submit_media_asset_rights_dispute_for_onchain_username(
            config, registry, treasury, asset, directory, shard, beneficiary, title, description,
            claims, usage_grants, evidence_urls, metadata_json, payment, clock, ctx,
        );
    }

    public fun submit_media_asset_rights_dispute_for_profile_username_from_parts(
        config: &PoCConfig,
        registry: &mut GovernanceDAO,
        treasury: &EcosystemTreasury,
        asset: &mut MediaAsset,
        shard: &PoCUsernameBeneficiaryShard,
        username_registry: &UsernameRegistry,
        profile: &Profile,
        username: vector<u8>,
        title: String,
        description: String,
        claim_types: vector<u8>,
        claimants: vector<address>,
        claim_asset_ids: vector<Option<ID>>,
        rights_masks: vector<u64>,
        claim_scopes: vector<u8>,
        verification_statuses: vector<u8>,
        evidence_commitments: vector<Option<vector<u8>>>,
        usage_classes: vector<u8>,
        granted_rights: vector<u64>,
        license_types: vector<u8>,
        compensation_types: vector<u8>,
        compensation_bps: vector<u64>,
        attribution_required: vector<bool>,
        derivatives_permitted: vector<bool>,
        commercial_use_permitted: vector<bool>,
        effective_from: vector<u64>,
        expires_at: vector<Option<u64>>,
        revocable: vector<bool>,
        evidence_urls: Option<vector<String>>,
        metadata_json: Option<String>,
        payment: &mut Coin<MYSO>,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        let (claims, usage_grants) = rights_lists_from_parts(
            claim_types, claimants, claim_asset_ids, rights_masks, claim_scopes,
            verification_statuses, evidence_commitments, usage_classes, granted_rights,
            license_types, compensation_types, compensation_bps, attribution_required,
            derivatives_permitted, commercial_use_permitted, effective_from, expires_at, revocable,
        );
        submit_media_asset_rights_dispute_for_profile_username(
            config, registry, treasury, asset, shard, username_registry, profile, username,
            title, description, claims, usage_grants, evidence_urls, metadata_json, payment, clock, ctx,
        );
    }

    public fun submit_media_asset_rights_dispute_for_offchain_identity_from_parts(
        config: &PoCConfig,
        registry: &mut GovernanceDAO,
        treasury: &EcosystemTreasury,
        asset: &mut MediaAsset,
        directory: &PoCUsernameBeneficiaryDirectory,
        shard: &PoCUsernameBeneficiaryShard,
        existing_beneficiary: &PoCUsernameBeneficiary,
        identity_source: u8,
        identity_hash: vector<u8>,
        handle: vector<u8>,
        title: String,
        description: String,
        claim_types: vector<u8>,
        claimants: vector<address>,
        claim_asset_ids: vector<Option<ID>>,
        rights_masks: vector<u64>,
        claim_scopes: vector<u8>,
        verification_statuses: vector<u8>,
        evidence_commitments: vector<Option<vector<u8>>>,
        usage_classes: vector<u8>,
        granted_rights: vector<u64>,
        license_types: vector<u8>,
        compensation_types: vector<u8>,
        compensation_bps: vector<u64>,
        attribution_required: vector<bool>,
        derivatives_permitted: vector<bool>,
        commercial_use_permitted: vector<bool>,
        effective_from: vector<u64>,
        expires_at: vector<Option<u64>>,
        revocable: vector<bool>,
        evidence_urls: Option<vector<String>>,
        metadata_json: Option<String>,
        payment: &mut Coin<MYSO>,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        let (claims, usage_grants) = rights_lists_from_parts(
            claim_types, claimants, claim_asset_ids, rights_masks, claim_scopes,
            verification_statuses, evidence_commitments, usage_classes, granted_rights,
            license_types, compensation_types, compensation_bps, attribution_required,
            derivatives_permitted, commercial_use_permitted, effective_from, expires_at, revocable,
        );
        submit_media_asset_rights_dispute_for_offchain_identity(
            config, registry, treasury, asset, directory, shard, existing_beneficiary,
            identity_source, identity_hash, handle, title, description,
            claims, usage_grants, evidence_urls, metadata_json, payment, clock, ctx,
        );
    }

    public fun submit_media_asset_rights_dispute_for_new_offchain_identity_from_parts(
        config: &PoCConfig,
        registry: &mut GovernanceDAO,
        treasury: &EcosystemTreasury,
        asset: &mut MediaAsset,
        directory: &PoCUsernameBeneficiaryDirectory,
        shard: &PoCUsernameBeneficiaryShard,
        username_registry: &UsernameRegistry,
        identity_source: u8,
        identity_hash: vector<u8>,
        handle: vector<u8>,
        title: String,
        description: String,
        claim_types: vector<u8>,
        claimants: vector<address>,
        claim_asset_ids: vector<Option<ID>>,
        rights_masks: vector<u64>,
        claim_scopes: vector<u8>,
        verification_statuses: vector<u8>,
        evidence_commitments: vector<Option<vector<u8>>>,
        usage_classes: vector<u8>,
        granted_rights: vector<u64>,
        license_types: vector<u8>,
        compensation_types: vector<u8>,
        compensation_bps: vector<u64>,
        attribution_required: vector<bool>,
        derivatives_permitted: vector<bool>,
        commercial_use_permitted: vector<bool>,
        effective_from: vector<u64>,
        expires_at: vector<Option<u64>>,
        revocable: vector<bool>,
        evidence_urls: Option<vector<String>>,
        metadata_json: Option<String>,
        payment: &mut Coin<MYSO>,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        let (claims, usage_grants) = rights_lists_from_parts(
            claim_types, claimants, claim_asset_ids, rights_masks, claim_scopes,
            verification_statuses, evidence_commitments, usage_classes, granted_rights,
            license_types, compensation_types, compensation_bps, attribution_required,
            derivatives_permitted, commercial_use_permitted, effective_from, expires_at, revocable,
        );
        submit_media_asset_rights_dispute_for_new_offchain_identity(
            config, registry, treasury, asset, directory, shard, username_registry,
            identity_source, identity_hash, handle, title, description,
            claims, usage_grants, evidence_urls, metadata_json, payment, clock, ctx,
        );
    }

    /// Oracle-only: append resolved MediaAsset IDs to a published post (post-first flow).
    /// Call in the same PTB as `analyze_post_composition` so the analysis matches the post's list.
    public fun attach_resolved_media_assets(
        config: &PoCConfig,
        post: &mut social_contracts::post::Post,
        ids: vector<ID>,
        clock: &Clock,
        ctx: &TxContext,
    ): vector<ID> {
        assert_poc_config_version(config);
        assert_oracle(config, ctx);
        social_contracts::post::append_media_asset_ids(post, ids, clock)
    }

    public fun analyze_post_composition(
        config: &PoCConfig,
        registry: &mut PoCRegistry,
        vault_directory: &mut PoCVaultDirectory,
        post: &mut social_contracts::post::Post,
        composition_status: u8,
        monetization_status: u8,
        analysis: CompositionAnalysis,
        manifest: Option<RevenueManifest>,
        reasoning: Option<String>,
        evidence_urls: Option<vector<String>>,
        contains_derivatives: bool,
        contains_unresolved_assets: bool,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        run_analyze_post_composition(
            config,
            registry,
            vault_directory,
            post,
            composition_status,
            monetization_status,
            analysis,
            manifest,
            reasoning,
            evidence_urls,
            contains_derivatives,
            contains_unresolved_assets,
            clock,
            ctx,
        );
    }

    /// Same as `analyze_post_composition`, then mirrors revenue manifest onto `TokenPool` when present.
    public fun analyze_post_composition_sync_token_pool(
        config: &PoCConfig,
        registry: &mut PoCRegistry,
        token_registry: &social_contracts::social_proof_tokens::TokenRegistry,
        vault_directory: &mut PoCVaultDirectory,
        post: &mut social_contracts::post::Post,
        pool: &mut social_contracts::social_proof_tokens::TokenPool,
        composition_status: u8,
        monetization_status: u8,
        analysis: CompositionAnalysis,
        manifest: Option<RevenueManifest>,
        reasoning: Option<String>,
        evidence_urls: Option<vector<String>>,
        contains_derivatives: bool,
        contains_unresolved_assets: bool,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        run_analyze_post_composition(
            config,
            registry,
            vault_directory,
            post,
            composition_status,
            monetization_status,
            analysis,
            manifest,
            reasoning,
            evidence_urls,
            contains_derivatives,
            contains_unresolved_assets,
            clock,
            ctx,
        );
        sync_token_pool_after_composition(token_registry, post, pool, clock, ctx);
    }

    fun sync_token_pool_after_composition(
        token_registry: &social_contracts::social_proof_tokens::TokenRegistry,
        post: &social_contracts::post::Post,
        pool: &mut social_contracts::social_proof_tokens::TokenPool,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        let post_id = social_contracts::post::get_id_address(post);
        let caller = tx_context::sender(ctx);
        assert!(
            social_contracts::social_proof_tokens::token_exists(token_registry, post_id),
            ENoTokenPoolForPost,
        );
        social_contracts::social_proof_tokens::sync_token_pool_manifest_from_post(
            token_registry,
            pool,
            post,
            caller,
            clock,
            ctx,
        );
    }

    /// `analyze_post_composition` with the analysis and manifest passed as parallel primitive
    /// vectors, since struct values can't be supplied as pure transaction arguments.
    public fun analyze_post_composition_from_parts(
        config: &PoCConfig,
        registry: &mut PoCRegistry,
        vault_directory: &mut PoCVaultDirectory,
        post: &mut social_contracts::post::Post,
        composition_status: u8,
        monetization_status: u8,
        analyzed_at: u64,
        usage_context: u8,
        asset_ids: vector<ID>,
        rights_versions: vector<u64>,
        economics_versions: vector<u64>,
        authorization_versions: vector<u64>,
        usage_classes: vector<u8>,
        manifest_beneficiaries: vector<address>,
        manifest_share_bps: vector<u64>,
        manifest_source_asset_ids: vector<Option<ID>>,
        manifest_payout_modes: vector<u8>,
        reasoning: Option<String>,
        evidence_urls: Option<vector<String>>,
        contains_derivatives: bool,
        contains_unresolved_assets: bool,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        let analysis = media_asset::composition_analysis_from_parts(
            analyzed_at,
            usage_context,
            asset_ids,
            rights_versions,
            economics_versions,
            authorization_versions,
            usage_classes,
        );
        let manifest = media_asset::revenue_manifest_from_parts(
            manifest_beneficiaries,
            manifest_share_bps,
            manifest_source_asset_ids,
            manifest_payout_modes,
        );
        run_analyze_post_composition(
            config,
            registry,
            vault_directory,
            post,
            composition_status,
            monetization_status,
            analysis,
            manifest,
            reasoning,
            evidence_urls,
            contains_derivatives,
            contains_unresolved_assets,
            clock,
            ctx,
        );
    }

    /// `analyze_post_composition_from_parts`, then mirrors the manifest onto the post's `TokenPool`.
    public fun analyze_post_composition_from_parts_sync_token_pool(
        config: &PoCConfig,
        registry: &mut PoCRegistry,
        token_registry: &social_contracts::social_proof_tokens::TokenRegistry,
        vault_directory: &mut PoCVaultDirectory,
        post: &mut social_contracts::post::Post,
        pool: &mut social_contracts::social_proof_tokens::TokenPool,
        composition_status: u8,
        monetization_status: u8,
        analyzed_at: u64,
        usage_context: u8,
        asset_ids: vector<ID>,
        rights_versions: vector<u64>,
        economics_versions: vector<u64>,
        authorization_versions: vector<u64>,
        usage_classes: vector<u8>,
        manifest_beneficiaries: vector<address>,
        manifest_share_bps: vector<u64>,
        manifest_source_asset_ids: vector<Option<ID>>,
        manifest_payout_modes: vector<u8>,
        reasoning: Option<String>,
        evidence_urls: Option<vector<String>>,
        contains_derivatives: bool,
        contains_unresolved_assets: bool,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        analyze_post_composition_from_parts(
            config,
            registry,
            vault_directory,
            post,
            composition_status,
            monetization_status,
            analyzed_at,
            usage_context,
            asset_ids,
            rights_versions,
            economics_versions,
            authorization_versions,
            usage_classes,
            manifest_beneficiaries,
            manifest_share_bps,
            manifest_source_asset_ids,
            manifest_payout_modes,
            reasoning,
            evidence_urls,
            contains_derivatives,
            contains_unresolved_assets,
            clock,
            ctx,
        );
        sync_token_pool_after_composition(token_registry, post, pool, clock, ctx);
    }

    /// Claim accumulated balance for coin type `T` from a beneficiary vault (splits per config bps + optional referrer).
    public entry fun claim_beneficiary_vault_balance<T>(
        config: &PoCConfig,
        treasury: &EcosystemTreasury,
        vault: &mut PoCBeneficiaryVault,
        referrer_opt: Option<address>,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        assert_poc_config_version(config);
        poc_vault::assert_vault_version(vault);
        poc_vault::claim_vault_balance<T>(
            vault,
            treasury,
            config.claim_treasury_fee_bps,
            config.max_referral_bps,
            referrer_opt,
            clock,
            ctx,
        );
    }

    /// Submit a PoC dispute with community voting
    public entry fun submit_poc_dispute(
        config: &PoCConfig,
        registry: &mut PoCRegistry,
        treasury: &EcosystemTreasury,
        post: &mut social_contracts::post::Post,
        evidence: String,
        mut payment: Coin<MYSO>,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        assert_poc_config_version(config);
        assert_poc_registry_version(registry);
        let disputer = tx_context::sender(ctx);
        let now = clock::timestamp_ms(clock);
        let post_id = social_contracts::post::get_id_address(post);

        let submitted_before = social_contracts::post::poc_disputes_submitted(post);
        assert!(submitted_before < max_disputes_per_post(config), EDisputeCapReached);
        let dispute_round = submitted_before + 1;

        let fee = if (dispute_round == DISPUTE_ROUND_FIRST) {
            config.dispute_cost
        } else {
            mul_div_u64_loose(
                config.dispute_cost,
                config.dispute_second_round_fee_multiplier_bps,
                10000,
            )
        };
        let required_total_stake_quorum = if (dispute_round == DISPUTE_ROUND_FIRST) {
            config.dispute_quorum_base_stake
        } else {
            mul_div_u64_loose(
                config.dispute_quorum_base_stake,
                config.dispute_second_round_quorum_multiplier_bps,
                10000,
            )
        };

        // Verify sufficient payment
        assert!(coin::value(&payment) >= fee, EInsufficientFunds);

        // Validate evidence length
        let evidence_len = string::length(&evidence);
        assert!(evidence_len <= config.max_reasoning_length, EInvalidReasoning);

        // Verify only post owner can dispute their post's PoC status
        assert!(disputer == social_contracts::post::get_post_owner(post), EUnauthorized);

        // Verify the post has PoC data to dispute (badge / redirection metadata)
        let has_poc_data = has_composition_data(post);
        assert!(has_poc_data, EPostNotFound);

        // Extract dispute fee and send to ecosystem treasury
        let dispute_fee = coin::split(&mut payment, fee, ctx);
        transfer::public_transfer(dispute_fee, social_contracts::profile::get_treasury_address(treasury));

        // Return excess payment
        if (coin::value(&payment) > 0) {
            transfer::public_transfer(payment, disputer);
        } else {
            coin::destroy_zero(payment);
        };

        social_contracts::post::increment_poc_disputes_submitted(post, max_disputes_per_post(config));
        social_contracts::post::mark_composition_dispute_opened(post);
        let post_poc_disputes_submitted_after = social_contracts::post::poc_disputes_submitted(post);

        let voting_start_ms = now;
        let voting_end_ms = now + config.voting_duration_ms;
        let evidence_for_event = copy evidence;

        // Create dispute with voting mechanism
        let dispute = PoCDispute {
            id: object::new(ctx),
            post_id,
            disputer,
            dispute_type: 1, // Generic PoC dispute
            status: DISPUTE_STATUS_VOTING,
            evidence,
            submitted_at: now,
            voting_start_ms,
            voting_end_ms,
            votes: vector::empty(),
            uphold_stake: 0,
            overturn_stake: 0,
            voter_records: table::new(ctx),
            voting_rewards_claimed: table::new(ctx),
            reward_pool: balance::zero(),
            dispute_round,
            effective_dispute_fee: fee,
            required_total_stake_quorum,
            version: upgrade::current_version(),
        };

        let dispute_id = object::uid_to_address(&dispute.id);

        // Update registry tracking
        registry.total_disputes_submitted = registry.total_disputes_submitted + 1;

        // Emit dispute submitted event
        event::emit(PoCDisputeSubmittedEvent {
            dispute_id,
            post_id,
            disputer,
            dispute_type: 1,
            stake_amount: fee,
            dispute_round,
            effective_fee: fee,
            required_total_stake_quorum,
            post_poc_disputes_submitted_after,
            voting_start_ms,
            voting_end_ms,
            evidence: evidence_for_event,
            timestamp: now,
        });

        // Share dispute for public voting
        transfer::share_object(dispute);
    }

    /// Cast a vote on a PoC dispute (community voting)
    public entry fun vote_on_dispute(
        config: &PoCConfig,
        registry: &mut PoCRegistry,
        dispute: &mut PoCDispute,
        vote_choice: u8, // VOTE_UPHOLD or VOTE_OVERTURN
        stake_coin: Coin<MYSO>,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        assert_poc_config_version(config);
        assert_poc_registry_version(registry);
        assert_poc_dispute_version(dispute);
        let voter = tx_context::sender(ctx);
        let t = clock::timestamp_ms(clock);
        let stake_amount = coin::value(&stake_coin);

        // Validate vote choice
        assert!(vote_choice == VOTE_UPHOLD || vote_choice == VOTE_OVERTURN, EUnauthorized);

        // Check vote limit
        let current_votes = vector::length(&dispute.votes);
        assert!(current_votes < config.max_votes_per_dispute, ETooManyVotes);

        // Validate stake amount is within bounds
        assert!(stake_amount >= config.min_vote_stake && stake_amount <= config.max_vote_stake, EInvalidStakeAmount);

        // Verify voting period is active
        assert!(t >= dispute.voting_start_ms, EVotingNotActive);
        assert!(t <= dispute.voting_end_ms, EVotingEnded);

        // Verify voter hasn't already voted
        assert!(!table::contains(&dispute.voter_records, voter), EAlreadyVoted);

        // Record the vote
        let vote = Vote {
            voter,
            vote_choice,
            stake_amount,
            voted_at: t,
        };

        vector::push_back(&mut dispute.votes, vote);
        table::add(&mut dispute.voter_records, voter, true);

        // Update stake totals
        if (vote_choice == VOTE_UPHOLD) {
            dispute.uphold_stake = dispute.uphold_stake + stake_amount;
        } else {
            dispute.overturn_stake = dispute.overturn_stake + stake_amount;
        };

        // Take stake and hold it in the dispute
        let stake_balance = coin::into_balance(stake_coin);
        balance::join(&mut dispute.reward_pool, stake_balance);

        // Update registry tracking
        registry.total_votes_cast = registry.total_votes_cast + 1;

        // Emit vote event
        event::emit(DisputeVoteCastEvent {
            dispute_id: object::uid_to_address(&dispute.id),
            voter,
            vote_choice,
            stake_amount,
            total_uphold_stake: dispute.uphold_stake,
            total_overturn_stake: dispute.overturn_stake,
            timestamp: t,
        });
    }

    fun finalize_dispute_voting_resolution(
        dispute: &mut PoCDispute,
        post: &mut social_contracts::post::Post,
        clock: &Clock,
        ctx: &TxContext
    ) {
        let t = clock::timestamp_ms(clock);
        let dispute_id = object::uid_to_address(&dispute.id);

        // Verify voting period has ended
        assert!(t > dispute.voting_end_ms, EVotingNotActive);

        // Verify there are votes to resolve
        assert!(vector::length(&dispute.votes) > 0, ENoVotesToResolve);

        let total_stake = dispute.uphold_stake + dispute.overturn_stake;
        let quorum_met = dispute.required_total_stake_quorum == 0 ||
            total_stake >= dispute.required_total_stake_quorum;

        // Determine winning side (insufficient quorum defaults to uphold)
        let winning_side = if (!quorum_met) {
            VOTE_UPHOLD
        } else if (dispute.uphold_stake > dispute.overturn_stake) {
            VOTE_UPHOLD
        } else {
            VOTE_OVERTURN
        };

        let (total_winning_stake, total_losing_stake) = if (winning_side == VOTE_UPHOLD) {
            (dispute.uphold_stake, dispute.overturn_stake)
        } else {
            (dispute.overturn_stake, dispute.uphold_stake)
        };

        social_contracts::post::mark_composition_dispute_closed(post);

        // Apply dispute resolution to post
        let (badge_revoked, redirection_removed) = if (winning_side == VOTE_OVERTURN) {
            // Challenger wins - clear PoC data and refund escrow to post owner
            social_contracts::post::clear_poc_data(post);
            (true, true)
        } else {
            // Original decision stands - no changes needed
            (false, false)
        };

        // Update dispute status
        dispute.status = if (winning_side == VOTE_UPHOLD) {
            DISPUTE_STATUS_RESOLVED_UPHELD
        } else {
            DISPUTE_STATUS_RESOLVED_OVERTURNED
        };

        let post_poc_disputes_submitted = social_contracts::post::poc_disputes_submitted(post);

        // Emit resolution event
        event::emit(PoCDisputeResolvedEvent {
            dispute_id,
            post_id: dispute.post_id,
            resolution: dispute.status,
            winning_side,
            total_winning_stake,
            total_losing_stake,
            badge_revoked,
            redirection_removed,
            quorum_met,
            post_poc_disputes_submitted,
            timestamp: t,
        });
    }

    /// Resolve PoC dispute after voting period ends
    public entry fun resolve_dispute_voting(
        dispute: &mut PoCDispute,
        post: &mut social_contracts::post::Post,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        assert_poc_dispute_version(dispute);
        finalize_dispute_voting_resolution(dispute, post, clock, ctx);
    }

    /// Same as `resolve_dispute_voting`, then mirrors post PoC state onto `TokenPool` when the post has an SPT registry entry.
    public entry fun resolve_dispute_voting_sync_token_pool(
        dispute: &mut PoCDispute,
        post: &mut social_contracts::post::Post,
        token_registry: &social_contracts::social_proof_tokens::TokenRegistry,
        pool: &mut social_contracts::social_proof_tokens::TokenPool,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        assert_poc_dispute_version(dispute);
        finalize_dispute_voting_resolution(dispute, post, clock, ctx);
        let post_id = social_contracts::post::get_id_address(post);
        let sender = tx_context::sender(ctx);
        assert!(
            social_contracts::social_proof_tokens::token_exists(token_registry, post_id),
            ENoTokenPoolForPost,
        );
        social_contracts::social_proof_tokens::sync_token_pool_poc_from_post(
            token_registry,
            pool,
            post,
            sender,
            clock,
            ctx,
        );
    }

    /// Claim voting rewards after dispute resolution
    public entry fun claim_voting_reward(
        dispute: &mut PoCDispute,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        assert_poc_dispute_version(dispute);
        let claimer = tx_context::sender(ctx);
        let timestamp = clock::timestamp_ms(clock);
        let dispute_id = object::uid_to_address(&dispute.id);
        
        // Verify dispute is resolved
        assert!(
            dispute.status == DISPUTE_STATUS_RESOLVED_UPHELD || 
            dispute.status == DISPUTE_STATUS_RESOLVED_OVERTURNED,
            EVotingNotActive
        );
        
        // Find the voter's vote and verify they voted on winning side
        let votes_len = vector::length(&dispute.votes);
        let mut vote_index = 0;
        let mut found_vote = false;
        let mut voter_stake = 0;
        let mut voter_choice = 0;
        
        while (vote_index < votes_len && !found_vote) {
            let vote = vector::borrow(&dispute.votes, vote_index);
            if (vote.voter == claimer) {
                found_vote = true;
                voter_stake = vote.stake_amount;
                voter_choice = vote.vote_choice;
            };
            vote_index = vote_index + 1;
        };
        
        assert!(found_vote, EUnauthorized);

        assert!(
            !table::contains(&dispute.voting_rewards_claimed, claimer),
            EDuplicateVoteRewardClaim
        );
        
        // Determine winning side from resolved status
        let winning_side = if (dispute.status == DISPUTE_STATUS_RESOLVED_UPHELD) {
            VOTE_UPHOLD
        } else {
            VOTE_OVERTURN
        };
        
        assert!(voter_choice == winning_side, EUnauthorized);
        
        // Calculate reward
        let (total_winning_stake, total_losing_stake) = if (winning_side == VOTE_UPHOLD) {
            (dispute.uphold_stake, dispute.overturn_stake)
        } else {
            (dispute.overturn_stake, dispute.uphold_stake)
        };
        
        // Calculate proportional reward: original stake + share of losing side
        let reward_from_losers = if (total_winning_stake > 0) {
            (((voter_stake as u128) * (total_losing_stake as u128)) / (total_winning_stake as u128)) as u64
        } else {
            0
        };
        
        let total_payout = voter_stake + reward_from_losers;
        
        // Verify sufficient balance in reward pool
        assert!(balance::value(&dispute.reward_pool) >= total_payout, EInsufficientFunds);
        
        // Transfer reward to voter
        let reward_coin = coin::from_balance(
            balance::split(&mut dispute.reward_pool, total_payout),
            ctx
        );
        transfer::public_transfer(reward_coin, claimer);
        
        table::add(&mut dispute.voting_rewards_claimed, claimer, true);

        // Emit reward event
        event::emit(VotingRewardClaimedEvent {
            dispute_id,
            voter: claimer,
            original_stake: voter_stake,
            reward_amount: reward_from_losers,
            total_payout,
            timestamp,
        });
    }

    // === Helper Functions ===

    #[test_only]
    fun assert_embed_audio_derivative_media_type(embedded_audio_only_derivative: bool, media_type: u8) {
        assert!(
            !embedded_audio_only_derivative || media_type == MEDIA_TYPE_VIDEO,
            EInvalidMediaType
        );
    }

    #[test_only]
    fun similarity_redirect_percentage(
        threshold: u64,
        highest_similarity_score: u64,
        redirect_ceiling: u64,
    ): u64 {
        let delta_numerator = highest_similarity_score - threshold;
        let delta_denominator = 100 - threshold;
        let delta_percentage = if (delta_denominator > 0) {
            (delta_numerator * 100) / delta_denominator
        } else {
            100
        };
        (redirect_ceiling * delta_percentage) / 100
    }

    /// Converts basis points (0-10000) to redirect percent 0-100 for `post::revenue_redirect_percentage` (nearest integer percent).
    #[test_only]
    fun bps_to_redirect_percent(bps: u64): u64 {
        let capped = if (bps > 10000) {
            10000
        } else {
            bps
        };
        let p = (capped + 50) / 100;
        if (p > 100) {
            100
        } else {
            p
        }
    }

    // === Public Getter Functions ===

    /// Check if an address is the authorized oracle
    public fun is_authorized_oracle(config: &PoCConfig, caller: address): bool {
        caller == config.oracle_address
    }

    /// Oracle authorization gate for sibling modules (e.g. media_asset).
    public(package) fun assert_oracle(config: &PoCConfig, ctx: &TxContext) {
        assert!(is_authorized_oracle(config, tx_context::sender(ctx)), ENotOracle);
    }

    /// Get registry statistics
    public fun get_registry_stats(registry: &PoCRegistry): (u64, u64, u64, u64) {
        (
            registry.total_badges_issued,
            registry.total_redirections_created,
            registry.total_disputes_submitted,
            registry.total_votes_cast
        )
    }

    /// Check if a post has composition data that can be disputed
    public fun has_composition_data(post: &social_contracts::post::Post): bool {
        social_contracts::post::has_composition_monetization(post) ||
            social_contracts::post::composition_status(post) == social_contracts::media_asset::composition_verified()
    }

    /// Get dispute voting status; `current_time_ms` should be `clock::timestamp_ms(clock)`.
    public fun get_dispute_voting_status(dispute: &PoCDispute, current_time_ms: u64): (bool, bool, u8) {
        let voting_active = current_time_ms >= dispute.voting_start_ms && current_time_ms <= dispute.voting_end_ms;
        let voting_ended = current_time_ms > dispute.voting_end_ms;
        (voting_active, voting_ended, dispute.status)
    }

    /// Get dispute stake totals
    public fun get_dispute_stakes(dispute: &PoCDispute): (u64, u64, u64) {
        (dispute.uphold_stake, dispute.overturn_stake, vector::length(&dispute.votes))
    }

    /// Check if user has already voted on dispute
    public fun has_user_voted(dispute: &PoCDispute, user: address): bool {
        table::contains(&dispute.voter_records, user)
    }

    // === Versioning Functions ===

    /// Get the version of the PoC config
    public fun config_version(config: &PoCConfig): u64 {
        config.version
    }

    /// Get the version of a PoC dispute
    public fun dispute_version(dispute: &PoCDispute): u64 {
        dispute.version
    }

    /// Get the version of the PoC registry
    public fun registry_version(registry: &PoCRegistry): u64 {
        registry.version
    }

    /// Migration function for PoCConfig
    public entry fun migrate_poc_config(
        config: &mut PoCConfig,
        _: &UpgradeAdminCap,
        ctx: &mut TxContext
    ) {
        let current_version = upgrade::current_version();
        
        // Verify this is an upgrade
        assert!(config.version < current_version, EWrongVersion);
        
        // Remember old version and update to new version
        let old_version = config.version;
        config.version = current_version;
        
        // Emit event for object migration
        let config_id = object::id(config);
        upgrade::emit_migration_event(
            config_id,
            string::utf8(b"PoCConfig"),
            old_version,
            tx_context::sender(ctx)
        );
    }

    /// Migration function for PoCDispute
    public entry fun migrate_poc_dispute(
        dispute: &mut PoCDispute,
        _: &UpgradeAdminCap,
        ctx: &mut TxContext
    ) {
        let current_version = upgrade::current_version();
        
        // Verify this is an upgrade
        assert!(dispute.version < current_version, EWrongVersion);
        
        // Remember old version and update to new version
        let old_version = dispute.version;
        dispute.version = current_version;
        
        // Emit event for object migration
        let dispute_id = object::id(dispute);
        upgrade::emit_migration_event(
            dispute_id,
            string::utf8(b"PoCDispute"),
            old_version,
            tx_context::sender(ctx)
        );
    }

    /// Migration function for PoCRegistry
    public entry fun migrate_poc_registry(
        registry: &mut PoCRegistry,
        _: &UpgradeAdminCap,
        ctx: &mut TxContext
    ) {
        let current_version = upgrade::current_version();
        
        // Verify this is an upgrade
        assert!(registry.version < current_version, EWrongVersion);
        
        // Remember old version and update to new version
        let old_version = registry.version;
        registry.version = current_version;
        
        // Emit event for object migration
        let registry_id = object::id(registry);
        upgrade::emit_migration_event(
            registry_id,
            string::utf8(b"PoCRegistry"),
            old_version,
            tx_context::sender(ctx)
        );
    }

    /// Create a PoCAdminCap for bootstrap (package visibility only)
    /// This function is only callable by other modules in the same package
    public(package) fun create_poc_admin_cap(ctx: &mut TxContext): PoCAdminCap {
        PoCAdminCap {
            id: object::new(ctx)
        }
    }

    // === Test-only functions ===

    #[test_only]
    public fun test_clear_self_match_original_creator(
        post_owner: address,
        original_creator: Option<address>,
    ): Option<address> {
        clear_self_match_original_creator(post_owner, original_creator)
    }

    #[test_only]
    public fun test_would_apply_derivative_redirect(
        post_owner: address,
        original_creator: Option<address>,
        highest_similarity_score: u64,
        threshold: u64,
    ): bool {
        let cleared = clear_self_match_original_creator(post_owner, original_creator);
        highest_similarity_score >= threshold && option::is_some(&cleared)
    }

    #[test_only]
    public fun test_bps_to_redirect_percent(bps: u64): u64 {
        bps_to_redirect_percent(bps)
    }

    #[test_only]
    public fun test_similarity_redirect_percentage(
        threshold: u64,
        highest_similarity_score: u64,
        redirect_ceiling: u64,
    ): u64 {
        similarity_redirect_percentage(threshold, highest_similarity_score, redirect_ceiling)
    }

    #[test_only]
    public fun test_assert_embed_audio_derivative_media_type(
        embedded_audio_only_derivative: bool,
        media_type: u8,
    ) {
        assert_embed_audio_derivative_media_type(embedded_audio_only_derivative, media_type);
    }

    #[test_only]
    public fun test_mul_div_u64_loose(a: u64, b: u64, divisor: u64): u64 {
        mul_div_u64_loose(a, b, divisor)
    }

    #[test_only]
    /// Initialize the PoC system for testing
    public fun test_init(clock: &Clock, dispute_governance_registry_id: ID, ctx: &mut TxContext) {
        let sender = tx_context::sender(ctx);
        bootstrap_init(clock, dispute_governance_registry_id, ctx);
        
        // Create and transfer admin capabilities to the transaction sender
        transfer::public_transfer(PoCAdminCap { id: object::new(ctx) }, sender);
        transfer::public_transfer(
            poc_username_beneficiary::create_beneficiary_admin_cap(ctx),
            sender,
        );
    }
}

#[allow(duplicate_alias, unused_use, lint(public_entry))]
module social_contracts::poc_vault {
    use std::option::{Self, Option};
    use std::type_name::{Self, TypeName};

    use myso::{
        bag::{Self, Bag},
        balance::{Self, Balance},
        clock::{Self, Clock},
        coin::{Self, Coin},
        event,
        object::{Self, UID},
        table::{Self, Table},
        transfer,
        tx_context::{Self, TxContext},
    };
    use myso::myso::MYSO;
    use std::string;
    use social_contracts::profile::{Self, EcosystemTreasury};
    use social_contracts::upgrade::{Self, UpgradeAdminCap};

    const EUnauthorized: u64 = 1;
    const EWrongBeneficiary: u64 = 2;
    const EVaultEmpty: u64 = 3;
    const EInvalidReferrer: u64 = 4;
    const EBpsTooLarge: u64 = 5;
    const EDEPOSIT_BELOW_MINIMUM: u64 = 6;
    const EClaimInvariant: u64 = 7;
    const EWrongVersion: u64 = 8;

    public(package) fun assert_vault_directory_version(directory: &PoCVaultDirectory) {
        assert!(directory.version == upgrade::current_version(), EWrongVersion);
    }

    public(package) fun assert_vault_version(vault: &PoCBeneficiaryVault) {
        assert!(vault.version == upgrade::current_version(), EWrongVersion);
    }

    /// Minimum amount (per asset) accepted into the vault; configurable via `PoCConfig`.
    /// Bag key for `Balance<T>` buckets (same phantom-key pattern as orderbook `BalanceKey`).
    public struct VaultBalanceKey<phantom T> has copy, drop, store {}

    /// Maps beneficiary wallet → shared `PoCBeneficiaryVault` object address (lookup only).
    public struct PoCVaultDirectory has key {
        id: UID,
        vault_by_beneficiary: Table<address, address>,
        version: u64,
    }

    /// One shared vault per beneficiary; anyone may deposit; only beneficiary may claim per coin type.
    public struct PoCBeneficiaryVault has key {
        id: UID,
        beneficiary: address,
        balances: Bag,
        version: u64,
    }

    public struct PoCBeneficiaryVaultDepositEvent has copy, drop {
        vault_id: address,
        beneficiary: address,
        coin_type: TypeName,
        amount: u64,
        source_post_id: Option<address>,
        timestamp: u64,
    }

    public struct PoCBeneficiaryVaultClaimedEvent has copy, drop {
        vault_id: address,
        beneficiary: address,
        coin_type: TypeName,
        referrer: Option<address>,
        treasury_amount: u64,
        referrer_amount: u64,
        beneficiary_amount: u64,
        join_referral_applied: bool,
        timestamp: u64,
    }

    /// Same balance semantics as a regular deposit, but not post-tip revenue.
    public struct PoCBeneficiaryVaultSptDepositEvent has copy, drop {
        vault_id: address,
        beneficiary: address,
        coin_type: TypeName,
        amount: u64,
        source_post_id: Option<address>,
        timestamp: u64,
    }

    public(package) fun bootstrap_init_directory(ctx: &mut TxContext) {
        transfer::share_object(PoCVaultDirectory {
            id: object::new(ctx),
            vault_by_beneficiary: table::new(ctx),
            version: upgrade::current_version(),
        });
    }

    /// Beneficiary wallet for this vault (depositor routing assertions).
    public fun beneficiary_address(vault: &PoCBeneficiaryVault): address {
        vault.beneficiary
    }

    public(package) fun vault_routes_to_beneficiary(vault: &PoCBeneficiaryVault, beneficiary: address): bool {
        vault.beneficiary == beneficiary
    }

    /// Returns the vault object address for `beneficiary`, creating and sharing a vault if needed.
    public(package) fun ensure_beneficiary_vault(
        directory: &mut PoCVaultDirectory,
        beneficiary: address,
        ctx: &mut TxContext
    ): address {
        assert_vault_directory_version(directory);
        if (table::contains(&directory.vault_by_beneficiary, beneficiary)) {
            *table::borrow(&directory.vault_by_beneficiary, beneficiary)
        } else {
            let vault = PoCBeneficiaryVault {
                id: object::new(ctx),
                beneficiary,
                balances: bag::new(ctx),
                version: upgrade::current_version(),
            };
            let vault_address = object::uid_to_address(&vault.id);
            transfer::share_object(vault);
            table::add(&mut directory.vault_by_beneficiary, beneficiary, vault_address);
            vault_address
        }
    }

    public(package) fun deposit_coin<T>(
        vault: &mut PoCBeneficiaryVault,
        expected_beneficiary: address,
        fee_coin: Coin<T>,
        source_post_id: Option<address>,
        min_vault_deposit_amount: u64,
        clock: &Clock,
        _ctx: &TxContext
    ) {
        let amount = credit_vault(vault, expected_beneficiary, fee_coin, min_vault_deposit_amount);
        if (amount == 0) { return };
        event::emit(PoCBeneficiaryVaultDepositEvent {
            vault_id: object::uid_to_address(&vault.id),
            beneficiary: vault.beneficiary,
            coin_type: type_name::with_defining_ids<T>(),
            amount, source_post_id, timestamp: clock::timestamp_ms(clock),
        });
    }

    /// Trading revenue is not a tip. Emit a distinct event to avoid duplicate tip/revenue rows.
    public(package) fun deposit_spt_coin<T>(
        vault: &mut PoCBeneficiaryVault,
        expected_beneficiary: address,
        fee_coin: Coin<T>,
        source_post_id: Option<address>,
        min_vault_deposit_amount: u64,
        clock: &Clock,
        _ctx: &TxContext
    ) {
        let amount = credit_vault(vault, expected_beneficiary, fee_coin, min_vault_deposit_amount);
        if (amount == 0) { return };
        event::emit(PoCBeneficiaryVaultSptDepositEvent {
            vault_id: object::uid_to_address(&vault.id),
            beneficiary: vault.beneficiary,
            coin_type: type_name::with_defining_ids<T>(),
            amount, source_post_id, timestamp: clock::timestamp_ms(clock),
        });
    }

    fun credit_vault<T>(
        vault: &mut PoCBeneficiaryVault,
        expected_beneficiary: address,
        fee_coin: Coin<T>,
        min_vault_deposit_amount: u64,
    ): u64 {
        assert_vault_version(vault);
        assert!(vault.beneficiary == expected_beneficiary, EWrongBeneficiary);
        let amount = coin::value(&fee_coin);
        if (amount == 0) {
            coin::destroy_zero(fee_coin);
            return 0
        };
        assert!(amount >= min_vault_deposit_amount, EDEPOSIT_BELOW_MINIMUM);
        let key = VaultBalanceKey<T> {};
        let incoming = coin::into_balance(fee_coin);
        if (bag::contains(&vault.balances, key)) {
            let slot: &mut Balance<T> = bag::borrow_mut(&mut vault.balances, key);
            balance::join(slot, incoming);
        } else {
            bag::add(&mut vault.balances, key, incoming);
        };
        amount
    }

    /// Claim entire balance for coin type `T` with treasury fee (bps) and optional referrer slice.
    public(package) fun claim_vault_balance<T>(
        vault: &mut PoCBeneficiaryVault,
        treasury: &EcosystemTreasury,
        treasury_fee_bps: u64,
        max_referral_bps: u64,
        referrer_opt: Option<address>,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        assert_vault_version(vault);
        assert!(tx_context::sender(ctx) == vault.beneficiary, EUnauthorized);
        assert!(treasury_fee_bps <= 10000 && max_referral_bps <= 10000, EBpsTooLarge);

        let key = VaultBalanceKey<T> {};
        assert!(
            bag::contains_with_type<VaultBalanceKey<T>, Balance<T>>(&vault.balances, key),
            EVaultEmpty
        );
        let stored_balance = bag::remove<VaultBalanceKey<T>, Balance<T>>(&mut vault.balances, key);
        let gross = balance::value(&stored_balance);
        assert!(gross > 0, EVaultEmpty);

        if (option::is_some(&referrer_opt)) {
            let r = *option::borrow(&referrer_opt);
            assert!(r != @0x0 && r != vault.beneficiary, EInvalidReferrer);
        };

        let treasury_amt = (gross * treasury_fee_bps) / 10000;
        let after_treasury = gross - treasury_amt;
        let referrer_amt = if (option::is_some(&referrer_opt)) {
            (after_treasury * max_referral_bps) / 10000
        } else {
            0
        };
        let beneficiary_amt = gross - treasury_amt - referrer_amt;
        assert!(
            treasury_amt + referrer_amt + beneficiary_amt == gross,
            EClaimInvariant
        );

        let mut all_coin = coin::from_balance(stored_balance, ctx);

        if (treasury_amt > 0) {
            let treasury_coin = coin::split(&mut all_coin, treasury_amt, ctx);
            transfer::public_transfer(treasury_coin, profile::get_treasury_address(treasury));
        };
        if (referrer_amt > 0) {
            let ref_addr = *option::borrow(&referrer_opt);
            let ref_coin = coin::split(&mut all_coin, referrer_amt, ctx);
            transfer::public_transfer(ref_coin, ref_addr);
        };
        if (beneficiary_amt > 0) {
            let ben_coin = coin::split(&mut all_coin, beneficiary_amt, ctx);
            transfer::public_transfer(ben_coin, vault.beneficiary);
        };
        coin::destroy_zero(all_coin);

        event::emit(PoCBeneficiaryVaultClaimedEvent {
            vault_id: object::uid_to_address(&vault.id),
            beneficiary: vault.beneficiary,
            coin_type: type_name::with_defining_ids<T>(),
            referrer: referrer_opt,
            treasury_amount: treasury_amt,
            referrer_amount: referrer_amt,
            beneficiary_amount: beneficiary_amt,
            join_referral_applied: false,
            timestamp: clock::timestamp_ms(clock),
        });
    }

    /// Claim vault balance when the linked wallet differs from `vault.beneficiary` (identity-routed vaults).
    public(package) fun claim_vault_balance_for_linked_wallet<T>(
        vault: &mut PoCBeneficiaryVault,
        linked_wallet: address,
        treasury: &EcosystemTreasury,
        treasury_fee_bps: u64,
        join_referral_bps: u64,
        apply_join_referral: bool,
        join_referrer_opt: Option<address>,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        assert_vault_version(vault);
        assert!(tx_context::sender(ctx) == linked_wallet, EUnauthorized);
        assert!(treasury_fee_bps <= 10000 && join_referral_bps <= 10000, EBpsTooLarge);

        let key = VaultBalanceKey<T> {};
        assert!(
            bag::contains_with_type<VaultBalanceKey<T>, Balance<T>>(&vault.balances, key),
            EVaultEmpty
        );
        let stored_balance = bag::remove<VaultBalanceKey<T>, Balance<T>>(&mut vault.balances, key);
        let gross = balance::value(&stored_balance);
        assert!(gross > 0, EVaultEmpty);

        let (referrer_opt, referrer_amt, join_referral_applied) = if (
            apply_join_referral &&
                join_referral_bps > 0 &&
                option::is_some(&join_referrer_opt)
        ) {
            let r = *option::borrow(&join_referrer_opt);
            assert!(r != @0x0 && r != linked_wallet, EInvalidReferrer);
            let treasury_amt_preview = (gross * treasury_fee_bps) / 10000;
            let after_treasury = gross - treasury_amt_preview;
            let ref_amt = (after_treasury * join_referral_bps) / 10000;
            (join_referrer_opt, ref_amt, true)
        } else {
            (option::none(), 0, false)
        };

        let treasury_amt = (gross * treasury_fee_bps) / 10000;
        let beneficiary_amt = gross - treasury_amt - referrer_amt;
        assert!(
            treasury_amt + referrer_amt + beneficiary_amt == gross,
            EClaimInvariant
        );

        let mut all_coin = coin::from_balance(stored_balance, ctx);

        if (treasury_amt > 0) {
            let treasury_coin = coin::split(&mut all_coin, treasury_amt, ctx);
            transfer::public_transfer(treasury_coin, profile::get_treasury_address(treasury));
        };
        if (referrer_amt > 0) {
            let ref_addr = *option::borrow(&referrer_opt);
            let ref_coin = coin::split(&mut all_coin, referrer_amt, ctx);
            transfer::public_transfer(ref_coin, ref_addr);
        };
        if (beneficiary_amt > 0) {
            let ben_coin = coin::split(&mut all_coin, beneficiary_amt, ctx);
            transfer::public_transfer(ben_coin, linked_wallet);
        };
        coin::destroy_zero(all_coin);

        event::emit(PoCBeneficiaryVaultClaimedEvent {
            vault_id: object::uid_to_address(&vault.id),
            beneficiary: vault.beneficiary,
            coin_type: type_name::with_defining_ids<T>(),
            referrer: referrer_opt,
            treasury_amount: treasury_amt,
            referrer_amount: referrer_amt,
            beneficiary_amount: beneficiary_amt,
            join_referral_applied,
            timestamp: clock::timestamp_ms(clock),
        });
    }

    /// Sweep remaining balance for coin type `T` to ecosystem treasury (admin end path).
    public(package) fun sweep_vault_balance_to_treasury<T>(
        vault: &mut PoCBeneficiaryVault,
        treasury: &EcosystemTreasury,
        ctx: &mut TxContext
    ): u64 {
        assert_vault_version(vault);
        let key = VaultBalanceKey<T> {};
        if (!bag::contains_with_type<VaultBalanceKey<T>, Balance<T>>(&vault.balances, key)) {
            return 0
        };
        let stored_balance = bag::remove<VaultBalanceKey<T>, Balance<T>>(&mut vault.balances, key);
        let amount = balance::value(&stored_balance);
        if (amount == 0) {
            balance::destroy_zero(stored_balance);
            return 0
        };
        let payout = coin::from_balance(stored_balance, ctx);
        transfer::public_transfer(payout, profile::get_treasury_address(treasury));
        amount
    }

    public(package) fun vault_has_balance<T>(vault: &PoCBeneficiaryVault): bool {
        let key = VaultBalanceKey<T> {};
        if (!bag::contains_with_type<VaultBalanceKey<T>, Balance<T>>(&vault.balances, key)) {
            return false
        };
        let slot: &Balance<T> = bag::borrow(&vault.balances, key);
        balance::value(slot) > 0
    }

    #[test_only]
    public fun balance_for_testing<T>(vault: &PoCBeneficiaryVault): u64 {
        let key = VaultBalanceKey<T> {};
        if (!bag::contains_with_type<VaultBalanceKey<T>, Balance<T>>(&vault.balances, key)) { return 0 };
        balance::value(bag::borrow<VaultBalanceKey<T>, Balance<T>>(&vault.balances, key))
    }

    public entry fun migrate_poc_vault_directory(
        directory: &mut PoCVaultDirectory,
        _: &UpgradeAdminCap,
        ctx: &mut TxContext
    ) {
        let current_version = upgrade::current_version();
        assert!(directory.version < current_version, EWrongVersion);
        let old_version = directory.version;
        directory.version = current_version;
        upgrade::emit_migration_event(
            object::id(directory),
            string::utf8(b"PoCVaultDirectory"),
            old_version,
            tx_context::sender(ctx)
        );
    }

    public entry fun migrate_poc_beneficiary_vault(
        vault: &mut PoCBeneficiaryVault,
        _: &UpgradeAdminCap,
        ctx: &mut TxContext
    ) {
        let current_version = upgrade::current_version();
        assert!(vault.version < current_version, EWrongVersion);
        let old_version = vault.version;
        vault.version = current_version;
        upgrade::emit_migration_event(
            object::id(vault),
            string::utf8(b"PoCBeneficiaryVault"),
            old_version,
            tx_context::sender(ctx)
        );
    }

    #[test_only]
    public fun test_deposit_mys(
        vault: &mut PoCBeneficiaryVault,
        amount: u64,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        let beneficiary = vault.beneficiary;
        let c = coin::mint_for_testing(amount, ctx);
        deposit_coin<MYSO>(vault, beneficiary, c, option::none(), 1, clock, ctx);
    }

    #[test_only]
    /// Shared empty vault for tests that must pass a `PoCBeneficiaryVault` when PoC vault-mode is inactive (unused).
    public fun create_shared_dummy_vault_for_testing(beneficiary: address, ctx: &mut TxContext) {
        transfer::share_object(PoCBeneficiaryVault {
            id: object::new(ctx),
            beneficiary,
            balances: bag::new(ctx),
            version: upgrade::current_version(),
        });
    }
}

#[allow(duplicate_alias, unused_use, lint(public_entry))]
module social_contracts::poc_username_beneficiary {
    use std::string::{Self, String};
    use std::option::{Self, Option};
    use std::vector;

    use myso::{
        object::{Self, UID, ID},
        tx_context::{Self, TxContext},
        clock::{Self, Clock},
        transfer,
        event,
        dynamic_field,
        table::{Self, Table},
        hash as myso_hash,
    };
    use myso::myso::MYSO;
    use social_contracts::upgrade::{Self, UpgradeAdminCap};
    use social_contracts::profile::{Self, ProfileConfig, UsernameRegistry, EcosystemTreasury};
    use social_contracts::poc_vault::{Self as poc_vault, PoCBeneficiaryVault, PoCVaultDirectory};
    use social_contracts::memory;
    use social_contracts::ai_credit;

    const NUM_SHARDS: u64 = 256;

    const STATUS_ACTIVE: u8 = 1;
    const STATUS_CLAIMED: u8 = 2;
    const STATUS_ENDED: u8 = 3;

    const IDENTITY_SOURCE_X: u8 = 1;

    const END_REASON_ADMIN: u8 = 1;

    const EInvalidRecipient: u64 = 12;
    const ETransferNotAccepted: u64 = 13;
    const ENotReservedForSender: u64 = 14;

    public struct PendingBeneficiaryTransferKey has copy, drop, store {}
    public struct AcceptedBeneficiaryTransferKey has copy, drop, store {}

    public struct PendingBeneficiaryTransfer has store, drop {
        recipient: address,
        evidence_hash: vector<u8>,
        proposed_at: u64,
    }

    public struct UsernameBeneficiaryTransferProposedEvent has copy, drop {
        beneficiary_id: address,
        identity_source: u8,
        identity_hash: vector<u8>,
        recipient: address,
        evidence_hash: vector<u8>,
        proposed_by: address,
        proposed_at: u64,
    }

    public struct UsernameBeneficiaryTransferAcceptedEvent has copy, drop {
        beneficiary_id: address,
        identity_source: u8,
        identity_hash: vector<u8>,
        recipient: address,
        accepted_at: u64,
    }

    const EUnauthorized: u64 = 1;
    const EUsernameNotAvailable: u64 = 2;
    const EIdentityAlreadyProvisioned: u64 = 3;
    const EInvalidStatus: u64 = 4;
    const EVerificationFailed: u64 = 5;
    const EWalletAlreadyLinked: u64 = 6;
    const EWalletNotLinked: u64 = 7;
    const EJoinReferralAlreadyPaid: u64 = 8;
    const EInvalidIdentitySource: u64 = 9;
    const EInvalidUsername: u64 = 10;
    const EWrongVersion: u64 = 11;

    public(package) fun assert_directory_version(directory: &PoCUsernameBeneficiaryDirectory) {
        assert!(directory.version == upgrade::current_version(), EWrongVersion);
    }

    public(package) fun assert_shard_version(shard: &PoCUsernameBeneficiaryShard) {
        assert!(shard.version == upgrade::current_version(), EWrongVersion);
    }

    public(package) fun assert_beneficiary_version(beneficiary: &PoCUsernameBeneficiary) {
        assert!(beneficiary.version == upgrade::current_version(), EWrongVersion);
    }

    /// Admin capability for username beneficiary provisioning lifecycle.
    public struct PoCBeneficiaryAdminCap has key, store {
        id: UID,
    }

    public struct CreatorIdentityKey has store, copy, drop {
        source: u8,
        identity_hash: vector<u8>,
    }

    public struct VerificationRequirements has store, copy, drop {
        required_x_handle: String,
    }

    public struct PoCUsernameBeneficiaryDirectory has key {
        id: UID,
        shard_ids: vector<ID>,
        beneficiary_by_identity: Table<CreatorIdentityKey, ID>,
        wallet_by_identity: Table<CreatorIdentityKey, address>,
        version: u64,
    }

    public struct PoCUsernameBeneficiaryShard has key {
        id: UID,
        shard_index: u64,
        username_to_beneficiary: Table<String, ID>,
        version: u64,
    }

    public struct PoCUsernameBeneficiary has key {
        id: UID,
        username: String,
        creator_identity: CreatorIdentityKey,
        verification: VerificationRequirements,
        provisioned_at: u64,
        status: u8,
        claimed_profile_id: Option<address>,
        claimed_by: Option<address>,
        claimed_at: Option<u64>,
        ended_at: Option<u64>,
        ended_by: Option<address>,
        end_reason_code: Option<u8>,
        oracle_evidence_hash: vector<u8>,
        vault_id: address,
        beneficiary_address: address,
        provisioned_by: address,
        join_referral_paid: bool,
        join_referrer: Option<address>,
        join_referral_paid_at: Option<u64>,
        /// The creator's recipient wallet, set at claim (the `wallet` argument, i.e. the accepted
        /// transfer recipient when one exists). Never cleared — vault access keys off it.
        /// Distinct from `claimed_by`, which is the oracle that sent the claim.
        linked_wallet: Option<address>,
        /// Set when the claim found an existing profile on `linked_wallet`: the username stays
        /// locked for that wallet until it calls `adopt_reserved_username` or `release_reserved_username`.
        reserved_for: Option<address>,
        version: u64,
    }

    public struct UsernameBeneficiaryProvisionedEvent has copy, drop {
        beneficiary_id: address,
        username: String,
        creator_identity_source: u8,
        creator_identity_hash: vector<u8>,
        required_x_handle: String,
        beneficiary_address: address,
        vault_id: address,
        provisioned_by: address,
        provisioned_at: u64,
    }

    /// `profile_id` is set when the claim created the creator's profile; `reserved_for` is set
    /// instead when `linked_wallet` already had a profile and the username is held for it.
    public struct UsernameBeneficiaryClaimedEvent has copy, drop {
        beneficiary_id: address,
        username: String,
        profile_id: Option<address>,
        claimed_by: address,
        linked_wallet: address,
        reserved_for: Option<address>,
        oracle_evidence_hash: vector<u8>,
        claimed_at: u64,
    }

    public struct ReservedUsernameAdoptedEvent has copy, drop {
        beneficiary_id: address,
        username: String,
        old_username: Option<String>,
        profile_id: address,
        wallet: address,
        adopted_at: u64,
    }

    public struct ReservedUsernameReleasedEvent has copy, drop {
        beneficiary_id: address,
        username: String,
        wallet: address,
        released_at: u64,
    }

    public struct UsernameBeneficiaryEndedEvent has copy, drop {
        beneficiary_id: address,
        username: String,
        ended_by: address,
        end_reason_code: u8,
        swept_mys_amount: u64,
        ended_at: u64,
    }

    public struct UsernameBeneficiaryConflictEvent has copy, drop {
        username: String,
        existing_beneficiary_id: address,
        attempted_by: address,
    }

    public struct CreatorIdentityWalletLinkedEvent has copy, drop {
        creator_identity_source: u8,
        creator_identity_hash: vector<u8>,
        wallet: address,
        beneficiary_id: address,
        linked_at: u64,
    }

    public(package) fun create_beneficiary_admin_cap(ctx: &mut TxContext): PoCBeneficiaryAdminCap {
        PoCBeneficiaryAdminCap { id: object::new(ctx) }
    }

    public(package) fun bootstrap_init_directory(ctx: &mut TxContext) {
        let mut shard_ids = vector::empty<ID>();
        let mut i = 0u64;
        while (i < NUM_SHARDS) {
            let shard = PoCUsernameBeneficiaryShard {
                id: object::new(ctx),
                shard_index: i,
                username_to_beneficiary: table::new(ctx),
                version: upgrade::current_version(),
            };
            let shard_id = object::id(&shard);
            transfer::share_object(shard);
            vector::push_back(&mut shard_ids, shard_id);
            i = i + 1;
        };
        transfer::share_object(PoCUsernameBeneficiaryDirectory {
            id: object::new(ctx),
            shard_ids,
            beneficiary_by_identity: table::new(ctx),
            wallet_by_identity: table::new(ctx),
            version: upgrade::current_version(),
        });
    }

    public fun is_username_beneficiary_active(
        registry: &UsernameRegistry,
        username: &String,
    ): bool {
        profile::is_username_beneficiary_locked(registry, username)
    }

    public fun shard_index_for_username(username: &String): u64 {
        let bytes = string::as_bytes(username);
        let h = myso_hash::blake2b256(bytes);
        let first = *vector::borrow(&h, 0);
        (first as u64) % NUM_SHARDS
    }

    public fun assert_shard_matches_username(shard: &PoCUsernameBeneficiaryShard, username: &String) {
        assert!(shard.shard_index == shard_index_for_username(username), EUnauthorized);
    }

    fun identity_beneficiary_address(key: &CreatorIdentityKey): address {
        let mut data = vector::empty<u8>();
        vector::push_back(&mut data, key.source);
        vector::append(&mut data, key.identity_hash);
        object::id_to_address(&object::id_from_bytes(myso_hash::blake2b256(&data)))
    }

    public(package) fun derived_identity_beneficiary_address(
        identity_source: u8,
        identity_hash: vector<u8>,
    ): address {
        identity_beneficiary_address(&identity_key(identity_source, identity_hash))
    }

    /// `x_{canonical_handle}` — charset is `a-z`, `0-9`, `_`, `.` only.
    public(package) fun namespaced_offchain_username(handle: vector<u8>): String {
        let canonical = profile::canonical_registry_username_from_bytes(handle);
        let mut bytes = vector[120u8, 95u8];
        vector::append(&mut bytes, *string::as_bytes(&canonical));
        let name = string::utf8(bytes);
        let len = vector::length(string::as_bytes(&name));
        assert!(len >= 2 && len <= 50, EInvalidUsername);
        name
    }

    public(package) fun lookup_beneficiary_id_by_identity(
        directory: &PoCUsernameBeneficiaryDirectory,
        identity_source: u8,
        identity_hash: vector<u8>,
    ): Option<ID> {
        let key = identity_key(identity_source, identity_hash);
        if (table::contains(&directory.beneficiary_by_identity, key)) {
            option::some(*table::borrow(&directory.beneficiary_by_identity, key))
        } else {
            option::none()
        }
    }

    public(package) fun lookup_beneficiary_id_by_username(
        shard: &PoCUsernameBeneficiaryShard,
        username: &String,
    ): Option<ID> {
        if (table::contains(&shard.username_to_beneficiary, *username)) {
            option::some(*table::borrow(&shard.username_to_beneficiary, *username))
        } else {
            option::none()
        }
    }

    public fun username_beneficiary_address(beneficiary: &PoCUsernameBeneficiary): address {
        beneficiary.beneficiary_address
    }

    public fun username_beneficiary_username(beneficiary: &PoCUsernameBeneficiary): String {
        beneficiary.username
    }

    fun canonical_username(username: vector<u8>): String {
        profile::canonical_registry_username_from_bytes(username)
    }

    fun canonical_x_handle(handle: vector<u8>): String {
        profile::canonical_registry_username_from_bytes(handle)
    }

    fun copy_bytes(bytes: &vector<u8>): vector<u8> {
        let mut result = vector::empty<u8>();
        let mut i = 0;
        while (i < vector::length(bytes)) {
            vector::push_back(&mut result, *vector::borrow(bytes, i));
            i = i + 1;
        };
        result
    }

    public fun beneficiary_status(beneficiary: &PoCUsernameBeneficiary): u8 {
        beneficiary.status
    }

    public(package) fun propose_transfer(
        beneficiary: &mut PoCUsernameBeneficiary,
        recipient: address,
        evidence_hash: vector<u8>,
        attested_x_handle: vector<u8>,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_beneficiary_version(beneficiary);
        assert!(beneficiary.status == STATUS_ACTIVE, EInvalidStatus);
        assert!(recipient != @0x0 && recipient != beneficiary.beneficiary_address, EInvalidRecipient);
        assert!(vector::length(&evidence_hash) == 32, EVerificationFailed);
        assert!(canonical_x_handle(attested_x_handle) == beneficiary.verification.required_x_handle, EVerificationFailed);
        assert!(
            !dynamic_field::exists_<AcceptedBeneficiaryTransferKey>(&beneficiary.id, AcceptedBeneficiaryTransferKey {}),
            EInvalidStatus,
        );
        let pending_key = PendingBeneficiaryTransferKey {};
        if (dynamic_field::exists_<PendingBeneficiaryTransferKey>(&beneficiary.id, pending_key)) {
            let _old = dynamic_field::remove<PendingBeneficiaryTransferKey, PendingBeneficiaryTransfer>(&mut beneficiary.id, pending_key);
        };
        let proposed_at = clock::timestamp_ms(clock);
        dynamic_field::add(
            &mut beneficiary.id,
            pending_key,
            PendingBeneficiaryTransfer { recipient, evidence_hash: copy_bytes(&evidence_hash), proposed_at },
        );
        event::emit(UsernameBeneficiaryTransferProposedEvent {
            beneficiary_id: object::id_to_address(&object::id(beneficiary)),
            identity_source: beneficiary.creator_identity.source,
            identity_hash: copy_bytes(&beneficiary.creator_identity.identity_hash),
            recipient,
            evidence_hash,
            proposed_by: tx_context::sender(ctx),
            proposed_at,
        });
    }

    public(package) fun accept_transfer(
        beneficiary: &mut PoCUsernameBeneficiary,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_beneficiary_version(beneficiary);
        assert!(beneficiary.status == STATUS_ACTIVE, EInvalidStatus);
        let pending_key = PendingBeneficiaryTransferKey {};
        assert!(dynamic_field::exists_<PendingBeneficiaryTransferKey>(&beneficiary.id, pending_key), ETransferNotAccepted);
        let pending = dynamic_field::borrow<PendingBeneficiaryTransferKey, PendingBeneficiaryTransfer>(&beneficiary.id, pending_key);
        let recipient = pending.recipient;
        assert!(tx_context::sender(ctx) == recipient, EUnauthorized);
        let _pending = dynamic_field::remove<PendingBeneficiaryTransferKey, PendingBeneficiaryTransfer>(&mut beneficiary.id, pending_key);
        dynamic_field::add(&mut beneficiary.id, AcceptedBeneficiaryTransferKey {}, recipient);
        event::emit(UsernameBeneficiaryTransferAcceptedEvent {
            beneficiary_id: object::id_to_address(&object::id(beneficiary)),
            identity_source: beneficiary.creator_identity.source,
            identity_hash: copy_bytes(&beneficiary.creator_identity.identity_hash),
            recipient,
            accepted_at: clock::timestamp_ms(clock),
        });
    }

    fun identity_key(source: u8, identity_hash: vector<u8>): CreatorIdentityKey {
        assert!(source == IDENTITY_SOURCE_X, EInvalidIdentitySource);
        CreatorIdentityKey { source, identity_hash }
    }

    fun emit_username_conflict(
        username: String,
        existing_beneficiary_id: address,
        attempted_by: address,
    ) {
        event::emit(UsernameBeneficiaryConflictEvent {
            username,
            existing_beneficiary_id,
            attempted_by,
        });
    }

    public(package) fun create_username_beneficiary(
        directory: &mut PoCUsernameBeneficiaryDirectory,
        shard: &mut PoCUsernameBeneficiaryShard,
        vault_directory: &mut PoCVaultDirectory,
        username_registry: &mut UsernameRegistry,
        username: vector<u8>,
        identity_source: u8,
        identity_hash: vector<u8>,
        required_x_handle: vector<u8>,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        assert_directory_version(directory);
        assert_shard_version(shard);
        poc_vault::assert_vault_directory_version(vault_directory);
        let username = canonical_username(username);
        assert_shard_matches_username(shard, &username);
        let username_len = vector::length(string::as_bytes(&username));
        assert!(username_len >= 2 && username_len <= 50, EInvalidUsername);
        let required_x_handle = canonical_x_handle(required_x_handle);
        let creator_identity = identity_key(identity_source, identity_hash);
        let provisioned_by = tx_context::sender(ctx);
        let now = clock::timestamp_ms(clock);

        assert!(profile::is_username_available(username_registry, username), EUsernameNotAvailable);
        if (table::contains(&shard.username_to_beneficiary, username)) {
            let existing_id = *table::borrow(&shard.username_to_beneficiary, username);
            emit_username_conflict(
                username,
                object::id_to_address(&existing_id),
                provisioned_by,
            );
            abort EUsernameNotAvailable
        };
        if (table::contains(&directory.beneficiary_by_identity, creator_identity)) {
            let existing_id = *table::borrow(&directory.beneficiary_by_identity, creator_identity);
            emit_username_conflict(
                username,
                object::id_to_address(&existing_id),
                provisioned_by,
            );
            abort EIdentityAlreadyProvisioned
        };

        profile::lock_username_for_beneficiary(username_registry, username);
        let beneficiary_address = identity_beneficiary_address(&creator_identity);
        let vault_id = poc_vault::ensure_beneficiary_vault(vault_directory, beneficiary_address, ctx);

        let beneficiary = PoCUsernameBeneficiary {
            id: object::new(ctx),
            username,
            creator_identity,
            verification: VerificationRequirements { required_x_handle },
            provisioned_at: now,
            status: STATUS_ACTIVE,
            claimed_profile_id: option::none(),
            claimed_by: option::none(),
            claimed_at: option::none(),
            ended_at: option::none(),
            ended_by: option::none(),
            end_reason_code: option::none(),
            oracle_evidence_hash: vector::empty(),
            vault_id,
            beneficiary_address,
            provisioned_by,
            join_referral_paid: false,
            join_referrer: option::none(),
            join_referral_paid_at: option::none(),
            linked_wallet: option::none(),
            reserved_for: option::none(),
            version: upgrade::current_version(),
        };
        let beneficiary_id = object::id(&beneficiary);
        let beneficiary_addr = object::id_to_address(&beneficiary_id);
        let event_x_handle = beneficiary.verification.required_x_handle;

        transfer::share_object(beneficiary);

        table::add(&mut directory.beneficiary_by_identity, creator_identity, beneficiary_id);
        table::add(&mut shard.username_to_beneficiary, username, beneficiary_id);

        event::emit(UsernameBeneficiaryProvisionedEvent {
            beneficiary_id: beneficiary_addr,
            username,
            creator_identity_source: creator_identity.source,
            creator_identity_hash: creator_identity.identity_hash,
            required_x_handle: event_x_handle,
            beneficiary_address,
            vault_id,
            provisioned_by,
            provisioned_at: now,
        });
    }

    public(package) fun claim_username_beneficiary(
        directory: &mut PoCUsernameBeneficiaryDirectory,
        shard: &mut PoCUsernameBeneficiaryShard,
        username_registry: &mut UsernameRegistry,
        profile_config: &ProfileConfig,
        memory_registry: &mut memory::MemoryRegistry,
        ai_credit_config: &mut ai_credit::AiCreditConfig,
        beneficiary: &mut PoCUsernameBeneficiary,
        evidence_hash: vector<u8>,
        attested_x_handle: vector<u8>,
        display_name: vector<u8>,
        bio: vector<u8>,
        profile_picture_url: vector<u8>,
        cover_photo_url: vector<u8>,
        wallet: address,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        assert_directory_version(directory);
        assert_shard_version(shard);
        assert_beneficiary_version(beneficiary);
        assert!(beneficiary.status == STATUS_ACTIVE, EInvalidStatus);
        assert_shard_matches_username(shard, &beneficiary.username);
        let accepted_key = AcceptedBeneficiaryTransferKey {};
        if (dynamic_field::exists_<AcceptedBeneficiaryTransferKey>(&beneficiary.id, accepted_key)) {
            let accepted_recipient = *dynamic_field::borrow<AcceptedBeneficiaryTransferKey, address>(&beneficiary.id, accepted_key);
            assert!(wallet == accepted_recipient, EUnauthorized);
        } else {
            assert!(
                !dynamic_field::exists_<PendingBeneficiaryTransferKey>(&beneficiary.id, PendingBeneficiaryTransferKey {}),
                ETransferNotAccepted,
            );
        };
        let attested = canonical_x_handle(attested_x_handle);
        assert!(
            attested == beneficiary.verification.required_x_handle,
            EVerificationFailed
        );
        assert!(
            !table::contains(&directory.wallet_by_identity, beneficiary.creator_identity),
            EWalletAlreadyLinked
        );

        // A wallet that already has a profile keeps it: the identity + vault link still happens and
        // the username stays locked for that wallet (adopt or release later, owner-signed).
        let has_profile = option::is_some(&profile::lookup_profile_by_owner(username_registry, wallet));
        let (profile_id, reserved_for) = if (has_profile) {
            (option::none<address>(), option::some(wallet))
        } else {
            let created = profile::create_profile_from_beneficiary_claim(
                username_registry,
                profile_config,
                memory_registry,
                ai_credit_config,
                display_name,
                beneficiary.username,
                bio,
                profile_picture_url,
                cover_photo_url,
                wallet,
                clock,
                ctx,
            );
            (option::some(created), option::none<address>())
        };

        let now = clock::timestamp_ms(clock);
        beneficiary.status = STATUS_CLAIMED;
        beneficiary.claimed_profile_id = profile_id;
        beneficiary.claimed_by = option::some(tx_context::sender(ctx));
        beneficiary.claimed_at = option::some(now);
        beneficiary.oracle_evidence_hash = evidence_hash;
        beneficiary.linked_wallet = option::some(wallet);
        beneficiary.reserved_for = reserved_for;

        table::add(&mut directory.wallet_by_identity, beneficiary.creator_identity, wallet);

        if (!has_profile) {
            // The profile now owns the username; no reservation remains.
            if (table::contains(&shard.username_to_beneficiary, beneficiary.username)) {
                table::remove(&mut shard.username_to_beneficiary, beneficiary.username);
            };
            profile::unlock_username_for_beneficiary(username_registry, beneficiary.username);
        };

        let beneficiary_id = object::id_to_address(&object::id(beneficiary));
        event::emit(CreatorIdentityWalletLinkedEvent {
            creator_identity_source: beneficiary.creator_identity.source,
            creator_identity_hash: beneficiary.creator_identity.identity_hash,
            wallet,
            beneficiary_id,
            linked_at: now,
        });
        event::emit(UsernameBeneficiaryClaimedEvent {
            beneficiary_id,
            username: beneficiary.username,
            profile_id,
            claimed_by: tx_context::sender(ctx),
            linked_wallet: wallet,
            reserved_for,
            oracle_evidence_hash: beneficiary.oracle_evidence_hash,
            claimed_at: now,
        });
    }

    /// The reserved wallet takes the beneficiary username onto its existing profile
    /// (its current username, if any, is freed). Owner-signed; no oracle needed.
    public(package) fun adopt_reserved_username(
        shard: &mut PoCUsernameBeneficiaryShard,
        username_registry: &mut UsernameRegistry,
        beneficiary: &mut PoCUsernameBeneficiary,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_shard_version(shard);
        assert_beneficiary_version(beneficiary);
        assert!(beneficiary.status == STATUS_CLAIMED, EInvalidStatus);
        let wallet = tx_context::sender(ctx);
        assert_reserved_for(beneficiary, wallet);
        assert_shard_matches_username(shard, &beneficiary.username);

        let profile_id = profile::profile_id_for_owner(username_registry, wallet);
        let old_username = profile::reassign_username_for_beneficiary(
            username_registry,
            profile_id,
            beneficiary.username,
            wallet,
        );
        beneficiary.claimed_profile_id = option::some(profile_id);
        beneficiary.reserved_for = option::none();
        if (table::contains(&shard.username_to_beneficiary, beneficiary.username)) {
            table::remove(&mut shard.username_to_beneficiary, beneficiary.username);
        };

        event::emit(ReservedUsernameAdoptedEvent {
            beneficiary_id: object::id_to_address(&object::id(beneficiary)),
            username: beneficiary.username,
            old_username,
            profile_id,
            wallet,
            adopted_at: clock::timestamp_ms(clock),
        });
    }

    /// The reserved wallet declines the username: the lock is released for anyone to claim.
    /// The identity/vault link (`linked_wallet`) is unaffected.
    public(package) fun release_reserved_username(
        shard: &mut PoCUsernameBeneficiaryShard,
        username_registry: &mut UsernameRegistry,
        beneficiary: &mut PoCUsernameBeneficiary,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_shard_version(shard);
        assert_beneficiary_version(beneficiary);
        assert!(beneficiary.status == STATUS_CLAIMED, EInvalidStatus);
        let wallet = tx_context::sender(ctx);
        assert_reserved_for(beneficiary, wallet);
        assert_shard_matches_username(shard, &beneficiary.username);

        profile::unlock_username_for_beneficiary(username_registry, beneficiary.username);
        beneficiary.reserved_for = option::none();
        if (table::contains(&shard.username_to_beneficiary, beneficiary.username)) {
            table::remove(&mut shard.username_to_beneficiary, beneficiary.username);
        };

        event::emit(ReservedUsernameReleasedEvent {
            beneficiary_id: object::id_to_address(&object::id(beneficiary)),
            username: beneficiary.username,
            wallet,
            released_at: clock::timestamp_ms(clock),
        });
    }

    fun assert_reserved_for(beneficiary: &PoCUsernameBeneficiary, wallet: address) {
        assert!(
            option::is_some(&beneficiary.reserved_for)
                && *option::borrow(&beneficiary.reserved_for) == wallet,
            ENotReservedForSender,
        );
    }

    public fun linked_wallet(beneficiary: &PoCUsernameBeneficiary): Option<address> {
        beneficiary.linked_wallet
    }

    public fun reserved_for(beneficiary: &PoCUsernameBeneficiary): Option<address> {
        beneficiary.reserved_for
    }

    public fun claimed_profile_id(beneficiary: &PoCUsernameBeneficiary): Option<address> {
        beneficiary.claimed_profile_id
    }

    public(package) fun claim_username_beneficiary_vault_balance<T>(
        treasury_fee_bps: u64,
        join_referral_bps: u64,
        directory: &PoCUsernameBeneficiaryDirectory,
        beneficiary: &mut PoCUsernameBeneficiary,
        treasury: &EcosystemTreasury,
        vault: &mut PoCBeneficiaryVault,
        join_referrer: Option<address>,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        assert_directory_version(directory);
        assert_beneficiary_version(beneficiary);
        poc_vault::assert_vault_version(vault);
        assert!(beneficiary.status == STATUS_CLAIMED, EInvalidStatus);
        assert!(
            table::contains(&directory.wallet_by_identity, beneficiary.creator_identity),
            EWalletNotLinked
        );
        let linked_wallet = *table::borrow(
            &directory.wallet_by_identity,
            beneficiary.creator_identity,
        );
        // Vault access keys off the recipient wallet recorded at claim, never the username,
        // so it is unaffected by adopting or releasing a reserved username.
        assert!(
            option::is_some(&beneficiary.linked_wallet)
                && *option::borrow(&beneficiary.linked_wallet) == linked_wallet,
            EWalletNotLinked
        );
        assert!(
            poc_vault::vault_routes_to_beneficiary(vault, beneficiary.beneficiary_address),
            EUnauthorized
        );

        let apply_join_referral = !beneficiary.join_referral_paid;
        if (apply_join_referral && option::is_some(&join_referrer)) {
            assert!(!beneficiary.join_referral_paid, EJoinReferralAlreadyPaid);
        };

        poc_vault::claim_vault_balance_for_linked_wallet<T>(
            vault,
            linked_wallet,
            treasury,
            treasury_fee_bps,
            join_referral_bps,
            apply_join_referral,
            join_referrer,
            clock,
            ctx,
        );

        if (apply_join_referral && option::is_some(&join_referrer) && join_referral_bps > 0) {
            beneficiary.join_referral_paid = true;
            beneficiary.join_referrer = join_referrer;
            beneficiary.join_referral_paid_at = option::some(clock::timestamp_ms(clock));
        } else if (apply_join_referral) {
            beneficiary.join_referral_paid = true;
            beneficiary.join_referral_paid_at = option::some(clock::timestamp_ms(clock));
        };
    }

    public(package) fun end_username_beneficiary(
        directory: &mut PoCUsernameBeneficiaryDirectory,
        shard: &mut PoCUsernameBeneficiaryShard,
        username_registry: &mut UsernameRegistry,
        beneficiary: &mut PoCUsernameBeneficiary,
        vault: &mut PoCBeneficiaryVault,
        treasury: &EcosystemTreasury,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        assert_directory_version(directory);
        assert_shard_version(shard);
        assert_beneficiary_version(beneficiary);
        poc_vault::assert_vault_version(vault);
        assert!(beneficiary.status == STATUS_ACTIVE, EInvalidStatus);
        assert_shard_matches_username(shard, &beneficiary.username);
        let ended_by = tx_context::sender(ctx);
        let now = clock::timestamp_ms(clock);
        let reason_code = END_REASON_ADMIN;

        let swept_mys_amount = poc_vault::sweep_vault_balance_to_treasury<MYSO>(
            vault,
            treasury,
            ctx,
        );

        beneficiary.status = STATUS_ENDED;
        beneficiary.ended_at = option::some(now);
        beneficiary.ended_by = option::some(ended_by);
        beneficiary.end_reason_code = option::some(reason_code);

        if (table::contains(&directory.beneficiary_by_identity, beneficiary.creator_identity)) {
            table::remove(&mut directory.beneficiary_by_identity, beneficiary.creator_identity);
        };
        if (table::contains(&shard.username_to_beneficiary, beneficiary.username)) {
            table::remove(&mut shard.username_to_beneficiary, beneficiary.username);
        };
        profile::unlock_username_for_beneficiary(username_registry, beneficiary.username);

        let beneficiary_id = object::id_to_address(&object::id(beneficiary));
        event::emit(UsernameBeneficiaryEndedEvent {
            beneficiary_id,
            username: beneficiary.username,
            ended_by,
            end_reason_code: reason_code,
            swept_mys_amount,
            ended_at: now,
        });
    }

    public entry fun migrate_poc_username_beneficiary_directory(
        directory: &mut PoCUsernameBeneficiaryDirectory,
        _: &UpgradeAdminCap,
        ctx: &mut TxContext
    ) {
        let current_version = upgrade::current_version();
        assert!(directory.version < current_version, EWrongVersion);
        let old_version = directory.version;
        directory.version = current_version;
        upgrade::emit_migration_event(
            object::id(directory),
            string::utf8(b"PoCUsernameBeneficiaryDirectory"),
            old_version,
            tx_context::sender(ctx)
        );
    }

    public entry fun migrate_poc_username_beneficiary_shard(
        shard: &mut PoCUsernameBeneficiaryShard,
        _: &UpgradeAdminCap,
        ctx: &mut TxContext
    ) {
        let current_version = upgrade::current_version();
        assert!(shard.version < current_version, EWrongVersion);
        let old_version = shard.version;
        shard.version = current_version;
        upgrade::emit_migration_event(
            object::id(shard),
            string::utf8(b"PoCUsernameBeneficiaryShard"),
            old_version,
            tx_context::sender(ctx)
        );
    }

    public entry fun migrate_poc_username_beneficiary(
        beneficiary: &mut PoCUsernameBeneficiary,
        _: &UpgradeAdminCap,
        ctx: &mut TxContext
    ) {
        let current_version = upgrade::current_version();
        assert!(beneficiary.version < current_version, EWrongVersion);
        let old_version = beneficiary.version;
        beneficiary.version = current_version;
        upgrade::emit_migration_event(
            object::id(beneficiary),
            string::utf8(b"PoCUsernameBeneficiary"),
            old_version,
            tx_context::sender(ctx)
        );
    }

    #[test_only]
    public fun beneficiary_shard_object_id(
        directory: &PoCUsernameBeneficiaryDirectory,
        username: vector<u8>,
    ): ID {
        let username_str = string::utf8(username);
        let idx = shard_index_for_username(&username_str);
        *vector::borrow(&directory.shard_ids, idx)
    }

    #[test_only]
    public fun join_referral_paid(beneficiary: &PoCUsernameBeneficiary): bool {
        beneficiary.join_referral_paid
    }

    #[test_only]
    public fun test_register_shard_username(
        shard: &mut PoCUsernameBeneficiaryShard,
        username: vector<u8>,
        beneficiary_id: ID,
    ) {
        let username = string::utf8(username);
        if (!table::contains(&shard.username_to_beneficiary, username)) {
            table::add(&mut shard.username_to_beneficiary, username, beneficiary_id);
        };
    }
}
