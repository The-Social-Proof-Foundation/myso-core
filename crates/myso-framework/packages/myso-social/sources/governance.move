// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

/// Governance module for the MySocial network
/// Manages the decentralized governance system with delegate council and community assembly
/// Implements proposal submission, voting, and execution processes
///
/// Delegate panel refresh runs inside [`try_update_delegate_panel_if_due`], which is invoked from
/// `update_delegate_panel` and piggybacked on delegate-election flows (nominations,
/// `vote_for_delegate` / `clear_vote_for_delegate`), proposal submission, delegate **proposal** review
/// votes ([`run_delegate_review_vote`]), and community **finalize** ([`finalize_community_voting_internals`]).
/// Community voting entries ([`community_vote_on_proposal`]) intentionally do not trigger refresh.
/// A refresh applies when the epoch has reached at least one full `delegate_term_epochs` boundary and
/// that boundary has not been applied yet (catch-up: e.g. epoch 93 applies boundary 90 if still pending).
/// Refresh is lazy until one of those transactions runs while eligible; use a keeper if you need a
/// strict wall-clock guarantee when governance is idle.
///
/// The seated council of one registry may unanimously void a nominee before that refresh is due
/// ([`reject_nominee`]). Voiding drops the nominee record, leaves a tombstone in `nominee_addresses`,
/// and bars renomination until the next applied panel. Community votes are cycle-scoped
/// (`DelegateVoteMark.cycle_id`); the veto does not walk voters. Seating preserves the winning
/// generation on `Delegate.vote_generation` so stale marks stay inactive after election.

#[allow(duplicate_alias, unused_use, lint(public_entry))]
module social_contracts::governance {
    use std::{bcs, hash, option, string::{Self, String}, vector};
    
    use myso::{
        object::{Self, UID, ID},
        tx_context::{Self, TxContext},
        clock::{Self, Clock},
        transfer,
        dynamic_field,
        vec_set::{Self, VecSet},
        event,
        table::{Self, Table},
        coin::{Self, Coin},
        balance::{Self, Balance}
    };
    use myso::myso::MYSO;

    use mydata::bf_hmac_encryption::{EncryptedObject, VerifiedDerivedKey, PublicKey, decrypt};
    
    use social_contracts::profile::{Self as profile, EcosystemTreasury, UsernameRegistry};
    use social_contracts::jury::{Self, JuryCase, JuryConfig, JurorRoster};
    use social_contracts::upgrade::{Self, UpgradeAdminCap};

    /// Error codes
    const EUnauthorized: u64 = 0;
    const EInvalidAmount: u64 = 1;
    const EInvalidParameter: u64 = 2;
    const ENotDelegate: u64 = 3;
    const EAlreadyDelegate: u64 = 4;
    const EProposalNotFound: u64 = 6;
    const EInvalidProposalStatus: u64 = 7;
    const EAlreadyVoted: u64 = 8;
    const ENotVotingPhase: u64 = 9;
    const EVotingPeriodNotEnded: u64 = 11;
    const EVotingPeriodEnded: u64 = 12;
    const EExceedsMaxVotes: u64 = 13;
    const EInvalidVoteCount: u64 = 14;
    const EInvalidRegistry: u64 = 15;
    const EAlreadyNominated: u64 = 16;
    const EWrongVersion: u64 = 17;
    const EDelegateAnonNotAllowed: u64 = 18;
    const EOverflow: u64 = 19;
    const ENoExistingVote: u64 = 20;
    const EWrongRegistryForTreasuryRoute: u64 = 21;
    const EUsePlatformVoteEntry: u64 = 22;
    const EProfileRequired: u64 = 23;
    const EJuryHasJurisdiction: u64 = 24;
    const EJuryStageDisabled: u64 = 25;
    const EAlreadyReferred: u64 = 26;
    const EDelegateAlreadyActed: u64 = 27;
    const ENoEscalationTrigger: u64 = 28;
    const EPoolTooSmallForJury: u64 = 29;
    const EWrongJuryCase: u64 = 30;
    const EJuryNotFinished: u64 = 31;
    const EInvalidJuryPolicy: u64 = 32;
    const ENoJuryRecord: u64 = 33;
    const ERefundsOutstanding: u64 = 34;
    const EClaimWindowClosed: u64 = 35;
    const ENothingToClaim: u64 = 36;
    const EAlreadyClaimed: u64 = 37;
    const ENotRefunded: u64 = 38;
    const ENotANominee: u64 = 39;
    const ERejectionWindowClosed: u64 = 40;
    const ENomineeBarredThisCycle: u64 = 41;
    const EAlreadyRejectedNominee: u64 = 42;
    const ENoRejectionVote: u64 = 43;

    /// Forfeiture reason (indexer) — same values as old refund reason codes.
    const FORFEIT_REASON_QUORUM_NOT_MET: u8 = 0;
    const FORFEIT_REASON_COMMUNITY_REJECTED: u8 = 1;
    const FORFEIT_REASON_DELEGATE_REJECTED: u8 = 2;
    const FORFEIT_REASON_JURY_REJECTED: u8 = 3;
    /// For [`ProposalRewardPoolForfeitedToTreasuryEvent`]: ecosystem treasury.
    const TREASURY_ROUTE_ECOSYSTEM: u8 = 0;
    /// Platform governance (on-platform treasury, not the shared ecosystem treasury object).
    const TREASURY_ROUTE_PLATFORM: u8 = 1;

    /// Maximum u64 value for overflow protection
    const MAX_U64: u64 = 18446744073709551615;

    /// Proposal type constants
    const PROPOSAL_TYPE_ECOSYSTEM: u8 = 0;
    const PROPOSAL_TYPE_PROOF_OF_CREATIVITY: u8 = 1;
    const PROPOSAL_TYPE_SPOT: u8 = 2;
    const PROPOSAL_TYPE_PLATFORM: u8 = 3;

    /// Proposal status constants
    const STATUS_SUBMITTED: u8 = 0;
    const STATUS_DELEGATE_REVIEW: u8 = 1;
    const STATUS_COMMUNITY_VOTING: u8 = 2;
    const STATUS_APPROVED: u8 = 3;
    const STATUS_REJECTED: u8 = 4;
    const STATUS_IMPLEMENTED: u8 = 5;
    const STATUS_OWNER_RESCIND: u8 = 6;

    /// Field names for dynamic fields
    const VOTED_COMMUNITY_FIELD: vector<u8> = b"voted_community";
    const DELEGATE_VOTES_FIELD: vector<u8> = b"delegate_votes";
    const VOTED_DELEGATES_LIST_FIELD: vector<u8> = b"voted_delegates_list";
    const DELEGATE_REASONS_FIELD: vector<u8> = b"delegate_reasons";
    const ENCRYPTED_VOTES_FIELD: vector<u8> = b"encrypted_votes";
    const ANON_VOTERS_FIELD: vector<u8> = b"anon_voters";
    /// Per-registry jury policy; absent means the AI jury is off and governance behaves as it always has.
    const JURY_POLICY_FIELD: vector<u8> = b"jury_policy";
    /// Per-proposal jury records, one per human step the jury can take over.
    const JURY_COUNCIL_FIELD: vector<u8> = b"jury_council";
    const JURY_COMMUNITY_FIELD: vector<u8> = b"jury_community";
    /// What each community voter paid for extra votes, so a refund can pay each one back exactly.
    const VOTE_PAID_FIELD: vector<u8> = b"vote_paid";
    /// Set when a community step is refunded because no jury could form.
    const VOTE_REFUND_FIELD: vector<u8> = b"vote_refund";

    /// How long a step waits for a jury that cannot form before it resolves without one: the
    /// council step goes to the community vote, the community step is refunded.
    const JURY_DEFER_MAX_MS: u64 = 2_592_000_000;
    /// How long voters have to claim a refund. After it, the unclaimed rest may go to the treasury.
    const VOTE_REFUND_CLAIM_WINDOW_MS: u64 = 31_536_000_000;

    /// What [`open_jury_for_proposal`] did.
    const ESCALATE_OPENED: u8 = 0;
    const ESCALATE_JURY_PAUSED: u8 = 1;
    const ESCALATE_DEFERRED: u8 = 2;
    const ESCALATE_ADVANCED: u8 = 3;
    const ESCALATE_REFUNDED: u8 = 4;

    const JURY_STAGE_COUNCIL: u8 = 1;
    const JURY_STAGE_COMMUNITY: u8 = 2;

    const JURY_STATE_REFERRING: u8 = 1;
    const JURY_STATE_AWAITING: u8 = 2;
    const JURY_STATE_ESCALATED: u8 = 3;
    const JURY_STATE_DECIDED: u8 = 4;

    const JURY_TRIGGER_REFERRAL_MAJORITY: u8 = 1;
    const JURY_TRIGGER_COUNCIL_TIE: u8 = 2;
    const JURY_TRIGGER_COUNCIL_DEADLINE: u8 = 3;
    const JURY_TRIGGER_QUORUM_NOT_MET: u8 = 4;
    const JURY_TRIGGER_VOTE_TIE: u8 = 5;

    /// Jury menu: option 0 moves the proposal forward (council: to the community vote; community:
    /// approve), option 1 rejects it.
    const JURY_OUTCOME_FORWARD: u8 = 0;
    const JURY_OUTCOME_REJECT: u8 = 1;

    const JURY_ACTION_ADVANCE: u8 = 0;
    const JURY_ACTION_APPROVE: u8 = 1;
    const JURY_ACTION_REJECT: u8 = 2;
    /// The case could not seat a jury; its fee went back to the pool and the step waits again.
    const JURY_ACTION_DEFERRED: u8 = 3;

    const JURY_EVIDENCE_KIND_PROPOSAL: u8 = 1;
    /// Stored on a case so an indexer can tell it is not a task case's failure path.
    const JURY_FAILURE_PATH_DEFAULT_DECISION: u8 = 2;
    const NO_DECISION: u8 = 255;

    /// Admin capability for Governance system management
    public struct GovernanceAdminCap has key, store {
        id: UID,
    }

    /// Governance registry that keeps track of all delegates and proposals
    public struct GovernanceDAO has key {
        id: UID,
        /// Registry type identifier (ecosystem, proof of creativity, platform)
        registry_type: u8,
        /// Configuration parameters
        delegate_count: u64,
        delegate_term_epochs: u64,
        proposal_submission_cost: u64,
        max_votes_per_user: u64,
        quadratic_base_cost: u64,
        voting_period_ms: u64,  // Voting period duration in milliseconds
        quorum_votes: u64,  // Minimum number of votes required for a valid proposal outcome
        /// Tables and mappings
        delegates: Table<address, Delegate>,
        proposals: Table<ID, bool>,
        proposal_types: Table<ID, u8>,
        proposals_by_status: Table<u8, vector<ID>>,
        treasury: Balance<MYSO>, /// Treasury for proposal costs and rewards
        nominated_delegates: Table<address, NominatedDelegate>,
        delegate_addresses: VecSet<address>,
        nominee_addresses: VecSet<address>,
        /// target -> (voter -> cycle-scoped upvote mark)
        voters: Table<address, Table<address, DelegateVoteMark>>,
        version: u64,
        /// Largest epoch boundary `k * delegate_term_epochs` for which a full panel election has run (`0` = none yet).
        last_delegate_panel_boundary_epoch: u64,
        /// Next nomination cycle id (starts at 1; 0 is reserved for founding delegates).
        next_vote_cycle: u64,
        /// Seated-delegate rejection ballots keyed by nominee address.
        nominee_ballots: Table<address, NomineeBallot>,
        /// Voided nominee -> `last_delegate_panel_boundary_epoch` captured at the void.
        nominee_bars: Table<address, u64>,
    }

    /// Cycle-scoped community rating on a nominee or seated delegate.
    public struct DelegateVoteMark has store, drop {
        upvote: bool,
        cycle_id: u64,
    }

    /// Unanimous-rejection ballot for one nominee cycle (seated delegates only).
    public struct NomineeBallot has store, drop {
        cycle_id: u64,
        voters: VecSet<address>,
    }

    /// Delegate struct representing a member of the delegate council
    public struct Delegate has store {
        address: address,
        upvotes: u64,
        downvotes: u64,
        proposals_reviewed: u64,
        proposals_submitted: u64,
        sided_winning_proposals: u64,  // Number of proposals where delegate voted with the winning side
        sided_losing_proposals: u64,   // Number of proposals where delegate voted with the losing side
        term_start: u64,  // Epoch when term started
        term_end: u64,    // Epoch when term ends
        /// Generation those up/down counters belong to (`0` for founding; otherwise a nomination cycle).
        vote_generation: u64,
    }

    /// Nominee struct representing a user nominated but not yet active
    public struct NominatedDelegate has store {
        address: address,
        scheduled_term_start_epoch: u64,
        upvotes: u64,
        downvotes: u64,
        cycle_id: u64,
    }

    /// Proposal struct representing a governance proposal
    public struct Proposal has key {
        id: UID,
        title: String,
        description: String,
        proposal_type: u8,  // Ecosystem, Proof of Creativity, Platform
        reference_id: Option<ID>,  // Optional reference to content/post ID
        metadata_json: Option<String>, // Optional JSON metadata string
        submitter: address,
        submission_time: u64,
        delegate_approval_count: u64,
        delegate_rejection_count: u64,
        community_votes_for: u64,
        community_votes_against: u64,
        status: u8,  // Submitted, DelegateReview, CommunityVoting, Approved, Rejected, Implemented
        voting_start_time: u64,  // Voting start time in milliseconds
        voting_end_time: u64,    // Voting end time in milliseconds
        reward_pool: Balance<MYSO>,
    }

    /// Vote struct for tracking individual votes - unused fields removed
    public struct Vote has store, drop {}

    /// How the AI jury backs up the human steps of one registry. Stored as a dynamic field on the
    /// registry, so adding it changes no object layout.
    public struct RegistryJuryPolicy has store, copy, drop {
        council_stage_enabled: bool,
        community_stage_enabled: bool,
        /// A proposal's council window runs from the later of its submission and this time, so
        /// proposals already waiting when the policy is switched on get a full window.
        enabled_at_ms: u64,
        council_window_ms: u64,
        jury_size: u64,
        round2_size: u64,
        jury_fee_bps: u64,
        /// 0 means no cap.
        jury_fee_cap_mist: u64,
        min_pool_for_jury_mist: u64,
        quorum: u64,
        approval_bps_council: u64,
        approval_bps_community: u64,
    }

    /// One step of one proposal that the jury has taken, or may take, over.
    public struct JuryReview has store, drop {
        stage: u8,
        state: u8,
        trigger: u8,
        /// Delegates who asked for the jury instead of voting (council step only).
        referrers: vector<address>,
        case_id: Option<ID>,
        escalated_at_ms: u64,
        decided_at_ms: u64,
        decision: u8,
        /// When this step first found no jury able to form; 0 if it never has. The 30-day wait is
        /// measured from here and never restarts.
        deferred_since_ms: u64,
    }

    public struct VotePayments has store {
        paid: Table<address, u64>,
        total_mist: u64,
    }

    /// A community step refunded because no jury could form. Voters pull their own share, so the
    /// refund never loops over every voter.
    public struct VoteRefund has store {
        refunded_at_ms: u64,
        claim_deadline_ms: u64,
        /// What the pool held for voters when the refund happened.
        voter_pool_mist: u64,
        /// Sum of what voters paid; each claim pays `paid * voter_pool_mist / paid_total_mist`.
        paid_total_mist: u64,
        /// Paid amounts not yet claimed. Zero means only rounding dust is left in the pool.
        outstanding_paid_mist: u64,
        claimed: Table<address, u64>,
    }

    public struct JuryUnavailableEvent has copy, drop {
        proposal_id: ID,
        stage: u8,
        /// Set when a case opened but could not seat its jurors; its fee went back to the pool.
        case_id: Option<ID>,
        formable_seats: u64,
        required_seats: u64,
        deferred_since_ms: u64,
        at_ms: u64,
    }

    public struct ProposalRefundedJuryUnavailableEvent has copy, drop {
        proposal_id: ID,
        submitter: address,
        submitter_refund_mist: u64,
        voter_refund_pool_mist: u64,
        claim_deadline_ms: u64,
        refunded_at_ms: u64,
    }

    public struct VoteRefundClaimedEvent has copy, drop {
        proposal_id: ID,
        voter: address,
        amount_mist: u64,
        claimed_at_ms: u64,
    }

    public struct VoteRefundsSweptEvent has copy, drop {
        proposal_id: ID,
        recipient: address,
        amount_mist: u64,
        swept_at_ms: u64,
    }

    /// Records the exact treasury transfer (or zero remainder) from a finished jury case.
    public struct JuryCaseRemainderSweptEvent has copy, drop {
        case_id: ID,
        recipient: address,
        amount_mist: u64,
    }

    public struct JuryPolicyUpdatedEvent has copy, drop {
        registry_id: ID,
        council_stage_enabled: bool,
        community_stage_enabled: bool,
        council_window_ms: u64,
        jury_size: u64,
        round2_size: u64,
        jury_fee_bps: u64,
        jury_fee_cap_mist: u64,
        min_pool_for_jury_mist: u64,
        quorum: u64,
        approval_bps_council: u64,
        approval_bps_community: u64,
        updated_at_ms: u64,
    }

    public struct DelegateReferredToJuryEvent has copy, drop {
        proposal_id: ID,
        delegate_address: address,
        reason: Option<String>,
        referral_count: u64,
        majority_reached: bool,
        referred_at_ms: u64,
    }

    public struct ProposalEscalatedToJuryEvent has copy, drop {
        proposal_id: ID,
        stage: u8,
        trigger: u8,
        case_id: ID,
        jury_fee_mist: u64,
        pool_remaining_mist: u64,
        escalated_at_ms: u64,
    }

    /// The community vote ended with no quorum or a tie, and the registry hands that to the jury.
    public struct CommunityVoteNeedsJuryEvent has copy, drop {
        proposal_id: ID,
        trigger: u8,
        votes_for: u64,
        votes_against: u64,
        quorum_votes: u64,
        time_ms: u64,
    }

    /// `decision`: 0 forward (advance or approve), 1 reject. `failed` means the jury could not
    /// decide and the step's default applied.
    public struct JuryDecisionAppliedEvent has copy, drop {
        proposal_id: ID,
        stage: u8,
        decision: u8,
        failed: bool,
        case_id: Option<ID>,
        applied_at_ms: u64,
    }

    public struct ProposalRejectedByJuryEvent has copy, drop {
        proposal_id: ID,
        stage: u8,
        rejection_time: u64,
    }

    /// Event emitted when a new delegate is elected
    public struct DelegateElectedEvent has copy, drop {
        delegate_address: address,
        term_start: u64,
        term_end: u64,
        registry_type: u8,
        upvotes: u64,
        downvotes: u64,
        vote_generation: u64,
        registry_id: ID,
    }

    /// Event emitted when a user is nominated to become a delegate in a future term
    public struct DelegateNominatedEvent has copy, drop {
        nominee_address: address,
        scheduled_term_start_epoch: u64,
        registry_type: u8,
        cycle_id: u64,
        registry_id: ID,
    }

    /// Event emitted when a delegate or nominee is voted for/against
    public struct DelegateVotedEvent has copy, drop {
        target_address: address,
        voter: address,
        is_active_delegate: bool,
        upvote: bool,
        new_upvote_count: u64,
        new_downvote_count: u64,
        registry_type: u8,
        cycle_id: u64,
        registry_id: ID,
    }

    /// Event emitted when a user clears their delegate/nominee up or down vote
    public struct DelegateVoteClearedEvent has copy, drop {
        target_address: address,
        voter: address,
        is_active_delegate: bool,
        new_upvote_count: u64,
        new_downvote_count: u64,
        registry_type: u8,
        cycle_id: u64,
        registry_id: ID,
    }

    /// Event emitted when a seated delegate casts a nominee rejection
    public struct NomineeRejectionCastEvent has copy, drop {
        nominee_address: address,
        delegate_address: address,
        cycle_id: u64,
        rejection_count: u64,
        seated_count: u64,
        registry_type: u8,
        registry_id: ID,
    }

    /// Event emitted when a seated delegate withdraws a nominee rejection
    public struct NomineeRejectionWithdrawnEvent has copy, drop {
        nominee_address: address,
        delegate_address: address,
        cycle_id: u64,
        rejection_count: u64,
        seated_count: u64,
        registry_type: u8,
        registry_id: ID,
    }

    /// Event emitted when the seated council unanimously voids a nominee for the current cycle
    public struct NomineeVoidedEvent has copy, drop {
        nominee_address: address,
        cycle_id: u64,
        registry_type: u8,
        registry_id: ID,
        cleared_upvotes: u64,
        cleared_downvotes: u64,
    }

    /// Event emitted when a proposal is submitted
    public struct ProposalSubmittedEvent has copy, drop {
        proposal_id: ID,
        title: String,
        description: String,
        proposal_type: u8,
        reference_id: Option<ID>,
        metadata_json: Option<String>,
        submitter: address,
        reward_amount: u64,
        submission_time: u64,
    }

    /// Event emitted when a delegate votes on a proposal
    public struct DelegateVoteEvent has copy, drop {
        proposal_id: ID,
        delegate_address: address,
        approve: bool,
        vote_time: u64,
        reason: Option<String>,
    }

    /// Event emitted when a community member votes on a proposal
    public struct CommunityVoteEvent has copy, drop {
        proposal_id: ID,
        voter: address,
        vote_weight: u64,
        approve: bool,
        vote_time: u64,
        vote_cost: u64,
    }

    /// Event emitted when an anonymous vote is submitted
    public struct AnonymousVoteEvent has copy, drop {
        proposal_id: ID,
        voter: address,
        vote_time: u64,
        encrypted_vote_data: vector<u8>, // Raw encrypted vote data for indexer storage
    }

    /// Event emitted when a proposal is approved by the delegate council
    public struct ProposalApprovedForVotingEvent has copy, drop {
        proposal_id: ID,
        voting_start_time: u64,
        voting_end_time: u64,
    }

    /// Event emitted when a proposal is rejected by the delegate council
    public struct ProposalRejectedEvent has copy, drop {
        proposal_id: ID,
        rejection_time: u64,
    }

    /// Event emitted when a proposal is approved by the community
    public struct ProposalApprovedEvent has copy, drop {
        proposal_id: ID,
        approval_time: u64,
        votes_for: u64,
        votes_against: u64,
    }

    /// Event emitted when a proposal is rejected by the community
    public struct ProposalRejectedByCommunityEvent has copy, drop {
        proposal_id: ID,
        rejection_time: u64,
        votes_for: u64,
        votes_against: u64,
    }

    /// Event emitted when a proposal is implemented
    public struct ProposalImplementedEvent has copy, drop {
        proposal_id: ID,
        implementation_time: u64,
        description: Option<String>,
    }

    /// Failed proposal pool sent to a treasury (ecosystem or platform governance) instead of the submitter.
    public struct ProposalRewardPoolForfeitedToTreasuryEvent has copy, drop {
        proposal_id: ID,
        recipient: address,
        amount: u64,
        reason: u8,
        registry_type: u8,
        treasury_route: u8,
        forfeited_time: u64,
    }

    /// Approved proposal: reward pool sent to the submitter when marked implemented.
    public struct ProposalImplementationRewardToSubmitterEvent has copy, drop {
        proposal_id: ID,
        submitter: address,
        amount: u64,
        registry_type: u8,
        sent_time: u64,
    }

    /// Event emitted when vote decryption fails
    public struct VoteDecryptionFailedEvent has copy, drop {
        proposal_id: ID,
        voter: address,
        failure_reason: String,
        timestamp: u64,
    }

    /// Event emitted when a proposal is rescinded by its submitter
    public struct ProposalRescindedEvent has copy, drop {
        proposal_id: ID,
        submitter: address,
        rescind_time: u64,
        refund_amount: u64,
    }

    /// Event emitted when governance parameters are updated
    public struct GovernanceParametersUpdatedEvent has copy, drop {
        registry_type: u8,
        updated_by: address,
        delegate_count: u64,
        delegate_term_epochs: u64,
        proposal_submission_cost: u64,
        max_votes_per_user: u64,
        quadratic_base_cost: u64,
        voting_period_ms: u64,
        quorum_votes: u64,
        timestamp: u64,
    }

    /// Event emitted when a governance registry is created
    /// This event matches the GovernanceRegistryEvent structure expected by the indexer
    public struct GovernanceRegistryCreatedEvent has copy, drop {
        registry_id: ID,
        registry_type: u8,
        delegate_count: u64,
        delegate_term_epochs: u64,
        proposal_submission_cost: u64,
        max_votes_per_user: u64,
        quadratic_base_cost: u64,
        voting_period_ms: u64,
        quorum_votes: u64,
        updated_at: u64, // Using updated_at to match indexer structure (represents creation time)
    }

    /// Event emitted when a delegate panel refresh applies a completed term boundary
    /// (`last_delegate_panel_boundary_epoch` on the DAO).
    public struct DelegatePanelRefreshedEvent has copy, drop {
        registry_id: ID,
        boundary_epoch: u64,
        registry_type: u8,
        executed_at_epoch: u64,
    }

    /// PoC + SPoT governance registry IDs returned from bootstrap for wiring into module configs.
    public struct BootstrapGovernanceRegistryIds has copy, drop {
        poc_governance_registry_id: ID,
        spot_governance_registry_id: ID,
    }

    public fun poc_governance_registry_id(ids: &BootstrapGovernanceRegistryIds): ID {
        ids.poc_governance_registry_id
    }

    public fun spot_governance_registry_id(ids: &BootstrapGovernanceRegistryIds): ID {
        ids.spot_governance_registry_id
    }

    /// Bootstrap initialization function - creates the governance registries.
    /// Returns PoC and SPoT registry IDs for wiring into [`proof_of_creativity`] and [`social_proof_of_truth`].
    public(package) fun bootstrap_init(clock: &Clock, ctx: &mut TxContext): BootstrapGovernanceRegistryIds {
        let current_time = clock::timestamp_ms(clock);
        let founder = tx_context::sender(ctx);

        // Create MySocial Ecosystem Governance Registry
        let mut ecosystem_registry = GovernanceDAO {
            id: object::new(ctx),
            registry_type: PROPOSAL_TYPE_ECOSYSTEM,
            // Configuration parameters specific to ecosystem governance
            delegate_count: 3, // Larger council for ecosystem decisions
            delegate_term_epochs: 90, // 3 months for ecosystem delegates
            proposal_submission_cost: 100_000_000_000, // 100 MYSO for ecosystem proposals
            max_votes_per_user: 10, // Up to 10 votes per user
            quadratic_base_cost: 10_000_000_000, // 10 MYSO per additional vote
            voting_period_ms: 7 * 24 * 60 * 60 * 1000, // 7 days in milliseconds for ecosystem votes
            quorum_votes: 20, // 20 votes required for ecosystem proposals
            // Tables
            delegates: table::new<address, Delegate>(ctx),
            proposals: table::new<ID, bool>(ctx),
            proposal_types: table::new<ID, u8>(ctx),
            proposals_by_status: table::new<u8, vector<ID>>(ctx),
            treasury: balance::zero(),
            nominated_delegates: table::new<address, NominatedDelegate>(ctx),
            delegate_addresses: vec_set::empty<address>(),
            nominee_addresses: vec_set::empty<address>(),
            voters: table::new<address, Table<address, DelegateVoteMark>>(ctx),
            version: upgrade::current_version(),
            last_delegate_panel_boundary_epoch: 0,
            next_vote_cycle: 1,
            nominee_ballots: table::new<address, NomineeBallot>(ctx),
            nominee_bars: table::new<address, u64>(ctx),
        };
        
        // Initialize ecosystem registry's status tables
        initialize_registry_tables(&mut ecosystem_registry, ctx);
        
        // Get ecosystem registry ID before sharing
        let ecosystem_registry_id = object::id(&ecosystem_registry);
        
        // Emit event for ecosystem registry creation
        event::emit(GovernanceRegistryCreatedEvent {
            registry_id: ecosystem_registry_id,
            registry_type: PROPOSAL_TYPE_ECOSYSTEM,
            delegate_count: ecosystem_registry.delegate_count,
            delegate_term_epochs: ecosystem_registry.delegate_term_epochs,
            proposal_submission_cost: ecosystem_registry.proposal_submission_cost,
            max_votes_per_user: ecosystem_registry.max_votes_per_user,
            quadratic_base_cost: ecosystem_registry.quadratic_base_cost,
            voting_period_ms: ecosystem_registry.voting_period_ms,
            quorum_votes: ecosystem_registry.quorum_votes,
            updated_at: current_time,
        });

        seed_founding_delegate(&mut ecosystem_registry, founder, ctx);
        
        // Share the ecosystem registry object
        transfer::share_object(ecosystem_registry);
        
        // Create Proof of Creativity Governance Registry
        let mut proof_of_creativity_registry = GovernanceDAO {
            id: object::new(ctx),
            registry_type: PROPOSAL_TYPE_PROOF_OF_CREATIVITY,
            // Configuration parameters specific to proof of creativity governance
            delegate_count: 2, // Smaller council for proof of creativity
            delegate_term_epochs: 180, // 3 months for proof of creativity delegates
            proposal_submission_cost: 25_000_000_000, // 25 MYSO for proof of creativity
            max_votes_per_user: 3, // Up to 3 votes per user
            quadratic_base_cost: 2_500_000_000, // 2.5 MYSO per additional vote
            voting_period_ms: 24 * 60 * 60 * 1000, // 1 day in milliseconds for proof of creativity votes
            quorum_votes: 10, // 10 votes required for proof of creativity proposals
            // Tables
            delegates: table::new<address, Delegate>(ctx),
            proposals: table::new<ID, bool>(ctx),
            proposal_types: table::new<ID, u8>(ctx),
            proposals_by_status: table::new<u8, vector<ID>>(ctx),
            treasury: balance::zero(),
            nominated_delegates: table::new<address, NominatedDelegate>(ctx),
            delegate_addresses: vec_set::empty<address>(),
            nominee_addresses: vec_set::empty<address>(),
            voters: table::new<address, Table<address, DelegateVoteMark>>(ctx),
            version: upgrade::current_version(),
            last_delegate_panel_boundary_epoch: 0,
            next_vote_cycle: 1,
            nominee_ballots: table::new<address, NomineeBallot>(ctx),
            nominee_bars: table::new<address, u64>(ctx),
        };
        
        // Initialize proof of creativity registry's status tables
        initialize_registry_tables(&mut proof_of_creativity_registry, ctx);
        
        // Get proof of creativity registry ID before sharing
        let proof_of_creativity_registry_id = object::id(&proof_of_creativity_registry);
        
        // Emit event for proof of creativity registry creation
        event::emit(GovernanceRegistryCreatedEvent {
            registry_id: proof_of_creativity_registry_id,
            registry_type: PROPOSAL_TYPE_PROOF_OF_CREATIVITY,
            delegate_count: proof_of_creativity_registry.delegate_count,
            delegate_term_epochs: proof_of_creativity_registry.delegate_term_epochs,
            proposal_submission_cost: proof_of_creativity_registry.proposal_submission_cost,
            max_votes_per_user: proof_of_creativity_registry.max_votes_per_user,
            quadratic_base_cost: proof_of_creativity_registry.quadratic_base_cost,
            voting_period_ms: proof_of_creativity_registry.voting_period_ms,
            quorum_votes: proof_of_creativity_registry.quorum_votes,
            updated_at: current_time,
        });

        seed_founding_delegate(&mut proof_of_creativity_registry, founder, ctx);
        
        // Share the proof of creativity registry object
        transfer::share_object(proof_of_creativity_registry);

        // Create Social Proof of Truth Governance Registry
        let mut spot_registry = GovernanceDAO {
            id: object::new(ctx),
            registry_type: PROPOSAL_TYPE_SPOT,
            delegate_count: 3,
            delegate_term_epochs: 90,
            proposal_submission_cost: 10_000_000_000,
            max_votes_per_user: 5,
            quadratic_base_cost: 1_000_000_000,
            voting_period_ms: 3 * 24 * 60 * 60 * 1000,
            quorum_votes: 10,
            delegates: table::new<address, Delegate>(ctx),
            proposals: table::new<ID, bool>(ctx),
            proposal_types: table::new<ID, u8>(ctx),
            proposals_by_status: table::new<u8, vector<ID>>(ctx),
            treasury: balance::zero(),
            nominated_delegates: table::new<address, NominatedDelegate>(ctx),
            delegate_addresses: vec_set::empty<address>(),
            nominee_addresses: vec_set::empty<address>(),
            voters: table::new<address, Table<address, DelegateVoteMark>>(ctx),
            version: upgrade::current_version(),
            last_delegate_panel_boundary_epoch: 0,
            next_vote_cycle: 1,
            nominee_ballots: table::new<address, NomineeBallot>(ctx),
            nominee_bars: table::new<address, u64>(ctx),
        };

        initialize_registry_tables(&mut spot_registry, ctx);

        let spot_registry_id = object::id(&spot_registry);

        event::emit(GovernanceRegistryCreatedEvent {
            registry_id: spot_registry_id,
            registry_type: PROPOSAL_TYPE_SPOT,
            delegate_count: spot_registry.delegate_count,
            delegate_term_epochs: spot_registry.delegate_term_epochs,
            proposal_submission_cost: spot_registry.proposal_submission_cost,
            max_votes_per_user: spot_registry.max_votes_per_user,
            quadratic_base_cost: spot_registry.quadratic_base_cost,
            voting_period_ms: spot_registry.voting_period_ms,
            quorum_votes: spot_registry.quorum_votes,
            updated_at: current_time,
        });

        seed_founding_delegate(&mut spot_registry, founder, ctx);
        transfer::share_object(spot_registry);

        BootstrapGovernanceRegistryIds {
            poc_governance_registry_id: proof_of_creativity_registry_id,
            spot_governance_registry_id: spot_registry_id,
        }
    }

    /// Install the founding delegate without going through nomination (bootstrap / platform creation).
    fun seed_founding_delegate(registry: &mut GovernanceDAO, addr: address, ctx: &TxContext) {
        let current_epoch = tx_context::epoch(ctx);
        let delegate_term_epochs = registry.delegate_term_epochs;
        let term_start = current_epoch;
        let term_end = term_start + delegate_term_epochs;

        let new_delegate = Delegate {
            address: addr,
            upvotes: 0,
            downvotes: 0,
            proposals_reviewed: 0,
            proposals_submitted: 0,
            sided_winning_proposals: 0,
            sided_losing_proposals: 0,
            term_start,
            term_end,
            vote_generation: 0,
        };
        table::add(&mut registry.delegates, addr, new_delegate);
        vec_set::insert(&mut registry.delegate_addresses, addr);

        event::emit(DelegateElectedEvent {
            delegate_address: addr,
            term_start,
            term_end,
            registry_type: registry.registry_type,
            upvotes: 0,
            downvotes: 0,
            vote_generation: 0,
            registry_id: object::id(registry),
        });
    }

    fun assert_has_profile(username_registry: &UsernameRegistry, addr: address) {
        assert!(option::is_some(&profile::lookup_profile_by_owner(username_registry, addr)), EProfileRequired);
    }

    fun initialize_registry_tables(registry: &mut GovernanceDAO, _ctx: &mut TxContext) {
        table::add(&mut registry.proposals_by_status, STATUS_SUBMITTED, vector::empty<ID>());
        table::add(&mut registry.proposals_by_status, STATUS_DELEGATE_REVIEW, vector::empty<ID>());
        table::add(&mut registry.proposals_by_status, STATUS_COMMUNITY_VOTING, vector::empty<ID>());
        table::add(&mut registry.proposals_by_status, STATUS_APPROVED, vector::empty<ID>());
        table::add(&mut registry.proposals_by_status, STATUS_REJECTED, vector::empty<ID>());
        table::add(&mut registry.proposals_by_status, STATUS_IMPLEMENTED, vector::empty<ID>());
        table::add(&mut registry.proposals_by_status, STATUS_OWNER_RESCIND, vector::empty<ID>());
    }

    /// Update governance parameters (internal function)
    /// This function does not perform authorization checks - callers must verify permissions
    fun update_governance_parameters_internal(
        registry: &mut GovernanceDAO,
        delegate_count: u64,
        delegate_term_epochs: u64,
        proposal_submission_cost: u64,
        max_votes_per_user: u64,
        quadratic_base_cost: u64,
        voting_period_ms: u64,
        quorum_votes: u64,
        clock: &Clock,
        _ctx: &mut TxContext
    ) {
        // Check version compatibility
        assert!(registry.version == upgrade::current_version(), EWrongVersion);
        
        // Ensure parameters are sensible
        assert!(delegate_count > 1, EInvalidParameter);
        assert!(delegate_term_epochs > 0, EInvalidParameter);
        // proposal_submission_cost can be 0
        assert!(max_votes_per_user > 0, EInvalidParameter);
        // quadratic_base_cost can be 0 (if voting is free)
        assert!(voting_period_ms > 0, EInvalidParameter);
        assert!(quorum_votes > 0, EInvalidParameter);
        
        // Update parameters
        registry.delegate_count = delegate_count;
        registry.delegate_term_epochs = delegate_term_epochs;
        registry.proposal_submission_cost = proposal_submission_cost;
        registry.max_votes_per_user = max_votes_per_user;
        registry.quadratic_base_cost = quadratic_base_cost;
        registry.voting_period_ms = voting_period_ms;
        registry.quorum_votes = quorum_votes;
        
        // Emit governance parameters updated event
        event::emit(GovernanceParametersUpdatedEvent {
            registry_type: registry.registry_type,
            updated_by: tx_context::sender(_ctx),
            delegate_count,
            delegate_term_epochs,
            proposal_submission_cost,
            max_votes_per_user,
            quadratic_base_cost,
            voting_period_ms,
            quorum_votes,
            timestamp: clock::timestamp_ms(clock),
        });
    }

    /// Update governance parameters for platform registries
    /// Can only be called by the platform module (which verifies platform ownership)
    /// This function is package-private to prevent direct calls that bypass platform ownership verification
    public(package) fun update_platform_governance_parameters(
        registry: &mut GovernanceDAO,
        platform_developer: address,
        delegate_count: u64,
        delegate_term_epochs: u64,
        proposal_submission_cost: u64,
        max_votes_per_user: u64,
        quadratic_base_cost: u64,
        voting_period_ms: u64,
        quorum_votes: u64,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        // Verify this is a platform registry
        assert!(registry.registry_type == PROPOSAL_TYPE_PLATFORM, EInvalidRegistry);
        
        // Verify caller is platform developer
        let caller = tx_context::sender(ctx);
        assert!(platform_developer == caller, EUnauthorized);
        
        // Call the internal update function
        update_governance_parameters_internal(
            registry,
            delegate_count,
            delegate_term_epochs,
            proposal_submission_cost,
            max_votes_per_user,
            quadratic_base_cost,
            voting_period_ms,
            quorum_votes,
            clock,
            ctx
        );
    }

    /// Update governance parameters for ecosystem/proof-of-creativity registries
    /// Can only be called by governance admin
    public entry fun update_governance_parameters(
        registry: &mut GovernanceDAO,
        _: &GovernanceAdminCap,
        delegate_count: u64,
        delegate_term_epochs: u64,
        proposal_submission_cost: u64,
        max_votes_per_user: u64,
        quadratic_base_cost: u64,
        voting_period_ms: u64,
        quorum_votes: u64,
        clock: &Clock,
        _ctx: &mut TxContext
    ) {
        // Verify this is NOT a platform registry
        assert!(registry.registry_type != PROPOSAL_TYPE_PLATFORM, EInvalidRegistry);
        
        // Call the internal update function
        update_governance_parameters_internal(
            registry,
            delegate_count,
            delegate_term_epochs,
            proposal_submission_cost,
            max_votes_per_user,
            quadratic_base_cost,
            voting_period_ms,
            quorum_votes,
            clock,
            _ctx
        );
    }

    /// Nominate self as a delegate. The sender must own a profile.
    public entry fun nominate_delegate(
        registry: &mut GovernanceDAO,
        username_registry: &UsernameRegistry,
        ctx: &mut TxContext
    ) {
        assert!(registry.version == upgrade::current_version(), EWrongVersion);

        let caller = tx_context::sender(ctx);
        assert_has_profile(username_registry, caller);
        let current_epoch = tx_context::epoch(ctx);

        assert!(!table::contains(&registry.delegates, caller), EAlreadyDelegate);
        assert!(!table::contains(&registry.nominated_delegates, caller), EAlreadyNominated);

        let mut already_refreshed = false;
        if (table::contains(&registry.nominee_bars, caller)) {
            let barred_at = *table::borrow(&registry.nominee_bars, caller);
            let bar_live = barred_at == registry.last_delegate_panel_boundary_epoch;
            if (bar_live && panel_refresh_due(registry, current_epoch)) {
                try_update_delegate_panel_if_due(registry, ctx);
                already_refreshed = true;
            };
            if (table::contains(&registry.nominee_bars, caller)) {
                let barred_at_after = *table::borrow(&registry.nominee_bars, caller);
                if (barred_at_after == registry.last_delegate_panel_boundary_epoch) {
                    abort ENomineeBarredThisCycle
                };
                let _ = table::remove(&mut registry.nominee_bars, caller);
            };
        };

        let cycle_id = registry.next_vote_cycle;
        assert!(cycle_id <= MAX_U64 - 1, EOverflow);
        registry.next_vote_cycle = cycle_id + 1;

        let scheduled_term_start_epoch =
            ((current_epoch / registry.delegate_term_epochs) + 1) * registry.delegate_term_epochs;

        let nominated_delegate = NominatedDelegate {
            address: caller,
            scheduled_term_start_epoch,
            upvotes: 0,
            downvotes: 0,
            cycle_id,
        };
        table::add(&mut registry.nominated_delegates, caller, nominated_delegate);
        vec_set::insert(&mut registry.nominee_addresses, caller);

        // Voter tables outlive a nomination (void, lost election, lost seat) and are reused;
        // stale marks are ignored because their `cycle_id` no longer matches.
        if (!table::contains(&registry.voters, caller)) {
            table::add(&mut registry.voters, caller, table::new<address, DelegateVoteMark>(ctx));
        };

        event::emit(DelegateNominatedEvent {
            nominee_address: caller,
            scheduled_term_start_epoch,
            registry_type: registry.registry_type,
            cycle_id,
            registry_id: object::id(registry),
        });

        if (!already_refreshed) {
            try_update_delegate_panel_if_due(registry, ctx);
        };
    }

    /// Vote for or against a delegate or nominee delegate.
    /// Positive votes support the target, negative votes express disapproval.
    /// Users can change their vote at any time. The sender must own a profile.
    /// Only a mark whose `cycle_id` matches the target's current generation is live.
    public entry fun vote_for_delegate(
        registry: &mut GovernanceDAO,
        username_registry: &UsernameRegistry,
        target_address: address,
        upvote: bool,
        ctx: &mut TxContext
    ) {
        assert!(registry.version == upgrade::current_version(), EWrongVersion);

        let caller = tx_context::sender(ctx);
        assert_has_profile(username_registry, caller);
        assert!(caller != target_address, EUnauthorized);

        let is_active_delegate: bool;
        let upvote_count: u64;
        let downvote_count: u64;
        let generation: u64;

        let same_live_vote: bool;
        if (table::contains(&registry.delegates, target_address)) {
            is_active_delegate = true;
            if (!table::contains(&registry.voters, target_address)) {
                table::add(
                    &mut registry.voters,
                    target_address,
                    table::new<address, DelegateVoteMark>(ctx),
                );
            };
            let result = {
                let delegate = table::borrow_mut(&mut registry.delegates, target_address);
                let voter_table = table::borrow_mut(&mut registry.voters, target_address);
                apply_generation_vote(
                    voter_table,
                    caller,
                    upvote,
                    delegate.vote_generation,
                    &mut delegate.upvotes,
                    &mut delegate.downvotes,
                )
            };
            same_live_vote = result;
            let delegate = table::borrow(&registry.delegates, target_address);
            generation = delegate.vote_generation;
            upvote_count = delegate.upvotes;
            downvote_count = delegate.downvotes;
        } else if (table::contains(&registry.nominated_delegates, target_address)) {
            is_active_delegate = false;
            if (!table::contains(&registry.voters, target_address)) {
                table::add(
                    &mut registry.voters,
                    target_address,
                    table::new<address, DelegateVoteMark>(ctx),
                );
            };
            let result = {
                let nominee = table::borrow_mut(&mut registry.nominated_delegates, target_address);
                let voter_table = table::borrow_mut(&mut registry.voters, target_address);
                apply_generation_vote(
                    voter_table,
                    caller,
                    upvote,
                    nominee.cycle_id,
                    &mut nominee.upvotes,
                    &mut nominee.downvotes,
                )
            };
            same_live_vote = result;
            let nominee = table::borrow(&registry.nominated_delegates, target_address);
            generation = nominee.cycle_id;
            upvote_count = nominee.upvotes;
            downvote_count = nominee.downvotes;
        } else {
            abort ENotDelegate
        };

        if (same_live_vote) {
            try_update_delegate_panel_if_due(registry, ctx);
            return
        };

        event::emit(DelegateVotedEvent {
            target_address,
            voter: caller,
            is_active_delegate,
            upvote,
            new_upvote_count: upvote_count,
            new_downvote_count: downvote_count,
            registry_type: registry.registry_type,
            cycle_id: generation,
            registry_id: object::id(registry),
        });

        try_update_delegate_panel_if_due(registry, ctx);
    }

    /// Apply a vote against counters that belong to `generation`.
    /// A mark from another generation is treated as a first vote for the current generation.
    /// Returns `true` when the caller already has the same live vote (no-op).
    fun apply_generation_vote(
        voter_table: &mut Table<address, DelegateVoteMark>,
        caller: address,
        upvote: bool,
        generation: u64,
        upvotes: &mut u64,
        downvotes: &mut u64,
    ): bool {
        if (table::contains(voter_table, caller)) {
            let previous = table::borrow(voter_table, caller);
            if (previous.cycle_id == generation) {
                if (previous.upvote == upvote) {
                    return true
                };
                if (previous.upvote) {
                    assert!(*upvotes > 0, EOverflow);
                    *upvotes = *upvotes - 1;
                } else {
                    assert!(*downvotes > 0, EOverflow);
                    *downvotes = *downvotes - 1;
                };
                if (upvote) {
                    assert!(*upvotes <= MAX_U64 - 1, EOverflow);
                    *upvotes = *upvotes + 1;
                } else {
                    assert!(*downvotes <= MAX_U64 - 1, EOverflow);
                    *downvotes = *downvotes + 1;
                };
                let mark = table::borrow_mut(voter_table, caller);
                mark.upvote = upvote;
                mark.cycle_id = generation;
                return false
            };
            // Stale mark: overwrite without decrementing current counters.
            let mark = table::borrow_mut(voter_table, caller);
            mark.upvote = upvote;
            mark.cycle_id = generation;
        } else {
            table::add(voter_table, caller, DelegateVoteMark { upvote, cycle_id: generation });
        };

        if (upvote) {
            assert!(*upvotes <= MAX_U64 - 1, EOverflow);
            *upvotes = *upvotes + 1;
        } else {
            assert!(*downvotes <= MAX_U64 - 1, EOverflow);
            *downvotes = *downvotes + 1;
        };
        false
    }

    /// Remove the caller's up or down vote on a delegate or nominee (neutral / undo).
    /// Aborts with `ENoExistingVote` if the caller has no live vote for the current generation.
    public entry fun clear_vote_for_delegate(
        registry: &mut GovernanceDAO,
        target_address: address,
        ctx: &mut TxContext
    ) {
        assert!(registry.version == upgrade::current_version(), EWrongVersion);

        let caller = tx_context::sender(ctx);
        assert!(caller != target_address, EUnauthorized);

        let is_active_delegate: bool;
        let upvote_count: u64;
        let downvote_count: u64;
        let generation: u64;

        if (table::contains(&registry.delegates, target_address)) {
            is_active_delegate = true;
            assert!(table::contains(&registry.voters, target_address), ENoExistingVote);
            let generation_tmp = {
                let delegate = table::borrow(&registry.delegates, target_address);
                delegate.vote_generation
            };
            generation = generation_tmp;

            let previous = {
                let voter_table = table::borrow(&registry.voters, target_address);
                assert!(table::contains(voter_table, caller), ENoExistingVote);
                let mark = table::borrow(voter_table, caller);
                assert!(mark.cycle_id == generation, ENoExistingVote);
                mark.upvote
            };

            let voter_table = table::borrow_mut(&mut registry.voters, target_address);
            let _ = table::remove(voter_table, caller);

            let delegate = table::borrow_mut(&mut registry.delegates, target_address);
            if (previous) {
                assert!(delegate.upvotes > 0, EOverflow);
                delegate.upvotes = delegate.upvotes - 1;
            } else {
                assert!(delegate.downvotes > 0, EOverflow);
                delegate.downvotes = delegate.downvotes - 1;
            };
            upvote_count = delegate.upvotes;
            downvote_count = delegate.downvotes;
        } else if (table::contains(&registry.nominated_delegates, target_address)) {
            is_active_delegate = false;
            assert!(table::contains(&registry.voters, target_address), ENoExistingVote);
            let generation_tmp = {
                let nominee = table::borrow(&registry.nominated_delegates, target_address);
                nominee.cycle_id
            };
            generation = generation_tmp;

            let previous = {
                let voter_table = table::borrow(&registry.voters, target_address);
                assert!(table::contains(voter_table, caller), ENoExistingVote);
                let mark = table::borrow(voter_table, caller);
                assert!(mark.cycle_id == generation, ENoExistingVote);
                mark.upvote
            };

            let voter_table = table::borrow_mut(&mut registry.voters, target_address);
            let _ = table::remove(voter_table, caller);

            let nominee = table::borrow_mut(&mut registry.nominated_delegates, target_address);
            if (previous) {
                assert!(nominee.upvotes > 0, EOverflow);
                nominee.upvotes = nominee.upvotes - 1;
            } else {
                assert!(nominee.downvotes > 0, EOverflow);
                nominee.downvotes = nominee.downvotes - 1;
            };
            upvote_count = nominee.upvotes;
            downvote_count = nominee.downvotes;
        } else {
            abort ENotDelegate
        };

        event::emit(DelegateVoteClearedEvent {
            target_address,
            voter: caller,
            is_active_delegate,
            new_upvote_count: upvote_count,
            new_downvote_count: downvote_count,
            registry_type: registry.registry_type,
            cycle_id: generation,
            registry_id: object::id(registry),
        });

        try_update_delegate_panel_if_due(registry, ctx);
    }

    /// True when a completed `delegate_term_epochs` boundary is still unapplied, including catch-up.
    fun panel_refresh_due(registry: &GovernanceDAO, current_epoch: u64): bool {
        if (current_epoch == 0) {
            return false
        };
        let delegate_term_epochs = registry.delegate_term_epochs;
        if (delegate_term_epochs == 0) {
            return false
        };
        let latest_completed_boundary =
            (current_epoch / delegate_term_epochs) * delegate_term_epochs;
        if (latest_completed_boundary == 0) {
            return false
        };
        registry.last_delegate_panel_boundary_epoch < latest_completed_boundary
    }

    /// When `ctx.epoch()` has reached a completed term boundary that has not yet been applied,
    /// recomputes the delegate council from incumbents and nominees. Otherwise returns immediately.
    fun try_update_delegate_panel_if_due(
        registry: &mut GovernanceDAO,
        ctx: &TxContext
    ) {
        // Check version compatibility
        assert!(registry.version == upgrade::current_version(), EWrongVersion);

        let current_epoch = tx_context::epoch(ctx);
        let delegate_term_epochs = registry.delegate_term_epochs;
        assert!(delegate_term_epochs > 0, EInvalidParameter);

        if (!panel_refresh_due(registry, current_epoch)) {
            return
        };

        let latest_completed_boundary =
            (current_epoch / delegate_term_epochs) * delegate_term_epochs;

        // --- Gather Candidates Data --- 
        let mut candidate_addresses = vector::empty<address>();
        let mut candidate_upvotes = vector::empty<u64>();
        let mut candidate_downvotes = vector::empty<u64>();
        let mut candidate_net_votes = vector::empty<u64>(); // For sorting calculations
        let mut candidate_is_incumbent = vector::empty<bool>(); // Track incumbent status for tie-breaking
        let mut candidate_generations = vector::empty<u64>();

        // Use 1000 as the baseline score where upvotes and downvotes are equal
        let baseline_score: u64 = 1000;

        // 1. Gather Active Delegates (using the tracking set)
        let active_delegate_keys_vec = vec_set::into_keys(registry.delegate_addresses); // Consumes the set
        let len_active = vector::length(&active_delegate_keys_vec);
        
        let mut i = 0;
        while (i < len_active) {
            let addr = *vector::borrow(&active_delegate_keys_vec, i);
            // Need to borrow from the actual table to get full data
            if (table::contains(&registry.delegates, addr)) { // Check existence before borrow
                let delegate: &Delegate = table::borrow(&registry.delegates, addr);
                vector::push_back(&mut candidate_addresses, addr);
                vector::push_back(&mut candidate_upvotes, delegate.upvotes);
                vector::push_back(&mut candidate_downvotes, delegate.downvotes);
                vector::push_back(&mut candidate_is_incumbent, true); // Mark as incumbent
                vector::push_back(&mut candidate_generations, delegate.vote_generation);
                
                // Calculate net votes with baseline offset (allows negative effective scores)
                let net_votes = if (delegate.upvotes >= delegate.downvotes) {
                    // If more upvotes than downvotes, add the difference to baseline
                    baseline_score + (delegate.upvotes - delegate.downvotes)
                } else {
                    // If more downvotes than upvotes, subtract the difference from baseline
                    // But make sure we don't underflow
                    if (delegate.downvotes - delegate.upvotes >= baseline_score) {
                        0 // Minimum score
                    } else {
                        baseline_score - (delegate.downvotes - delegate.upvotes)
                    }
                };
                
                vector::push_back(&mut candidate_net_votes, net_votes);
            };
            // Note: If delegate wasn't found in table (somehow desynced), it's skipped.
            i = i + 1;
        };
        // Recreate the delegate_addresses set as empty, it will be repopulated with winners
        registry.delegate_addresses = vec_set::empty<address>();

        // 2. Gather Nominated Delegates (using the tracking set)
        let nominee_keys_vec = vec_set::into_keys(registry.nominee_addresses); // Consumes the set
        let len_nominated = vector::length(&nominee_keys_vec);
        
        let mut j = 0;
        while (j < len_nominated) {
            let addr = *vector::borrow(&nominee_keys_vec, j);
            // Check if it was already added as an active delegate (shouldn't happen if sets are correct)
            // We can skip this check if we ensure sets are managed correctly.
            // Need to borrow from the actual table to get full data
            if (table::contains(&registry.nominated_delegates, addr)) { // Check existence
                let nominee: &NominatedDelegate = table::borrow(&registry.nominated_delegates, addr);
                vector::push_back(&mut candidate_addresses, addr);
                vector::push_back(&mut candidate_upvotes, nominee.upvotes);
                vector::push_back(&mut candidate_downvotes, nominee.downvotes);
                vector::push_back(&mut candidate_is_incumbent, false); // Mark as non-incumbent
                vector::push_back(&mut candidate_generations, nominee.cycle_id);
                
                // Calculate net votes with baseline offset (allows negative effective scores)
                let net_votes = if (nominee.upvotes >= nominee.downvotes) {
                    // If more upvotes than downvotes, add the difference to baseline
                    baseline_score + (nominee.upvotes - nominee.downvotes)
                } else {
                    // If more downvotes than upvotes, subtract the difference from baseline
                    // But make sure we don't underflow
                    if (nominee.downvotes - nominee.upvotes >= baseline_score) {
                        0 // Minimum score
                    } else {
                        baseline_score - (nominee.downvotes - nominee.upvotes)
                    }
                };
                
                vector::push_back(&mut candidate_net_votes, net_votes);
            };
            j = j + 1;
        };
        // Recreate the nominee_addresses set as empty, losers will not be re-added.
        registry.nominee_addresses = vec_set::empty<address>();

        // --- Sort Candidate Data by net votes (higher is better) --- 
        let candidate_count = vector::length(&candidate_addresses);
        let mut a = 0;
        while (a < candidate_count) {
            let mut b = a + 1;
            while (b < candidate_count) {
                // Compare net votes
                let a_votes = *vector::borrow(&candidate_net_votes, a);
                let b_votes = *vector::borrow(&candidate_net_votes, b);
                
                // If b has more net votes than a, or they're tied but b is an incumbent and a is not, swap them
                let should_swap = if (b_votes > a_votes) {
                    true
                } else if (b_votes == a_votes) {
                    // Tie-breaking: prefer incumbent delegates
                    let a_incumbent = *vector::borrow(&candidate_is_incumbent, a);
                    let b_incumbent = *vector::borrow(&candidate_is_incumbent, b);
                    
                    // Only swap if b is incumbent and a is not
                    b_incumbent && !a_incumbent
                } else {
                    false
                };
                
                if (should_swap) {
                    // Swap addresses
                    let temp_addr = *vector::borrow(&candidate_addresses, a);
                    *vector::borrow_mut(&mut candidate_addresses, a) = *vector::borrow(&candidate_addresses, b);
                    *vector::borrow_mut(&mut candidate_addresses, b) = temp_addr;
                    
                    // Swap upvotes
                    let temp_up = *vector::borrow(&candidate_upvotes, a);
                    *vector::borrow_mut(&mut candidate_upvotes, a) = *vector::borrow(&candidate_upvotes, b);
                    *vector::borrow_mut(&mut candidate_upvotes, b) = temp_up;
                    
                    // Swap downvotes
                    let temp_down = *vector::borrow(&candidate_downvotes, a);
                    *vector::borrow_mut(&mut candidate_downvotes, a) = *vector::borrow(&candidate_downvotes, b);
                    *vector::borrow_mut(&mut candidate_downvotes, b) = temp_down;
                    
                    // Swap net votes
                    let temp_net = *vector::borrow(&candidate_net_votes, a);
                    *vector::borrow_mut(&mut candidate_net_votes, a) = *vector::borrow(&candidate_net_votes, b);
                    *vector::borrow_mut(&mut candidate_net_votes, b) = temp_net;
                    
                    // Swap incumbent status
                    let temp_inc = *vector::borrow(&candidate_is_incumbent, a);
                    *vector::borrow_mut(&mut candidate_is_incumbent, a) = *vector::borrow(&candidate_is_incumbent, b);
                    *vector::borrow_mut(&mut candidate_is_incumbent, b) = temp_inc;

                    let temp_gen = *vector::borrow(&candidate_generations, a);
                    *vector::borrow_mut(&mut candidate_generations, a) = *vector::borrow(&candidate_generations, b);
                    *vector::borrow_mut(&mut candidate_generations, b) = temp_gen;
                };
                b = b + 1;
            };
            a = a + 1;
        };

        // --- Select Winners and Update State --- 
        let num_winners_to_select = registry.delegate_count;
        let actual_candidate_count = vector::length(&candidate_addresses);
        let final_winner_count = if (actual_candidate_count < num_winners_to_select) { actual_candidate_count } else { num_winners_to_select };

        // --- Cleanup Old State --- 
        // 1. Remove *all* previously active delegates from the table
        // We iterate using the keys vector we got earlier
        let mut k = 0;
        while (k < len_active) {
            let addr = *vector::borrow(&active_delegate_keys_vec, k);
            // Check if it exists before removing (might have been removed if somehow duplicated)
            if (table::contains(&registry.delegates, addr)) {
                 let old_delegate = table::remove(&mut registry.delegates, addr);
                 let Delegate { address: _, upvotes: _, downvotes: _, proposals_reviewed: _, proposals_submitted: _, sided_winning_proposals: _, sided_losing_proposals: _, term_start: _, term_end: _, vote_generation: _ } = old_delegate;
            };
            k = k + 1;
        };

        // 2. Remove *all* previously nominated delegates from the table
        let mut l = 0;
        while (l < len_nominated) {
            let addr = *vector::borrow(&nominee_keys_vec, l);
            if (table::contains(&registry.nominated_delegates, addr)) { 
                let old_nominee = table::remove(&mut registry.nominated_delegates, addr);
                let NominatedDelegate { address: _, scheduled_term_start_epoch: _, upvotes: _, downvotes: _, cycle_id: _ } = old_nominee;
             };
             l = l + 1;
        };

        // --- Add Winners to the Delegates Table --- 
        // The delegates table should now be empty. Add the winners.
        let mut m = 0;
        while (m < final_winner_count) {
            let winner_addr = *vector::borrow(&candidate_addresses, m);
            let winner_upvotes = *vector::borrow(&candidate_upvotes, m);
            let winner_downvotes = *vector::borrow(&candidate_downvotes, m);
            let winner_generation = *vector::borrow(&candidate_generations, m);
            
            let term_start = current_epoch;
            let term_end = term_start + delegate_term_epochs;

            let new_delegate = Delegate {
                address: winner_addr,
                upvotes: winner_upvotes,
                downvotes: winner_downvotes,
                proposals_reviewed: 0, // Reset counters
                proposals_submitted: 0,
                sided_winning_proposals: 0,
                sided_losing_proposals: 0,
                term_start: term_start,
                term_end: term_end,
                vote_generation: winner_generation,
            };
            // Add winner to the (previously emptied) delegates table
            table::add(&mut registry.delegates, winner_addr, new_delegate);
            // Add winner's address back to the tracking set
            vec_set::insert(&mut registry.delegate_addresses, winner_addr);

            event::emit(DelegateElectedEvent {
                delegate_address: winner_addr,
                term_start: term_start,
                term_end: term_end,
                registry_type: registry.registry_type,
                upvotes: winner_upvotes,
                downvotes: winner_downvotes,
                vote_generation: winner_generation,
                registry_id: object::id(registry),
            });
            m = m + 1;
        };

        registry.last_delegate_panel_boundary_epoch = latest_completed_boundary;

        event::emit(DelegatePanelRefreshedEvent {
            registry_id: object::id(registry),
            boundary_epoch: latest_completed_boundary,
            registry_type: registry.registry_type,
            executed_at_epoch: current_epoch,
        });

        // Drop helper vectors (still contain sorted candidates / keys after winner pass)
        candidate_addresses.destroy!(|_| {});
        candidate_upvotes.destroy!(|_| {});
        candidate_downvotes.destroy!(|_| {});
        candidate_net_votes.destroy!(|_| {});
        candidate_is_incumbent.destroy!(|_| {});
        candidate_generations.destroy!(|_| {});
        active_delegate_keys_vec.destroy!(|_| {});
        nominee_keys_vec.destroy!(|_| {});
    }

    /// Updates delegate panel at the end of a delegate term cycle (keeper / manual backstop).
    public entry fun update_delegate_panel(
        registry: &mut GovernanceDAO,
        ctx: &mut TxContext
    ) {
        try_update_delegate_panel_if_due(registry, ctx);
    }

    /// A seated delegate rejects a nominee. When every seated delegate has rejected, the nominee
    /// is voided for this cycle. Does not walk community voters or `nominee_addresses`.
    public entry fun reject_nominee(
        registry: &mut GovernanceDAO,
        nominee_address: address,
        ctx: &mut TxContext
    ) {
        assert!(registry.version == upgrade::current_version(), EWrongVersion);
        let caller = tx_context::sender(ctx);
        assert!(table::contains(&registry.delegates, caller), ENotDelegate);
        assert!(table::contains(&registry.nominated_delegates, nominee_address), ENotANominee);
        let current_epoch = tx_context::epoch(ctx);
        assert!(!panel_refresh_due(registry, current_epoch), ERejectionWindowClosed);

        let cycle_id = {
            let nominee = table::borrow(&registry.nominated_delegates, nominee_address);
            nominee.cycle_id
        };
        let seated_count = table::length(&registry.delegates);

        if (table::contains(&registry.nominee_ballots, nominee_address)) {
            let existing_cycle = {
                let ballot = table::borrow(&registry.nominee_ballots, nominee_address);
                ballot.cycle_id
            };
            if (existing_cycle != cycle_id) {
                let _ = table::remove(&mut registry.nominee_ballots, nominee_address);
                table::add(&mut registry.nominee_ballots, nominee_address, NomineeBallot {
                    cycle_id,
                    voters: vec_set::empty<address>(),
                });
            };
        } else {
            table::add(&mut registry.nominee_ballots, nominee_address, NomineeBallot {
                cycle_id,
                voters: vec_set::empty<address>(),
            });
        };

        let rejection_count = {
            let ballot = table::borrow_mut(&mut registry.nominee_ballots, nominee_address);
            assert!(!vec_set::contains(&ballot.voters, &caller), EAlreadyRejectedNominee);
            vec_set::insert(&mut ballot.voters, caller);
            vec_set::length(&ballot.voters)
        };

        event::emit(NomineeRejectionCastEvent {
            nominee_address,
            delegate_address: caller,
            cycle_id,
            rejection_count,
            seated_count,
            registry_type: registry.registry_type,
            registry_id: object::id(registry),
        });

        if (rejection_count == seated_count) {
            void_nominee(registry, nominee_address);
        };
    }

    /// Withdraw a rejection before unanimity. Cannot undo a completed void.
    public entry fun withdraw_nominee_rejection(
        registry: &mut GovernanceDAO,
        nominee_address: address,
        ctx: &mut TxContext
    ) {
        assert!(registry.version == upgrade::current_version(), EWrongVersion);
        let caller = tx_context::sender(ctx);
        assert!(table::contains(&registry.delegates, caller), ENotDelegate);
        assert!(table::contains(&registry.nominated_delegates, nominee_address), ENotANominee);
        let current_epoch = tx_context::epoch(ctx);
        assert!(!panel_refresh_due(registry, current_epoch), ERejectionWindowClosed);

        let cycle_id = {
            let nominee = table::borrow(&registry.nominated_delegates, nominee_address);
            nominee.cycle_id
        };
        assert!(table::contains(&registry.nominee_ballots, nominee_address), ENoRejectionVote);
        let ballot_cycle = {
            let ballot = table::borrow(&registry.nominee_ballots, nominee_address);
            ballot.cycle_id
        };
        assert!(ballot_cycle == cycle_id, ENoRejectionVote);

        let rejection_count = {
            let ballot = table::borrow_mut(&mut registry.nominee_ballots, nominee_address);
            assert!(vec_set::contains(&ballot.voters, &caller), ENoRejectionVote);
            vec_set::remove(&mut ballot.voters, &caller);
            vec_set::length(&ballot.voters)
        };
        let seated_count = table::length(&registry.delegates);

        event::emit(NomineeRejectionWithdrawnEvent {
            nominee_address,
            delegate_address: caller,
            cycle_id,
            rejection_count,
            seated_count,
            registry_type: registry.registry_type,
            registry_id: object::id(registry),
        });
    }

    /// Drop the nominee record for this cycle. Leaves `nominee_addresses` and community marks in place.
    fun void_nominee(registry: &mut GovernanceDAO, nominee_address: address) {
        let nominated = table::remove(&mut registry.nominated_delegates, nominee_address);
        let NominatedDelegate {
            address: _,
            scheduled_term_start_epoch: _,
            upvotes,
            downvotes,
            cycle_id,
        } = nominated;

        if (table::contains(&registry.nominee_ballots, nominee_address)) {
            let _ = table::remove(&mut registry.nominee_ballots, nominee_address);
        };

        let barred_at = registry.last_delegate_panel_boundary_epoch;
        if (table::contains(&registry.nominee_bars, nominee_address)) {
            *table::borrow_mut(&mut registry.nominee_bars, nominee_address) = barred_at;
        } else {
            table::add(&mut registry.nominee_bars, nominee_address, barred_at);
        };

        event::emit(NomineeVoidedEvent {
            nominee_address,
            cycle_id,
            registry_type: registry.registry_type,
            registry_id: object::id(registry),
            cleared_upvotes: upvotes,
            cleared_downvotes: downvotes,
        });
    }

    /// Universal function to submit any type of proposal
    /// Handles proposal types: ecosystem and proof of creativity
    public entry fun submit_proposal(
        registry: &mut GovernanceDAO,
        proposal_type: u8,
        title: String,
        description: String,
        disputed_id: Option<ID>, // Optional ID for disputes (content only)
        reference_id: Option<ID>, // Optional reference
        metadata_json: Option<String>,
        coin: &mut Coin<MYSO>,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        // Check version compatibility
        assert!(registry.version == upgrade::current_version(), EWrongVersion);
        
        // Verify proposal type is valid
        assert!(proposal_type <= PROPOSAL_TYPE_PLATFORM, EInvalidParameter);
        
        // Verify registry type matches proposal type
        assert!(registry.registry_type == proposal_type, EInvalidRegistry);
        
        // Handle reference ID based on proposal type
        let actual_reference_id = if (proposal_type == PROPOSAL_TYPE_ECOSYSTEM) {
            // Ecosystem proposals use reference_id as provided
            reference_id
        } else if (proposal_type == PROPOSAL_TYPE_PROOF_OF_CREATIVITY) {
            // Proof of creativity proposals should have either reference_id or disputed_id
            if (option::is_some(&reference_id)) {
                reference_id
            } else if (option::is_some(&disputed_id)) {
                disputed_id
            } else {
                // Proof of creativity proposals should reference creative content
                assert!(false, EInvalidParameter);
                option::none<ID>()
            }
        } else if (proposal_type == PROPOSAL_TYPE_SPOT) {
            assert!(option::is_some(&reference_id), EInvalidParameter);
            reference_id
        } else {
            // For other proposal types (like platform), use reference_id if provided
            reference_id
        };
        
        let _proposal_id = submit_proposal_internal(
            registry,
            title,
            description,
            proposal_type,
            actual_reference_id,
            metadata_json,
            coin,
            clock,
            ctx
        );
    }

    /// Submit a new proposal to the ecosystem registry
    /// Requires staking MYSO tokens equal to the proposal submission cost
    public entry fun submit_ecosystem_proposal(
        registry: &mut GovernanceDAO,
        title: String,
        description: String,
        reference_id: Option<ID>,
        metadata_json: Option<String>,
        coin: &mut Coin<MYSO>,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        submit_proposal(
            registry,
            PROPOSAL_TYPE_ECOSYSTEM,
            title,
            description,
            option::none<ID>(), // No disputed ID for ecosystem proposals
            reference_id,
            metadata_json,
            coin,
            clock,
            ctx
        );
    }

    /// Submit a proof of creativity proposal
    public entry fun submit_proof_of_creativity_proposal(
        registry: &mut GovernanceDAO,
        title: String,
        description: String,
        creative_content_id: ID,
        metadata_json: Option<String>,
        coin: &mut Coin<MYSO>,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        submit_proposal(
            registry,
            PROPOSAL_TYPE_PROOF_OF_CREATIVITY,
            title,
            description,
            option::none<ID>(), // No disputed ID for proof of creativity
            option::some(creative_content_id), // Reference to creative content
            metadata_json,
            coin,
            clock,
            ctx
        );
    }

    /// Submit a SPoT resolution proposal (binary ratification of one outcome for a contested market).
    public entry fun submit_spot_resolution_proposal(
        registry: &mut GovernanceDAO,
        title: String,
        description: String,
        spot_record_id: ID,
        metadata_json: Option<String>,
        coin: &mut Coin<MYSO>,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        assert!(registry.registry_type == PROPOSAL_TYPE_SPOT, EInvalidRegistry);
        let _ = submit_spot_proposal_and_return_id(
            registry,
            title,
            description,
            spot_record_id,
            metadata_json,
            coin,
            clock,
            ctx
        );
    }

    /// Package helper: submit a SPoT resolution proposal and return its ID.
    public(package) fun submit_spot_proposal_and_return_id(
        registry: &mut GovernanceDAO,
        title: String,
        description: String,
        spot_record_id: ID,
        metadata_json: Option<String>,
        coin: &mut Coin<MYSO>,
        clock: &Clock,
        ctx: &mut TxContext
    ): ID {
        assert!(registry.registry_type == PROPOSAL_TYPE_SPOT, EInvalidRegistry);
        submit_proposal_internal(
            registry,
            title,
            description,
            PROPOSAL_TYPE_SPOT,
            option::some(spot_record_id),
            metadata_json,
            coin,
            clock,
            ctx
        )
    }

    /// Package helper: submit a PoC governance proposal and return its ID.
    public(package) fun submit_poc_proposal_and_return_id(
        registry: &mut GovernanceDAO,
        title: String,
        description: String,
        reference_id: ID,
        metadata_json: Option<String>,
        coin: &mut Coin<MYSO>,
        clock: &Clock,
        ctx: &mut TxContext,
    ): ID {
        assert!(registry.registry_type == PROPOSAL_TYPE_PROOF_OF_CREATIVITY, EInvalidRegistry);
        submit_proposal_internal(
            registry,
            title,
            description,
            PROPOSAL_TYPE_PROOF_OF_CREATIVITY,
            option::some(reference_id),
            metadata_json,
            coin,
            clock,
            ctx,
        )
    }

    /// Internal function for submitting proposals
    fun submit_proposal_internal(
        registry: &mut GovernanceDAO,
        title: String,
        description: String,
        proposal_type: u8,
        reference_id: Option<ID>,
        metadata_json: Option<String>,
        coin: &mut Coin<MYSO>,
        clock: &Clock,
        ctx: &mut TxContext
    ): ID {
        let caller = tx_context::sender(ctx);
        let current_time = clock::timestamp_ms(clock);
        
        // Check stake amount
        assert!(coin::value(coin) >= registry.proposal_submission_cost, EInvalidAmount);
        
        // Create proposal
        let proposal_id = object::new(ctx);
        let mut proposal = Proposal {
            id: proposal_id,
            title: title,
            description: description,
            proposal_type: proposal_type,
            reference_id: reference_id,
            metadata_json: metadata_json,
            submitter: caller,
            submission_time: current_time,
            delegate_approval_count: 0,
            delegate_rejection_count: 0,
            community_votes_for: 0,
            community_votes_against: 0,
            status: STATUS_DELEGATE_REVIEW,
            voting_start_time: 0,
            voting_end_time: 0,
            reward_pool: balance::zero(),
        };
        
        // Split coin and add to proposal's reward pool
        let proposal_coin = coin::split(coin, registry.proposal_submission_cost, ctx);
        balance::join(&mut proposal.reward_pool, coin::into_balance(proposal_coin));
        
        // Initialize dynamic fields for vote tracking
        let delegate_votes = table::new<address, bool>(ctx);
        dynamic_field::add(&mut proposal.id, DELEGATE_VOTES_FIELD, delegate_votes);
        
        let voted_community = vec_set::empty<address>();
        dynamic_field::add(&mut proposal.id, VOTED_COMMUNITY_FIELD, voted_community);
        
        // Share proposal as shared object and register in registry
        let proposal_id_copy = object::id(&proposal);
        transfer::share_object(proposal);
        table::add(&mut registry.proposals, proposal_id_copy, true);
        table::add(&mut registry.proposal_types, proposal_id_copy, proposal_type);
        
        // Add to proposals by status
        let proposals_of_status = table::borrow_mut(&mut registry.proposals_by_status, STATUS_DELEGATE_REVIEW);
        vector::push_back(proposals_of_status, proposal_id_copy);
        
        // Increment proposal count for delegate if applicable
        if (table::contains(&registry.delegates, caller)) {
            let delegate = table::borrow_mut(&mut registry.delegates, caller);
            delegate.proposals_submitted = delegate.proposals_submitted + 1;
        };
        
        // Emit event
        event::emit(ProposalSubmittedEvent {
            proposal_id: proposal_id_copy,
            title: title,
            description: description,
            proposal_type: proposal_type,
            reference_id: reference_id,
            metadata_json: metadata_json,
            submitter: caller,
            reward_amount: registry.proposal_submission_cost,
            submission_time: current_time,
        });

        try_update_delegate_panel_if_due(registry, ctx);

        proposal_id_copy
    }

    /// Allow a proposal owner to rescind their proposal if it's still in the delegate review stage
    public entry fun rescind_proposal(
        registry: &mut GovernanceDAO,
        proposal: &mut Proposal,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        // Check version compatibility
        assert!(registry.version == upgrade::current_version(), EWrongVersion);
        
        let caller = tx_context::sender(ctx);
        let current_time = clock::timestamp_ms(clock);
        let proposal_id = object::id(proposal);
        
        // Verify proposal exists and is in delegate review phase
        assert!(table::contains(&registry.proposals, proposal_id), EProposalNotFound);
        
        // Verify caller is the proposal submitter
        assert!(proposal.submitter == caller, EUnauthorized);
        
        // Verify proposal is still in delegate review stage
        assert!(proposal.status == STATUS_DELEGATE_REVIEW, EInvalidProposalStatus);
        // Once a jury has the proposal the submitter cannot withdraw it (and the remaining pool)
        // to dodge the verdict.
        assert!(!council_jury_has_jurisdiction(proposal), EJuryHasJurisdiction);
        
        // Update proposals by status - remove from delegate review
        let from_status = table::borrow_mut(&mut registry.proposals_by_status, STATUS_DELEGATE_REVIEW);
        let mut index = 0;
        let len = vector::length(from_status);
        while (index < len) {
            if (*vector::borrow(from_status, index) == proposal_id) {
                vector::remove(from_status, index);
                break
            };
            index = index + 1;
        };
        
        // Return staked tokens to submitter
        let refund_amount = balance::value(&proposal.reward_pool);
        if (refund_amount > 0) {
            let refund_coin = coin::from_balance(balance::withdraw_all(&mut proposal.reward_pool), ctx);
            transfer::public_transfer(refund_coin, caller);
        } else {
            // Empty the balance even if zero, for consistency
            balance::destroy_zero(balance::withdraw_all(&mut proposal.reward_pool));
        };
        
        // Emit event for the rescinded proposal
        event::emit(ProposalRescindedEvent {
            proposal_id,
            submitter: caller,
            rescind_time: current_time,
            refund_amount,
        });
        
        // Update proposal status to owner rescinded
        proposal.status = STATUS_OWNER_RESCIND;
        
        // Add to owner rescinded list
        let to_status = table::borrow_mut(&mut registry.proposals_by_status, STATUS_OWNER_RESCIND);
        vector::push_back(to_status, proposal_id);
    }

    /// Move a proposal to community voting phase
    fun move_to_community_voting(
        registry: &mut GovernanceDAO,
        proposal: &mut Proposal,
        clock: &Clock,
        _ctx: &TxContext
    ) {
        let proposal_id = object::id(proposal);
        
        // Update status
        proposal.status = STATUS_COMMUNITY_VOTING;
        
        // Get current timestamp in milliseconds for voting period calculation
        let current_time_ms = clock::timestamp_ms(clock);
        
        // Set voting period based on registry voting period (using milliseconds)
        proposal.voting_start_time = current_time_ms;
        proposal.voting_end_time = current_time_ms + registry.voting_period_ms;
        
        // Update proposals by status
        let from_status = table::borrow_mut(&mut registry.proposals_by_status, STATUS_DELEGATE_REVIEW);
        let mut index = 0;
        let len = vector::length(from_status);
        while (index < len) {
            if (*vector::borrow(from_status, index) == proposal_id) {
                vector::remove(from_status, index);
                break
            };
            index = index + 1;
        };
        
        let to_status = table::borrow_mut(&mut registry.proposals_by_status, STATUS_COMMUNITY_VOTING);
        vector::push_back(to_status, proposal_id);
        
        // Emit event - use millisecond timestamps
        event::emit(ProposalApprovedForVotingEvent {
            proposal_id,
            voting_start_time: current_time_ms,
            voting_end_time: current_time_ms + registry.voting_period_ms,
        });
    }

    /// Community vote on a proposal with quadratic voting
    /// Users can cast multiple votes by paying a quadratically increasing cost. The sender must own a profile.
    /// Platform registries must use `platform::community_vote_on_platform_governance_proposal`.
    public entry fun community_vote_on_proposal(
        registry: &mut GovernanceDAO,
        username_registry: &UsernameRegistry,
        proposal: &mut Proposal,
        vote_count: u64,
        approve: bool,
        coin: &mut Coin<MYSO>,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        assert!(registry.registry_type != PROPOSAL_TYPE_PLATFORM, EUsePlatformVoteEntry);
        community_vote_internal(registry, username_registry, proposal, vote_count, approve, coin, clock, ctx)
    }

    /// Enforces the profile requirement; callers must enforce any registry-specific voter
    /// eligibility (platform membership / blocks).
    public(package) fun community_vote_internal(
        registry: &GovernanceDAO,
        username_registry: &UsernameRegistry,
        proposal: &mut Proposal,
        vote_count: u64,
        approve: bool,
        coin: &mut Coin<MYSO>,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        // Check version compatibility
        assert!(registry.version == upgrade::current_version(), EWrongVersion);
        
        let caller = tx_context::sender(ctx);
        assert_has_profile(username_registry, caller);
        let current_time_ms = clock::timestamp_ms(clock);
        let proposal_id = object::id(proposal);
        
        // Calculate vote cost before borrowing from registry
        let quadratic_base_cost = registry.quadratic_base_cost;
        let vote_cost = if (vote_count <= 1) {
            0
        } else {
            // Quadratic cost formula: base_cost * (vote_count^2 - 1)
            quadratic_base_cost * ((vote_count * vote_count) - 1)
        };
        
        // Verify proposal exists and is in community voting phase
        assert!(table::contains(&registry.proposals, proposal_id), EProposalNotFound);
        assert!(proposal.status == STATUS_COMMUNITY_VOTING, ENotVotingPhase);
        
        // Verify voting period hasn't ended (check using milliseconds)
        assert!(current_time_ms <= proposal.voting_end_time, EVotingPeriodEnded);
        
        // Verify vote count is valid (at least 1, no more than max)
        assert!(vote_count > 0, EInvalidVoteCount);
        assert!(vote_count <= registry.max_votes_per_user, EExceedsMaxVotes);
        
        // Check if user has already voted
        let voted_community: &mut VecSet<address> = dynamic_field::borrow_mut(&mut proposal.id, VOTED_COMMUNITY_FIELD);
        assert!(!vec_set::contains(voted_community, &caller), EAlreadyVoted);
        
        // Check if user has enough funds for votes
        if (vote_cost > 0) {
            assert!(coin::value(coin) >= vote_cost, EInvalidAmount);
            
            // Split coin and add to proposal's reward pool for the additional votes
            let vote_coin = coin::split(coin, vote_cost, ctx);
            balance::join(&mut proposal.reward_pool, coin::into_balance(vote_coin));
        };
        
        // Record vote
        vec_set::insert(voted_community, caller);
        if (vote_cost > 0) {
            record_vote_payment(proposal, caller, vote_cost, ctx);
        };
        
        // Update vote tally
        if (approve) {
            proposal.community_votes_for = proposal.community_votes_for + vote_count;
        } else {
            proposal.community_votes_against = proposal.community_votes_against + vote_count;
        };
        
        // Emit event (use millisecond timestamp for the event record)
        event::emit(CommunityVoteEvent {
            proposal_id,
            voter: caller,
            vote_weight: vote_count,
            approve,
            vote_time: current_time_ms,
            vote_cost,
        });
    }

    /// Submit an anonymous encrypted vote on a proposal. The sender must own a profile.
    /// Platform registries must use `platform::community_vote_anonymous_on_platform_governance_proposal`.
    public fun community_vote_anonymous(
        registry: &mut GovernanceDAO,
        username_registry: &UsernameRegistry,
        proposal: &mut Proposal,
        encrypted_vote: EncryptedObject,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        assert!(registry.registry_type != PROPOSAL_TYPE_PLATFORM, EUsePlatformVoteEntry);
        community_vote_anonymous_internal(registry, username_registry, proposal, encrypted_vote, clock, ctx)
    }

    /// Enforces the profile requirement; callers must enforce any registry-specific voter
    /// eligibility (platform membership / blocks).
    public(package) fun community_vote_anonymous_internal(
        registry: &GovernanceDAO,
        username_registry: &UsernameRegistry,
        proposal: &mut Proposal,
        encrypted_vote: EncryptedObject,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        assert!(registry.version == upgrade::current_version(), EWrongVersion);
        let caller = tx_context::sender(ctx);
        assert_has_profile(username_registry, caller);
        let current_time_ms = clock::timestamp_ms(clock);
        let proposal_id = object::id(proposal);

        assert!(table::contains(&registry.proposals, proposal_id), EProposalNotFound);
        assert!(proposal.status == STATUS_COMMUNITY_VOTING, ENotVotingPhase);
        assert!(current_time_ms <= proposal.voting_end_time, EVotingPeriodEnded);
        assert!(!table::contains(&registry.delegates, caller), EDelegateAnonNotAllowed);

        let voted_community: &mut VecSet<address> = dynamic_field::borrow_mut(&mut proposal.id, VOTED_COMMUNITY_FIELD);
        assert!(!vec_set::contains(voted_community, &caller), EAlreadyVoted);
        vec_set::insert(voted_community, caller);

        if (!dynamic_field::exists_(&proposal.id, ENCRYPTED_VOTES_FIELD)) {
            let tbl = table::new<address, EncryptedObject>(ctx);
            dynamic_field::add(&mut proposal.id, ENCRYPTED_VOTES_FIELD, tbl);
        };
        let enc_tbl: &mut Table<address, EncryptedObject> = dynamic_field::borrow_mut(&mut proposal.id, ENCRYPTED_VOTES_FIELD);
        table::add(enc_tbl, caller, encrypted_vote);

        if (!dynamic_field::exists_(&proposal.id, ANON_VOTERS_FIELD)) {
            let set = vec_set::empty<address>();
            dynamic_field::add(&mut proposal.id, ANON_VOTERS_FIELD, set);
        };
        let anon_set: &mut VecSet<address> = dynamic_field::borrow_mut(&mut proposal.id, ANON_VOTERS_FIELD);
        vec_set::insert(anon_set, caller);

        // Serialize the entire EncryptedObject for indexer storage
        let mut serialized_vote = vector::empty<u8>();
        serialized_vote.append(*encrypted_vote.blob());
        
        event::emit(AnonymousVoteEvent {
            proposal_id,
            voter: caller,
            vote_time: current_time_ms,
            encrypted_vote_data: serialized_vote, // Emit encrypted blob for indexer
        });
    }

    const DELEGATE_VOTE_STILL_IN_REVIEW: u8 = 0;
    const DELEGATE_VOTE_TO_COMMUNITY: u8 = 1;
    const DELEGATE_VOTE_TO_REJECT: u8 = 2;

    const FINALIZE_OUTCOME_APPROVED: u8 = 0;
    const FINALIZE_OUTCOME_REJECT_COMMUNITY: u8 = 1;
    const FINALIZE_OUTCOME_REJECT_QUORUM: u8 = 2;
    /// The jury decides; no status, bucket or delegate statistic has changed.
    const FINALIZE_OUTCOME_NEEDS_JURY: u8 = 3;

    public fun community_finalize_voting_approved_value(): u8 { FINALIZE_OUTCOME_APPROVED }
    public fun community_finalize_voting_reject_community_value(): u8 { FINALIZE_OUTCOME_REJECT_COMMUNITY }
    public fun community_finalize_voting_reject_quorum_value(): u8 { FINALIZE_OUTCOME_REJECT_QUORUM }
    public fun community_finalize_voting_needs_jury_value(): u8 { FINALIZE_OUTCOME_NEEDS_JURY }
    public fun delegate_vote_outcome_reject_value(): u8 { DELEGATE_VOTE_TO_REJECT }

    public fun forfeit_reason_quorum_not_met_value(): u8 { FORFEIT_REASON_QUORUM_NOT_MET }
    public fun forfeit_reason_community_rejected_value(): u8 { FORFEIT_REASON_COMMUNITY_REJECTED }
    public fun forfeit_reason_delegate_rejected_value(): u8 { FORFEIT_REASON_DELEGATE_REJECTED }
    public fun forfeit_reason_jury_rejected_value(): u8 { FORFEIT_REASON_JURY_REJECTED }

    public(package) fun assert_platform_delegate_manual_reject(
        registry: &GovernanceDAO,
        proposal: &Proposal,
        clock: &Clock,
        ctx: &TxContext
    ): u64 {
        assert!(registry.version == upgrade::current_version(), EWrongVersion);
        assert!(registry.registry_type == PROPOSAL_TYPE_PLATFORM, EWrongRegistryForTreasuryRoute);
        let caller = tx_context::sender(ctx);
        assert!(table::contains(&registry.delegates, caller), ENotDelegate);
        let proposal_id = object::id(proposal);
        assert!(table::contains(&registry.proposals, proposal_id), EProposalNotFound);
        assert!(proposal.status == STATUS_DELEGATE_REVIEW, EInvalidProposalStatus);
        assert!(!council_jury_has_jurisdiction(proposal), EJuryHasJurisdiction);
        clock::timestamp_ms(clock)
    }

    fun assert_shared_global_registry(registry: &GovernanceDAO) {
        assert!(
            registry.registry_type == PROPOSAL_TYPE_ECOSYSTEM
                || registry.registry_type == PROPOSAL_TYPE_PROOF_OF_CREATIVITY
                || registry.registry_type == PROPOSAL_TYPE_SPOT,
            EWrongRegistryForTreasuryRoute
        );
    }

    fun forfeit_proposal_pool_to_treasury_address(
        registry: &GovernanceDAO,
        proposal: &mut Proposal,
        recipient: address,
        reason: u8,
        treasury_route: u8,
        time_ms: u64,
        ctx: &mut TxContext
    ) {
        let proposal_id = object::id(proposal);
        let reg_type = registry.registry_type;
        let amount = balance::value(&proposal.reward_pool);
        if (amount > 0) {
            let c = coin::from_balance(balance::withdraw_all(&mut proposal.reward_pool), ctx);
            transfer::public_transfer(c, recipient);
        } else {
            balance::destroy_zero(balance::withdraw_all(&mut proposal.reward_pool));
        };
        event::emit(ProposalRewardPoolForfeitedToTreasuryEvent {
            proposal_id,
            recipient,
            amount,
            reason,
            registry_type: reg_type,
            treasury_route,
            forfeited_time: time_ms,
        });
    }

    /// Updates status tables only: delegate review to rejected. Caller sends pool + emits [ProposalRejectedEvent].
    fun transition_proposal_rejected_by_delegate_council(
        registry: &mut GovernanceDAO,
        proposal: &mut Proposal
    ) {
        let proposal_id = object::id(proposal);
        proposal.status = STATUS_REJECTED;
        let from_status = table::borrow_mut(&mut registry.proposals_by_status, STATUS_DELEGATE_REVIEW);
        let mut index = 0;
        let len = vector::length(from_status);
        while (index < len) {
            if (*vector::borrow(from_status, index) == proposal_id) {
                vector::remove(from_status, index);
                break
            };
            index = index + 1;
        };
        let to_status = table::borrow_mut(&mut registry.proposals_by_status, STATUS_REJECTED);
        vector::push_back(to_status, proposal_id);
    }

    fun complete_delegate_reject_to_ecosystem_treasury(
        registry: &mut GovernanceDAO,
        proposal: &mut Proposal,
        current_time: u64,
        ecosystem_treasury: &EcosystemTreasury,
        ctx: &mut TxContext
    ) {
        let proposal_id = object::id(proposal);
        transition_proposal_rejected_by_delegate_council(registry, proposal);
        let dest = profile::get_treasury_address(ecosystem_treasury);
        forfeit_proposal_pool_to_treasury_address(
            registry,
            proposal,
            dest,
            FORFEIT_REASON_DELEGATE_REJECTED,
            TREASURY_ROUTE_ECOSYSTEM,
            current_time,
            ctx,
        );
        event::emit(ProposalRejectedEvent {
            proposal_id,
            rejection_time: current_time,
        });
    }

    /// For platform: transition + forfeiture event (platform route) + [ProposalRejectedEvent]; returns pool balance for the caller to join into `Platform.treasury`.
    public(package) fun complete_delegate_reject_drain_to_platform_governance(
        registry: &mut GovernanceDAO,
        proposal: &mut Proposal,
        platform_treasury_address: address,
        current_time: u64,
        _ctx: &mut TxContext
    ): Balance<MYSO> {
        assert!(registry.registry_type == PROPOSAL_TYPE_PLATFORM, EWrongRegistryForTreasuryRoute);
        let proposal_id = object::id(proposal);
        transition_proposal_rejected_by_delegate_council(registry, proposal);
        let amount = balance::value(&proposal.reward_pool);
        event::emit(ProposalRewardPoolForfeitedToTreasuryEvent {
            proposal_id,
            recipient: platform_treasury_address,
            amount,
            reason: FORFEIT_REASON_DELEGATE_REJECTED,
            registry_type: registry.registry_type,
            treasury_route: TREASURY_ROUTE_PLATFORM,
            forfeited_time: current_time,
        });
        event::emit(ProposalRejectedEvent {
            proposal_id,
            rejection_time: current_time,
        });
        balance::withdraw_all(&mut proposal.reward_pool)
    }

    fun clone_bytes(b: &vector<u8>): vector<u8> {
        let mut out = vector::empty();
        let len = vector::length(b);
        let mut i = 0;
        while (i < len) {
            vector::push_back(&mut out, *vector::borrow(b, i));
            i = i + 1;
        };
        out
    }

    fun clone_option_string(opt: &Option<String>): Option<String> {
        if (option::is_none(opt)) {
            return option::none()
        };
        let s = option::borrow(opt);
        option::some(string::utf8(clone_bytes(string::as_bytes(s))))
    }

    /// Run delegate-in-review vote logic; returns 0=still in review, 1=advanced to community, 2=must complete delegate reject (ecosystem or platform) via separate entry.
    public(package) fun run_delegate_review_vote(
        registry: &mut GovernanceDAO,
        proposal: &mut Proposal,
        approve: bool,
        mut reason: Option<String>,
        clock: &Clock,
        ctx: &mut TxContext
    ): u8 {
        assert!(registry.version == upgrade::current_version(), EWrongVersion);
        try_update_delegate_panel_if_due(registry, ctx);
        let vote_time = clock::timestamp_ms(clock);
        let reason_for_event = clone_option_string(&reason);
        let caller = tx_context::sender(ctx);
        let proposal_id = object::id(proposal);
        assert!(table::contains(&registry.proposals, proposal_id), EProposalNotFound);
        assert!(table::contains(&registry.delegates, caller), ENotDelegate);
        assert!(proposal.status == STATUS_DELEGATE_REVIEW, EInvalidProposalStatus);
        assert!(!council_jury_has_jurisdiction(proposal), EJuryHasJurisdiction);

        let delegate_votes: &mut Table<address, bool> = dynamic_field::borrow_mut(&mut proposal.id, DELEGATE_VOTES_FIELD);
        assert!(!table::contains(delegate_votes, caller), EAlreadyVoted);

        table::add(delegate_votes, caller, approve);
        if (option::is_some(&reason)) {
            if (!dynamic_field::exists_(&proposal.id, DELEGATE_REASONS_FIELD)) {
                let reason_table = table::new<address, String>(ctx);
                dynamic_field::add(&mut proposal.id, DELEGATE_REASONS_FIELD, reason_table);
            };
            let reason_table: &mut Table<address, String> = dynamic_field::borrow_mut(
                &mut proposal.id,
                DELEGATE_REASONS_FIELD
            );
            table::add(reason_table, caller, option::extract(&mut reason));
        };
        if (!dynamic_field::exists_(&proposal.id, VOTED_DELEGATES_LIST_FIELD)) {
            let delegates_list = vector::empty<address>();
            dynamic_field::add(&mut proposal.id, VOTED_DELEGATES_LIST_FIELD, delegates_list);
        };
        let delegates_list: &mut vector<address> = dynamic_field::borrow_mut(
            &mut proposal.id,
            VOTED_DELEGATES_LIST_FIELD
        );
        vector::push_back(delegates_list, caller);

        if (approve) {
            proposal.delegate_approval_count = proposal.delegate_approval_count + 1;
        } else {
            proposal.delegate_rejection_count = proposal.delegate_rejection_count + 1;
        };

        let delegate = table::borrow_mut(&mut registry.delegates, caller);
        delegate.proposals_reviewed = delegate.proposals_reviewed + 1;

        let delegate_approval_count = proposal.delegate_approval_count;
        let delegate_rejection_count = proposal.delegate_rejection_count;
        let total_delegates = table::length(&registry.delegates);

        let outcome = if (delegate_approval_count > total_delegates / 2) {
            move_to_community_voting(registry, proposal, clock, ctx);
            DELEGATE_VOTE_TO_COMMUNITY
        } else if (delegate_rejection_count > total_delegates / 2) {
            DELEGATE_VOTE_TO_REJECT
        } else {
            DELEGATE_VOTE_STILL_IN_REVIEW
        };

        event::emit(DelegateVoteEvent {
            proposal_id,
            delegate_address: caller,
            approve,
            vote_time,
            reason: reason_for_event,
        });
        outcome
    }

    /// Global governance registries, including Spot: `ecosystem_treasury` receives a rejected proposal pool.
    public entry fun delegate_vote_on_proposal(
        registry: &mut GovernanceDAO,
        proposal: &mut Proposal,
        ecosystem_treasury: &EcosystemTreasury,
        approve: bool,
        reason: Option<String>,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        assert!(registry.version == upgrade::current_version(), EWrongVersion);
        assert_shared_global_registry(registry);
        let current_time = clock::timestamp_ms(clock);
        let out = run_delegate_review_vote(registry, proposal, approve, reason, clock, ctx);
        if (out == DELEGATE_VOTE_TO_REJECT) {
            complete_delegate_reject_to_ecosystem_treasury(
                registry,
                proposal,
                current_time,
                ecosystem_treasury,
                ctx
            );
        };
    }

    public(package) fun emit_implementation_reward_to_submitter_event(
        proposal_id: ID,
        submitter: address,
        amount: u64,
        registry_type: u8,
        sent_time: u64,
    ) {
        event::emit(ProposalImplementationRewardToSubmitterEvent {
            proposal_id,
            submitter,
            amount,
            registry_type,
            sent_time,
        });
    }

    public(package) fun finalize_community_voting_internals(
        registry: &mut GovernanceDAO,
        proposal: &mut Proposal,
        clock: &Clock,
        ctx: &TxContext,
    ): (u8, u64) {
        try_update_delegate_panel_if_due(registry, ctx);
        let current_time_ms = clock::timestamp_ms(clock);
        let proposal_id = object::id(proposal);
        assert!(table::contains(&registry.proposals, proposal_id), EProposalNotFound);
        assert!(proposal.status == STATUS_COMMUNITY_VOTING, EInvalidProposalStatus);
        assert!(current_time_ms > proposal.voting_end_time, EVotingPeriodNotEnded);
        assert!(!dynamic_field::exists_(&proposal.id, JURY_COMMUNITY_FIELD), EJuryHasJurisdiction);

        let total_votes = proposal.community_votes_for + proposal.community_votes_against;
        // A quorum miss (including no votes at all) or a tie goes to the jury instead of being
        // rejected, when the registry has switched that on and the pool can pay jurors. Nothing
        // else changes here: status, buckets and delegate stats wait for the jury's decision.
        {
            let quorum_met = total_votes >= registry.quorum_votes;
            let tie = proposal.community_votes_for == proposal.community_votes_against;
            if ((!quorum_met || tie) && community_jury_available(registry, proposal)) {
                let trigger = if (!quorum_met) { JURY_TRIGGER_QUORUM_NOT_MET } else { JURY_TRIGGER_VOTE_TIE };
                dynamic_field::add(
                    &mut proposal.id,
                    JURY_COMMUNITY_FIELD,
                    JuryReview {
                        stage: JURY_STAGE_COMMUNITY,
                        state: JURY_STATE_AWAITING,
                        trigger,
                        referrers: vector::empty(),
                        case_id: option::none(),
                        escalated_at_ms: 0,
                        decided_at_ms: 0,
                        decision: NO_DECISION,
                        deferred_since_ms: 0,
                    },
                );
                event::emit(CommunityVoteNeedsJuryEvent {
                    proposal_id,
                    trigger,
                    votes_for: proposal.community_votes_for,
                    votes_against: proposal.community_votes_against,
                    quorum_votes: registry.quorum_votes,
                    time_ms: current_time_ms,
                });
                return (FINALIZE_OUTCOME_NEEDS_JURY, current_time_ms)
            };
        };
        let from_status = table::borrow_mut(&mut registry.proposals_by_status, STATUS_COMMUNITY_VOTING);
        let mut index = 0;
        let len = vector::length(from_status);
        while (index < len) {
            if (*vector::borrow(from_status, index) == proposal_id) {
                vector::remove(from_status, index);
                break
            };
            index = index + 1;
        };

        let quorum_met = total_votes >= registry.quorum_votes;
        let majority_approve = proposal.community_votes_for > proposal.community_votes_against;
        if (quorum_met) {
            if (dynamic_field::exists_(&proposal.id, VOTED_DELEGATES_LIST_FIELD)) {
                let delegates_list: &vector<address> = dynamic_field::borrow(
                    &proposal.id,
                    VOTED_DELEGATES_LIST_FIELD
                );
                let delegate_votes: &Table<address, bool> = dynamic_field::borrow(
                    &proposal.id,
                    DELEGATE_VOTES_FIELD
                );
                let mut i = 0;
                let delegates_count = vector::length(delegates_list);
                while (i < delegates_count) {
                    let delegate_addr = *vector::borrow(delegates_list, i);
                    if (table::contains(&registry.delegates, delegate_addr)) {
                        let delegate = table::borrow_mut(&mut registry.delegates, delegate_addr);
                        let delegate_approved = *table::borrow(delegate_votes, delegate_addr);
                        if ((delegate_approved && majority_approve) || (!delegate_approved && !majority_approve)) {
                            delegate.sided_winning_proposals = delegate.sided_winning_proposals + 1;
                        } else {
                            delegate.sided_losing_proposals = delegate.sided_losing_proposals + 1;
                        };
                    };
                    i = i + 1;
                };
            };
            if (majority_approve) {
                proposal.status = STATUS_APPROVED;
                let to_status = table::borrow_mut(&mut registry.proposals_by_status, STATUS_APPROVED);
                vector::push_back(to_status, proposal_id);
                event::emit(ProposalApprovedEvent {
                    proposal_id,
                    approval_time: current_time_ms,
                    votes_for: proposal.community_votes_for,
                    votes_against: proposal.community_votes_against,
                });
                (FINALIZE_OUTCOME_APPROVED, current_time_ms)
            } else {
                proposal.status = STATUS_REJECTED;
                let to_status = table::borrow_mut(&mut registry.proposals_by_status, STATUS_REJECTED);
                vector::push_back(to_status, proposal_id);
                event::emit(ProposalRejectedByCommunityEvent {
                    proposal_id,
                    rejection_time: current_time_ms,
                    votes_for: proposal.community_votes_for,
                    votes_against: proposal.community_votes_against,
                });
                (FINALIZE_OUTCOME_REJECT_COMMUNITY, current_time_ms)
            }
        } else {
            proposal.status = STATUS_REJECTED;
            let to_status = table::borrow_mut(&mut registry.proposals_by_status, STATUS_REJECTED);
            vector::push_back(to_status, proposal_id);
            event::emit(ProposalRejectedByCommunityEvent {
                proposal_id,
                rejection_time: current_time_ms,
                votes_for: proposal.community_votes_for,
                votes_against: proposal.community_votes_against,
            });
            (FINALIZE_OUTCOME_REJECT_QUORUM, current_time_ms)
        }
    }

    /// Ecosystem and proof-of-creativity: finalize after community vote; on failure, reward pool to ecosystem treasury.
    public entry fun finalize_proposal(
        registry: &mut GovernanceDAO,
        proposal: &mut Proposal,
        ecosystem_treasury: &EcosystemTreasury,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        assert!(registry.version == upgrade::current_version(), EWrongVersion);
        assert_shared_global_registry(registry);
        let (outcome, time_ms) = finalize_community_voting_internals(registry, proposal, clock, ctx);
        if (outcome == FINALIZE_OUTCOME_REJECT_COMMUNITY) {
            let dest = profile::get_treasury_address(ecosystem_treasury);
            forfeit_proposal_pool_to_treasury_address(
                registry,
                proposal,
                dest,
                FORFEIT_REASON_COMMUNITY_REJECTED,
                TREASURY_ROUTE_ECOSYSTEM,
                time_ms,
                ctx
            );
        } else if (outcome == FINALIZE_OUTCOME_REJECT_QUORUM) {
            let dest = profile::get_treasury_address(ecosystem_treasury);
            forfeit_proposal_pool_to_treasury_address(
                registry,
                proposal,
                dest,
                FORFEIT_REASON_QUORUM_NOT_MET,
                TREASURY_ROUTE_ECOSYSTEM,
                time_ms,
                ctx
            );
        };
    }

    /// After community voting fails for a platform registry: move funds into this platform’s governance (treasury) balance.
    public(package) fun forfeit_proposal_pool_after_community_reject_to_platform_treasury(
        registry: &GovernanceDAO,
        proposal: &mut Proposal,
        platform_treasury_address: address,
        reason: u8,
        time_ms: u64,
    ): Balance<MYSO> {
        assert!(registry.registry_type == PROPOSAL_TYPE_PLATFORM, EWrongRegistryForTreasuryRoute);
        let proposal_id = object::id(proposal);
        let amount = balance::value(&proposal.reward_pool);
        event::emit(ProposalRewardPoolForfeitedToTreasuryEvent {
            proposal_id,
            recipient: platform_treasury_address,
            amount,
            reason,
            registry_type: registry.registry_type,
            treasury_route: TREASURY_ROUTE_PLATFORM,
            forfeited_time: time_ms,
        });
        balance::withdraw_all(&mut proposal.reward_pool)
    }

    /// Decrypt anonymous votes, merge tallies, and resolve community finalization. Callable from [`social_contracts::platform`] for platform registries.
    public(package) fun anonymous_tally_votes_and_finalize_community_internals(
        registry: &mut GovernanceDAO,
        proposal: &mut Proposal,
        keys: &vector<VerifiedDerivedKey>,
        public_keys: &vector<PublicKey>,
        clock: &Clock,
        ctx: &TxContext,
    ): (u8, u64) {
        assert!(registry.version == upgrade::current_version(), EWrongVersion);
        let current_time_ms = clock::timestamp_ms(clock);
        let proposal_id = object::id(proposal);
        assert!(table::contains(&registry.proposals, proposal_id), EProposalNotFound);
        // The tally is merged into the proposal before finalizing; once the jury is waiting a second
        // pass would count every vote again.
        assert!(!dynamic_field::exists_(&proposal.id, JURY_COMMUNITY_FIELD), EJuryHasJurisdiction);
        let mut votes_for = vector::empty<address>();
        let mut votes_against = vector::empty<address>();
        let mut invalid_votes = vector::empty<address>();
        {
            assert!(proposal.status == STATUS_COMMUNITY_VOTING, EInvalidProposalStatus);
            assert!(current_time_ms > proposal.voting_end_time, EVotingPeriodNotEnded);
            if (dynamic_field::exists_(&proposal.id, ENCRYPTED_VOTES_FIELD)) {
                let votes_tbl: &Table<address, EncryptedObject> = dynamic_field::borrow(
                    &proposal.id,
                    ENCRYPTED_VOTES_FIELD
                );
                let anon_set: &VecSet<address> = dynamic_field::borrow(&proposal.id, ANON_VOTERS_FIELD);
                let voters_vec = vec_set::into_keys(*anon_set);
                let mut i = 0;
                let len = vector::length(&voters_vec);
                while (i < len) {
                    let addr = *vector::borrow(&voters_vec, i);
                    let enc = table::borrow(votes_tbl, addr);
                    let dec = decrypt(enc, keys, public_keys);
                    if (option::is_some(&dec)) {
                        let b = option::borrow(&dec);
                        if (vector::length(b) == 1) {
                            let vote_value = *vector::borrow(b, 0);
                            if (vote_value == 1) {
                                vector::push_back(&mut votes_for, addr);
                            } else if (vote_value == 0) {
                                vector::push_back(&mut votes_against, addr);
                            } else {
                                vector::push_back(&mut invalid_votes, addr);
                                event::emit(VoteDecryptionFailedEvent {
                                    proposal_id,
                                    voter: addr,
                                    failure_reason: string::utf8(b"Invalid vote value - not 0 or 1"),
                                    timestamp: current_time_ms,
                                });
                            }
                        } else {
                            vector::push_back(&mut invalid_votes, addr);
                            event::emit(VoteDecryptionFailedEvent {
                                proposal_id,
                                voter: addr,
                                failure_reason: string::utf8(b"Invalid vote format - wrong byte length"),
                                timestamp: current_time_ms,
                            });
                        }
                    } else {
                        vector::push_back(&mut invalid_votes, addr);
                        event::emit(VoteDecryptionFailedEvent {
                            proposal_id,
                            voter: addr,
                            failure_reason: string::utf8(b"Decryption failed - invalid keys or corrupted data"),
                            timestamp: current_time_ms,
                        });
                    };
                    i = i + 1;
                };
                vector::destroy_empty(voters_vec);
            };
        };
        vector::destroy_empty(invalid_votes);
        {
            let mut i = 0;
            let len = vector::length(&votes_for);
            while (i < len) {
                assert!(proposal.community_votes_for <= MAX_U64 - 1, EOverflow);
                proposal.community_votes_for = proposal.community_votes_for + 1;
                i = i + 1;
            };
            let mut i = 0;
            let len = vector::length(&votes_against);
            while (i < len) {
                assert!(proposal.community_votes_against <= MAX_U64 - 1, EOverflow);
                proposal.community_votes_against = proposal.community_votes_against + 1;
                i = i + 1;
            };
        };
        vector::destroy_empty(votes_for);
        vector::destroy_empty(votes_against);
        finalize_community_voting_internals(registry, proposal, clock, ctx)
    }

    /// Finalize a proposal with anonymous votes by decrypting them first (ecosystem / proof-of-creativity only).
    public fun finalize_proposal_anonymous(
        registry: &mut GovernanceDAO,
        proposal: &mut Proposal,
        keys: &vector<VerifiedDerivedKey>,
        public_keys: &vector<PublicKey>,
        ecosystem_treasury: &EcosystemTreasury,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        assert_shared_global_registry(registry);
        let (outcome, time_ms) = anonymous_tally_votes_and_finalize_community_internals(
            registry,
            proposal,
            keys,
            public_keys,
            clock,
            ctx,
        );
        if (outcome == FINALIZE_OUTCOME_REJECT_COMMUNITY) {
            let dest = profile::get_treasury_address(ecosystem_treasury);
            forfeit_proposal_pool_to_treasury_address(
                registry,
                proposal,
                dest,
                FORFEIT_REASON_COMMUNITY_REJECTED,
                TREASURY_ROUTE_ECOSYSTEM,
                time_ms,
                ctx
            );
        } else if (outcome == FINALIZE_OUTCOME_REJECT_QUORUM) {
            let dest = profile::get_treasury_address(ecosystem_treasury);
            forfeit_proposal_pool_to_treasury_address(
                registry,
                proposal,
                dest,
                FORFEIT_REASON_QUORUM_NOT_MET,
                TREASURY_ROUTE_ECOSYSTEM,
                time_ms,
                ctx
            );
        };
    }

    /// Shared implementation transition + drains `reward_pool` for routing by the caller.
    public(package) fun mark_proposal_implemented_take_pool(
        registry: &mut GovernanceDAO,
        proposal: &mut Proposal,
        description: Option<String>,
        clock: &Clock,
        ctx: &TxContext
    ): Balance<MYSO> {
        assert!(registry.version == upgrade::current_version(), EWrongVersion);
        
        let caller = tx_context::sender(ctx);
        let current_time = clock::timestamp_ms(clock);
        let proposal_id = object::id(proposal);
        
        assert!(table::contains(&registry.proposals, proposal_id), EProposalNotFound);
        assert!(proposal.status == STATUS_APPROVED, EInvalidProposalStatus);
        
        assert!(
            proposal.submitter == caller || table::contains(&registry.delegates, caller),
            EUnauthorized
        );
        
        proposal.status = STATUS_IMPLEMENTED;
        
        let from_status = table::borrow_mut(&mut registry.proposals_by_status, STATUS_APPROVED);
        let mut index = 0;
        let len = vector::length(from_status);
        while (index < len) {
            if (*vector::borrow(from_status, index) == proposal_id) {
                vector::remove(from_status, index);
                break
            };
            index = index + 1;
        };
        
        let to_status = table::borrow_mut(&mut registry.proposals_by_status, STATUS_IMPLEMENTED);
        vector::push_back(to_status, proposal_id);
        
        event::emit(ProposalImplementedEvent {
            proposal_id,
            implementation_time: current_time,
            description,
        });
        
        balance::withdraw_all(&mut proposal.reward_pool)
    }

    /// PoC oracle may implement approved media-asset rights proposals (same package only).
    public(package) fun mark_proposal_implemented_take_pool_poc_oracle(
        registry: &mut GovernanceDAO,
        proposal: &mut Proposal,
        authorized_oracle: address,
        description: Option<String>,
        clock: &Clock,
        ctx: &TxContext,
    ): Balance<MYSO> {
        assert!(registry.version == upgrade::current_version(), EWrongVersion);
        assert!(registry.registry_type == PROPOSAL_TYPE_PROOF_OF_CREATIVITY, EInvalidRegistry);
        assert!(tx_context::sender(ctx) == authorized_oracle, EUnauthorized);

        let current_time = clock::timestamp_ms(clock);
        let proposal_id = object::id(proposal);

        assert!(table::contains(&registry.proposals, proposal_id), EProposalNotFound);
        assert!(proposal.status == STATUS_APPROVED, EInvalidProposalStatus);

        proposal.status = STATUS_IMPLEMENTED;

        let from_status = table::borrow_mut(&mut registry.proposals_by_status, STATUS_APPROVED);
        let mut index = 0;
        let len = vector::length(from_status);
        while (index < len) {
            if (*vector::borrow(from_status, index) == proposal_id) {
                vector::remove(from_status, index);
                break
            };
            index = index + 1;
        };

        let to_status = table::borrow_mut(&mut registry.proposals_by_status, STATUS_IMPLEMENTED);
        vector::push_back(to_status, proposal_id);

        event::emit(ProposalImplementedEvent {
            proposal_id,
            implementation_time: current_time,
            description,
        });

        balance::withdraw_all(&mut proposal.reward_pool)
    }

    /// Mark implemented: reward the submitter with the implementation pool (ecosystem or proof-of-creativity registry).
    public entry fun mark_proposal_implemented_to_ecosystem_treasury(
        registry: &mut GovernanceDAO,
        proposal: &mut Proposal,
        _ecosystem_treasury: &EcosystemTreasury,
        description: Option<String>,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        assert_shared_global_registry(registry);
        let sent_time = clock::timestamp_ms(clock);
        let submitter = proposal.submitter;
        let bal = mark_proposal_implemented_take_pool(registry, proposal, description, clock, ctx);
        let amount = balance::value(&bal);
        if (amount > 0) {
            let c = coin::from_balance(bal, ctx);
            transfer::public_transfer(c, submitter);
        } else {
            balance::destroy_zero(bal);
        };
        event::emit(ProposalImplementationRewardToSubmitterEvent {
            proposal_id: object::id(proposal),
            submitter,
            amount,
            registry_type: registry.registry_type,
            sent_time,
        });
    }

    /// Mark implemented: platform registry when the linked [`Platform`] is not in the transaction — still pays the proposer.
    public entry fun mark_proposal_implemented_platform_to_ecosystem_treasury(
        registry: &mut GovernanceDAO,
        proposal: &mut Proposal,
        _ecosystem_treasury: &EcosystemTreasury,
        description: Option<String>,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        assert!(registry.registry_type == PROPOSAL_TYPE_PLATFORM, EWrongRegistryForTreasuryRoute);
        let sent_time = clock::timestamp_ms(clock);
        let submitter = proposal.submitter;
        let bal = mark_proposal_implemented_take_pool(registry, proposal, description, clock, ctx);
        let amount = balance::value(&bal);
        if (amount > 0) {
            let c = coin::from_balance(bal, ctx);
            transfer::public_transfer(c, submitter);
        } else {
            balance::destroy_zero(bal);
        };
        event::emit(ProposalImplementationRewardToSubmitterEvent {
            proposal_id: object::id(proposal),
            submitter,
            amount,
            registry_type: registry.registry_type,
            sent_time,
        });
    }

    /// Registry type discriminator for platform routing (see [`social_contracts::platform`]).
    public fun proposal_type_platform_value(): u8 {
        PROPOSAL_TYPE_PLATFORM
    }

    public fun proposal_type_spot_value(): u8 {
        PROPOSAL_TYPE_SPOT
    }

    public fun proposal_type_proof_of_creativity_value(): u8 {
        PROPOSAL_TYPE_PROOF_OF_CREATIVITY
    }

    public fun proposal_status(proposal: &Proposal): u8 {
        proposal.status
    }

    public fun proposal_reference_id(proposal: &Proposal): Option<ID> {
        proposal.reference_id
    }

    public fun status_approved_value(): u8 {
        STATUS_APPROVED
    }

    public fun status_rejected_value(): u8 {
        STATUS_REJECTED
    }

    /// Get all proposals of a specific type
    public fun get_proposals_by_type(
        registry: &GovernanceDAO,
        proposal_type: u8
    ): vector<ID> {
        assert!(proposal_type <= PROPOSAL_TYPE_PLATFORM, EInvalidParameter);
        let mut result = vector::empty<ID>();
        let statuses = vector[ STATUS_SUBMITTED, STATUS_DELEGATE_REVIEW, STATUS_COMMUNITY_VOTING, STATUS_APPROVED, STATUS_REJECTED, STATUS_IMPLEMENTED ];
        let mut s = 0;
        while (s < vector::length(&statuses)) {
            let status = *vector::borrow(&statuses, s);
            let proposals_of_status: &vector<ID> = table::borrow(&registry.proposals_by_status, status);
            let mut p = 0;
            let num_proposals = vector::length(proposals_of_status);
            
            while (p < num_proposals) {
                let proposal_id = *vector::borrow(proposals_of_status, p);
                if (table::contains(&registry.proposal_types, proposal_id) && *table::borrow(&registry.proposal_types, proposal_id) == proposal_type) {
                    vector::push_back(&mut result, proposal_id);
                };
                
                p = p + 1;
            };
            
            s = s + 1;
        };
        vector::destroy_empty(statuses);
        result
    }

    /// Get all proposals with a specific status
    public fun get_proposals_by_status(
        registry: &GovernanceDAO,
        status: u8
    ): vector<ID> {
        assert!(status <= STATUS_IMPLEMENTED, EInvalidParameter);
        *table::borrow(&registry.proposals_by_status, status)
    }

    /// Get number of delegates
    public fun get_delegate_count(registry: &GovernanceDAO): u64 {
        table::length(&registry.delegates)
    }

    /// Registry type discriminator (ecosystem, proof of creativity, platform).
    public fun registry_type(registry: &GovernanceDAO): u8 {
        registry.registry_type
    }

    /// Get delegate information
    public fun get_delegate_info(
        registry: &GovernanceDAO,
        addr: address
    ): (u64, u64, u64, u64, u64, u64, u64, u64) {
        assert!(table::contains(&registry.delegates, addr), ENotDelegate);
        
        let delegate = table::borrow(&registry.delegates, addr);
        (
            delegate.upvotes,
            delegate.downvotes,
            delegate.proposals_reviewed,
            delegate.proposals_submitted,
            delegate.sided_winning_proposals,
            delegate.sided_losing_proposals,
            delegate.term_start,
            delegate.term_end
        )
    }

    /// Get proposal information
    public fun get_proposal_info(
        registry: &GovernanceDAO,
        proposal: &Proposal
    ): (String, String, u8, Option<ID>, Option<String>, address, u64, u8, u64, u64) {
        assert!(table::contains(&registry.proposals, object::id(proposal)), EProposalNotFound);
        (
            proposal.title,
            proposal.description,
            proposal.proposal_type,
            proposal.reference_id,
            proposal.metadata_json,
            proposal.submitter,
            proposal.submission_time,
            proposal.status,
            proposal.community_votes_for,
            proposal.community_votes_against
        )
    }

    public fun proposal_submission_cost(registry: &GovernanceDAO): u64 {
        registry.proposal_submission_cost
    }

    public fun proposal_submitter(proposal: &Proposal): address {
        proposal.submitter
    }

    /// Get the current treasury balance
    public fun treasury_balance(registry: &GovernanceDAO): u64 {
        balance::value(&registry.treasury)
    }

    /// Calculate cost for additional votes beyond the first free vote
    public fun calculate_vote_cost(
        vote_count: u64,
        registry: &GovernanceDAO
    ): u64 {
        if (vote_count <= 1) {
            return 0
        };
        
        // Quadratic cost formula: base_cost * (vote_count^2 - 1)
        registry.quadratic_base_cost * ((vote_count * vote_count) - 1)
    }

    /// Check if an address is a delegate
    public fun is_delegate( registry: &GovernanceDAO, addr: address ): bool {
        table::contains(&registry.delegates, addr)
    }

    /// True while `addr` has a live nomination record.
    public fun is_nominated(registry: &GovernanceDAO, addr: address): bool {
        table::contains(&registry.nominated_delegates, addr)
    }

    /// True while `addr` is still listed in `nominee_addresses`, including a void tombstone.
    public fun nominee_address_tracked(registry: &GovernanceDAO, addr: address): bool {
        vec_set::contains(&registry.nominee_addresses, &addr)
    }

    /// Seated delegates who have rejected `addr` on the live nomination cycle. `0` if none.
    public fun nominee_rejection_count(registry: &GovernanceDAO, addr: address): u64 {
        if (!table::contains(&registry.nominated_delegates, addr)) {
            return 0
        };
        if (!table::contains(&registry.nominee_ballots, addr)) {
            return 0
        };
        let cycle_id = table::borrow(&registry.nominated_delegates, addr).cycle_id;
        let ballot = table::borrow(&registry.nominee_ballots, addr);
        if (ballot.cycle_id != cycle_id) {
            0
        } else {
            vec_set::length(&ballot.voters)
        }
    }

    /// True while a void bar still matches the last applied panel boundary.
    public fun nominee_barred(registry: &GovernanceDAO, addr: address): bool {
        if (!table::contains(&registry.nominee_bars, addr)) {
            return false
        };
        *table::borrow(&registry.nominee_bars, addr) == registry.last_delegate_panel_boundary_epoch
    }

    /// Current up and down counts on a live nominee.
    public fun nominee_vote_counts(registry: &GovernanceDAO, addr: address): (u64, u64) {
        let nominee = table::borrow(&registry.nominated_delegates, addr);
        (nominee.upvotes, nominee.downvotes)
    }

    /// Generation whose counters are live on a seated delegate.
    public fun delegate_vote_generation(registry: &GovernanceDAO, addr: address): u64 {
        table::borrow(&registry.delegates, addr).vote_generation
    }

    /// Stored community mark for `voter` on `target`: `(upvote, cycle_id)`.
    public fun vote_mark(registry: &GovernanceDAO, target: address, voter: address): (bool, u64) {
        let voter_table = table::borrow(&registry.voters, target);
        let mark = table::borrow(voter_table, voter);
        (mark.upvote, mark.cycle_id)
    }

    /// Up and down counts on a seated delegate.
    public fun delegate_vote_counts(registry: &GovernanceDAO, addr: address): (u64, u64) {
        let delegate = table::borrow(&registry.delegates, addr);
        (delegate.upvotes, delegate.downvotes)
    }

    /// Nomination cycle id, or aborts if `addr` is not a live nominee.
    public fun nominee_cycle_id(registry: &GovernanceDAO, addr: address): u64 {
        table::borrow(&registry.nominated_delegates, addr).cycle_id
    }

    /// Scheduled term start stored at nomination. Not rewritten when the term length changes.
    public fun nominee_scheduled_term_start_epoch(registry: &GovernanceDAO, addr: address): u64 {
        table::borrow(&registry.nominated_delegates, addr).scheduled_term_start_epoch
    }

    /// Check if delegate term has expired
    public fun is_delegate_term_expired(
        registry: &GovernanceDAO,
        addr: address,
        current_epoch: u64
    ): bool {
        if (!table::contains(&registry.delegates, addr)) {
            return false
        };
        
        let delegate = table::borrow(&registry.delegates, addr);
        delegate.term_end <= current_epoch
    }

    /// Get governance parameters
    public fun get_governance_parameters(
        registry: &GovernanceDAO
    ): (u64, u64, u64, u64, u64, u64, u64) {
        (
            registry.delegate_count,
            registry.delegate_term_epochs,
            registry.proposal_submission_cost,
            registry.max_votes_per_user,
            registry.quadratic_base_cost,
            registry.voting_period_ms,
            registry.quorum_votes
        )
    }

    /// If more than half of delegates reject, reject the proposal manually (ecosystem / proof-of-creativity only).
    public entry fun reject_proposal_manually(
        registry: &mut GovernanceDAO,
        proposal: &mut Proposal,
        ecosystem_treasury: &EcosystemTreasury,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        assert!(registry.version == upgrade::current_version(), EWrongVersion);
        assert_shared_global_registry(registry);
        let caller = tx_context::sender(ctx);
        assert!(table::contains(&registry.delegates, caller), ENotDelegate);
        let proposal_id = object::id(proposal);
        assert!(table::contains(&registry.proposals, proposal_id), EProposalNotFound);
        assert!(proposal.status == STATUS_DELEGATE_REVIEW, EInvalidProposalStatus);
        assert!(!council_jury_has_jurisdiction(proposal), EJuryHasJurisdiction);
        let current_time = clock::timestamp_ms(clock);
        complete_delegate_reject_to_ecosystem_treasury(
            registry,
            proposal,
            current_time,
            ecosystem_treasury,
            ctx
        );
    }

    /// Create a platform-specific governance registry when a platform is approved
    /// This function can only be called by the platform toggle_platform_approval function
    /// The transaction sender is seeded as the founding delegate (same pattern as `bootstrap_init`).
    public(package) fun create_platform_governance(
        delegate_count: u64,
        delegate_term_epochs: u64,
        proposal_submission_cost: u64,
        max_votes_per_user: u64,
        quadratic_base_cost: u64,
        voting_period_ms: u64,
        quorum_votes: u64,
        clock: &Clock,
        ctx: &mut TxContext
    ): ID {
        let current_time = clock::timestamp_ms(clock);
        let founding_delegate = tx_context::sender(ctx);
        
        // Create Platform Governance Registry with parameters
        let mut platform_registry = GovernanceDAO {
            id: object::new(ctx),
            registry_type: PROPOSAL_TYPE_PLATFORM,
            // Configuration parameters specific to platform governance
            delegate_count, 
            delegate_term_epochs,
            proposal_submission_cost,
            max_votes_per_user,
            quadratic_base_cost,
            voting_period_ms,
            quorum_votes,
            // Tables
            delegates: table::new<address, Delegate>(ctx),
            proposals: table::new<ID, bool>(ctx),
            proposal_types: table::new<ID, u8>(ctx),
            proposals_by_status: table::new<u8, vector<ID>>(ctx),
            treasury: balance::zero(),
            nominated_delegates: table::new<address, NominatedDelegate>(ctx),
            delegate_addresses: vec_set::empty<address>(),
            nominee_addresses: vec_set::empty<address>(),
            voters: table::new<address, Table<address, DelegateVoteMark>>(ctx),
            version: upgrade::current_version(),
            last_delegate_panel_boundary_epoch: 0,
            next_vote_cycle: 1,
            nominee_ballots: table::new<address, NomineeBallot>(ctx),
            nominee_bars: table::new<address, u64>(ctx),
        };
        
        // Initialize registry tables
        initialize_registry_tables(&mut platform_registry, ctx);
        seed_founding_delegate(&mut platform_registry, founding_delegate, ctx);
        
        // Get the ID before sharing
        let registry_id = object::id(&platform_registry);
        
        // Emit event for platform registry creation
        event::emit(GovernanceRegistryCreatedEvent {
            registry_id,
            registry_type: PROPOSAL_TYPE_PLATFORM,
            delegate_count: platform_registry.delegate_count,
            delegate_term_epochs: platform_registry.delegate_term_epochs,
            proposal_submission_cost: platform_registry.proposal_submission_cost,
            max_votes_per_user: platform_registry.max_votes_per_user,
            quadratic_base_cost: platform_registry.quadratic_base_cost,
            voting_period_ms: platform_registry.voting_period_ms,
            quorum_votes: platform_registry.quorum_votes,
            updated_at: current_time,
        });
        
        // Share the registry object
        transfer::share_object(platform_registry);
        
        // Return the registry ID
        registry_id
    }

    /// Get version of GovernanceDAO
    public fun version(registry: &GovernanceDAO): u64 {
        registry.version
    }

    /// Largest `k * delegate_term_epochs` boundary for which a full delegate panel election has been applied.
    public fun last_delegate_panel_boundary_epoch(registry: &GovernanceDAO): u64 {
        registry.last_delegate_panel_boundary_epoch
    }

    /// Set version of GovernanceDAO
    public(package) fun set_version(registry: &mut GovernanceDAO, new_version: u64) {
        registry.version = new_version;
    }

    /// Public entry function that migrates registry to the latest version
    public entry fun migrate_registry(
        registry: &mut GovernanceDAO,
        _: &UpgradeAdminCap,
        ctx: &mut TxContext,
    ) {
        let current_version = registry.version;
        let latest_version = upgrade::current_version();

        assert!(current_version < latest_version, EWrongVersion);

        // Version-specific migrations would go here when needed

        let old_version = current_version;
        registry.version = latest_version;

        upgrade::emit_migration_event(
            object::id(registry),
            string::utf8(b"GovernanceDAO"),
            old_version,
            tx_context::sender(ctx),
        );
    }

    /// Create a GovernanceAdminCap for bootstrap (package visibility only)
    /// This function is only callable by other modules in the same package
    public(package) fun create_governance_admin_cap(ctx: &mut TxContext): GovernanceAdminCap {
        GovernanceAdminCap {
            id: object::new(ctx)
        }
    }


    // ============================================================
    // AI jury: the fallback behind each human step
    // ============================================================

    fun jury_state(proposal: &Proposal, field: vector<u8>): u8 {
        if (!dynamic_field::exists_(&proposal.id, field)) {
            return 0
        };
        let review: &JuryReview = dynamic_field::borrow(&proposal.id, field);
        review.state
    }

    /// True once the jury has the council step (or has already decided it): delegates can no longer
    /// vote, reject or rescind.
    fun council_jury_has_jurisdiction(proposal: &Proposal): bool {
        let state = jury_state(proposal, JURY_COUNCIL_FIELD);
        state == JURY_STATE_ESCALATED || state == JURY_STATE_DECIDED
    }

    fun jury_policy_of(registry: &GovernanceDAO): Option<RegistryJuryPolicy> {
        if (dynamic_field::exists_(&registry.id, JURY_POLICY_FIELD)) {
            let policy: &RegistryJuryPolicy = dynamic_field::borrow(&registry.id, JURY_POLICY_FIELD);
            option::some(*policy)
        } else {
            option::none()
        }
    }

    /// Whether a quorum miss or tie at the community step goes to the jury: the policy is on and the
    /// pool is big enough to pay jurors. Decided from the registry and proposal alone so the
    /// existing finalize entries need no new arguments.
    fun community_jury_available(registry: &GovernanceDAO, proposal: &Proposal): bool {
        let policy = jury_policy_of(registry);
        if (option::is_none(&policy)) {
            return false
        };
        let policy = option::destroy_some(policy);
        policy.community_stage_enabled
            && balance::value(&proposal.reward_pool) >= policy.min_pool_for_jury_mist
            && policy.min_pool_for_jury_mist > 0
    }

    /// Set (or replace) a registry's jury policy. Until one is set the jury does nothing.
    public entry fun set_registry_jury_policy(
        _: &GovernanceAdminCap,
        registry: &mut GovernanceDAO,
        council_stage_enabled: bool,
        community_stage_enabled: bool,
        council_window_ms: u64,
        jury_size: u64,
        round2_size: u64,
        jury_fee_bps: u64,
        jury_fee_cap_mist: u64,
        min_pool_for_jury_mist: u64,
        quorum: u64,
        approval_bps_council: u64,
        approval_bps_community: u64,
        clock: &Clock,
    ) {
        set_jury_policy_internal(
            registry,
            council_stage_enabled,
            community_stage_enabled,
            council_window_ms,
            jury_size,
            round2_size,
            jury_fee_bps,
            jury_fee_cap_mist,
            min_pool_for_jury_mist,
            quorum,
            approval_bps_council,
            approval_bps_community,
            clock,
        );
    }

    public(package) fun set_jury_policy_internal(
        registry: &mut GovernanceDAO,
        council_stage_enabled: bool,
        community_stage_enabled: bool,
        council_window_ms: u64,
        jury_size: u64,
        round2_size: u64,
        jury_fee_bps: u64,
        jury_fee_cap_mist: u64,
        min_pool_for_jury_mist: u64,
        quorum: u64,
        approval_bps_council: u64,
        approval_bps_community: u64,
        clock: &Clock,
    ) {
        assert!(registry.version == upgrade::current_version(), EWrongVersion);
        assert!(quorum >= 1 && jury_size >= quorum && round2_size >= quorum, EInvalidJuryPolicy);
        assert!(jury_fee_bps <= 5000, EInvalidJuryPolicy);
        assert!(approval_bps_council >= 5000 && approval_bps_council <= 10000, EInvalidJuryPolicy);
        assert!(approval_bps_community >= 5000 && approval_bps_community <= 10000, EInvalidJuryPolicy);
        // A jury that is switched on but cannot be paid would be a free vote.
        assert!(
            !(council_stage_enabled || community_stage_enabled) || (jury_fee_bps > 0 && min_pool_for_jury_mist > 0),
            EInvalidJuryPolicy,
        );
        let now = clock::timestamp_ms(clock);
        let existing = jury_policy_of(registry);
        let enabled_at_ms = if (option::is_some(&existing) && option::borrow(&existing).enabled_at_ms > 0) {
            option::borrow(&existing).enabled_at_ms
        } else {
            now
        };
        let policy = RegistryJuryPolicy {
            council_stage_enabled,
            community_stage_enabled,
            enabled_at_ms,
            council_window_ms,
            jury_size,
            round2_size,
            jury_fee_bps,
            jury_fee_cap_mist,
            min_pool_for_jury_mist,
            quorum,
            approval_bps_council,
            approval_bps_community,
        };
        if (dynamic_field::exists_(&registry.id, JURY_POLICY_FIELD)) {
            let stored: &mut RegistryJuryPolicy = dynamic_field::borrow_mut(&mut registry.id, JURY_POLICY_FIELD);
            *stored = policy;
        } else {
            dynamic_field::add(&mut registry.id, JURY_POLICY_FIELD, policy);
        };
        event::emit(JuryPolicyUpdatedEvent {
            registry_id: object::id(registry),
            council_stage_enabled,
            community_stage_enabled,
            council_window_ms,
            jury_size,
            round2_size,
            jury_fee_bps,
            jury_fee_cap_mist,
            min_pool_for_jury_mist,
            quorum,
            approval_bps_council,
            approval_bps_community,
            updated_at_ms: now,
        });
    }

    /// Delegates in the registry who are among the referrers of this proposal's council step.
    fun live_referrer_count(registry: &GovernanceDAO, review: &JuryReview): u64 {
        let mut count = 0;
        let mut i = 0;
        let len = vector::length(&review.referrers);
        while (i < len) {
            if (table::contains(&registry.delegates, *vector::borrow(&review.referrers, i))) {
                count = count + 1;
            };
            i = i + 1;
        };
        count
    }

    /// Current delegates who have voted approve or reject on the proposal.
    fun live_voter_count(registry: &GovernanceDAO, proposal: &Proposal): u64 {
        let votes: &Table<address, bool> = dynamic_field::borrow(&proposal.id, DELEGATE_VOTES_FIELD);
        let addrs = vec_set::keys(&registry.delegate_addresses);
        let mut count = 0;
        let mut i = 0;
        let len = vector::length(addrs);
        while (i < len) {
            let addr = *vector::borrow(addrs, i);
            if (table::contains(&registry.delegates, addr) && table::contains(votes, addr)) {
                count = count + 1;
            };
            i = i + 1;
        };
        count
    }

    /// A delegate asks the AI jury to take the council step instead of voting. When more than half
    /// of the current delegates have asked, anyone may escalate. Referrals never enter the delegate
    /// vote tables, so finalization statistics are unaffected.
    public entry fun delegate_refer_to_jury(
        registry: &mut GovernanceDAO,
        proposal: &mut Proposal,
        reason: Option<String>,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        assert!(registry.version == upgrade::current_version(), EWrongVersion);
        try_update_delegate_panel_if_due(registry, ctx);
        let caller = tx_context::sender(ctx);
        let proposal_id = object::id(proposal);
        assert!(table::contains(&registry.proposals, proposal_id), EProposalNotFound);
        assert!(table::contains(&registry.delegates, caller), ENotDelegate);
        assert!(proposal.status == STATUS_DELEGATE_REVIEW, EInvalidProposalStatus);
        assert!(!council_jury_has_jurisdiction(proposal), EJuryHasJurisdiction);
        let policy = jury_policy_of(registry);
        assert!(option::is_some(&policy), EJuryStageDisabled);
        let policy = option::destroy_some(policy);
        assert!(policy.council_stage_enabled, EJuryStageDisabled);
        assert!(balance::value(&proposal.reward_pool) >= policy.min_pool_for_jury_mist, EPoolTooSmallForJury);
        {
            let votes: &Table<address, bool> = dynamic_field::borrow(&proposal.id, DELEGATE_VOTES_FIELD);
            assert!(!table::contains(votes, caller), EDelegateAlreadyActed);
        };
        if (!dynamic_field::exists_(&proposal.id, JURY_COUNCIL_FIELD)) {
            dynamic_field::add(
                &mut proposal.id,
                JURY_COUNCIL_FIELD,
                JuryReview {
                    stage: JURY_STAGE_COUNCIL,
                    state: JURY_STATE_REFERRING,
                    trigger: 0,
                    referrers: vector::empty(),
                    case_id: option::none(),
                    escalated_at_ms: 0,
                    decided_at_ms: 0,
                    decision: NO_DECISION,
                    deferred_since_ms: 0,
                },
            );
        };
        let total_delegates = table::length(&registry.delegates);
        let (referral_count, majority_reached) = {
            let review: &mut JuryReview = dynamic_field::borrow_mut(&mut proposal.id, JURY_COUNCIL_FIELD);
            assert!(!vector::contains(&review.referrers, &caller), EAlreadyReferred);
            vector::push_back(&mut review.referrers, caller);
            let count = live_referrer_count(registry, review);
            let majority = count > total_delegates / 2;
            if (majority && review.trigger == 0) {
                review.trigger = JURY_TRIGGER_REFERRAL_MAJORITY;
            };
            (count, majority)
        };
        event::emit(DelegateReferredToJuryEvent {
            proposal_id,
            delegate_address: caller,
            reason,
            referral_count,
            majority_reached,
            referred_at_ms: clock::timestamp_ms(clock),
        });
    }

    /// Why the council step may go to the jury now, or aborts if it may not: a referral majority,
    /// every current delegate having acted without a majority, or the council window running out.
    fun council_trigger(
        registry: &GovernanceDAO,
        proposal: &Proposal,
        policy: &RegistryJuryPolicy,
        now: u64,
    ): u8 {
        let total = table::length(&registry.delegates);
        let referrers = if (dynamic_field::exists_(&proposal.id, JURY_COUNCIL_FIELD)) {
            let review: &JuryReview = dynamic_field::borrow(&proposal.id, JURY_COUNCIL_FIELD);
            live_referrer_count(registry, review)
        } else {
            0
        };
        if (referrers > total / 2) {
            return JURY_TRIGGER_REFERRAL_MAJORITY
        };
        if (total > 0 && live_voter_count(registry, proposal) + referrers >= total) {
            return JURY_TRIGGER_COUNCIL_TIE
        };
        let start = if (proposal.submission_time > policy.enabled_at_ms) {
            proposal.submission_time
        } else {
            policy.enabled_at_ms
        };
        if (policy.council_window_ms > 0 && now > start + policy.council_window_ms) {
            return JURY_TRIGGER_COUNCIL_DEADLINE
        };
        abort ENoEscalationTrigger
    }

    /// Content the jury judges, fixed on the case so it cannot be swapped later.
    fun proposal_content_digest(proposal: &Proposal): vector<u8> {
        let mut bytes = vector::empty<u8>();
        vector::append(&mut bytes, bcs::to_bytes(&proposal.title));
        vector::append(&mut bytes, bcs::to_bytes(&proposal.description));
        vector::append(&mut bytes, bcs::to_bytes(&proposal.metadata_json));
        vector::append(&mut bytes, bcs::to_bytes(&proposal.reference_id));
        hash::sha3_256(bytes)
    }

    /// Everyone who has a stake in this proposal's outcome, up to the jury's exclusion limit:
    /// the current delegates, the submitter, any extra addresses (a platform's owner) and, at the
    /// community step, the voters. The limit is a cap on a case, so on a very large vote only the
    /// first voters are excluded.
    fun stakeholder_owners(
        registry: &GovernanceDAO,
        proposal: &Proposal,
        extra: vector<address>,
        include_voters: bool,
        limit: u64,
    ): vector<address> {
        let mut out = vec_set::empty<address>();
        let delegates = vec_set::keys(&registry.delegate_addresses);
        let mut i = 0;
        while (i < vector::length(delegates)) {
            add_excluded_owner(&mut out, *vector::borrow(delegates, i), limit);
            i = i + 1;
        };
        add_excluded_owner(&mut out, proposal.submitter, limit);
        let mut j = 0;
        while (j < vector::length(&extra)) {
            add_excluded_owner(&mut out, *vector::borrow(&extra, j), limit);
            j = j + 1;
        };
        if (include_voters) {
            if (dynamic_field::exists_(&proposal.id, VOTED_COMMUNITY_FIELD)) {
                let voters: &VecSet<address> = dynamic_field::borrow(&proposal.id, VOTED_COMMUNITY_FIELD);
                let keys = vec_set::keys(voters);
                let mut k = 0;
                while (k < vector::length(keys)) {
                    add_excluded_owner(&mut out, *vector::borrow(keys, k), limit);
                    k = k + 1;
                };
            };
            if (dynamic_field::exists_(&proposal.id, ANON_VOTERS_FIELD)) {
                let voters: &VecSet<address> = dynamic_field::borrow(&proposal.id, ANON_VOTERS_FIELD);
                let keys = vec_set::keys(voters);
                let mut k = 0;
                while (k < vector::length(keys)) {
                    add_excluded_owner(&mut out, *vector::borrow(keys, k), limit);
                    k = k + 1;
                };
            };
        };
        vec_set::into_keys(out)
    }

    fun add_excluded_owner(out: &mut VecSet<address>, addr: address, limit: u64) {
        if (vec_set::length(out) < limit && !vec_set::contains(out, &addr)) {
            vec_set::insert(out, addr);
        };
    }

    /// Carve the jury fee out of the proposal's pool: `jury_fee_bps` of what is left, capped.
    fun take_jury_fee(proposal: &mut Proposal, policy: &RegistryJuryPolicy): Balance<MYSO> {
        let pool = balance::value(&proposal.reward_pool);
        assert!(pool >= policy.min_pool_for_jury_mist, EPoolTooSmallForJury);
        let mut fee = ((((pool as u128) * (policy.jury_fee_bps as u128)) / 10000u128) as u64);
        if (policy.jury_fee_cap_mist > 0 && fee > policy.jury_fee_cap_mist) {
            fee = policy.jury_fee_cap_mist;
        };
        assert!(fee > 0, EPoolTooSmallForJury);
        balance::split(&mut proposal.reward_pool, fee)
    }

    /// Anyone moves a proposal to the jury at the step that has earned it: the council step once a
    /// referral majority, a tie, or the council window allows it, or the community step after a vote
    /// that ended with no quorum or a tie.
    ///
    /// No fee is taken unless a jury can actually form for this case (enough independent owners
    /// outside the case's stakeholders for every round). When one cannot, the step waits, and once
    /// it has waited `JURY_DEFER_MAX_MS` the next call resolves it without a jury: the council step
    /// goes to the community vote, the community step refunds everyone. A juror shortage never
    /// forfeits the pool.
    ///
    /// Returns `ESCALATE_OPENED`, `ESCALATE_DEFERRED`, `ESCALATE_ADVANCED`, `ESCALATE_REFUNDED`, or
    /// `ESCALATE_JURY_PAUSED` when the jury is switched off and the community default (reject)
    /// applied; only then does the caller forfeit the pool, for `jury_default_forfeit_reason`.
    public(package) fun open_jury_for_proposal(
        registry: &mut GovernanceDAO,
        proposal: &mut Proposal,
        jury_config: &JuryConfig,
        roster: &JurorRoster,
        stage: u8,
        sweep_to: address,
        extra_exclusions: vector<address>,
        clock: &Clock,
        ctx: &mut TxContext,
    ): u8 {
        assert!(registry.version == upgrade::current_version(), EWrongVersion);
        let now = clock::timestamp_ms(clock);
        let proposal_id = object::id(proposal);
        assert!(table::contains(&registry.proposals, proposal_id), EProposalNotFound);
        let policy = jury_policy_of(registry);
        assert!(option::is_some(&policy), EJuryStageDisabled);
        let policy = option::destroy_some(policy);

        let trigger = if (stage == JURY_STAGE_COUNCIL) {
            assert!(proposal.status == STATUS_DELEGATE_REVIEW, EInvalidProposalStatus);
            assert!(policy.council_stage_enabled, EJuryStageDisabled);
            assert!(!council_jury_has_jurisdiction(proposal), EJuryHasJurisdiction);
            council_trigger(registry, proposal, &policy, now)
        } else {
            assert!(stage == JURY_STAGE_COMMUNITY, EInvalidParameter);
            assert!(proposal.status == STATUS_COMMUNITY_VOTING, EInvalidProposalStatus);
            assert!(jury_state(proposal, JURY_COMMUNITY_FIELD) == JURY_STATE_AWAITING, ENoJuryRecord);
            let review: &JuryReview = dynamic_field::borrow(&proposal.id, JURY_COMMUNITY_FIELD);
            review.trigger
        };

        if (!jury::config_active(jury_config)) {
            // A paused jury must not strand a finished vote. The council step simply stays with the
            // humans; the community step takes its default. Pausing is a governance decision, not a
            // shortage, so this keeps the default reject.
            assert!(stage == JURY_STAGE_COMMUNITY, EJuryStageDisabled);
            apply_default_community_reject(registry, proposal, now);
            return ESCALATE_JURY_PAUSED
        };

        let field = if (stage == JURY_STAGE_COUNCIL) { JURY_COUNCIL_FIELD } else { JURY_COMMUNITY_FIELD };
        // A council step can reach the jury by tie or deadline with no referral ever recorded.
        ensure_jury_review(proposal, field, stage);

        let owners = stakeholder_owners(
            registry,
            proposal,
            extra_exclusions,
            stage == JURY_STAGE_COMMUNITY,
            jury::max_exclusions(jury_config),
        );
        let round_sizes = vector[policy.jury_size, policy.round2_size];
        let required = jury::required_seats(jury_config, &round_sizes);
        let no_ids = vector::empty<ID>();
        let seats = jury::formable_seats(jury_config, roster, &owners, &no_ids, &no_ids, now, required);
        if (seats < required) {
            let deferred_since = {
                let review: &mut JuryReview = dynamic_field::borrow_mut(&mut proposal.id, field);
                if (review.deferred_since_ms == 0) {
                    review.deferred_since_ms = now;
                };
                review.deferred_since_ms
            };
            if (now - deferred_since >= JURY_DEFER_MAX_MS) {
                if (stage == JURY_STAGE_COUNCIL) {
                    resolve_council_without_jury(registry, proposal, clock, ctx);
                    return ESCALATE_ADVANCED
                };
                refund_community_without_jury(registry, proposal, now, ctx);
                return ESCALATE_REFUNDED
            };
            event::emit(JuryUnavailableEvent {
                proposal_id,
                stage,
                case_id: option::none(),
                formable_seats: seats,
                required_seats: required,
                deferred_since_ms: deferred_since,
                at_ms: now,
            });
            return ESCALATE_DEFERRED
        };

        let fee = take_jury_fee(proposal, &policy);
        let fee_mist = balance::value(&fee);
        let approval_bps = if (stage == JURY_STAGE_COUNCIL) { policy.approval_bps_council } else { policy.approval_bps_community };
        let mut case = jury::open_case(
            jury_config,
            jury::subject_governance(),
            proposal_id,
            stage,
            2,
            approval_bps,
            policy.quorum,
            round_sizes,
            false,
            JURY_FAILURE_PATH_DEFAULT_DECISION,
            0,
            owners,
            no_ids,
            vector::empty<ID>(),
            fee,
            fee_mist / policy.jury_size,
            sweep_to,
            clock,
            ctx,
        );
        jury::add_evidence(
            jury_config,
            &mut case,
            proposal.submitter,
            JURY_EVIDENCE_KIND_PROPOSAL,
            proposal_content_digest(proposal),
            b"governance:proposal",
            clock,
        );
        let case_id = jury::share_case(case);

        {
            let review: &mut JuryReview = dynamic_field::borrow_mut(&mut proposal.id, field);
            review.state = JURY_STATE_ESCALATED;
            review.trigger = trigger;
            review.case_id = option::some(case_id);
            review.escalated_at_ms = now;
        };
        event::emit(ProposalEscalatedToJuryEvent {
            proposal_id,
            stage,
            trigger,
            case_id,
            jury_fee_mist: fee_mist,
            pool_remaining_mist: balance::value(&proposal.reward_pool),
            escalated_at_ms: now,
        });
        ESCALATE_OPENED
    }

    fun ensure_jury_review(proposal: &mut Proposal, field: vector<u8>, stage: u8) {
        if (!dynamic_field::exists_(&proposal.id, field)) {
            dynamic_field::add(
                &mut proposal.id,
                field,
                JuryReview {
                    stage,
                    state: JURY_STATE_REFERRING,
                    trigger: 0,
                    referrers: vector::empty(),
                    case_id: option::none(),
                    escalated_at_ms: 0,
                    decided_at_ms: 0,
                    decision: NO_DECISION,
                    deferred_since_ms: 0,
                },
            );
        };
    }

    /// The council step waited the full period for a jury: the humans decide, as when a council
    /// jury fails. No fee was taken.
    fun resolve_council_without_jury(
        registry: &mut GovernanceDAO,
        proposal: &mut Proposal,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        let now = clock::timestamp_ms(clock);
        let proposal_id = object::id(proposal);
        {
            let review: &mut JuryReview = dynamic_field::borrow_mut(&mut proposal.id, JURY_COUNCIL_FIELD);
            review.state = JURY_STATE_DECIDED;
            review.decision = JURY_OUTCOME_FORWARD;
            review.decided_at_ms = now;
            review.case_id = option::none();
        };
        move_to_community_voting(registry, proposal, clock, ctx);
        event::emit(JuryDecisionAppliedEvent {
            proposal_id,
            stage: JURY_STAGE_COUNCIL,
            decision: JURY_OUTCOME_FORWARD,
            failed: true,
            case_id: option::none(),
            applied_at_ms: now,
        });
    }

    /// The community step waited the full period for a jury. Nothing is forfeited: the submitter
    /// gets the stake back now, and each voter can claim exactly what they paid until the deadline.
    /// The proposal ends rejected, since it never won.
    fun refund_community_without_jury(
        registry: &mut GovernanceDAO,
        proposal: &mut Proposal,
        now: u64,
        ctx: &mut TxContext,
    ) {
        let proposal_id = object::id(proposal);
        let pool = balance::value(&proposal.reward_pool);
        let paid_total = if (dynamic_field::exists_(&proposal.id, VOTE_PAID_FIELD)) {
            let payments: &VotePayments = dynamic_field::borrow(&proposal.id, VOTE_PAID_FIELD);
            payments.total_mist
        } else {
            0
        };
        // Voters are repaid first; a fee an earlier council jury spent comes out of the stake.
        let voter_pool = if (pool < paid_total) { pool } else { paid_total };
        let submitter_refund = pool - voter_pool;
        if (submitter_refund > 0) {
            let stake = coin::from_balance(balance::split(&mut proposal.reward_pool, submitter_refund), ctx);
            transfer::public_transfer(stake, proposal.submitter);
        };

        remove_from_bucket(registry, STATUS_COMMUNITY_VOTING, proposal_id);
        proposal.status = STATUS_REJECTED;
        vector::push_back(table::borrow_mut(&mut registry.proposals_by_status, STATUS_REJECTED), proposal_id);
        {
            let review: &mut JuryReview = dynamic_field::borrow_mut(&mut proposal.id, JURY_COMMUNITY_FIELD);
            review.state = JURY_STATE_DECIDED;
            review.decision = JURY_OUTCOME_REJECT;
            review.decided_at_ms = now;
            review.case_id = option::none();
        };
        let claim_deadline_ms = now + VOTE_REFUND_CLAIM_WINDOW_MS;
        dynamic_field::add(&mut proposal.id, VOTE_REFUND_FIELD, VoteRefund {
            refunded_at_ms: now,
            claim_deadline_ms,
            voter_pool_mist: voter_pool,
            paid_total_mist: paid_total,
            outstanding_paid_mist: paid_total,
            claimed: table::new(ctx),
        });
        event::emit(ProposalRefundedJuryUnavailableEvent {
            proposal_id,
            submitter: proposal.submitter,
            submitter_refund_mist: submitter_refund,
            voter_refund_pool_mist: voter_pool,
            claim_deadline_ms,
            refunded_at_ms: now,
        });
    }

    fun record_vote_payment(proposal: &mut Proposal, voter: address, amount: u64, ctx: &mut TxContext) {
        if (!dynamic_field::exists_(&proposal.id, VOTE_PAID_FIELD)) {
            dynamic_field::add(&mut proposal.id, VOTE_PAID_FIELD, VotePayments { paid: table::new(ctx), total_mist: 0 });
        };
        let payments: &mut VotePayments = dynamic_field::borrow_mut(&mut proposal.id, VOTE_PAID_FIELD);
        if (table::contains(&payments.paid, voter)) {
            let prior = table::borrow_mut(&mut payments.paid, voter);
            *prior = *prior + amount;
        } else {
            table::add(&mut payments.paid, voter, amount);
        };
        payments.total_mist = payments.total_mist + amount;
    }

    /// What the sender paid to vote on a refunded proposal, taken out of the pool.
    public(package) fun claim_vote_refund_internal(
        registry: &GovernanceDAO,
        proposal: &mut Proposal,
        clock: &Clock,
        ctx: &TxContext,
    ): Balance<MYSO> {
        assert!(registry.version == upgrade::current_version(), EWrongVersion);
        let proposal_id = object::id(proposal);
        assert!(table::contains(&registry.proposals, proposal_id), EProposalNotFound);
        assert!(dynamic_field::exists_(&proposal.id, VOTE_REFUND_FIELD), ENotRefunded);
        let now = clock::timestamp_ms(clock);
        let voter = tx_context::sender(ctx);
        let paid = if (dynamic_field::exists_(&proposal.id, VOTE_PAID_FIELD)) {
            let payments: &VotePayments = dynamic_field::borrow(&proposal.id, VOTE_PAID_FIELD);
            if (table::contains(&payments.paid, voter)) { *table::borrow(&payments.paid, voter) } else { 0 }
        } else {
            0
        };
        let amount = {
            let refund: &mut VoteRefund = dynamic_field::borrow_mut(&mut proposal.id, VOTE_REFUND_FIELD);
            assert!(now <= refund.claim_deadline_ms, EClaimWindowClosed);
            assert!(!table::contains(&refund.claimed, voter), EAlreadyClaimed);
            assert!(paid > 0, ENothingToClaim);
            let amount = (((paid as u128) * (refund.voter_pool_mist as u128) / (refund.paid_total_mist as u128)) as u64);
            refund.outstanding_paid_mist = refund.outstanding_paid_mist - paid;
            table::add(&mut refund.claimed, voter, now);
            amount
        };
        event::emit(VoteRefundClaimedEvent { proposal_id, voter, amount_mist: amount, claimed_at_ms: now });
        balance::split(&mut proposal.reward_pool, amount)
    }

    /// Global registries: claim a vote refund. Platform registries use
    /// `platform::claim_platform_vote_refund`.
    public entry fun claim_vote_refund(
        registry: &GovernanceDAO,
        proposal: &mut Proposal,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        assert!(registry.registry_type != PROPOSAL_TYPE_PLATFORM, EUsePlatformVoteEntry);
        let refund = claim_vote_refund_internal(registry, proposal, clock, ctx);
        if (balance::value(&refund) > 0) {
            transfer::public_transfer(coin::from_balance(refund, ctx), tx_context::sender(ctx));
        } else {
            balance::destroy_zero(refund);
        };
    }

    /// The only way money leaves a refunded pool other than a claim: allowed once every voter has
    /// claimed (only rounding dust is left) or once the claim deadline has passed.
    public(package) fun take_unclaimed_vote_refunds(
        registry: &GovernanceDAO,
        proposal: &mut Proposal,
        recipient: address,
        clock: &Clock,
    ): Balance<MYSO> {
        assert!(registry.version == upgrade::current_version(), EWrongVersion);
        let proposal_id = object::id(proposal);
        assert!(table::contains(&registry.proposals, proposal_id), EProposalNotFound);
        assert!(dynamic_field::exists_(&proposal.id, VOTE_REFUND_FIELD), ENotRefunded);
        let now = clock::timestamp_ms(clock);
        {
            let refund: &mut VoteRefund = dynamic_field::borrow_mut(&mut proposal.id, VOTE_REFUND_FIELD);
            assert!(refund.outstanding_paid_mist == 0 || now > refund.claim_deadline_ms, ERefundsOutstanding);
            refund.outstanding_paid_mist = 0;
        };
        let rest = balance::withdraw_all(&mut proposal.reward_pool);
        event::emit(VoteRefundsSweptEvent {
            proposal_id,
            recipient,
            amount_mist: balance::value(&rest),
            swept_at_ms: now,
        });
        rest
    }

    /// Global registries: send what voters did not claim (or rounding dust) to the ecosystem
    /// treasury. Permissionless.
    public entry fun sweep_vote_refunds(
        registry: &GovernanceDAO,
        proposal: &mut Proposal,
        ecosystem_treasury: &EcosystemTreasury,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        assert_shared_global_registry(registry);
        let dest = profile::get_treasury_address(ecosystem_treasury);
        let rest = take_unclaimed_vote_refunds(registry, proposal, dest, clock);
        if (balance::value(&rest) > 0) {
            transfer::public_transfer(coin::from_balance(rest, ctx), dest);
        } else {
            balance::destroy_zero(rest);
        };
    }

    /// Why a defaulted community rejection forfeits the pool: a tie is a community rejection, a
    /// quorum miss is what it always was.
    public(package) fun jury_default_forfeit_reason(proposal: &Proposal): u8 {
        let review: &JuryReview = dynamic_field::borrow(&proposal.id, JURY_COMMUNITY_FIELD);
        if (review.trigger == JURY_TRIGGER_VOTE_TIE) {
            FORFEIT_REASON_COMMUNITY_REJECTED
        } else {
            FORFEIT_REASON_QUORUM_NOT_MET
        }
    }

    fun remove_from_bucket(registry: &mut GovernanceDAO, status: u8, proposal_id: ID) {
        let from_status = table::borrow_mut(&mut registry.proposals_by_status, status);
        let mut index = 0;
        let len = vector::length(from_status);
        while (index < len) {
            if (*vector::borrow(from_status, index) == proposal_id) {
                vector::remove(from_status, index);
                break
            };
            index = index + 1;
        };
    }

    /// The community step ended with the jury switched off: what the vote would have done anyway.
    fun apply_default_community_reject(registry: &mut GovernanceDAO, proposal: &mut Proposal, now: u64) {
        let proposal_id = object::id(proposal);
        remove_from_bucket(registry, STATUS_COMMUNITY_VOTING, proposal_id);
        proposal.status = STATUS_REJECTED;
        vector::push_back(table::borrow_mut(&mut registry.proposals_by_status, STATUS_REJECTED), proposal_id);
        {
            let review: &mut JuryReview = dynamic_field::borrow_mut(&mut proposal.id, JURY_COMMUNITY_FIELD);
            review.state = JURY_STATE_DECIDED;
            review.decision = JURY_OUTCOME_REJECT;
            review.decided_at_ms = now;
        };
        event::emit(ProposalRejectedByCommunityEvent {
            proposal_id,
            rejection_time: now,
            votes_for: proposal.community_votes_for,
            votes_against: proposal.community_votes_against,
        });
        event::emit(JuryDecisionAppliedEvent {
            proposal_id,
            stage: JURY_STAGE_COMMUNITY,
            decision: JURY_OUTCOME_REJECT,
            failed: true,
            case_id: option::none(),
            applied_at_ms: now,
        });
    }

    /// Apply a finished jury case to its proposal. Returns the action taken so the caller can route
    /// funds: `JURY_ACTION_ADVANCE` (the council step moved to the community vote),
    /// `JURY_ACTION_APPROVE`, `JURY_ACTION_REJECT` (the caller forfeits the pool), or
    /// `JURY_ACTION_DEFERRED` (nothing to route).
    ///
    /// A case that could not seat its jurors is a shortage, not a decision: its unspent fee goes back
    /// to the pool and the step waits for a jury again, under the same 30-day bound. A jury that
    /// could not decide (or timed out, or was voided) uses the step's default: the council step
    /// advances (humans decide), the community step rejects (what a no-quorum or tied vote did
    /// before). Delegate statistics are not touched: a jury decision says nothing about how
    /// delegates sided.
    public(package) fun apply_jury_case(
        registry: &mut GovernanceDAO,
        proposal: &mut Proposal,
        case: &mut JuryCase,
        clock: &Clock,
        ctx: &TxContext,
    ): (u8, u64) {
        assert!(registry.version == upgrade::current_version(), EWrongVersion);
        let now = clock::timestamp_ms(clock);
        let proposal_id = object::id(proposal);
        assert!(table::contains(&registry.proposals, proposal_id), EProposalNotFound);
        assert!(jury::case_subject_kind(case) == jury::subject_governance(), EWrongJuryCase);
        assert!(jury::case_subject_id(case) == proposal_id, EWrongJuryCase);
        let stage = jury::case_stage(case);
        let field = if (stage == JURY_STAGE_COUNCIL) { JURY_COUNCIL_FIELD } else { JURY_COMMUNITY_FIELD };
        assert!(jury_state(proposal, field) == JURY_STATE_ESCALATED, ENoJuryRecord);
        {
            let review: &JuryReview = dynamic_field::borrow(&proposal.id, field);
            assert!(*option::borrow(&review.case_id) == object::id(case), EWrongJuryCase);
        };
        assert!(jury::case_is_finished(case), EJuryNotFinished);
        let state = jury::case_state(case);
        assert!(state == jury::case_final() || state == jury::case_failed(), EJuryNotFinished);
        jury::mark_executed(case);

        let failed = state == jury::case_failed();
        if (failed && jury::case_fail_reason(case) == jury::fail_cannot_form()) {
            defer_after_unformed_case(proposal, case, stage, field, now);
            return (JURY_ACTION_DEFERRED, now)
        };
        let forward = if (failed) {
            stage == JURY_STAGE_COUNCIL
        } else {
            *option::borrow(&jury::case_final_outcome(case)) == JURY_OUTCOME_FORWARD
        };
        let case_id = object::id(case);

        let action = if (stage == JURY_STAGE_COUNCIL) {
            assert!(proposal.status == STATUS_DELEGATE_REVIEW, EInvalidProposalStatus);
            if (forward) {
                move_to_community_voting(registry, proposal, clock, ctx);
                JURY_ACTION_ADVANCE
            } else {
                transition_proposal_rejected_by_delegate_council(registry, proposal);
                event::emit(ProposalRejectedEvent { proposal_id, rejection_time: now });
                JURY_ACTION_REJECT
            }
        } else {
            assert!(proposal.status == STATUS_COMMUNITY_VOTING, EInvalidProposalStatus);
            remove_from_bucket(registry, STATUS_COMMUNITY_VOTING, proposal_id);
            if (forward) {
                proposal.status = STATUS_APPROVED;
                vector::push_back(table::borrow_mut(&mut registry.proposals_by_status, STATUS_APPROVED), proposal_id);
                event::emit(ProposalApprovedEvent {
                    proposal_id,
                    approval_time: now,
                    votes_for: proposal.community_votes_for,
                    votes_against: proposal.community_votes_against,
                });
                JURY_ACTION_APPROVE
            } else {
                proposal.status = STATUS_REJECTED;
                vector::push_back(table::borrow_mut(&mut registry.proposals_by_status, STATUS_REJECTED), proposal_id);
                event::emit(ProposalRejectedByCommunityEvent {
                    proposal_id,
                    rejection_time: now,
                    votes_for: proposal.community_votes_for,
                    votes_against: proposal.community_votes_against,
                });
                JURY_ACTION_REJECT
            }
        };
        {
            let review: &mut JuryReview = dynamic_field::borrow_mut(&mut proposal.id, field);
            review.state = JURY_STATE_DECIDED;
            review.decision = if (forward) { JURY_OUTCOME_FORWARD } else { JURY_OUTCOME_REJECT };
            review.decided_at_ms = now;
        };
        if (action == JURY_ACTION_REJECT) {
            event::emit(ProposalRejectedByJuryEvent { proposal_id, stage, rejection_time: now });
        };
        event::emit(JuryDecisionAppliedEvent {
            proposal_id,
            stage,
            decision: if (forward) { JURY_OUTCOME_FORWARD } else { JURY_OUTCOME_REJECT },
            failed,
            case_id: option::some(case_id),
            applied_at_ms: now,
        });
        (action, now)
    }

    /// Global registries (ecosystem, proof of creativity, SPoT): send a proposal to the jury at the
    /// step that has earned it. Permissionless. Unspent juror shares are swept to the ecosystem
    /// treasury. When no jury can form the step waits (see [`open_jury_for_proposal`]). When the
    /// jury is switched off at the community step, the proposal is rejected as a no-quorum or tied
    /// vote always was.
    public entry fun escalate_to_jury(
        registry: &mut GovernanceDAO,
        proposal: &mut Proposal,
        jury_config: &JuryConfig,
        roster: &JurorRoster,
        ecosystem_treasury: &EcosystemTreasury,
        stage: u8,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        assert_shared_global_registry(registry);
        let dest = profile::get_treasury_address(ecosystem_treasury);
        let result = open_jury_for_proposal(
            registry,
            proposal,
            jury_config,
            roster,
            stage,
            dest,
            vector::empty<address>(),
            clock,
            ctx,
        );
        if (result == ESCALATE_JURY_PAUSED) {
            let reason = jury_default_forfeit_reason(proposal);
            forfeit_proposal_pool_to_treasury_address(
                registry,
                proposal,
                dest,
                reason,
                TREASURY_ROUTE_ECOSYSTEM,
                clock::timestamp_ms(clock),
                ctx,
            );
        };
    }

    /// Global registries: apply a finished jury case to its proposal. Permissionless.
    public entry fun apply_jury_decision(
        registry: &mut GovernanceDAO,
        proposal: &mut Proposal,
        case: &mut JuryCase,
        ecosystem_treasury: &EcosystemTreasury,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        assert_shared_global_registry(registry);
        let (action, now) = apply_jury_case(registry, proposal, case, clock, ctx);
        if (action == JURY_ACTION_REJECT) {
            let dest = profile::get_treasury_address(ecosystem_treasury);
            forfeit_proposal_pool_to_treasury_address(
                registry,
                proposal,
                dest,
                FORFEIT_REASON_JURY_REJECTED,
                TREASURY_ROUTE_ECOSYSTEM,
                now,
                ctx,
            );
        };
    }

    fun defer_after_unformed_case(proposal: &mut Proposal, case: &mut JuryCase, stage: u8, field: vector<u8>, now: u64) {
        if (stage == JURY_STAGE_COUNCIL) {
            assert!(proposal.status == STATUS_DELEGATE_REVIEW, EInvalidProposalStatus);
        } else {
            assert!(proposal.status == STATUS_COMMUNITY_VOTING, EInvalidProposalStatus);
        };
        balance::join(&mut proposal.reward_pool, jury::sweep_remainder(case));
        let proposal_id = object::id(proposal);
        let deferred_since = {
            let review: &mut JuryReview = dynamic_field::borrow_mut(&mut proposal.id, field);
            // The council step goes back to the delegates; the community step waits for a jury.
            review.state = if (stage == JURY_STAGE_COUNCIL) { JURY_STATE_REFERRING } else { JURY_STATE_AWAITING };
            if (review.deferred_since_ms == 0) {
                review.deferred_since_ms = now;
            };
            review.deferred_since_ms
        };
        event::emit(JuryUnavailableEvent {
            proposal_id,
            stage,
            case_id: option::some(object::id(case)),
            formable_seats: 0,
            required_seats: 0,
            deferred_since_ms: deferred_since,
            at_ms: now,
        });
    }

    /// Pay what the jurors did not claim back to the address the case named, once the case has ended
    /// and its fees are settled. Permissionless. A governance case must be applied first, so a case
    /// that could not form returns its fee to the proposal instead of the treasury.
    public entry fun sweep_jury_case(case: &mut JuryCase, ctx: &mut TxContext) {
        if (jury::case_subject_kind(case) == jury::subject_governance()) {
            assert!(jury::case_executed(case), EJuryNotFinished);
        };
        let remainder = jury::sweep_remainder(case);
        let amount_mist = balance::value(&remainder);
        let recipient = jury::case_sweep_to(case);
        if (amount_mist > 0) {
            transfer::public_transfer(coin::from_balance(remainder, ctx), recipient);
        } else {
            balance::destroy_zero(remainder);
        };
        event::emit(JuryCaseRemainderSweptEvent { case_id: object::id(case), recipient, amount_mist });
    }

    // Views
    public fun jury_policy_enabled(registry: &GovernanceDAO): bool {
        let policy = jury_policy_of(registry);
        option::is_some(&policy) && {
            let p = option::borrow(&policy);
            p.council_stage_enabled || p.community_stage_enabled
        }
    }
    public fun jury_council_state(proposal: &Proposal): u8 { jury_state(proposal, JURY_COUNCIL_FIELD) }
    public fun jury_community_state(proposal: &Proposal): u8 { jury_state(proposal, JURY_COMMUNITY_FIELD) }
    public fun jury_stage_council_value(): u8 { JURY_STAGE_COUNCIL }
    public fun jury_stage_community_value(): u8 { JURY_STAGE_COMMUNITY }
    public fun jury_action_advance_value(): u8 { JURY_ACTION_ADVANCE }
    public fun jury_action_approve_value(): u8 { JURY_ACTION_APPROVE }
    public fun jury_action_reject_value(): u8 { JURY_ACTION_REJECT }
    public fun jury_action_deferred_value(): u8 { JURY_ACTION_DEFERRED }
    public fun escalate_opened_value(): u8 { ESCALATE_OPENED }
    public fun escalate_jury_paused_value(): u8 { ESCALATE_JURY_PAUSED }
    public fun escalate_deferred_value(): u8 { ESCALATE_DEFERRED }
    public fun escalate_advanced_value(): u8 { ESCALATE_ADVANCED }
    public fun escalate_refunded_value(): u8 { ESCALATE_REFUNDED }
    public fun jury_defer_max_ms(): u64 { JURY_DEFER_MAX_MS }
    public fun vote_refund_claim_window_ms(): u64 { VOTE_REFUND_CLAIM_WINDOW_MS }
    /// When the step first found no jury able to form; 0 if never.
    public fun jury_deferred_since_ms(proposal: &Proposal, stage: u8): u64 {
        let field = if (stage == JURY_STAGE_COUNCIL) { JURY_COUNCIL_FIELD } else { JURY_COMMUNITY_FIELD };
        if (!dynamic_field::exists_(&proposal.id, field)) {
            return 0
        };
        let review: &JuryReview = dynamic_field::borrow(&proposal.id, field);
        review.deferred_since_ms
    }
    public fun vote_refunded(proposal: &Proposal): bool { dynamic_field::exists_(&proposal.id, VOTE_REFUND_FIELD) }
    public fun vote_paid_mist(proposal: &Proposal, voter: address): u64 {
        if (!dynamic_field::exists_(&proposal.id, VOTE_PAID_FIELD)) {
            return 0
        };
        let payments: &VotePayments = dynamic_field::borrow(&proposal.id, VOTE_PAID_FIELD);
        if (table::contains(&payments.paid, voter)) { *table::borrow(&payments.paid, voter) } else { 0 }
    }
    public fun vote_refund_claim_deadline_ms(proposal: &Proposal): u64 {
        let refund: &VoteRefund = dynamic_field::borrow(&proposal.id, VOTE_REFUND_FIELD);
        refund.claim_deadline_ms
    }
    public fun vote_refund_outstanding_mist(proposal: &Proposal): u64 {
        let refund: &VoteRefund = dynamic_field::borrow(&proposal.id, VOTE_REFUND_FIELD);
        refund.outstanding_paid_mist
    }
    public fun proposal_pool_value(proposal: &Proposal): u64 { balance::value(&proposal.reward_pool) }

    #[test_only]
    /// Seat `addr` on the delegate council (unit tests only).
    public fun test_add_delegate(registry: &mut GovernanceDAO, addr: address) {
        table::add(&mut registry.delegates, addr, Delegate {
            address: addr,
            upvotes: 0,
            downvotes: 0,
            proposals_reviewed: 0,
            proposals_submitted: 0,
            sided_winning_proposals: 0,
            sided_losing_proposals: 0,
            term_start: 0,
            term_end: 1000000,
            vote_generation: 0,
        });
        vec_set::insert(&mut registry.delegate_addresses, addr);
    }

    #[test_only]
    /// Grant a governance admin cap to the transaction sender (unit tests only).
    public fun test_grant_admin_cap(ctx: &mut TxContext) {
        let sender = tx_context::sender(ctx);
        transfer::public_transfer(create_governance_admin_cap(ctx), sender);
    }
}
