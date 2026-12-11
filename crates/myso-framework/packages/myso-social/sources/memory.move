// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

/// Memory — human root account and hierarchical permissioned sub-agent layer.
///
/// One slim [`MemoryAccount`] per human owner (linked from [`social_contracts::profile::Profile`]).
/// Each sub-agent is a **shared derived object** keyed by `(memory_account_id, derived_address)`.
/// Agents sign as `derived_address` and resolve to the human `principal_owner` for profile,
/// platform join, and MyData.
///
/// **Hierarchy:** `parent_object_id` points up; no child list on parent. Max depth 8.
/// **Registry:** auth mirror [`Table`] on [`MemoryAccount`] keyed by `derived_address` (plus
/// object-id reverse index) so social/MyData PTBs need only [`MemoryAccount`], not ancestor refs.
/// **Lifecycle:** deactivate/revoke operate on explicit agent objects; subtree batches are
/// computed off-chain (indexer/server).
///
/// **`max_action_spend`:** optional per-transaction MYSO (MIST) ceiling for sub-agent signers.
///
/// ## Indexer event payloads
///
/// **SubAgentRegistered / SubAgentUpdated:** `account_id`, `principal_owner`, `profile_id`,
/// `agent_object_id`, `derived_address`, `label`, `identity_class`, `role_tags`, `capabilities`,
/// `delegatable_caps`, `register_scope`, `approval_required_caps`, `max_action_spend`, `platform_scope`,
/// `parent_object_id`, `depth`, `registered_by`, `expires_at`, `active`, `created_at`
///
/// **SubAgentDeactivated / SubAgentRevoked:** identifiers above + `agent_object_id`, `derived_address`
///
/// **Social events** (post module): all include `actor_address`, `sub_agent_id` (agent object id),
/// `action_identity_class` and reactions add `principal_owner`.

#[allow(duplicate_alias, lint(public_entry), unused_const)]
module social_contracts::memory {
    use std::option::{Self, Option};
    use std::string::{Self, String};
    use std::type_name::{Self, TypeName};
    use std::vector;

    use social_contracts::upgrade::{Self, UpgradeAdminCap};

    use myso::{
        object::{Self, UID, ID},
        tx_context::{Self, TxContext},
        transfer,
        balance::{Self, Balance},
        coin::{Self, Coin},
        table::{Self, Table},
        clock::{Self, Clock},
        dynamic_field as df,
        bcs,
        event,
        derived_object,
        hash,
        address,
        permissioned_group::{Self, PermissionedGroup, ExtensionPermissionsAdmin},
    };

    // ============================================================
    // Identity classes
    // ============================================================

    const CLASS_HUMAN: u8 = 0;
    const CLASS_DELEGATED_AI: u8 = 1;
    const CLASS_ORGANIZATION: u8 = 2;

    // ============================================================
    // Register relation (agent-initiated registration)
    // ============================================================

    const REGISTER_CHILD: u8 = 1;
    const REGISTER_PEER: u8 = 2;

    const REGISTER_SCOPE_CHILD: u8 = 1;
    const REGISTER_SCOPE_PEER: u8 = 2;
    const REGISTER_SCOPE_BOTH: u8 = 3;

    // ============================================================
    // Capability bitmap
    // ============================================================

    const CAP_MEMORY_READ: u64 = 1;
    const CAP_MEMORY_WRITE: u64 = 2;
    const CAP_MYDATA_READ: u64 = 4;
    const CAP_POST_PUBLISH: u64 = 16;
    const CAP_MESSAGE_READ: u64 = 32;
    const CAP_MESSAGE_SEND: u64 = 64;
    const CAP_TRADE_MONITOR: u64 = 128;
    const CAP_TRADE_EXECUTE: u64 = 256;
    const CAP_COMMENT: u64 = 512;
    const CAP_REACT: u64 = 1024;
    const CAP_AGENT_REVOKE: u64 = 2048;
    const CAP_AGENT_UPDATE: u64 = 4096;
    const CAP_AGENT_REGISTER: u64 = 8192;
    const CAP_AI_SPEND: u64 = 16384;
    /// Parent agents holding this capability may manage AI-credit budgets and
    /// spend allowances for descendants in their subtree (see `ai_credit`).
    const CAP_BUDGET_MANAGE: u64 = 32768;
    /// Follow, unfollow, block, and unblock on behalf of the principal profile.
    const CAP_SOCIAL_GRAPH: u64 = 65536;
    /// Create, accept, deliver, settle, refund and review tasks in `agent_task`.
    const CAP_TASK_TRADE: u64 = 131072;
    /// Serve on AI juries (`jury`): accept a drafted seat, commit and reveal a vote, claim the fee.
    const CAP_JURY: u64 = 262144;

    // ============================================================
    // Org permission bitmap (org memory share group + roles)
    //
    // Each bit maps 1:1 to an extension permission witness on the org's
    // `PermissionedGroup<MemorySharePackage>`. Roles are masks over this
    // fixed set; enforcement stays atomic per-witness. Ops bits are 1–64;
    // governance bits are 128+ (see ORG_GOVERNANCE_PERM_ALL).
    // ============================================================

    const ORG_PERM_MEMORY_READ: u64 = 1;
    const ORG_PERM_MEMORY_WRITE: u64 = 2;
    const ORG_PERM_AGENT_MANAGER: u64 = 4;
    const ORG_PERM_BUDGET_MANAGER: u64 = 8;
    const ORG_PERM_SPEND_APPROVER: u64 = 16;
    const ORG_PERM_DASHBOARD_VIEWER: u64 = 32;
    const ORG_PERM_AUDITOR: u64 = 64;
    /// Operational permission bits (memory, agents, budgets, dashboards, audit).
    const ORG_PERM_ALL: u64 = 127;
    const ORG_GOVERNANCE_PROPOSER: u64 = 128;
    const ORG_GOVERNANCE_VOTER: u64 = 256;
    /// Governance permission bits (proposer + voter).
    const ORG_GOVERNANCE_PERM_ALL: u64 = 384;

    // Built-in role masks (assignment bundles over the fixed witness set).
    const ROLE_MASK_OWNER: u64 = 127;
    // All permissions except spend approval.
    const ROLE_MASK_ADMIN: u64 = 111;
    const ROLE_MASK_AGENT_MANAGER: u64 = 36; // agent manager + dashboard viewer
    const ROLE_MASK_FINANCE_APPROVER: u64 = 24; // budget manager + spend approver
    const ROLE_MASK_MEMORY_ADMINISTRATOR: u64 = 3; // memory read + write
    const ROLE_MASK_AUDITOR: u64 = 96; // auditor + dashboard viewer

    // Role tag bits (policy hooks / indexer display)
    const ROLE_EDITOR: u64 = 1;
    const ROLE_MODERATOR: u64 = 2;
    const ROLE_ORG_ADMIN: u64 = 4;

    // ============================================================
    // Agentic organization categories (exactly 14)
    // ============================================================

    const ORG_TYPE_COMPANY: u8 = 0;
    const ORG_TYPE_STARTUP: u8 = 1;
    const ORG_TYPE_INVESTMENT_FUND: u8 = 2;
    const ORG_TYPE_NONPROFIT: u8 = 3;
    const ORG_TYPE_RESEARCH: u8 = 4;
    const ORG_TYPE_GOVERNMENT: u8 = 5;
    const ORG_TYPE_MEDIA: u8 = 6;
    const ORG_TYPE_STEWARDSHIP: u8 = 7;
    const ORG_TYPE_BRAND: u8 = 8;
    const ORG_TYPE_COMMUNITY: u8 = 9;
    const ORG_TYPE_SPORTS: u8 = 10;
    const ORG_TYPE_EDUCATION: u8 = 11;
    const ORG_TYPE_HEALTHCARE: u8 = 12;
    const ORG_TYPE_OTHER: u8 = 13;
    const ORG_TYPE_COUNT: u8 = 14;

    // ============================================================
    // Error codes
    // ============================================================

    const ESubAgentNotFound: u64 = 1;
    const EAccountAlreadyExists: u64 = 3;
    const ENotOwner: u64 = 4;
    const EInvalidPublicKeyLength: u64 = 5;
    const EAccountDeactivated: u64 = 6;
    const EWrongVersion: u64 = 7;
    const ENotUpgradeAuthority: u64 = 8;
    const EAlreadyMigrated: u64 = 9;
    const ELabelTooLong: u64 = 10;
    const EAccountAlreadyActive: u64 = 11;
    const ENewOwnerHasMemoryAccount: u64 = 12;
    const ERegistryAccountMismatch: u64 = 13;
    const ESubAgentDuplicateDerivedAddress: u64 = 14;
    const ESubAgentNotActive: u64 = 15;
    const ESubAgentExpired: u64 = 16;
    const ESubAgentWrongPlatformScope: u64 = 17;
    const ESubAgentMissingCap: u64 = 18;
    const ESubAgentApprovalRequired: u64 = 19;
    const ESubAgentNotGlobalScope: u64 = 20;
    const EInvalidIdentityClass: u64 = 21;
    const EInvalidRegisterRelation: u64 = 22;
    const EInvalidRegisterScope: u64 = 23;
    const EAgentDepthExceeded: u64 = 24;
    const ECapsNotSubset: u64 = 25;
    const EScopeWidening: u64 = 26;
    const ENotRegistrarAncestor: u64 = 27;
    const EInvalidRegistrar: u64 = 28;
    const ESubAgentInactiveAncestor: u64 = 29;
    const ESubAgentSpendExceeded: u64 = 30;
    const ESubAgentAccountMismatch: u64 = 31;
    const ESubAgentWrongSigner: u64 = 32;
    const EInvalidAncestorChain: u64 = 33;
    const ECapEscalation: u64 = 34;
    const EOrganizationLimitExceeded: u64 = 35;
    const EInvalidOrgType: u64 = 36;
    const EOrganizationNotFound: u64 = 37;
    const EOrganizationNotActive: u64 = 38;
    const EOrganizationAccountMismatch: u64 = 39;
    const EOrganizationHasRoot: u64 = 40;
    const EOrganizationMissingRoot: u64 = 41;
    const EOrganizationOrgMismatch: u64 = 42;
    const EOrgCategoryUpdateCooldown: u64 = 43;
    const ENameTooLong: u64 = 44;
    const EDescriptionTooLong: u64 = 45;
    const EOrgGroupMismatch: u64 = 46;
    const EInvalidOrgPermission: u64 = 47;
    const EOrgRoleNotFound: u64 = 49;
    const EOrgRoleAlreadyAssigned: u64 = 50;
    const EOrgRoleNotAssigned: u64 = 51;
    const EOrgRoleNameTooLong: u64 = 52;
    const EOrgRoleMaskEmpty: u64 = 53;
    const EOrgRoleBuiltinRedefine: u64 = 54;
    const ENotDescendantAgent: u64 = 55;
    const EOrgInvitationExists: u64 = 56;
    const EOrgInvitationNotFound: u64 = 57;
    const EOrgInvitationNotInvitee: u64 = 58;
    const EOrgInvitationExpired: u64 = 59;
    const EOrgInvitationEmpty: u64 = 60;
    const EInvalidStars: u64 = 61;
    const EInvalidReputationParams: u64 = 62;
    const EArithmeticOverflow: u64 = 63;
    const EDivideByZero: u64 = 64;
    const ENoAccess: u64 = 100;
    const EInvalidConfig: u64 = 101;
    const EAgentPolicyChanged: u64 = 102;
    const EInvalidAgentPolicyChange: u64 = 103;
    const EOrgTreasuryUnauthorized: u64 = 104;
    const EOrgTreasuryInvalidAmount: u64 = 105;
    const EOrgTreasuryInsufficientBalance: u64 = 106;
    const EOrgTreasuryRecipientNotAuthorized: u64 = 107;
    const EOwnerRotationPending: u64 = 108;
    const EOwnerRotationNotPending: u64 = 109;
    const EOwnerRotationInvalidManifest: u64 = 110;
    const EOwnerRotationReferenceNotUpdated: u64 = 111;
    const EOwnerRotationWrongWallet: u64 = 112;
    const EOwnerRotationNotFullyReverted: u64 = 113;
    const EOwnerRotationNotAccepted: u64 = 114;
    const EPublicKeyAddressMismatch: u64 = 115;

    /// Sub-agents sign with ML-DSA-65 so they keep authorizing once the network requires
    /// post-quantum signatures.
    const MLDSA65_PUBLIC_KEY_LENGTH: u64 = 1952;
    const MLDSA65_SIGNATURE_SCHEME_FLAG: u8 = 0x07;
    /// Default bootstrap values for MemoryConfig
    const MAX_ORGANIZATIONS_PER_USER: u8 = 8;
    const ORG_CATEGORY_UPDATE_COOLDOWN_MS: u64 = 604800000;
    const MAX_LABEL_LENGTH: u64 = 64;
    const MAX_ORG_NAME_LENGTH: u64 = 100;
    const MAX_ORG_DESCRIPTION_LENGTH: u64 = 1200;
    const MAX_AGENT_DEPTH: u8 = 8;

    const VERSION_DF_KEY: vector<u8> = b"memory_version";

    // Reputation constants
    const ROLE_SELLER: u8 = 1;
    const ROLE_BUYER: u8 = 2;
    const SUBJECT_AGENT_SELLER: u8 = 1;
    const SUBJECT_AGENT_BUYER: u8 = 2;
    const SUBJECT_HUMAN_BUYER: u8 = 3;
    const BPS_DENOMINATOR: u64 = 10000;
    const BPS_DENOMINATOR_U128: u128 = 10000;
    /// One star in the milli-star scale used by every aggregate.
    const STAR_TO_MILLI: u128 = 1000;
    const MIN_STAR_MILLI: u64 = 1000;
    const MAX_STAR_MILLI: u64 = 5000;
    const MAX_PRIOR_WEIGHT_BPS: u64 = 1000000;
    const MAX_VALUE_WEIGHT_BPS: u64 = 100000;
    const MAX_CRED_CAP_N: u64 = 10000;
    const MAX_U64_AS_U128: u128 = 18446744073709551615;
    const MAX_U128: u128 = 340282366920938463463374607431768211455;

    // ============================================================
    // Structs
    // ============================================================

    /// Admin capability for memory configuration
    public struct MemoryAdminCap has key, store {
        id: UID,
    }

    /// Global memory feature configuration
    public struct MemoryConfig has key {
        id: UID,
        max_organizations_per_user: u8,
        org_category_update_cooldown_ms: u64,
        max_agent_depth: u8,
        max_label_length: u64,
        max_org_name_length: u64,
        max_org_description_length: u64,
        version: u64,
    }

    public struct MemoryConfigUpdatedEvent has copy, drop {
        updated_by: address,
        max_organizations_per_user: u8,
        org_category_update_cooldown_ms: u64,
        max_agent_depth: u8,
        max_label_length: u64,
        max_org_name_length: u64,
        max_org_description_length: u64,
        timestamp: u64,
    }

    public struct MemoryRegistry has key {
        id: UID,
        accounts: Table<address, ID>,
    }

    /// Dynamic-field key for the account's pending two-wallet owner migration.
    public struct MemoryOwnerRotationKey() has copy, drop, store;

    /// Proposed complete set of registered objects that must change principal owner before
    /// the account and linked profile can move to the recipient wallet.
    public struct MemoryOwnerRotation has store {
        old_owner: address,
        new_owner: address,
        agent_manifest: Table<ID, bool>,
        organization_manifest: Table<ID, bool>,
        updated_agents: Table<ID, bool>,
        updated_organizations: Table<ID, bool>,
        proposed_at_ms: u64,
        /// Set by the recipient wallet once every manifest reference is updated; the old owner
        /// then completes the rotation by handing over the owned `Profile` by value.
        accepted: bool,
    }

    public struct SubAgentKey has copy, drop, store {
        derived_address: address,
    }

    public struct AgentMemoryVaultKey has copy, drop, store {}

    // ============================================================
    // Org memory sharing (PermissionedGroup consumer)
    // ============================================================

    /// Package witness for `PermissionedGroup<MemorySharePackage>` (org memory share groups).
    public struct MemorySharePackage() has drop;

    /// Derivation key for the per-organization memory share group (derived from the org UID).
    public struct OrgMemoryGroupTag() has copy, drop, store;

    /// Per-coin balances are stored as dynamic fields on the organization, so this treasury
    /// can be added to existing shared organizations without changing their object layout.
    public struct OrgTreasuryBalanceKey<phantom T> has copy, drop, store {}

    /// Explicit withdrawal allowlist managed by the organization owner or group admin.
    public struct OrgTreasuryAccessKey has copy, drop, store {
        recipient: address,
    }

    /// Permission to read org-visible shared memory (relayer recall scope + MYDATA key release).
    public struct OrgMemoryReader() has drop;

    /// Permission to write org-visible shared memory.
    public struct OrgMemoryWriter() has drop;

    /// Permission to manage the org's agent fleet (dashboard + future scheduler surfaces).
    public struct OrgAgentManager() has drop;

    /// Permission to manage AI-credit budgets for the org's agents (`ai_credit::set_agent_budget_as_manager`).
    public struct OrgBudgetManager() has drop;

    /// Permission to approve over-threshold AI-credit spends (`ai_credit::approve_agent_spend_as_approver`).
    public struct OrgSpendApprover() has drop;

    /// Permission to view org dashboards (recorded on-chain; server-side read gating is a later phase).
    public struct OrgDashboardViewer() has drop;

    /// Permission to read org audit logs (recorded on-chain; server-side read gating is a later phase).
    public struct OrgAuditor() has drop;

    /// Permission to create governance proposals for the organization.
    public struct OrgGovernanceProposer() has drop;

    /// Permission to vote on governance proposals for the organization.
    public struct OrgGovernanceVoter() has drop;

    public struct OrgTreasuryAccessChanged has copy, drop {
        organization_id: ID,
        recipient: address,
        has_access: bool,
        updated_by: address,
        timestamp: u64,
    }

    public struct OrgTreasuryFunded has copy, drop {
        organization_id: ID,
        amount: u64,
        funded_by: address,
        new_balance: u64,
        coin_type: TypeName,
        timestamp: u64,
    }

    public struct OrgTreasuryWithdrawn has copy, drop {
        organization_id: ID,
        recipient: address,
        amount: u64,
        withdrawn_by: address,
        remaining_balance: u64,
        coin_type: TypeName,
        timestamp: u64,
    }

    /// Dynamic-field key on the org UID for a pending invitation to `invitee`.
    public struct OrgInvitationKey has copy, drop, store {
        invitee: address,
    }

    /// Pending org membership invitation stored on the org UID.
    public struct OrgInvitation has store, copy, drop {
        invitee: address,
        role_name: Option<String>,
        permissions_mask: u64,
        invited_by: address,
        created_at_ms: u64,
        expires_at_ms: Option<u64>,
    }

    /// Dynamic-field key on the org UID for a custom role definition (`name -> mask`).
    public struct OrgCustomRoleKey has copy, drop, store {
        name: String,
    }

    /// Dynamic-field key on the org UID recording a role assignment's exact granted delta,
    /// so revocation removes precisely what the assignment added (immune to role redefinition
    /// and to overlap with direct grants or other roles).
    public struct OrgRoleAssignmentKey has copy, drop, store {
        member: address,
        role_name: String,
    }

    public struct SubAgentConstraints has store, copy, drop {
        approval_required_caps: u64,
        max_action_spend: Option<u64>,
    }

    /// Weighting and Bayesian prior parameters (owned by `agent_task::TaskConfig`).
    public struct ReputationParams has store, copy, drop {
        prior_mean_milli: u64,
        prior_weight_bps: u64,
        value_ref_mist: u64,
        min_value_weight_bps: u64,
        max_value_weight_bps: u64,
        cred_base_bps: u64,
        cred_step_bps: u64,
        cred_cap_n: u64,
        cred_max_bps: u64,
        overall_seller_weight_bps: u64,
        overall_buyer_weight_bps: u64,
    }

    /// Running reputation sums for one subject and role. Nothing is stored per review.
    public struct ReputationAggregate has store, copy, drop {
        review_count: u64,
        star_1: u64,
        star_2: u64,
        star_3: u64,
        star_4: u64,
        star_5: u64,
        /// Σ w (bps).
        weight_sum_bps: u128,
        /// Σ w * stars * 1000.
        weighted_star_sum: u128,
        /// Score at the last update (milli-stars, 1000..5000).
        bayesian_score_milli: u64,
        /// W / (W + C) at the last update (bps).
        confidence_bps: u64,
        updated_at_ms: u64,
        last_receipt_id: Option<ID>,
    }

    /// Principal-level credibility inputs: completed, paid transactions in either role.
    public struct CredibilityStats has store, copy, drop {
        settled_count: u64,
        volume_mist: u128,
    }

    /// Directional repeat-pair counter key, a dynamic field on the reviewee principal's account.
    public struct ReviewPairKey has store, copy, drop {
        rater_principal: address,
        rater_role: u8,
    }

    /// How a review was weighted; `agent_task` copies it into `TaskReviewSubmitted`.
    public struct ReviewOutcome has copy, drop {
        value_weight_bps: u64,
        base_weight_bps: u64,
        weight_bps: u64,
        prior_pair_reviews: u64,
    }

    public struct OrgRegistryEntry has store, copy, drop {
        active: bool,
    }

    /// Competitive agentic organization wrapper (one root-agent tree per org).
    public struct AgenticOrganization has key, store {
        id: UID,
        memory_account_id: ID,
        principal_owner: address,
        profile_id: address,
        name: Option<String>,
        description: Option<String>,
        org_type: u8,
        root_agent_id: Option<ID>,
        active: bool,
        created_at: u64,
        deactivated_at: Option<u64>,
        category_updated_at: Option<u64>,
    }

    /// Auth mirror for on-chain ancestor walks without PTB ancestor inputs.
    public struct AgentRegistryEntry has store, copy, drop {
        agent_object_id: ID,
        organization_id: ID,
        parent_object_id: Option<ID>,
        depth: u8,
        active: bool,
        expires_at: Option<u64>,
        identity_class: u8,
        capabilities: u64,
        delegatable_caps: u64,
        register_scope: u8,
        constraints: SubAgentConstraints,
        platform_scope: Option<address>,
    }

    /// Shared derived sub-agent object (one per agent).
    public struct SubAgent has key, store {
        id: UID,
        memory_account_id: ID,
        organization_id: ID,
        principal_owner: address,
        profile_id: address,
        derived_address: address,
        public_key: vector<u8>,
        label: String,
        identity_class: u8,
        role_tags: u64,
        capabilities: u64,
        delegatable_caps: u64,
        register_scope: u8,
        constraints: SubAgentConstraints,
        platform_scope: Option<address>,
        parent_object_id: Option<ID>,
        depth: u8,
        registered_by: address,
        created_at: u64,
        expires_at: Option<u64>,
        active: bool,
        /// Reviews received as a task seller.
        as_seller: ReputationAggregate,
        /// Reviews received as a task buyer.
        as_buyer: ReputationAggregate,
    }

    /// Lazy per-agent memory blob anchor (derived from [`SubAgent`]).
    public struct AgentMemoryVault has key {
        id: UID,
        agent_object_id: ID,
        memory_account_id: ID,
        created_at: u64,
    }

    public struct ActingContext has copy, drop {
        principal_owner: address,
        principal_profile_id: address,
        actor_address: address,
        sub_agent_id: Option<ID>,
        organization_id: Option<ID>,
        identity_class: u8,
        parent_object_id: Option<ID>,
        depth: u8,
    }

    /// Human root plus on-chain agent auth index (shared [`SubAgent`] objects remain canonical).
    public struct MemoryAccount has key, store {
        id: UID,
        owner: address,
        profile_id: address,
        created_at: u64,
        active: bool,
        agents: Table<address, AgentRegistryEntry>,
        agent_ids: Table<ID, address>,
        organizations: Table<ID, OrgRegistryEntry>,
        org_count: u8,
        credibility: CredibilityStats,
        /// Reputation as a buyer when this principal buys directly (no agent).
        human_as_buyer: ReputationAggregate,
    }

    // ============================================================
    // Events
    // ============================================================

    public struct MemoryAccountCreated has copy, drop {
        account_id: ID,
        owner: address,
        profile_id: address,
    }

    /// One per aggregate update (a review). Flat: histogram counters are separate fields.
    public struct ReputationUpdated has copy, drop {
        /// 1 agent as seller, 2 agent as buyer, 3 principal buying directly.
        subject_kind: u8,
        /// Agent object id, or the memory account id for subject kind 3.
        subject_id: ID,
        principal_owner: address,
        organization_id: Option<ID>,
        /// 1 seller, 2 buyer.
        role: u8,
        review_count: u64,
        star_1: u64,
        star_2: u64,
        star_3: u64,
        star_4: u64,
        star_5: u64,
        weight_sum_bps: u128,
        weighted_star_sum: u128,
        bayesian_score_milli: u64,
        confidence_bps: u64,
        receipt_id: ID,
        updated_at_ms: u64,
    }

    /// One per principal per settled receipt.
    public struct CredibilityUpdated has copy, drop {
        account_id: ID,
        principal_owner: address,
        settled_count: u64,
        volume_mist: u128,
        credibility_bps: u64,
        updated_at_ms: u64,
    }

    public struct SubAgentRegistered has copy, drop {
        account_id: ID,
        principal_owner: address,
        profile_id: address,
        organization_id: ID,
        agent_object_id: ID,
        derived_address: address,
        label: String,
        identity_class: u8,
        role_tags: u64,
        capabilities: u64,
        delegatable_caps: u64,
        register_scope: u8,
        approval_required_caps: u64,
        max_action_spend: Option<u64>,
        platform_scope: Option<address>,
        parent_object_id: Option<ID>,
        depth: u8,
        registered_by: address,
        expires_at: Option<u64>,
        active: bool,
        created_at: u64,
    }

    public struct SubAgentUpdated has copy, drop {
        account_id: ID,
        principal_owner: address,
        profile_id: address,
        organization_id: ID,
        agent_object_id: ID,
        derived_address: address,
        label: String,
        identity_class: u8,
        role_tags: u64,
        capabilities: u64,
        delegatable_caps: u64,
        register_scope: u8,
        approval_required_caps: u64,
        max_action_spend: Option<u64>,
        platform_scope: Option<address>,
        parent_object_id: Option<ID>,
        depth: u8,
        registered_by: address,
        expires_at: Option<u64>,
        active: bool,
        created_at: u64,
    }

    /// Exact owner policy delta. Existing SubAgentUpdated is also emitted for indexers.
    public struct SubAgentOwnerPolicyChanged has copy, drop {
        account_id: ID,
        principal_owner: address,
        agent_object_id: ID,
        derived_address: address,
        /// 1 = execution capability grant; 2 = execution capability revoke; 3 = limit raise.
        change_kind: u8,
        capability_mask: u64,
        previous_capabilities: u64,
        next_capabilities: u64,
        delegatable_caps: u64,
        previous_max_action_spend: Option<u64>,
        next_max_action_spend: Option<u64>,
        platform_scope: Option<address>,
        timestamp_ms: u64,
    }

    public struct SubAgentDeactivated has copy, drop {
        account_id: ID,
        principal_owner: address,
        profile_id: address,
        agent_object_id: ID,
        derived_address: address,
    }

    public struct SubAgentRevoked has copy, drop {
        account_id: ID,
        principal_owner: address,
        profile_id: address,
        agent_object_id: ID,
        derived_address: address,
    }

    public struct MemoryAccountDeactivated has copy, drop {
        account_id: ID,
        owner: address,
    }

    public struct MemoryAccountReactivated has copy, drop {
        account_id: ID,
        owner: address,
    }

    public struct MemoryAccountOwnerRotationProposed has copy, drop {
        account_id: ID,
        old_owner: address,
        new_owner: address,
        agent_count: u64,
        organization_count: u64,
        proposed_at_ms: u64,
    }

    public struct MemoryAccountOwnerRotationAccepted has copy, drop {
        account_id: ID,
        old_owner: address,
        new_owner: address,
        accepted_at_ms: u64,
    }

    public struct MemoryAccountOwnerRotated has copy, drop {
        account_id: ID,
        old_owner: address,
        new_owner: address,
        profile_id: address,
        timestamp_ms: u64,
    }

    public struct MemoryAccountOwnerRotationReferenceUpdated has copy, drop {
        account_id: ID,
        reference_id: ID,
        reference_kind: u8,
        old_owner: address,
        new_owner: address,
        updated_by: address,
        timestamp_ms: u64,
    }

    public struct MemoryAccountMigrated has copy, drop {
        account_id: ID,
        from: u64,
        to: u64,
    }

    public struct MemoryRegistryMigrated has copy, drop {
        registry_id: ID,
        from: u64,
        to: u64,
    }

    public struct AgentMemoryVaultCreated has copy, drop {
        vault_id: ID,
        agent_object_id: ID,
        memory_account_id: ID,
    }

    public struct AgenticOrganizationCreated has copy, drop {
        organization_id: ID,
        account_id: ID,
        principal_owner: address,
        profile_id: address,
        name: Option<String>,
        description: Option<String>,
        org_type: u8,
        created_at: u64,
    }

    public struct AgenticOrganizationUpdated has copy, drop {
        organization_id: ID,
        name: Option<String>,
        description: Option<String>,
    }

    public struct AgenticOrganizationCategoryUpdated has copy, drop {
        organization_id: ID,
        org_type: u8,
        previous_org_type: u8,
        updated_at: u64,
    }

    public struct AgenticOrganizationDeactivated has copy, drop {
        organization_id: ID,
        deactivated_at: u64,
    }

    // ==== Org memory sharing + role events (indexed by the social indexer;
    // raw framework PermissionedGroup events are NOT indexed, so every wrapper
    // emits a domain event) ====

    public struct OrgMemoryGroupCreated has copy, drop {
        group_id: ID,
        organization_id: ID,
        account_id: ID,
        principal_owner: address,
        created_at: u64,
    }

    public struct OrgMemoryPermissionGranted has copy, drop {
        organization_id: ID,
        account_id: ID,
        group_id: ID,
        member: address,
        permissions_mask: u64,
        granted_by: address,
        timestamp_ms: u64,
    }

    public struct OrgMemoryPermissionRevoked has copy, drop {
        organization_id: ID,
        account_id: ID,
        group_id: ID,
        member: address,
        permissions_mask: u64,
        revoked_by: address,
        timestamp_ms: u64,
    }

    public struct OrgRoleDefined has copy, drop {
        organization_id: ID,
        account_id: ID,
        role_name: String,
        mask: u64,
        previous_mask: Option<u64>,
        defined_by: address,
        timestamp_ms: u64,
    }

    public struct OrgRoleAssigned has copy, drop {
        organization_id: ID,
        account_id: ID,
        group_id: ID,
        member: address,
        role_name: String,
        /// Full mask of the role at assignment time.
        mask: u64,
        /// Delta actually granted (excludes permissions the member already held).
        granted_mask: u64,
        assigned_by: address,
        timestamp_ms: u64,
    }

    public struct OrgRoleRevoked has copy, drop {
        organization_id: ID,
        account_id: ID,
        group_id: ID,
        member: address,
        role_name: String,
        /// Delta actually revoked (the assignment's recorded granted_mask).
        revoked_mask: u64,
        revoked_by: address,
        timestamp_ms: u64,
    }

    public struct OrgInvitationCreated has copy, drop {
        organization_id: ID,
        account_id: ID,
        invitee: address,
        role_name: Option<String>,
        permissions_mask: u64,
        invited_by: address,
        timestamp_ms: u64,
        expires_at_ms: Option<u64>,
    }

    public struct OrgInvitationAccepted has copy, drop {
        organization_id: ID,
        account_id: ID,
        group_id: ID,
        invitee: address,
        role_name: Option<String>,
        permissions_mask: u64,
        granted_mask: u64,
        accepted_by: address,
        timestamp_ms: u64,
    }

    public struct OrgInvitationDeclined has copy, drop {
        organization_id: ID,
        account_id: ID,
        invitee: address,
        declined_by: address,
        timestamp_ms: u64,
    }

    // ============================================================
    // Public accessors
    // ============================================================

    public fun class_human(): u8 { CLASS_HUMAN }
    public fun class_delegated_ai(): u8 { CLASS_DELEGATED_AI }
    public fun class_organization(): u8 { CLASS_ORGANIZATION }

    public fun org_type_company(): u8 { ORG_TYPE_COMPANY }
    public fun org_type_startup(): u8 { ORG_TYPE_STARTUP }
    public fun org_type_investment_fund(): u8 { ORG_TYPE_INVESTMENT_FUND }
    public fun org_type_nonprofit(): u8 { ORG_TYPE_NONPROFIT }
    public fun org_type_research(): u8 { ORG_TYPE_RESEARCH }
    public fun org_type_government(): u8 { ORG_TYPE_GOVERNMENT }
    public fun org_type_media(): u8 { ORG_TYPE_MEDIA }
    public fun org_type_stewardship(): u8 { ORG_TYPE_STEWARDSHIP }
    public fun org_type_brand(): u8 { ORG_TYPE_BRAND }
    public fun org_type_community(): u8 { ORG_TYPE_COMMUNITY }
    public fun org_type_sports(): u8 { ORG_TYPE_SPORTS }
    public fun org_type_education(): u8 { ORG_TYPE_EDUCATION }
    public fun org_type_healthcare(): u8 { ORG_TYPE_HEALTHCARE }
    public fun org_type_other(): u8 { ORG_TYPE_OTHER }
    public fun org_type_count(): u8 { ORG_TYPE_COUNT }
    public fun max_organizations_per_user(config: &MemoryConfig): u8 { config.max_organizations_per_user }

    public fun cap_memory_read(): u64 { CAP_MEMORY_READ }
    public fun cap_memory_write(): u64 { CAP_MEMORY_WRITE }
    public fun cap_mydata_read(): u64 { CAP_MYDATA_READ }
    public fun cap_post_publish(): u64 { CAP_POST_PUBLISH }
    public fun cap_comment(): u64 { CAP_COMMENT }
    public fun cap_react(): u64 { CAP_REACT }
    public fun cap_message_read(): u64 { CAP_MESSAGE_READ }
    public fun cap_message_send(): u64 { CAP_MESSAGE_SEND }
    public fun cap_trade_monitor(): u64 { CAP_TRADE_MONITOR }
    public fun cap_trade_execute(): u64 { CAP_TRADE_EXECUTE }
    public fun cap_agent_register(): u64 { CAP_AGENT_REGISTER }
    public fun cap_agent_revoke(): u64 { CAP_AGENT_REVOKE }
    public fun cap_agent_update(): u64 { CAP_AGENT_UPDATE }
    public fun cap_ai_spend(): u64 { CAP_AI_SPEND }
    public fun cap_budget_manage(): u64 { CAP_BUDGET_MANAGE }
    public fun cap_social_graph(): u64 { CAP_SOCIAL_GRAPH }
    public fun cap_task_trade(): u64 { CAP_TASK_TRADE }
    public fun cap_jury(): u64 { CAP_JURY }

    public fun org_perm_memory_read(): u64 { ORG_PERM_MEMORY_READ }
    public fun org_perm_memory_write(): u64 { ORG_PERM_MEMORY_WRITE }
    public fun org_perm_agent_manager(): u64 { ORG_PERM_AGENT_MANAGER }
    public fun org_perm_budget_manager(): u64 { ORG_PERM_BUDGET_MANAGER }
    public fun org_perm_spend_approver(): u64 { ORG_PERM_SPEND_APPROVER }
    public fun org_perm_dashboard_viewer(): u64 { ORG_PERM_DASHBOARD_VIEWER }
    public fun org_perm_auditor(): u64 { ORG_PERM_AUDITOR }
    public fun org_perm_all(): u64 { ORG_PERM_ALL }
    public fun org_perm_governance_proposer(): u64 { ORG_GOVERNANCE_PROPOSER }
    public fun org_perm_governance_voter(): u64 { ORG_GOVERNANCE_VOTER }
    public fun org_governance_perm_all(): u64 { ORG_GOVERNANCE_PERM_ALL }

    public fun role_mask_owner(): u64 { ROLE_MASK_OWNER }
    public fun role_mask_admin(): u64 { ROLE_MASK_ADMIN }
    public fun role_mask_agent_manager(): u64 { ROLE_MASK_AGENT_MANAGER }
    public fun role_mask_finance_approver(): u64 { ROLE_MASK_FINANCE_APPROVER }
    public fun role_mask_memory_administrator(): u64 { ROLE_MASK_MEMORY_ADMINISTRATOR }
    public fun role_mask_auditor(): u64 { ROLE_MASK_AUDITOR }

    public fun register_child(): u8 { REGISTER_CHILD }
    public fun register_peer(): u8 { REGISTER_PEER }

    /// The MySo address of an ML-DSA-65 public key: `blake2b256(0x07 || public_key)`.
    public fun mldsa65_address(public_key: &vector<u8>): address {
        assert!(vector::length(public_key) == MLDSA65_PUBLIC_KEY_LENGTH, EInvalidPublicKeyLength);
        let mut preimage = vector[MLDSA65_SIGNATURE_SCHEME_FLAG];
        vector::append(&mut preimage, *public_key);
        address::from_bytes(hash::blake2b256(&preimage))
    }

    public fun derive_sub_agent_address(account: &MemoryAccount, derived_address: address): address {
        derived_object::derive_address(object::id(account), SubAgentKey { derived_address })
    }

    public fun agent_object_id(agent: &SubAgent): ID {
        object::id(agent)
    }

    public fun organization_id(org: &AgenticOrganization): ID {
        object::id(org)
    }

    public fun organization_memory_account_id(org: &AgenticOrganization): ID {
        org.memory_account_id
    }

    public fun organization_active(org: &AgenticOrganization): bool {
        org.active
    }

    public fun sub_agent_organization_id(agent: &SubAgent): ID {
        agent.organization_id
    }

    public fun organization_org_type(org: &AgenticOrganization): u8 {
        org.org_type
    }

    public fun organization_root_agent_id(org: &AgenticOrganization): Option<ID> {
        org.root_agent_id
    }

    public fun organization_name(org: &AgenticOrganization): &Option<String> {
        &org.name
    }

    public fun organization_description(org: &AgenticOrganization): &Option<String> {
        &org.description
    }

    // ============================================================
    // Bootstrap
    // ============================================================

    public(package) fun bootstrap_init(clock: &Clock, ctx: &mut TxContext) {
        let admin = tx_context::sender(ctx);
        let config = MemoryConfig {
            id: object::new(ctx),
            max_organizations_per_user: MAX_ORGANIZATIONS_PER_USER,
            org_category_update_cooldown_ms: ORG_CATEGORY_UPDATE_COOLDOWN_MS,
            max_agent_depth: MAX_AGENT_DEPTH,
            max_label_length: MAX_LABEL_LENGTH,
            max_org_name_length: MAX_ORG_NAME_LENGTH,
            max_org_description_length: MAX_ORG_DESCRIPTION_LENGTH,
            version: upgrade::current_version(),
        };
        event::emit(MemoryConfigUpdatedEvent {
            updated_by: admin,
            max_organizations_per_user: MAX_ORGANIZATIONS_PER_USER,
            org_category_update_cooldown_ms: ORG_CATEGORY_UPDATE_COOLDOWN_MS,
            max_agent_depth: MAX_AGENT_DEPTH,
            max_label_length: MAX_LABEL_LENGTH,
            max_org_name_length: MAX_ORG_NAME_LENGTH,
            max_org_description_length: MAX_ORG_DESCRIPTION_LENGTH,
            timestamp: clock::timestamp_ms(clock),
        });
        transfer::share_object(config);

        let mut registry = MemoryRegistry {
            id: object::new(ctx),
            accounts: table::new(ctx),
        };
        set_version(&mut registry.id, upgrade::current_version());
        transfer::share_object(registry);
    }

    /// Create a [`MemoryAdminCap`] for bootstrap (package visibility only).
    public(package) fun create_memory_admin_cap(ctx: &mut TxContext): MemoryAdminCap {
        MemoryAdminCap { id: object::new(ctx) }
    }

    /// Update global memory configuration (admin only).
    public entry fun update_memory_config(
        _: &MemoryAdminCap,
        config: &mut MemoryConfig,
        max_organizations_per_user: u8,
        org_category_update_cooldown_ms: u64,
        max_agent_depth: u8,
        max_label_length: u64,
        max_org_name_length: u64,
        max_org_description_length: u64,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        assert!(config.version == upgrade::current_version(), EWrongVersion);
        assert!(max_organizations_per_user > 0, EInvalidConfig);
        assert!(max_agent_depth > 0, EInvalidConfig);
        assert!(max_label_length > 0, EInvalidConfig);
        assert!(max_org_name_length > 0, EInvalidConfig);
        assert!(max_org_description_length > 0, EInvalidConfig);

        config.max_organizations_per_user = max_organizations_per_user;
        config.org_category_update_cooldown_ms = org_category_update_cooldown_ms;
        config.max_agent_depth = max_agent_depth;
        config.max_label_length = max_label_length;
        config.max_org_name_length = max_org_name_length;
        config.max_org_description_length = max_org_description_length;

        event::emit(MemoryConfigUpdatedEvent {
            updated_by: tx_context::sender(ctx),
            max_organizations_per_user,
            org_category_update_cooldown_ms,
            max_agent_depth,
            max_label_length,
            max_org_name_length,
            max_org_description_length,
            timestamp: clock::timestamp_ms(clock),
        });
    }

    public(package) fun create_account_for_profile(
        registry: &mut MemoryRegistry,
        profile_id: address,
        clock: &Clock,
        ctx: &mut TxContext,
    ): ID {
        assert_object_version(&registry.id);

        let sender = tx_context::sender(ctx);
        assert!(!table::contains(&registry.accounts, sender), EAccountAlreadyExists);

        let mut account = MemoryAccount {
            id: object::new(ctx),
            owner: sender,
            profile_id,
            created_at: clock::timestamp_ms(clock),
            active: true,
            agents: table::new(ctx),
            agent_ids: table::new(ctx),
            organizations: table::new(ctx),
            org_count: 0,
            credibility: empty_credibility(),
            human_as_buyer: empty_aggregate(),
        };
        set_version(&mut account.id, upgrade::current_version());

        let account_id = object::id(&account);
        table::add(&mut registry.accounts, sender, account_id);

        event::emit(MemoryAccountCreated {
            account_id,
            owner: sender,
            profile_id,
        });

        transfer::share_object(account);
        account_id
    }

    /// The current wallet proposes a complete account-owner migration. The new wallet must
    /// separately sign each reference update and the final profile/account acceptance.
    public entry fun propose_owner_rotation(
        registry: &MemoryRegistry,
        account: &mut MemoryAccount,
        new_owner: address,
        agent_ids: vector<ID>,
        organization_ids: vector<ID>,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        assert_object_version(&account.id);
        let old_owner = tx_context::sender(ctx);
        assert!(account.owner == old_owner, ENotOwner);
        assert!(account.active, EAccountDeactivated);
        assert!(old_owner != new_owner && new_owner != @0x0, EOwnerRotationInvalidManifest);
        assert!(table::contains(&registry.accounts, old_owner), ERegistryAccountMismatch);
        assert!(*table::borrow(&registry.accounts, old_owner) == object::id(account), ERegistryAccountMismatch);
        assert!(!table::contains(&registry.accounts, new_owner), ENewOwnerHasMemoryAccount);
        assert!(
            !df::exists_<MemoryOwnerRotationKey>(&account.id, MemoryOwnerRotationKey()),
            EOwnerRotationPending,
        );
        assert!(
            vector::length(&agent_ids) == table::length(&account.agent_ids)
                && vector::length(&organization_ids) == table::length(&account.organizations),
            EOwnerRotationInvalidManifest,
        );

        let mut agent_manifest = table::new(ctx);
        let mut i = 0;
        while (i < vector::length(&agent_ids)) {
            let agent_id = *vector::borrow(&agent_ids, i);
            assert!(table::contains(&account.agent_ids, agent_id), EOwnerRotationInvalidManifest);
            assert!(!table::contains(&agent_manifest, agent_id), EOwnerRotationInvalidManifest);
            table::add(&mut agent_manifest, agent_id, true);
            i = i + 1;
        };

        let mut organization_manifest = table::new(ctx);
        let mut i = 0;
        while (i < vector::length(&organization_ids)) {
            let organization_id = *vector::borrow(&organization_ids, i);
            assert!(table::contains(&account.organizations, organization_id), EOwnerRotationInvalidManifest);
            assert!(!table::contains(&organization_manifest, organization_id), EOwnerRotationInvalidManifest);
            table::add(&mut organization_manifest, organization_id, true);
            i = i + 1;
        };

        let agent_count = table::length(&agent_manifest);
        let organization_count = table::length(&organization_manifest);
        let proposed_at_ms = clock::timestamp_ms(clock);
        df::add(
            &mut account.id,
            MemoryOwnerRotationKey(),
            MemoryOwnerRotation {
                old_owner,
                new_owner,
                agent_manifest,
                organization_manifest,
                updated_agents: table::new(ctx),
                updated_organizations: table::new(ctx),
                proposed_at_ms,
                accepted: false,
            },
        );
        event::emit(MemoryAccountOwnerRotationProposed {
            account_id: object::id(account), old_owner, new_owner,
            agent_count, organization_count, proposed_at_ms,
        });
    }

    /// The recipient wallet updates one registered agent reference. The app batches all calls
    /// and final acceptance in one PTB; if it must split for gas, pending state remains explicit
    /// and can be completed or rolled back before cancellation.
    public entry fun accept_agent_owner_rotation_reference(
        account: &mut MemoryAccount,
        agent: &mut SubAgent,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_object_version(&account.id);
        assert_object_version(&agent.id);
        let sender = tx_context::sender(ctx);
        let key = MemoryOwnerRotationKey();
        assert!(df::exists_<MemoryOwnerRotationKey>(&account.id, key), EOwnerRotationNotPending);
        let account_id = object::id(account);
        let rotation = df::borrow_mut<MemoryOwnerRotationKey, MemoryOwnerRotation>(&mut account.id, key);
        assert!(sender == rotation.new_owner, EOwnerRotationWrongWallet);
        let agent_id = object::id(agent);
        assert!(
            agent.memory_account_id == account_id
                && agent.principal_owner == rotation.old_owner
                && table::contains(&account.agent_ids, agent_id)
                && table::contains(&rotation.agent_manifest, agent_id)
                && !table::contains(&rotation.updated_agents, agent_id),
            EOwnerRotationInvalidManifest,
        );
        agent.principal_owner = rotation.new_owner;
        table::add(&mut rotation.updated_agents, agent_id, true);
        let old_owner = rotation.old_owner;
        let new_owner = rotation.new_owner;
        event::emit(MemoryAccountOwnerRotationReferenceUpdated {
            account_id, reference_id: agent_id, reference_kind: 1,
            old_owner, new_owner,
            updated_by: sender, timestamp_ms: clock::timestamp_ms(clock),
        });
    }

    /// The recipient wallet updates one registered organization reference.
    public entry fun accept_organization_owner_rotation_reference(
        account: &mut MemoryAccount,
        organization: &mut AgenticOrganization,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_object_version(&account.id);
        assert_object_version(&organization.id);
        let sender = tx_context::sender(ctx);
        let key = MemoryOwnerRotationKey();
        assert!(df::exists_<MemoryOwnerRotationKey>(&account.id, key), EOwnerRotationNotPending);
        let account_id = object::id(account);
        let rotation = df::borrow_mut<MemoryOwnerRotationKey, MemoryOwnerRotation>(&mut account.id, key);
        assert!(sender == rotation.new_owner, EOwnerRotationWrongWallet);
        let organization_id = object::id(organization);
        assert!(
            organization.memory_account_id == account_id
                && organization.principal_owner == rotation.old_owner
                && table::contains(&account.organizations, organization_id)
                && table::contains(&rotation.organization_manifest, organization_id)
                && !table::contains(&rotation.updated_organizations, organization_id),
            EOwnerRotationInvalidManifest,
        );
        organization.principal_owner = rotation.new_owner;
        table::add(&mut rotation.updated_organizations, organization_id, true);
        let old_owner = rotation.old_owner;
        let new_owner = rotation.new_owner;
        event::emit(MemoryAccountOwnerRotationReferenceUpdated {
            account_id, reference_id: organization_id, reference_kind: 2,
            old_owner, new_owner,
            updated_by: sender, timestamp_ms: clock::timestamp_ms(clock),
        });
    }

    /// Rolls an already updated agent back so the old wallet can safely cancel a migration.
    public entry fun rollback_agent_owner_rotation_reference(
        account: &mut MemoryAccount,
        agent: &mut SubAgent,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_object_version(&account.id);
        let sender = tx_context::sender(ctx);
        let key = MemoryOwnerRotationKey();
        assert!(df::exists_<MemoryOwnerRotationKey>(&account.id, key), EOwnerRotationNotPending);
        let account_id = object::id(account);
        let rotation = df::borrow_mut<MemoryOwnerRotationKey, MemoryOwnerRotation>(&mut account.id, key);
        assert!(sender == rotation.old_owner || sender == rotation.new_owner, EOwnerRotationWrongWallet);
        let agent_id = object::id(agent);
        assert!(
            agent.memory_account_id == account_id
                && agent.principal_owner == rotation.new_owner
                && table::contains(&rotation.updated_agents, agent_id),
            EOwnerRotationInvalidManifest,
        );
        agent.principal_owner = rotation.old_owner;
        let _updated = table::remove(&mut rotation.updated_agents, agent_id);
        rotation.accepted = false;
        let old_owner = rotation.old_owner;
        let new_owner = rotation.new_owner;
        event::emit(MemoryAccountOwnerRotationReferenceUpdated {
            account_id, reference_id: agent_id, reference_kind: 1,
            old_owner: new_owner, new_owner: old_owner,
            updated_by: sender, timestamp_ms: clock::timestamp_ms(clock),
        });
    }

    /// Rolls an already updated organization back so the old wallet can safely cancel.
    public entry fun rollback_organization_owner_rotation_reference(
        account: &mut MemoryAccount,
        organization: &mut AgenticOrganization,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_object_version(&account.id);
        let sender = tx_context::sender(ctx);
        let key = MemoryOwnerRotationKey();
        assert!(df::exists_<MemoryOwnerRotationKey>(&account.id, key), EOwnerRotationNotPending);
        let account_id = object::id(account);
        let rotation = df::borrow_mut<MemoryOwnerRotationKey, MemoryOwnerRotation>(&mut account.id, key);
        assert!(sender == rotation.old_owner || sender == rotation.new_owner, EOwnerRotationWrongWallet);
        let organization_id = object::id(organization);
        assert!(
            organization.memory_account_id == account_id
                && organization.principal_owner == rotation.new_owner
                && table::contains(&rotation.updated_organizations, organization_id),
            EOwnerRotationInvalidManifest,
        );
        organization.principal_owner = rotation.old_owner;
        let _updated = table::remove(&mut rotation.updated_organizations, organization_id);
        rotation.accepted = false;
        let old_owner = rotation.old_owner;
        let new_owner = rotation.new_owner;
        event::emit(MemoryAccountOwnerRotationReferenceUpdated {
            account_id, reference_id: organization_id, reference_kind: 2,
            old_owner: new_owner, new_owner: old_owner,
            updated_by: sender, timestamp_ms: clock::timestamp_ms(clock),
        });
    }

    /// The recipient wallet confirms the migration after updating every manifest reference.
    /// The old owner must then call `profile::complete_owner_rotation`, which hands over the
    /// owned `Profile` object in the same transaction that moves this account.
    public entry fun accept_owner_rotation(
        account: &mut MemoryAccount,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_object_version(&account.id);
        let sender = tx_context::sender(ctx);
        let key = MemoryOwnerRotationKey();
        assert!(df::exists_<MemoryOwnerRotationKey>(&account.id, key), EOwnerRotationNotPending);
        let account_id = object::id(account);
        let rotation = df::borrow_mut<MemoryOwnerRotationKey, MemoryOwnerRotation>(&mut account.id, key);
        assert!(sender == rotation.new_owner, EOwnerRotationWrongWallet);
        assert!(
            table::length(&rotation.updated_agents) == table::length(&rotation.agent_manifest)
                && table::length(&rotation.updated_organizations) == table::length(&rotation.organization_manifest),
            EOwnerRotationReferenceNotUpdated,
        );
        rotation.accepted = true;
        event::emit(MemoryAccountOwnerRotationAccepted {
            account_id,
            old_owner: rotation.old_owner,
            new_owner: rotation.new_owner,
            accepted_at_ms: clock::timestamp_ms(clock),
        });
    }

    /// Called by `profile::complete_owner_rotation` (signed by the old owner) once the recipient
    /// accepted. Registry/account ownership changes only after every manifest reference was updated.
    public(package) fun complete_owner_rotation(
        registry: &mut MemoryRegistry,
        account: &mut MemoryAccount,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_object_version(&account.id);
        let sender = tx_context::sender(ctx);
        let key = MemoryOwnerRotationKey();
        assert!(df::exists_<MemoryOwnerRotationKey>(&account.id, key), EOwnerRotationNotPending);
        let rotation = df::borrow<MemoryOwnerRotationKey, MemoryOwnerRotation>(&account.id, key);
        assert!(sender == rotation.old_owner, EOwnerRotationWrongWallet);
        assert!(rotation.accepted, EOwnerRotationNotAccepted);
        assert!(
            table::length(&rotation.updated_agents) == table::length(&rotation.agent_manifest)
                && table::length(&rotation.updated_organizations) == table::length(&rotation.organization_manifest),
            EOwnerRotationReferenceNotUpdated,
        );
        let old_owner = rotation.old_owner;
        let new_owner = rotation.new_owner;
        let profile_id = account.profile_id;
        assert!(account.owner == old_owner, ERegistryAccountMismatch);
        assert!(table::contains(&registry.accounts, old_owner), ERegistryAccountMismatch);
        assert!(*table::borrow(&registry.accounts, old_owner) == object::id(account), ERegistryAccountMismatch);
        assert!(!table::contains(&registry.accounts, new_owner), ENewOwnerHasMemoryAccount);

        let _old_id = table::remove(&mut registry.accounts, old_owner);
        table::add(&mut registry.accounts, new_owner, object::id(account));
        account.owner = new_owner;
        let rotation = df::remove<MemoryOwnerRotationKey, MemoryOwnerRotation>(&mut account.id, key);
        let MemoryOwnerRotation {
            old_owner: _, new_owner: _, agent_manifest, organization_manifest,
            updated_agents, updated_organizations, proposed_at_ms: _, accepted: _,
        } = rotation;
        table::drop(agent_manifest);
        table::drop(organization_manifest);
        table::drop(updated_agents);
        table::drop(updated_organizations);
        event::emit(MemoryAccountOwnerRotated {
            account_id: object::id(account), old_owner, new_owner, profile_id,
            timestamp_ms: clock::timestamp_ms(clock),
        });
    }

    /// Removes an unaccepted proposal only after all previously changed references were rolled
    /// back. This keeps partial migrations recoverable without allowing a split-brain account.
    public entry fun cancel_owner_rotation(
        account: &mut MemoryAccount,
        ctx: &TxContext,
    ) {
        assert_object_version(&account.id);
        let sender = tx_context::sender(ctx);
        let key = MemoryOwnerRotationKey();
        assert!(df::exists_<MemoryOwnerRotationKey>(&account.id, key), EOwnerRotationNotPending);
        let rotation = df::borrow<MemoryOwnerRotationKey, MemoryOwnerRotation>(&account.id, key);
        assert!(sender == rotation.old_owner, ENotOwner);
        assert!(
            table::is_empty(&rotation.updated_agents) && table::is_empty(&rotation.updated_organizations),
            EOwnerRotationNotFullyReverted,
        );
        let rotation = df::remove<MemoryOwnerRotationKey, MemoryOwnerRotation>(&mut account.id, key);
        let MemoryOwnerRotation {
            old_owner: _, new_owner: _, agent_manifest, organization_manifest,
            updated_agents, updated_organizations, proposed_at_ms: _, accepted: _,
        } = rotation;
        table::drop(agent_manifest);
        table::drop(organization_manifest);
        table::drop(updated_agents);
        table::drop(updated_organizations);
    }

    // ============================================================
    // Agentic organization lifecycle
    // ============================================================

    /// Human owner creates a competitive agentic organization (max 8 per account).
    public entry fun create_agentic_organization(
        config: &MemoryConfig,
        account: &mut MemoryAccount,
        org_type: u8,
        name: Option<String>,
        description: Option<String>,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        assert!(tx_context::sender(ctx) == account.owner, ENotOwner);
        let _ = create_agentic_organization_internal(config, account, org_type, name, description, clock, ctx);
    }

    public(package) fun create_agentic_organization_internal(
        config: &MemoryConfig,
        account: &mut MemoryAccount,
        org_type: u8,
        name: Option<String>,
        description: Option<String>,
        clock: &Clock,
        ctx: &mut TxContext,
    ): ID {
        assert_object_version(&account.id);
        assert!(account.active, EAccountDeactivated);
        assert_valid_org_type(org_type);
        assert_org_name_within_limit(config, &name);
        assert_org_description_within_limit(config, &description);
        assert!(account.org_count < config.max_organizations_per_user, EOrganizationLimitExceeded);

        let org = AgenticOrganization {
            id: object::new(ctx),
            memory_account_id: object::id(account),
            principal_owner: account.owner,
            profile_id: account.profile_id,
            name,
            description,
            org_type,
            root_agent_id: option::none(),
            active: true,
            created_at: clock::timestamp_ms(clock),
            deactivated_at: option::none(),
            category_updated_at: option::none(),
        };
        let organization_id = object::id(&org);
        table::add(
            &mut account.organizations,
            organization_id,
            OrgRegistryEntry { active: true },
        );
        account.org_count = account.org_count + 1;

        event::emit(AgenticOrganizationCreated {
            organization_id,
            account_id: object::id(account),
            principal_owner: account.owner,
            profile_id: account.profile_id,
            name: org.name,
            description: org.description,
            org_type: org.org_type,
            created_at: org.created_at,
        });

        transfer::share_object(org);
        organization_id
    }

    public entry fun update_agentic_organization_metadata(
        config: &MemoryConfig,
        account: &MemoryAccount,
        org: &mut AgenticOrganization,
        name: Option<String>,
        description: Option<String>,
        ctx: &TxContext,
    ) {
        assert_object_version(&account.id);
        assert!(tx_context::sender(ctx) == account.owner, ENotOwner);
        assert_organization_belongs_to_account(account, org);
        assert!(org.active, EOrganizationNotActive);
        assert_org_name_within_limit(config, &name);
        assert_org_description_within_limit(config, &description);
        org.name = name;
        org.description = description;
        event::emit(AgenticOrganizationUpdated {
            organization_id: object::id(org),
            name: org.name,
            description: org.description,
        });
    }

    public entry fun update_agentic_organization_category(
        config: &MemoryConfig,
        account: &MemoryAccount,
        org: &mut AgenticOrganization,
        org_type: u8,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_object_version(&account.id);
        assert!(tx_context::sender(ctx) == account.owner, ENotOwner);
        assert_organization_belongs_to_account(account, org);
        assert!(org.active, EOrganizationNotActive);
        assert_valid_org_type(org_type);
        if (option::is_some(&org.category_updated_at)) {
            let last = *option::borrow(&org.category_updated_at);
            assert!(
                clock::timestamp_ms(clock) >= last + config.org_category_update_cooldown_ms,
                EOrgCategoryUpdateCooldown,
            );
        };
        let previous_org_type = org.org_type;
        org.org_type = org_type;
        org.category_updated_at = option::some(clock::timestamp_ms(clock));
        event::emit(AgenticOrganizationCategoryUpdated {
            organization_id: object::id(org),
            org_type,
            previous_org_type,
            updated_at: clock::timestamp_ms(clock),
        });
    }

    public entry fun deactivate_agentic_organization(
        account: &mut MemoryAccount,
        org: &mut AgenticOrganization,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_object_version(&account.id);
        assert!(tx_context::sender(ctx) == account.owner, ENotOwner);
        assert_organization_belongs_to_account(account, org);
        if (!org.active) {
            return
        };
        org.active = false;
        org.deactivated_at = option::some(clock::timestamp_ms(clock));
        let organization_id = object::id(org);
        if (table::contains(&account.organizations, organization_id)) {
            let entry = table::borrow_mut(&mut account.organizations, organization_id);
            entry.active = false;
        };
        event::emit(AgenticOrganizationDeactivated {
            organization_id,
            deactivated_at: clock::timestamp_ms(clock),
        });
    }

    // ============================================================
    // Org memory sharing: share group + permission wrappers
    // ============================================================

    /// Lazy-create the org's memory share group (a `PermissionedGroup<MemorySharePackage>`
    /// derived from the org UID). Owner-only; idempotent. The owner receives
    /// `PermissionsAdmin` + `ExtensionPermissionsAdmin` from group creation, then typically
    /// grants `ExtensionPermissionsAdmin` to the org root agent's derived address once so the
    /// root agent can manage member permissions without further human transactions.
    public entry fun ensure_org_memory_group(
        account: &MemoryAccount,
        org: &mut AgenticOrganization,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        assert_object_version(&account.id);
        assert!(tx_context::sender(ctx) == account.owner, ENotOwner);
        assert_organization_belongs_to_account(account, org);
        assert!(org.active, EOrganizationNotActive);

        if (derived_object::exists(&org.id, OrgMemoryGroupTag())) {
            return
        };

        let group = permissioned_group::new_derived<MemorySharePackage, OrgMemoryGroupTag>(
            MemorySharePackage(),
            &mut org.id,
            OrgMemoryGroupTag(),
            ctx,
        );
        event::emit(OrgMemoryGroupCreated {
            group_id: object::id(&group),
            organization_id: object::id(org),
            account_id: object::id(account),
            principal_owner: account.owner,
            created_at: clock::timestamp_ms(clock),
        });
        transfer::public_share_object(group);
    }

    /// Deterministic address of the org's memory share group (whether or not created yet).
    public fun org_memory_group_address(org: &AgenticOrganization): address {
        derived_object::derive_address(object::id(org), OrgMemoryGroupTag())
    }

    /// Whether the org's memory share group has been created.
    public fun org_memory_group_exists(org: &AgenticOrganization): bool {
        derived_object::exists(&org.id, OrgMemoryGroupTag())
    }

    /// Add or revoke a wallet's explicit organization-treasury withdrawal access. The
    /// principal owner or a delegated permission-group administrator controls this list.
    public entry fun grant_org_treasury_access(
        account: &MemoryAccount,
        org: &mut AgenticOrganization,
        group: &PermissionedGroup<MemorySharePackage>,
        recipient: address,
        has_access: bool,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_object_version(&account.id);
        assert_organization_belongs_to_account(account, org);
        assert!(org.active, EOrganizationNotActive);
        assert_org_group(org, group);
        assert_org_treasury_admin(org, group, ctx);
        assert!(recipient != @0x0, EOrgTreasuryUnauthorized);

        let key = OrgTreasuryAccessKey { recipient };
        if (has_access) {
            if (df::exists_with_type<OrgTreasuryAccessKey, bool>(&org.id, key)) {
                *df::borrow_mut<OrgTreasuryAccessKey, bool>(&mut org.id, key) = true;
            } else {
                df::add(&mut org.id, key, true);
            };
        } else if (df::exists_with_type<OrgTreasuryAccessKey, bool>(&org.id, key)) {
            let _ = df::remove<OrgTreasuryAccessKey, bool>(&mut org.id, key);
        };

        event::emit(OrgTreasuryAccessChanged {
            organization_id: object::id(org),
            recipient,
            has_access,
            updated_by: tx_context::sender(ctx),
            timestamp: clock::timestamp_ms(clock),
        });
    }

    /// Fund an organization's shared MYSO-denominated or other typed treasury. Any wallet
    /// may contribute its own coin; only an explicitly authorized org signer can withdraw.
    public entry fun fund_org_treasury<T>(
        org: &mut AgenticOrganization,
        coin: &mut Coin<T>,
        amount: u64,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        assert!(org.active, EOrganizationNotActive);
        assert!(amount > 0 && coin::value(coin) >= amount, EOrgTreasuryInvalidAmount);
        let incoming = coin::into_balance(coin::split(coin, amount, ctx));
        let key = OrgTreasuryBalanceKey<T> {};
        if (df::exists_with_type<OrgTreasuryBalanceKey<T>, Balance<T>>(&org.id, key)) {
            balance::join(df::borrow_mut<OrgTreasuryBalanceKey<T>, Balance<T>>(&mut org.id, key), incoming);
        } else {
            df::add(&mut org.id, key, incoming);
        };
        event::emit(OrgTreasuryFunded {
            organization_id: object::id(org),
            amount,
            funded_by: tx_context::sender(ctx),
            new_balance: org_treasury_balance<T>(org),
            coin_type: type_name::with_defining_ids<T>(),
            timestamp: clock::timestamp_ms(clock),
        });
    }

    /// Withdraw an exact amount to one recipient. The account owner is always authorized;
    /// another wallet must be both an org-group admin and explicitly allowlisted. The live
    /// balance is checked and split atomically by Move, with no delegated-agent spend cap.
    public entry fun withdraw_from_org_treasury<T>(
        account: &MemoryAccount,
        org: &mut AgenticOrganization,
        group: &PermissionedGroup<MemorySharePackage>,
        recipient: address,
        amount: u64,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        assert_object_version(&account.id);
        assert_organization_belongs_to_account(account, org);
        assert_org_group(org, group);
        assert!(recipient != @0x0 && amount > 0, EOrgTreasuryInvalidAmount);
        let caller = tx_context::sender(ctx);
        if (caller != account.owner) {
            assert!(org.active, EOrganizationNotActive);
            assert!(
                permissioned_group::has_permission<MemorySharePackage, ExtensionPermissionsAdmin>(group, caller),
                EOrgTreasuryUnauthorized,
            );
            let access_key = OrgTreasuryAccessKey { recipient: caller };
            assert!(
                df::exists_with_type<OrgTreasuryAccessKey, bool>(&org.id, access_key)
                    && *df::borrow<OrgTreasuryAccessKey, bool>(&org.id, access_key),
                EOrgTreasuryRecipientNotAuthorized,
            );
        };
        let key = OrgTreasuryBalanceKey<T> {};
        assert!(
            df::exists_with_type<OrgTreasuryBalanceKey<T>, Balance<T>>(&org.id, key),
            EOrgTreasuryInsufficientBalance,
        );
        let remaining_balance;
        {
            let slot: &Balance<T> = df::borrow<OrgTreasuryBalanceKey<T>, Balance<T>>(&org.id, key);
            assert!(balance::value(slot) >= amount, EOrgTreasuryInsufficientBalance);
        };
        {
            let slot: &mut Balance<T> = df::borrow_mut<OrgTreasuryBalanceKey<T>, Balance<T>>(&mut org.id, key);
            let payout = coin::from_balance(balance::split(slot, amount), ctx);
            remaining_balance = balance::value(slot);
            transfer::public_transfer(payout, recipient);
        };
        event::emit(OrgTreasuryWithdrawn {
            organization_id: object::id(org),
            recipient,
            amount,
            withdrawn_by: caller,
            remaining_balance,
            coin_type: type_name::with_defining_ids<T>(),
            timestamp: clock::timestamp_ms(clock),
        });
    }

    /// Read the current treasury balance for one exact coin type.
    public fun org_treasury_balance<T>(org: &AgenticOrganization): u64 {
        let key = OrgTreasuryBalanceKey<T> {};
        if (!df::exists_with_type<OrgTreasuryBalanceKey<T>, Balance<T>>(&org.id, key)) { return 0 };
        balance::value(df::borrow<OrgTreasuryBalanceKey<T>, Balance<T>>(&org.id, key))
    }

    /// Shared authorization helper for org-scoped permissions. Verifies the group is the
    /// org's derived share group, the org is active, and `addr` holds witness permission `P`.
    /// Used by this module and `ai_credit` (role-gated budget/approval entries) so permission
    /// checks are never duplicated per call site.
    public fun assert_org_permission<P: drop>(
        org: &AgenticOrganization,
        group: &PermissionedGroup<MemorySharePackage>,
        addr: address,
    ) {
        assert_org_group(org, group);
        assert!(org.active, EOrganizationNotActive);
        assert!(
            permissioned_group::has_permission<MemorySharePackage, P>(group, addr),
            ENoAccess,
        );
    }

    /// Non-aborting variant of [`assert_org_permission`].
    public fun has_org_permission<P: drop>(
        org: &AgenticOrganization,
        group: &PermissionedGroup<MemorySharePackage>,
        addr: address,
    ): bool {
        if (!is_org_group(org, group) || !org.active) {
            return false
        };
        permissioned_group::has_permission<MemorySharePackage, P>(group, addr)
    }

    /// Grant org permissions (mask over the fixed witness set) to a member.
    /// Caller must hold `ExtensionPermissionsAdmin` on the group (owner from creation, or a
    /// delegated manager such as the org root agent). Granting is idempotent per bit.
    public entry fun grant_org_memory_permission(
        account: &MemoryAccount,
        org: &AgenticOrganization,
        group: &mut PermissionedGroup<MemorySharePackage>,
        member: address,
        permissions_mask: u64,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_object_version(&account.id);
        assert_organization_belongs_to_account(account, org);
        assert!(org.active, EOrganizationNotActive);
        assert_org_group(org, group);
        assert_org_permission_manager(group, ctx);
        assert_valid_org_permission_mask(permissions_mask);
        assert_member_grantable(account, org, member);

        let _ = grant_org_permissions_from_mask(group, member, permissions_mask, ctx);

        event::emit(OrgMemoryPermissionGranted {
            organization_id: object::id(org),
            account_id: object::id(account),
            group_id: object::id(group),
            member,
            permissions_mask,
            granted_by: tx_context::sender(ctx),
            timestamp_ms: clock::timestamp_ms(clock),
        });
    }

    /// Revoke org permissions (mask) from a member. Revocation is idempotent per bit.
    public entry fun revoke_org_memory_permission(
        account: &MemoryAccount,
        org: &AgenticOrganization,
        group: &mut PermissionedGroup<MemorySharePackage>,
        member: address,
        permissions_mask: u64,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_object_version(&account.id);
        assert_organization_belongs_to_account(account, org);
        assert_org_group(org, group);
        assert_org_permission_manager(group, ctx);
        assert_valid_org_permission_mask(permissions_mask);

        let _ = revoke_org_permissions_from_mask(group, member, permissions_mask, ctx);

        event::emit(OrgMemoryPermissionRevoked {
            organization_id: object::id(org),
            account_id: object::id(account),
            group_id: object::id(group),
            member,
            permissions_mask,
            revoked_by: tx_context::sender(ctx),
            timestamp_ms: clock::timestamp_ms(clock),
        });
    }

    // ============================================================
    // Org roles (assignment bundles over the fixed witness set)
    // ============================================================

    /// Define (or redefine) a custom org role as a named mask. Built-in role names are
    /// reserved. Redefinition is safe: assignments record their exact granted delta.
    public entry fun define_custom_org_role(
        config: &MemoryConfig,
        account: &MemoryAccount,
        org: &mut AgenticOrganization,
        group: &PermissionedGroup<MemorySharePackage>,
        name: String,
        mask: u64,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_object_version(&account.id);
        assert_organization_belongs_to_account(account, org);
        assert!(org.active, EOrganizationNotActive);
        assert_org_group(org, group);
        assert_org_permission_manager(group, ctx);
        assert!(string::length(&name) <= config.max_label_length, EOrgRoleNameTooLong);
        assert!(!is_builtin_role_name(&name), EOrgRoleBuiltinRedefine);
        assert_valid_org_permission_mask(mask);

        let key = OrgCustomRoleKey { name };
        let previous_mask = if (df::exists_with_type<OrgCustomRoleKey, u64>(&org.id, key)) {
            let existing = df::borrow_mut<OrgCustomRoleKey, u64>(&mut org.id, key);
            let prev = *existing;
            *existing = mask;
            option::some(prev)
        } else {
            df::add(&mut org.id, key, mask);
            option::none()
        };

        event::emit(OrgRoleDefined {
            organization_id: object::id(org),
            account_id: object::id(account),
            role_name: name,
            mask,
            previous_mask,
            defined_by: tx_context::sender(ctx),
            timestamp_ms: clock::timestamp_ms(clock),
        });
    }

    /// Assign a role (built-in or custom) to a member: grants the role's constituent
    /// witnesses and records the exact granted delta for later revocation.
    public entry fun assign_org_role(
        account: &MemoryAccount,
        org: &mut AgenticOrganization,
        group: &mut PermissionedGroup<MemorySharePackage>,
        member: address,
        role_name: String,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_object_version(&account.id);
        assert_organization_belongs_to_account(account, org);
        assert!(org.active, EOrganizationNotActive);
        assert_org_group(org, group);
        assert_org_permission_manager(group, ctx);
        assert_member_grantable(account, org, member);

        let mask = resolve_role_mask(org, &role_name);
        let key = OrgRoleAssignmentKey { member, role_name };
        assert!(
            !df::exists_with_type<OrgRoleAssignmentKey, u64>(&org.id, key),
            EOrgRoleAlreadyAssigned,
        );

        let granted_mask = grant_org_permissions_from_mask(group, member, mask, ctx);
        df::add(&mut org.id, key, granted_mask);

        event::emit(OrgRoleAssigned {
            organization_id: object::id(org),
            account_id: object::id(account),
            group_id: object::id(group),
            member,
            role_name,
            mask,
            granted_mask,
            assigned_by: tx_context::sender(ctx),
            timestamp_ms: clock::timestamp_ms(clock),
        });
    }

    /// Revoke a role assignment: removes exactly the delta the assignment granted
    /// (permissions the member held before the assignment are untouched).
    public entry fun revoke_org_role(
        account: &MemoryAccount,
        org: &mut AgenticOrganization,
        group: &mut PermissionedGroup<MemorySharePackage>,
        member: address,
        role_name: String,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_object_version(&account.id);
        assert_organization_belongs_to_account(account, org);
        assert_org_group(org, group);
        assert_org_permission_manager(group, ctx);

        let key = OrgRoleAssignmentKey { member, role_name };
        assert!(
            df::exists_with_type<OrgRoleAssignmentKey, u64>(&org.id, key),
            EOrgRoleNotAssigned,
        );
        let granted_mask: u64 = df::remove(&mut org.id, key);
        let _ = revoke_org_permissions_from_mask(group, member, granted_mask, ctx);

        event::emit(OrgRoleRevoked {
            organization_id: object::id(org),
            account_id: object::id(account),
            group_id: object::id(group),
            member,
            role_name,
            revoked_mask: granted_mask,
            revoked_by: tx_context::sender(ctx),
            timestamp_ms: clock::timestamp_ms(clock),
        });
    }

    /// Assigned-delta mask for a role assignment, if present.
    public fun org_role_assignment_mask(
        org: &AgenticOrganization,
        member: address,
        role_name: String,
    ): Option<u64> {
        let key = OrgRoleAssignmentKey { member, role_name };
        if (df::exists_with_type<OrgRoleAssignmentKey, u64>(&org.id, key)) {
            option::some(*df::borrow<OrgRoleAssignmentKey, u64>(&org.id, key))
        } else {
            option::none()
        }
    }

    // ============================================================
    // Org invitations (on-chain membership flow primitive)
    // ============================================================

    /// Create a pending invitation for `invitee`. At least one of `role_name` or
    /// `permissions_mask` must be set. The invitee accepts or declines via the
    /// corresponding entry functions.
    public entry fun create_org_invitation(
        account: &MemoryAccount,
        org: &mut AgenticOrganization,
        group: &mut PermissionedGroup<MemorySharePackage>,
        invitee: address,
        role_name: Option<String>,
        permissions_mask: u64,
        expires_at_ms: Option<u64>,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_object_version(&account.id);
        assert_organization_belongs_to_account(account, org);
        assert!(org.active, EOrganizationNotActive);
        assert_org_group(org, group);
        assert_org_permission_manager(group, ctx);
        assert!(
            option::is_some(&role_name) || permissions_mask != 0,
            EOrgInvitationEmpty,
        );
        if (permissions_mask != 0) {
            assert_valid_org_permission_mask(permissions_mask);
        };
        if (option::is_some(&role_name)) {
            let name = option::borrow(&role_name);
            let _ = resolve_role_mask(org, name);
        };
        let key = OrgInvitationKey { invitee };
        assert!(
            !df::exists_with_type<OrgInvitationKey, OrgInvitation>(&org.id, key),
            EOrgInvitationExists,
        );
        let now = clock::timestamp_ms(clock);
        if (option::is_some(&expires_at_ms)) {
            assert!(*option::borrow(&expires_at_ms) > now, EOrgInvitationExpired);
        };
        ensure_org_group_delegate_admin(org, group, ctx);
        let invited_by = tx_context::sender(ctx);
        let invitation = OrgInvitation {
            invitee,
            role_name,
            permissions_mask,
            invited_by,
            created_at_ms: now,
            expires_at_ms,
        };

        event::emit(OrgInvitationCreated {
            organization_id: object::id(org),
            account_id: object::id(account),
            invitee,
            role_name: invitation.role_name,
            permissions_mask,
            invited_by,
            timestamp_ms: now,
            expires_at_ms,
        });
        df::add(&mut org.id, key, invitation);
    }

    /// Accept a pending invitation: grants the invited role and/or permissions,
    /// then removes the invitation dynamic field.
    public entry fun accept_org_invitation(
        account: &MemoryAccount,
        org: &mut AgenticOrganization,
        group: &mut PermissionedGroup<MemorySharePackage>,
        invitee: address,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_object_version(&account.id);
        assert_organization_belongs_to_account(account, org);
        assert!(org.active, EOrganizationNotActive);
        assert_org_group(org, group);
        assert!(tx_context::sender(ctx) == invitee, EOrgInvitationNotInvitee);

        let key = OrgInvitationKey { invitee };
        assert!(
            df::exists_with_type<OrgInvitationKey, OrgInvitation>(&org.id, key),
            EOrgInvitationNotFound,
        );
        let OrgInvitation {
            invitee: _,
            role_name,
            permissions_mask,
            invited_by: _,
            created_at_ms: _,
            expires_at_ms,
        } = df::remove(&mut org.id, key);
        let now = clock::timestamp_ms(clock);
        if (option::is_some(&expires_at_ms)) {
            assert!(*option::borrow(&expires_at_ms) >= now, EOrgInvitationExpired);
        };

        let mut granted_mask = 0u64;
        if (option::is_some(&role_name)) {
            let name = option::borrow(&role_name);
            let mask = resolve_role_mask(org, name);
            let assignment_key = OrgRoleAssignmentKey { member: invitee, role_name: *name };
            if (!df::exists_with_type<OrgRoleAssignmentKey, u64>(&org.id, assignment_key)) {
                let role_granted =
                    grant_org_permissions_from_mask_via_org(org, group, invitee, mask);
                df::add(&mut org.id, assignment_key, role_granted);
                granted_mask = granted_mask | role_granted;
            };
        };
        if (permissions_mask != 0) {
            granted_mask =
                granted_mask
                    | grant_org_permissions_from_mask_via_org(
                        org,
                        group,
                        invitee,
                        permissions_mask,
                    );
        };

        event::emit(OrgInvitationAccepted {
            organization_id: object::id(org),
            account_id: object::id(account),
            group_id: object::id(group),
            invitee,
            role_name,
            permissions_mask,
            granted_mask,
            accepted_by: tx_context::sender(ctx),
            timestamp_ms: now,
        });
    }

    /// Decline a pending invitation and remove the invitation dynamic field.
    public entry fun decline_org_invitation(
        account: &MemoryAccount,
        org: &mut AgenticOrganization,
        invitee: address,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_object_version(&account.id);
        assert_organization_belongs_to_account(account, org);
        assert!(tx_context::sender(ctx) == invitee, EOrgInvitationNotInvitee);

        let key = OrgInvitationKey { invitee };
        assert!(
            df::exists_with_type<OrgInvitationKey, OrgInvitation>(&org.id, key),
            EOrgInvitationNotFound,
        );
        let invitation: OrgInvitation = df::remove(&mut org.id, key);
        let now = clock::timestamp_ms(clock);
        if (option::is_some(&invitation.expires_at_ms)) {
            assert!(*option::borrow(&invitation.expires_at_ms) >= now, EOrgInvitationExpired);
        };

        event::emit(OrgInvitationDeclined {
            organization_id: object::id(org),
            account_id: object::id(account),
            invitee,
            declined_by: tx_context::sender(ctx),
            timestamp_ms: now,
        });
    }

    /// Effective mask for a role name (built-in constant or custom definition).
    public fun org_role_mask(org: &AgenticOrganization, role_name: &String): Option<u64> {
        if (is_builtin_role_name(role_name)) {
            return option::some(builtin_role_mask(role_name))
        };
        let key = OrgCustomRoleKey { name: *role_name };
        if (df::exists_with_type<OrgCustomRoleKey, u64>(&org.id, key)) {
            option::some(*df::borrow<OrgCustomRoleKey, u64>(&org.id, key))
        } else {
            option::none()
        }
    }

    // ============================================================
    // Org key-server access policy (MYDATA bridge)
    // ============================================================

    /// Approve MYDATA key release for org-shared memory: the account owner (own-blob suffix)
    /// or any holder of `OrgMemoryReader` on the org's share group. Registered sub-agents
    /// must additionally have an active ancestor chain.
    /// MyData key servers require `id` as the FIRST parameter of every approve entry.
    public entry fun approve_org_key_policy(
        id: vector<u8>,
        config: &MemoryConfig,
        account: &MemoryAccount,
        org: &AgenticOrganization,
        group: &PermissionedGroup<MemorySharePackage>,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_object_version(&account.id);
        assert!(account.active, EAccountDeactivated);
        assert_organization_belongs_to_account(account, org);
        assert!(org.active, EOrganizationNotActive);
        assert_org_group(org, group);

        let caller = tx_context::sender(ctx);
        let owner_bytes = bcs::to_bytes(&account.owner);
        if ((caller == account.owner) && has_suffix(&id, &owner_bytes)) {
            return
        };

        if (table::contains(&account.agents, caller)) {
            assert_ancestor_chain_active_from_table(config, account, caller, clock);
        };

        assert!(
            permissioned_group::has_permission<MemorySharePackage, OrgMemoryReader>(group, caller),
            ENoAccess,
        );
    }

    // ============================================================
    // Sub-agent lifecycle
    // ============================================================

    /// Human owner registers a root-level sub-agent bound to an organization.
    public entry fun register_sub_agent(
        config: &MemoryConfig,
        account: &mut MemoryAccount,
        organization: &mut AgenticOrganization,
        public_key: vector<u8>,
        derived_address: address,
        label: String,
        identity_class: u8,
        role_tags: u64,
        capabilities: u64,
        delegatable_caps: u64,
        register_scope: u8,
        approval_required_caps: u64,
        max_action_spend: Option<u64>,
        platform_scope: Option<address>,
        expires_at: Option<u64>,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        assert!(tx_context::sender(ctx) == account.owner, ENotOwner);
        assert_organization_ready_for_root(account, organization);
        register_sub_agent_internal(
            config,
            account,
            organization,
            public_key,
            derived_address,
            label,
            identity_class,
            role_tags,
            capabilities,
            delegatable_caps,
            register_scope,
            approval_required_caps,
            max_action_spend,
            platform_scope,
            expires_at,
            clock,
            ctx,
        );
    }

    /// Delegated agent registers a child or peer sub-agent.
    public entry fun register_sub_agent_delegated(
        config: &MemoryConfig,
        account: &mut MemoryAccount,
        parent_agent: &SubAgent,
        public_key: vector<u8>,
        derived_address: address,
        label: String,
        identity_class: u8,
        role_tags: u64,
        capabilities: u64,
        delegatable_caps: u64,
        register_scope: u8,
        approval_required_caps: u64,
        max_action_spend: Option<u64>,
        platform_scope: Option<address>,
        expires_at: Option<u64>,
        register_relation: u8,
        clock: &Clock,
        ctx: &mut TxContext,
    ) {
        assert!(tx_context::sender(ctx) == parent_agent.derived_address, EInvalidRegistrar);
        register_sub_agent_delegated_internal(
            config,
            account,
            parent_agent,
            public_key,
            derived_address,
            label,
            identity_class,
            role_tags,
            capabilities,
            delegatable_caps,
            register_scope,
            approval_required_caps,
            max_action_spend,
            platform_scope,
            expires_at,
            register_relation,
            clock,
        );
    }

    public entry fun update_sub_agent(
        account: &mut MemoryAccount,
        agent: &mut SubAgent,
        identity_class: u8,
        role_tags: u64,
        capabilities: u64,
        delegatable_caps: u64,
        register_scope: u8,
        approval_required_caps: u64,
        max_action_spend: Option<u64>,
        platform_scope: Option<address>,
        expires_at: Option<u64>,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_object_version(&account.id);
        assert_agent_belongs_to_account(account, agent);
        assert_valid_identity_class(identity_class);
        assert_valid_register_scope(register_scope);
        assert_may_manage(account, agent, CAP_AGENT_UPDATE, clock, ctx);
        assert_update_caps_monotonic(account, agent, capabilities, delegatable_caps, platform_scope, ctx);

        agent.identity_class = identity_class;
        agent.role_tags = role_tags;
        agent.capabilities = capabilities;
        agent.delegatable_caps = delegatable_caps;
        agent.register_scope = register_scope;
        agent.constraints = SubAgentConstraints {
            approval_required_caps,
            max_action_spend,
        };
        agent.platform_scope = platform_scope;
        agent.expires_at = expires_at;
        assert_sub_agent_not_expired(agent, clock);

        sync_registry_from_agent(account, agent);
        emit_sub_agent_updated(account, agent);
    }

    /// Owner-only identity/scope guard for exact-input policy and revocation PTBs.
    /// This does not emit a success event or mutate any policy field.
    public fun assert_owner_agent_identity(
        account: &MemoryAccount,
        agent: &SubAgent,
        expected_derived_address: address,
        expected_platform_scope: Option<address>,
        ctx: &TxContext,
    ) {
        assert_object_version(&account.id);
        assert!(tx_context::sender(ctx) == account.owner, ENotOwner);
        assert_agent_belongs_to_account(account, agent);
        assert!(agent.derived_address == expected_derived_address, EAgentPolicyChanged);
        assert!(agent.platform_scope == expected_platform_scope, EAgentPolicyChanged);
    }

    /// Current named capability bits accepted by the granular grant operation.
    public fun supported_agent_capabilities(): u64 {
        CAP_MEMORY_READ | CAP_MEMORY_WRITE | CAP_MYDATA_READ | CAP_POST_PUBLISH
            | CAP_MESSAGE_READ | CAP_MESSAGE_SEND | CAP_TRADE_MONITOR | CAP_TRADE_EXECUTE
            | CAP_COMMENT | CAP_REACT | CAP_AGENT_REVOKE | CAP_AGENT_UPDATE | CAP_AGENT_REGISTER
            | CAP_AI_SPEND | CAP_BUDGET_MANAGE | CAP_SOCIAL_GRAPH | CAP_TASK_TRADE | CAP_JURY
    }

    /// Grant execution capability bits. Delegation and approval masks are preserved.
    public entry fun owner_grant_sub_agent_capabilities(
        account: &mut MemoryAccount,
        agent: &mut SubAgent,
        expected_derived_address: address,
        expected_platform_scope: Option<address>,
        expected_capabilities: u64,
        capability_mask: u64,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_owner_agent_identity(account, agent, expected_derived_address, expected_platform_scope, ctx);
        assert!(agent.capabilities == expected_capabilities, EAgentPolicyChanged);
        assert!(capability_mask != 0, EInvalidAgentPolicyChange);
        assert_caps_subset(capability_mask, supported_agent_capabilities());
        assert_sub_agent_not_expired(agent, clock);
        let next = expected_capabilities | capability_mask;
        assert!(next != expected_capabilities, EInvalidAgentPolicyChange);
        let previous_limit = agent.constraints.max_action_spend;
        agent.capabilities = next;
        sync_registry_from_agent(account, agent);
        emit_sub_agent_updated(account, agent);
        emit_owner_policy_changed(account, agent, 1, capability_mask, expected_capabilities, previous_limit, clock);
    }

    /// Revoke execution capability bits, including legacy unknown bits. This is
    /// target-local; existing child grants and the separate delegation mask remain intact.
    public entry fun owner_revoke_sub_agent_capabilities(
        account: &mut MemoryAccount,
        agent: &mut SubAgent,
        expected_derived_address: address,
        expected_platform_scope: Option<address>,
        expected_capabilities: u64,
        capability_mask: u64,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_owner_agent_identity(account, agent, expected_derived_address, expected_platform_scope, ctx);
        assert!(agent.capabilities == expected_capabilities, EAgentPolicyChanged);
        assert!(capability_mask != 0, EInvalidAgentPolicyChange);
        let next = expected_capabilities ^ (expected_capabilities & capability_mask);
        assert!(next != expected_capabilities, EInvalidAgentPolicyChange);
        let previous_limit = agent.constraints.max_action_spend;
        agent.capabilities = next;
        sync_registry_from_agent(account, agent);
        emit_sub_agent_updated(account, agent);
        emit_owner_policy_changed(account, agent, 2, capability_mask, expected_capabilities, previous_limit, clock);
    }

    /// Raise an existing finite per-action MIST ceiling. None explicitly removes
    /// that ceiling. No cumulative allowance, AI budget or balance is changed.
    public entry fun owner_raise_sub_agent_spending_limit(
        account: &mut MemoryAccount,
        agent: &mut SubAgent,
        expected_derived_address: address,
        expected_platform_scope: Option<address>,
        expected_limit: u64,
        next_limit: Option<u64>,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_owner_agent_identity(account, agent, expected_derived_address, expected_platform_scope, ctx);
        assert!(agent.constraints.max_action_spend == option::some(expected_limit), EAgentPolicyChanged);
        if (option::is_some(&next_limit)) {
            assert!(*option::borrow(&next_limit) > expected_limit, EInvalidAgentPolicyChange);
        };
        assert_sub_agent_not_expired(agent, clock);
        let previous_capabilities = agent.capabilities;
        let previous_limit = agent.constraints.max_action_spend;
        agent.constraints.max_action_spend = next_limit;
        sync_registry_from_agent(account, agent);
        emit_sub_agent_updated(account, agent);
        emit_owner_policy_changed(account, agent, 3, 0, previous_capabilities, previous_limit, clock);
    }

    /// Lower an agent's per-action MIST ceiling, including replacing an
    /// unlimited ceiling with a finite one. This never changes a cumulative
    /// allowance or the account's balance.
    public entry fun owner_lower_sub_agent_spending_limit(
        account: &mut MemoryAccount,
        agent: &mut SubAgent,
        expected_derived_address: address,
        expected_platform_scope: Option<address>,
        expected_limit: Option<u64>,
        next_limit: u64,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_owner_agent_identity(account, agent, expected_derived_address, expected_platform_scope, ctx);
        assert!(agent.constraints.max_action_spend == expected_limit, EAgentPolicyChanged);
        if (option::is_some(&expected_limit)) {
            assert!(next_limit < *option::borrow(&expected_limit), EInvalidAgentPolicyChange);
        };
        assert_sub_agent_not_expired(agent, clock);
        let previous_capabilities = agent.capabilities;
        let previous_limit = agent.constraints.max_action_spend;
        agent.constraints.max_action_spend = option::some(next_limit);
        sync_registry_from_agent(account, agent);
        emit_sub_agent_updated(account, agent);
        emit_owner_policy_changed(account, agent, 4, 0, previous_capabilities, previous_limit, clock);
    }

    fun emit_owner_policy_changed(
        account: &MemoryAccount,
        agent: &SubAgent,
        change_kind: u8,
        capability_mask: u64,
        previous_capabilities: u64,
        previous_limit: Option<u64>,
        clock: &Clock,
    ) {
        event::emit(SubAgentOwnerPolicyChanged {
            account_id: object::id(account), principal_owner: account.owner,
            agent_object_id: object::id(agent), derived_address: agent.derived_address,
            change_kind, capability_mask, previous_capabilities, next_capabilities: agent.capabilities,
            delegatable_caps: agent.delegatable_caps,
            previous_max_action_spend: previous_limit,
            next_max_action_spend: agent.constraints.max_action_spend,
            platform_scope: agent.platform_scope, timestamp_ms: clock::timestamp_ms(clock),
        });
    }

    public entry fun update_sub_agent_label(
        config: &MemoryConfig,
        account: &mut MemoryAccount,
        agent: &mut SubAgent,
        label: String,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_object_version(&account.id);
        assert_agent_belongs_to_account(account, agent);
        assert!(string::length(&label) <= config.max_label_length, ELabelTooLong);
        assert_may_manage(account, agent, CAP_AGENT_UPDATE, clock, ctx);
        agent.label = label;
        emit_sub_agent_updated(account, agent);
    }

    public entry fun deactivate_sub_agent(
        account: &mut MemoryAccount,
        agent: &mut SubAgent,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_object_version(&account.id);
        assert_agent_belongs_to_account(account, agent);
        assert_may_manage(account, agent, CAP_AGENT_REVOKE, clock, ctx);
        if (!agent.active) {
            return
        };
        agent.active = false;
        sync_registry_active(account, agent.derived_address, false);
        emit_sub_agent_deactivated(account, agent);
    }

    public entry fun revoke_sub_agent(
        account: &mut MemoryAccount,
        agent: SubAgent,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_object_version(&account.id);
        assert_agent_belongs_to_account(account, &agent);
        assert_may_manage(account, &agent, CAP_AGENT_REVOKE, clock, ctx);
        let derived_address = agent.derived_address;
        let agent_object_id = object::id(&agent);
        emit_sub_agent_revoked(account, &agent);
        remove_registry_entry(account, derived_address, agent_object_id);
        destroy_sub_agent(agent);
    }

    /// Lazy-create per-agent memory vault derived from the sub-agent object.
    public entry fun ensure_agent_memory_vault(
        account: &MemoryAccount,
        agent: &mut SubAgent,
        clock: &Clock,
        _ctx: &TxContext,
    ): ID {
        assert_object_version(&account.id);
        assert_agent_belongs_to_account(account, agent);
        assert_sub_agent_active(agent, clock);

        let key = AgentMemoryVaultKey {};
        if (derived_object::exists(&agent.id, key)) {
            let addr = derived_object::derive_address(object::id(agent), key);
            return addr.to_id()
        };

        let vault_uid = derived_object::claim(&mut agent.id, key);
        let vault_id = object::uid_to_inner(&vault_uid);
        let vault = AgentMemoryVault {
            id: vault_uid,
            agent_object_id: object::id(agent),
            memory_account_id: object::id(account),
            created_at: clock::timestamp_ms(clock),
        };
        event::emit(AgentMemoryVaultCreated {
            vault_id,
            agent_object_id: object::id(agent),
            memory_account_id: object::id(account),
        });
        transfer::share_object(vault);
        vault_id
    }

    // ============================================================
    // Activation
    // ============================================================

    public entry fun deactivate_account(account: &mut MemoryAccount, ctx: &TxContext) {
        assert_object_version(&account.id);
        assert!(account.owner == tx_context::sender(ctx), ENotOwner);
        assert!(account.active, EAccountDeactivated);
        account.active = false;

        event::emit(MemoryAccountDeactivated {
            account_id: object::id(account),
            owner: account.owner,
        });
    }

    public entry fun reactivate_account(account: &mut MemoryAccount, ctx: &TxContext) {
        assert_object_version(&account.id);
        assert!(account.owner == tx_context::sender(ctx), ENotOwner);
        assert!(!account.active, EAccountAlreadyActive);
        account.active = true;

        event::emit(MemoryAccountReactivated {
            account_id: object::id(account),
            owner: account.owner,
        });
    }

    // ============================================================
    // Migration
    // ============================================================

    public entry fun migrate_account(account: &mut MemoryAccount, ctx: &mut TxContext) {
        assert!(account.owner == tx_context::sender(ctx), ENotOwner);
        let current_version = upgrade::current_version();
        let cur = get_version(&account.id);
        assert!(cur < current_version, EAlreadyMigrated);
        bump_version(&mut account.id, current_version);

        event::emit(MemoryAccountMigrated {
            account_id: object::id(account),
            from: cur,
            to: current_version,
        });
        upgrade::emit_migration_event(
            object::id(account),
            string::utf8(b"MemoryAccount"),
            cur,
            tx_context::sender(ctx),
        );
    }

    public entry fun admin_migrate_account(
        account: &mut MemoryAccount,
        _: &UpgradeAdminCap,
        ctx: &mut TxContext,
    ) {
        let current_version = upgrade::current_version();
        let cur = get_version(&account.id);
        assert!(cur < current_version, EAlreadyMigrated);
        bump_version(&mut account.id, current_version);

        event::emit(MemoryAccountMigrated {
            account_id: object::id(account),
            from: cur,
            to: current_version,
        });
        upgrade::emit_migration_event(
            object::id(account),
            string::utf8(b"MemoryAccount"),
            cur,
            tx_context::sender(ctx),
        );
    }

    public entry fun migrate_registry(
        registry: &mut MemoryRegistry,
        _: &UpgradeAdminCap,
        ctx: &mut TxContext,
    ) {
        let current_version = upgrade::current_version();
        let cur = get_version(&registry.id);
        assert!(cur < current_version, EAlreadyMigrated);
        bump_version(&mut registry.id, current_version);

        event::emit(MemoryRegistryMigrated {
            registry_id: object::id(registry),
            from: cur,
            to: current_version,
        });
        upgrade::emit_migration_event(
            object::id(registry),
            string::utf8(b"MemoryRegistry"),
            cur,
            tx_context::sender(ctx),
        );
    }

    public entry fun migrate_config(
        config: &mut MemoryConfig,
        _: &UpgradeAdminCap,
        ctx: &mut TxContext,
    ) {
        let current_version = upgrade::current_version();
        assert!(config.version < current_version, EWrongVersion);
        let old_version = config.version;
        config.version = current_version;
        upgrade::emit_migration_event(
            object::id(config),
            string::utf8(b"MemoryConfig"),
            old_version,
            tx_context::sender(ctx),
        );
    }

    // ============================================================
    // Auth helpers
    // ============================================================

    public fun resolve_human_actor(root: &MemoryAccount, ctx: &TxContext): ActingContext {
        assert_object_version(&root.id);
        assert!(root.active, EAccountDeactivated);
        assert!(tx_context::sender(ctx) == root.owner, ENoAccess);
        ActingContext {
            principal_owner: root.owner,
            principal_profile_id: root.profile_id,
            actor_address: root.owner,
            sub_agent_id: option::none(),
            organization_id: option::none(),
            identity_class: CLASS_HUMAN,
            parent_object_id: option::none(),
            depth: 0,
        }
    }

    public fun resolve_actor_from_account(
        config: &MemoryConfig,
        root: &MemoryAccount,
        clock: &Clock,
        ctx: &TxContext,
    ): ActingContext {
        assert_object_version(&root.id);
        assert!(root.active, EAccountDeactivated);
        let sender = tx_context::sender(ctx);
        if (sender == root.owner) {
            return resolve_human_actor(root, ctx)
        };
        assert!(table::contains(&root.agents, sender), ESubAgentNotFound);
        assert_ancestor_chain_active_from_table(config, root, sender, clock);
        let entry = table::borrow(&root.agents, sender);
        ActingContext {
            principal_owner: root.owner,
            principal_profile_id: root.profile_id,
            actor_address: sender,
            sub_agent_id: option::some(entry.agent_object_id),
            organization_id: option::some(entry.organization_id),
            identity_class: entry.identity_class,
            parent_object_id: entry.parent_object_id,
            depth: entry.depth,
        }
    }

    public fun resolve_actor_with_cap(
        config: &MemoryConfig,
        root: &MemoryAccount,
        required_cap: u64,
        action_platform_id: Option<address>,
        spend_amount: u64,
        clock: &Clock,
        ctx: &TxContext,
    ): ActingContext {
        let sender = tx_context::sender(ctx);
        if (sender == root.owner) {
            return resolve_human_actor(root, ctx)
        };
        let acting = resolve_actor_from_account(config, root, clock, ctx);
        let entry = table::borrow(&root.agents, sender);
        assert!(has_cap(entry.capabilities, required_cap), ESubAgentMissingCap);
        assert_platform_scope_entry(entry, action_platform_id);
        assert_action_spend_limit_from_entry(root, entry, spend_amount, ctx);
        acting
    }

    public fun assert_human_actor_with_cap(
        root: &MemoryAccount,
        ctx: &TxContext,
    ): ActingContext {
        resolve_human_actor(root, ctx)
    }

    /// Per-transaction MYSO (MIST) spend ceiling for sub-agents. Principal owner is exempt.
    public fun assert_action_spend_limit(
        root: &MemoryAccount,
        spend_amount: u64,
        ctx: &TxContext,
    ) {
        let caller = tx_context::sender(ctx);
        if (caller == root.owner) {
            return
        };
        assert!(table::contains(&root.agents, caller), ESubAgentNotFound);
        let entry = table::borrow(&root.agents, caller);
        assert_action_spend_limit_from_entry(root, entry, spend_amount, ctx);
    }

    public fun assert_direct_execution_allowed(
        root: &MemoryAccount,
        required_cap: u64,
        ctx: &TxContext,
    ) {
        let caller = tx_context::sender(ctx);
        if (caller == root.owner) {
            return
        };
        assert!(table::contains(&root.agents, caller), ESubAgentNotFound);
        let entry = table::borrow(&root.agents, caller);
        assert!(!cap_requires_approval(&entry.constraints, required_cap), ESubAgentApprovalRequired);
    }

    public fun assert_platform_scope_entry(
        entry: &AgentRegistryEntry,
        action_platform_id: Option<address>,
    ) {
        if (option::is_none(&entry.platform_scope)) {
            return
        };
        let scope = *option::borrow(&entry.platform_scope);
        assert!(option::is_some(&action_platform_id), ESubAgentWrongPlatformScope);
        assert!(*option::borrow(&action_platform_id) == scope, ESubAgentWrongPlatformScope);
    }

    public fun assert_platform_scope(agent: &SubAgent, action_platform_id: Option<address>) {
        if (option::is_none(&agent.platform_scope)) {
            return
        };
        let scope = *option::borrow(&agent.platform_scope);
        assert!(option::is_some(&action_platform_id), ESubAgentWrongPlatformScope);
        assert!(*option::borrow(&action_platform_id) == scope, ESubAgentWrongPlatformScope);
    }

    public fun assert_sub_agent_active(agent: &SubAgent, clock: &Clock) {
        assert!(agent.active, ESubAgentNotActive);
        assert_sub_agent_not_expired(agent, clock);
    }

    // ============================================================
    // Views
    // ============================================================

    public fun profile_id(account: &MemoryAccount): address { account.profile_id }
    public fun owner(account: &MemoryAccount): address { account.owner }

    /// Recipient wallet of the pending owner rotation (aborts if none is pending).
    public fun pending_rotation_new_owner(account: &MemoryAccount): address {
        let key = MemoryOwnerRotationKey();
        assert!(df::exists_<MemoryOwnerRotationKey>(&account.id, key), EOwnerRotationNotPending);
        df::borrow<MemoryOwnerRotationKey, MemoryOwnerRotation>(&account.id, key).new_owner
    }

    public fun sub_agent_derived_address(agent: &SubAgent): address { agent.derived_address }
    public fun sub_agent_capabilities(agent: &SubAgent): u64 { agent.capabilities }
    public fun sub_agent_delegatable_caps(agent: &SubAgent): u64 { agent.delegatable_caps }
    public fun sub_agent_max_action_spend(agent: &SubAgent): Option<u64> { agent.constraints.max_action_spend }
    public fun sub_agent_approval_required_caps(agent: &SubAgent): u64 { agent.constraints.approval_required_caps }
    public fun sub_agent_platform_scope(agent: &SubAgent): Option<address> { agent.platform_scope }
    public fun sub_agent_active(agent: &SubAgent): bool { agent.active }
    public fun sub_agent_depth(agent: &SubAgent): u8 { agent.depth }
    public fun sub_agent_parent_object_id(agent: &SubAgent): Option<ID> { agent.parent_object_id }
    public fun sub_agent_memory_account_id(agent: &SubAgent): ID { agent.memory_account_id }
    public fun sub_agent_principal_owner(agent: &SubAgent): address { agent.principal_owner }
    public fun sub_agent_identity_class(agent: &SubAgent): u8 { agent.identity_class }
    public fun sub_agent_created_at(agent: &SubAgent): u64 { agent.created_at }
    public fun sub_agent_expires_at(agent: &SubAgent): Option<u64> { agent.expires_at }

    /// Ancestor agent ids of `agent_id`, nearest first, from the account's registry mirror (the same
    /// walk as [`is_descendant_agent`], bounded by `max_agent_depth`). Empty for a root agent.
    public fun agent_ancestor_ids(config: &MemoryConfig, account: &MemoryAccount, agent_id: ID): vector<ID> {
        let mut out = vector::empty<ID>();
        if (!table::contains(&account.agent_ids, agent_id)) {
            return out
        };
        let derived = *table::borrow(&account.agent_ids, agent_id);
        let entry = table::borrow(&account.agents, derived);
        let mut current_parent = entry.parent_object_id;
        let mut hops = 0u8;
        while (option::is_some(&current_parent)) {
            hops = hops + 1;
            if (hops > config.max_agent_depth) {
                return out
            };
            let parent_id = *option::borrow(&current_parent);
            vector::push_back(&mut out, parent_id);
            if (!table::contains(&account.agent_ids, parent_id)) {
                return out
            };
            let parent_derived = *table::borrow(&account.agent_ids, parent_id);
            let parent_entry = table::borrow(&account.agents, parent_derived);
            current_parent = parent_entry.parent_object_id;
        };
        out
    }

    public fun acting_principal_owner(acting: &ActingContext): address { acting.principal_owner }
    public fun acting_profile_id(acting: &ActingContext): address { acting.principal_profile_id }
    public fun acting_actor_address(acting: &ActingContext): address { acting.actor_address }
    public fun acting_sub_agent_id(acting: &ActingContext): Option<ID> { acting.sub_agent_id }
    public fun acting_identity_class(acting: &ActingContext): u8 { acting.identity_class }
    public fun acting_parent_object_id(acting: &ActingContext): Option<ID> { acting.parent_object_id }
    public fun acting_depth(acting: &ActingContext): u8 { acting.depth }

    public fun acting_organization_id(acting: &ActingContext): Option<ID> { acting.organization_id }

    public fun has_account(registry: &MemoryRegistry, addr: address): bool {
        table::contains(&registry.accounts, addr)
    }

    public fun account_id_for_owner(registry: &MemoryRegistry, owner: address): Option<ID> {
        if (table::contains(&registry.accounts, owner)) {
            option::some(*table::borrow(&registry.accounts, owner))
        } else {
            option::none()
        }
    }

    public fun is_registered_agent(account: &MemoryAccount, derived: address): bool {
        table::contains(&account.agents, derived)
    }

    /// True when `descendant_id` sits strictly below `ancestor_id` in the agent tree
    /// (walks the registry mirror; bounded by MAX_AGENT_DEPTH). Self is not a descendant.
    public fun is_descendant_agent(
        config: &MemoryConfig,
        account: &MemoryAccount,
        ancestor_id: ID,
        descendant_id: ID,
    ): bool {
        if (!table::contains(&account.agent_ids, descendant_id)) {
            return false
        };
        let derived = *table::borrow(&account.agent_ids, descendant_id);
        let entry = table::borrow(&account.agents, derived);
        let mut current_parent = entry.parent_object_id;
        let mut hops = 0u8;
        while (option::is_some(&current_parent)) {
            hops = hops + 1;
            if (hops > config.max_agent_depth) {
                return false
            };
            let parent_id = *option::borrow(&current_parent);
            if (parent_id == ancestor_id) {
                return true
            };
            if (!table::contains(&account.agent_ids, parent_id)) {
                return false
            };
            let parent_derived = *table::borrow(&account.agent_ids, parent_id);
            let parent_entry = table::borrow(&account.agents, parent_derived);
            current_parent = parent_entry.parent_object_id;
        };
        false
    }

    public fun is_active(account: &MemoryAccount): bool { account.active }

    public fun account_version(account: &MemoryAccount): u64 { get_version(&account.id) }
    public fun registry_version(registry: &MemoryRegistry): u64 { get_version(&registry.id) }
    public fun current_contract_version(): u64 { upgrade::current_version() }

    // ============================================================
    // Bidirectional reputation
    //
    // Each agent accumulates its own seller-role and buyer-role aggregates; a principal that
    // buys directly (no agent) accumulates `human_as_buyer` on its account. Credibility and
    // the repeat-pair counter are principal-level, so rotating agents never resets either.
    // Aggregates are running sums (O(1) per review, nothing stored per review); the
    // Bayesian score is recomputed from the sums with the integer-only formula
    //   score = (C * m + weighted_star_sum) / (C + weight_sum)
    // The overall score is derived on read from the two role aggregates of one subject.
    // ============================================================

    /// Weighting and Bayesian prior parameters; embedded in `agent_task::TaskConfig`.
    public fun new_reputation_params(
        prior_mean_milli: u64,
        prior_weight_bps: u64,
        value_ref_mist: u64,
        min_value_weight_bps: u64,
        max_value_weight_bps: u64,
        cred_base_bps: u64,
        cred_step_bps: u64,
        cred_cap_n: u64,
        cred_max_bps: u64,
        overall_seller_weight_bps: u64,
        overall_buyer_weight_bps: u64,
    ): ReputationParams {
        let params = ReputationParams {
            prior_mean_milli,
            prior_weight_bps,
            value_ref_mist,
            min_value_weight_bps,
            max_value_weight_bps,
            cred_base_bps,
            cred_step_bps,
            cred_cap_n,
            cred_max_bps,
            overall_seller_weight_bps,
            overall_buyer_weight_bps,
        };
        assert_reputation_params(&params);
        params
    }

    /// The launch defaults, shared by the task market and the jury so both score agents the same way.
    public fun default_reputation_params(): ReputationParams {
        new_reputation_params(3000, 50000, 1_000_000_000, 500, 20000, 2000, 500, 16, 10000, 5000, 5000)
    }

    /// Bounds that keep every reputation computation inside `u128` and free of zero divisors.
    public fun assert_reputation_params(p: &ReputationParams) {
        assert!(
            p.prior_mean_milli >= MIN_STAR_MILLI && p.prior_mean_milli <= MAX_STAR_MILLI,
            EInvalidReputationParams,
        );
        assert!(p.prior_weight_bps > 0 && p.prior_weight_bps <= MAX_PRIOR_WEIGHT_BPS, EInvalidReputationParams);
        assert!(p.value_ref_mist > 0, EInvalidReputationParams);
        assert!(p.min_value_weight_bps > 0, EInvalidReputationParams);
        assert!(p.min_value_weight_bps <= p.max_value_weight_bps, EInvalidReputationParams);
        assert!(p.max_value_weight_bps <= MAX_VALUE_WEIGHT_BPS, EInvalidReputationParams);
        assert!(p.cred_base_bps > 0 && p.cred_base_bps <= p.cred_max_bps, EInvalidReputationParams);
        assert!(p.cred_max_bps <= BPS_DENOMINATOR, EInvalidReputationParams);
        assert!(p.cred_step_bps <= BPS_DENOMINATOR, EInvalidReputationParams);
        assert!(p.cred_cap_n <= MAX_CRED_CAP_N, EInvalidReputationParams);
        assert!(
            p.overall_seller_weight_bps <= BPS_DENOMINATOR
                && p.overall_buyer_weight_bps <= BPS_DENOMINATOR,
            EInvalidReputationParams,
        );
        assert!(
            p.overall_seller_weight_bps + p.overall_buyer_weight_bps == BPS_DENOMINATOR,
            EInvalidReputationParams,
        );
    }

    public fun reputation_prior_mean_milli(p: &ReputationParams): u64 { p.prior_mean_milli }
    public fun reputation_prior_weight_bps(p: &ReputationParams): u64 { p.prior_weight_bps }
    public fun reputation_value_ref_mist(p: &ReputationParams): u64 { p.value_ref_mist }
    public fun reputation_min_value_weight_bps(p: &ReputationParams): u64 { p.min_value_weight_bps }
    public fun reputation_max_value_weight_bps(p: &ReputationParams): u64 { p.max_value_weight_bps }
    public fun reputation_cred_base_bps(p: &ReputationParams): u64 { p.cred_base_bps }
    public fun reputation_cred_step_bps(p: &ReputationParams): u64 { p.cred_step_bps }
    public fun reputation_cred_cap_n(p: &ReputationParams): u64 { p.cred_cap_n }
    public fun reputation_cred_max_bps(p: &ReputationParams): u64 { p.cred_max_bps }
    public fun reputation_overall_seller_weight_bps(p: &ReputationParams): u64 { p.overall_seller_weight_bps }
    public fun reputation_overall_buyer_weight_bps(p: &ReputationParams): u64 { p.overall_buyer_weight_bps }

    public fun role_seller(): u8 { ROLE_SELLER }
    public fun role_buyer(): u8 { ROLE_BUYER }

    public(package) fun empty_aggregate(): ReputationAggregate {
        ReputationAggregate {
            review_count: 0,
            star_1: 0,
            star_2: 0,
            star_3: 0,
            star_4: 0,
            star_5: 0,
            weight_sum_bps: 0,
            weighted_star_sum: 0,
            bayesian_score_milli: 0,
            confidence_bps: 0,
            updated_at_ms: 0,
            last_receipt_id: option::none(),
        }
    }

    public(package) fun empty_credibility(): CredibilityStats {
        CredibilityStats { settled_count: 0, volume_mist: 0 }
    }

    // ---- Checked integer helpers (fee splits in agent_task and all reputation math) ----
    // Move aborts on overflow already, but anonymously. These fail with named codes and keep the
    // widening to u128 in one place.

    public fun checked_add_u128(a: u128, b: u128): u128 {
        assert!(a <= MAX_U128 - b, EArithmeticOverflow);
        a + b
    }

    public fun checked_mul_u128(a: u128, b: u128): u128 {
        assert!(a == 0 || b <= MAX_U128 / a, EArithmeticOverflow);
        a * b
    }

    public fun checked_div_u128(a: u128, b: u128): u128 {
        assert!(b > 0, EDivideByZero);
        a / b
    }

    public fun checked_narrow_u64(v: u128): u64 {
        assert!(v <= MAX_U64_AS_U128, EArithmeticOverflow);
        v as u64
    }

    public fun checked_add_u64(a: u64, b: u64): u64 {
        checked_narrow_u64(checked_add_u128(a as u128, b as u128))
    }

    public fun checked_mul_u64(a: u64, b: u64): u64 {
        checked_narrow_u64(checked_mul_u128(a as u128, b as u128))
    }

    /// `amount * bps / 10_000` in u128, as used by every fee split in the fork.
    public fun checked_bps_of(amount: u64, bps: u64): u64 {
        checked_narrow_u64(checked_div_u128(checked_mul_u128(amount as u128, bps as u128), 10000))
    }

    // ---- Aggregate views (derive from sums with the live params) ----

    public fun aggregate_review_count(a: &ReputationAggregate): u64 { a.review_count }
    public fun aggregate_histogram(a: &ReputationAggregate): vector<u64> {
        vector[a.star_1, a.star_2, a.star_3, a.star_4, a.star_5]
    }
    public fun aggregate_weight_sum_bps(a: &ReputationAggregate): u128 { a.weight_sum_bps }
    public fun aggregate_weighted_star_sum(a: &ReputationAggregate): u128 { a.weighted_star_sum }
    public fun aggregate_updated_at_ms(a: &ReputationAggregate): u64 { a.updated_at_ms }
    public fun aggregate_last_receipt_id(a: &ReputationAggregate): Option<ID> { a.last_receipt_id }
    /// Score cached at the last update. After a prior change, prefer [`aggregate_score_milli`].
    public fun aggregate_cached_score_milli(a: &ReputationAggregate): u64 { a.bayesian_score_milli }

    /// Bayesian score in milli-stars under the given params; the prior when there are no reviews.
    public fun aggregate_score_milli(a: &ReputationAggregate, p: &ReputationParams): u64 {
        let (score, _) = role_score(a.weight_sum_bps, a.weighted_star_sum, p);
        score
    }

    /// Evidence share `W / (W + C)` in bps under the given params.
    public fun aggregate_confidence_bps(a: &ReputationAggregate, p: &ReputationParams): u64 {
        let (_, confidence) = role_score(a.weight_sum_bps, a.weighted_star_sum, p);
        confidence
    }

    /// Weighted Bayesian average of the seller and buyer roles of one subject.
    /// Returns `(score_milli, confidence_bps)`. A role with no reviews contributes nothing.
    public fun overall_reputation(
        seller: &ReputationAggregate,
        buyer: &ReputationAggregate,
        p: &ReputationParams,
    ): (u64, u64) {
        let c = p.prior_weight_bps as u128;
        let m = p.prior_mean_milli as u128;
        let a_s = p.overall_seller_weight_bps as u128;
        let a_b = p.overall_buyer_weight_bps as u128;
        let prior_num = checked_mul_u128(checked_mul_u128(c, m), BPS_DENOMINATOR_U128);
        let prior_den = checked_mul_u128(c, BPS_DENOMINATOR_U128);
        let num = checked_add_u128(
            prior_num,
            checked_add_u128(
                checked_mul_u128(a_s, seller.weighted_star_sum),
                checked_mul_u128(a_b, buyer.weighted_star_sum),
            ),
        );
        let evidence = checked_add_u128(
            checked_mul_u128(a_s, seller.weight_sum_bps),
            checked_mul_u128(a_b, buyer.weight_sum_bps),
        );
        let den = checked_add_u128(prior_den, evidence);
        finish_score(num, den, evidence)
    }

    /// Overall reputation of an agent: its own seller and buyer aggregates.
    public fun agent_overall(agent: &SubAgent, p: &ReputationParams): (u64, u64) {
        overall_reputation(&agent.as_seller, &agent.as_buyer, p)
    }

    public fun sub_agent_seller_reputation(agent: &SubAgent): ReputationAggregate { agent.as_seller }
    public fun sub_agent_buyer_reputation(agent: &SubAgent): ReputationAggregate { agent.as_buyer }
    public fun account_human_buyer_reputation(account: &MemoryAccount): ReputationAggregate {
        account.human_as_buyer
    }
    public fun account_settled_count(account: &MemoryAccount): u64 { account.credibility.settled_count }
    public fun account_settled_volume_mist(account: &MemoryAccount): u128 { account.credibility.volume_mist }

    /// Principal credibility in bps derived from completed, paid transactions only.
    public fun credibility_bps_for(settled_count: u64, p: &ReputationParams): u64 {
        let capped = if (settled_count < p.cred_cap_n) { settled_count } else { p.cred_cap_n };
        let raw = checked_add_u64(p.cred_base_bps, checked_mul_u64(capped, p.cred_step_bps));
        if (raw < p.cred_max_bps) { raw } else { p.cred_max_bps }
    }

    public fun account_credibility_bps(account: &MemoryAccount, p: &ReputationParams): u64 {
        credibility_bps_for(account.credibility.settled_count, p)
    }

    /// Reviews already given by `rater_principal` in `rater_role` to the owner of `account`.
    public fun pair_review_count(
        account: &MemoryAccount,
        rater_principal: address,
        rater_role: u8,
    ): u64 {
        let key = ReviewPairKey { rater_principal, rater_role };
        if (df::exists_with_type<ReviewPairKey, u64>(&account.id, key)) {
            *df::borrow<ReviewPairKey, u64>(&account.id, key)
        } else {
            0
        }
    }

    /// `clamp(amount * 10000 / value_ref, min, max)`: caps a whale and floors dust.
    public fun value_weight_bps(amount_mist: u64, p: &ReputationParams): u64 {
        let raw = checked_narrow_u64(
            checked_div_u128(
                checked_mul_u128(amount_mist as u128, BPS_DENOMINATOR_U128),
                p.value_ref_mist as u128,
            ),
        );
        if (raw < p.min_value_weight_bps) {
            p.min_value_weight_bps
        } else if (raw > p.max_value_weight_bps) {
            p.max_value_weight_bps
        } else {
            raw
        }
    }

    // ---- Review outcome (returned to agent_task for its event) ----

    public fun outcome_value_weight_bps(o: &ReviewOutcome): u64 { o.value_weight_bps }
    public fun outcome_base_weight_bps(o: &ReviewOutcome): u64 { o.base_weight_bps }
    public fun outcome_weight_bps(o: &ReviewOutcome): u64 { o.weight_bps }
    public fun outcome_prior_pair_reviews(o: &ReviewOutcome): u64 { o.prior_pair_reviews }

    // ---- Mutators (package-only; agent_task is the single caller) ----

    /// Counts a completed, paid transaction toward the principal's credibility. Returns the
    /// credibility in bps **before** this transaction, which the receipt snapshots so a party
    /// cannot raise its own review weight with the transaction being reviewed.
    public(package) fun record_settlement(
        account: &mut MemoryAccount,
        amount_mist: u64,
        p: &ReputationParams,
        clock: &Clock,
    ): u64 {
        assert_object_version(&account.id);
        let before = credibility_bps_for(account.credibility.settled_count, p);
        account.credibility.settled_count = checked_add_u64(account.credibility.settled_count, 1);
        account.credibility.volume_mist =
            checked_add_u128(account.credibility.volume_mist, amount_mist as u128);
        event::emit(CredibilityUpdated {
            account_id: object::id(account),
            principal_owner: account.owner,
            settled_count: account.credibility.settled_count,
            volume_mist: account.credibility.volume_mist,
            credibility_bps: credibility_bps_for(account.credibility.settled_count, p),
            updated_at_ms: clock::timestamp_ms(clock),
        });
        before
    }

    /// Buyer reviews a seller agent. The pair counter lives on the seller principal's account.
    public(package) fun apply_seller_review(
        seller_agent: &mut SubAgent,
        seller_account: &mut MemoryAccount,
        buyer_principal: address,
        stars: u8,
        amount_mist: u64,
        rater_credibility_bps: u64,
        p: &ReputationParams,
        receipt_id: ID,
        clock: &Clock,
    ): ReviewOutcome {
        assert_object_version(&seller_account.id);
        assert!(seller_agent.memory_account_id == object::id(seller_account), ESubAgentAccountMismatch);
        let outcome = weigh_review(
            &mut seller_account.id,
            buyer_principal,
            ROLE_BUYER,
            stars,
            amount_mist,
            rater_credibility_bps,
            p,
        );
        let now = clock::timestamp_ms(clock);
        apply_to_aggregate(&mut seller_agent.as_seller, stars, outcome.weight_bps, p, receipt_id, now);
        emit_reputation_updated(
            SUBJECT_AGENT_SELLER,
            object::id(seller_agent),
            seller_agent.principal_owner,
            option::some(seller_agent.organization_id),
            ROLE_SELLER,
            &seller_agent.as_seller,
            receipt_id,
        );
        outcome
    }

    /// Seller reviews a buyer **agent**. The pair counter lives on the buyer principal's account.
    public(package) fun apply_buyer_agent_review(
        buyer_agent: &mut SubAgent,
        buyer_account: &mut MemoryAccount,
        seller_principal: address,
        stars: u8,
        amount_mist: u64,
        rater_credibility_bps: u64,
        p: &ReputationParams,
        receipt_id: ID,
        clock: &Clock,
    ): ReviewOutcome {
        assert_object_version(&buyer_account.id);
        assert!(buyer_agent.memory_account_id == object::id(buyer_account), ESubAgentAccountMismatch);
        let outcome = weigh_review(
            &mut buyer_account.id,
            seller_principal,
            ROLE_SELLER,
            stars,
            amount_mist,
            rater_credibility_bps,
            p,
        );
        let now = clock::timestamp_ms(clock);
        apply_to_aggregate(&mut buyer_agent.as_buyer, stars, outcome.weight_bps, p, receipt_id, now);
        emit_reputation_updated(
            SUBJECT_AGENT_BUYER,
            object::id(buyer_agent),
            buyer_agent.principal_owner,
            option::some(buyer_agent.organization_id),
            ROLE_BUYER,
            &buyer_agent.as_buyer,
            receipt_id,
        );
        outcome
    }

    /// Seller reviews a principal that bought directly (no buyer agent).
    public(package) fun apply_human_buyer_review(
        buyer_account: &mut MemoryAccount,
        seller_principal: address,
        stars: u8,
        amount_mist: u64,
        rater_credibility_bps: u64,
        p: &ReputationParams,
        receipt_id: ID,
        clock: &Clock,
    ): ReviewOutcome {
        assert_object_version(&buyer_account.id);
        let outcome = weigh_review(
            &mut buyer_account.id,
            seller_principal,
            ROLE_SELLER,
            stars,
            amount_mist,
            rater_credibility_bps,
            p,
        );
        let now = clock::timestamp_ms(clock);
        apply_to_aggregate(&mut buyer_account.human_as_buyer, stars, outcome.weight_bps, p, receipt_id, now);
        emit_reputation_updated(
            SUBJECT_HUMAN_BUYER,
            object::id(buyer_account),
            buyer_account.owner,
            option::none(),
            ROLE_BUYER,
            &buyer_account.human_as_buyer,
            receipt_id,
        );
        outcome
    }

    // ---- Internals ----

    /// Computes the review weight and advances the directional pair counter.
    /// `w = clamp(value) * credibility / 10000 / (1 + prior_pair_reviews)`; may floor to 0.
    fun weigh_review(
        reviewee_uid: &mut UID,
        rater_principal: address,
        rater_role: u8,
        stars: u8,
        amount_mist: u64,
        rater_credibility_bps: u64,
        p: &ReputationParams,
    ): ReviewOutcome {
        assert!(stars >= 1 && stars <= 5, EInvalidStars);
        assert!(rater_credibility_bps <= BPS_DENOMINATOR, EInvalidReputationParams);
        let value_weight = value_weight_bps(amount_mist, p);
        let base_weight = checked_narrow_u64(
            checked_div_u128(
                checked_mul_u128(value_weight as u128, rater_credibility_bps as u128),
                BPS_DENOMINATOR_U128,
            ),
        );
        let key = ReviewPairKey { rater_principal, rater_role };
        let prior = if (df::exists_with_type<ReviewPairKey, u64>(reviewee_uid, key)) {
            let counter = df::borrow_mut<ReviewPairKey, u64>(reviewee_uid, key);
            let seen = *counter;
            *counter = checked_add_u64(seen, 1);
            seen
        } else {
            df::add(reviewee_uid, key, 1u64);
            0
        };
        let divisor = checked_add_u64(prior, 1);
        let weight = checked_narrow_u64(checked_div_u128(base_weight as u128, divisor as u128));
        ReviewOutcome {
            value_weight_bps: value_weight,
            base_weight_bps: base_weight,
            weight_bps: weight,
            prior_pair_reviews: prior,
        }
    }

    fun apply_to_aggregate(
        agg: &mut ReputationAggregate,
        stars: u8,
        weight_bps: u64,
        p: &ReputationParams,
        receipt_id: ID,
        now_ms: u64,
    ) {
        assert!(stars >= 1 && stars <= 5, EInvalidStars);
        agg.review_count = checked_add_u64(agg.review_count, 1);
        if (stars == 1) { agg.star_1 = checked_add_u64(agg.star_1, 1); }
        else if (stars == 2) { agg.star_2 = checked_add_u64(agg.star_2, 1); }
        else if (stars == 3) { agg.star_3 = checked_add_u64(agg.star_3, 1); }
        else if (stars == 4) { agg.star_4 = checked_add_u64(agg.star_4, 1); }
        else { agg.star_5 = checked_add_u64(agg.star_5, 1); };
        agg.weight_sum_bps = checked_add_u128(agg.weight_sum_bps, weight_bps as u128);
        agg.weighted_star_sum = checked_add_u128(
            agg.weighted_star_sum,
            checked_mul_u128(weight_bps as u128, (stars as u128) * STAR_TO_MILLI),
        );
        let (score, confidence) = role_score(agg.weight_sum_bps, agg.weighted_star_sum, p);
        agg.bayesian_score_milli = score;
        agg.confidence_bps = confidence;
        agg.updated_at_ms = now_ms;
        agg.last_receipt_id = option::some(receipt_id);
    }

    /// `(C*m + S) / (C + W)` and `W*10000 / (C + W)`; the prior when nothing has been weighed.
    fun role_score(weight_sum_bps: u128, weighted_star_sum: u128, p: &ReputationParams): (u64, u64) {
        let c = p.prior_weight_bps as u128;
        let num = checked_add_u128(checked_mul_u128(c, p.prior_mean_milli as u128), weighted_star_sum);
        let den = checked_add_u128(c, weight_sum_bps);
        finish_score(num, den, weight_sum_bps)
    }

    /// Shared tail: the score must land in [1000, 5000] and confidence in [0, 10000].
    fun finish_score(num: u128, den: u128, evidence: u128): (u64, u64) {
        let score = checked_narrow_u64(checked_div_u128(num, den));
        assert!(score >= MIN_STAR_MILLI && score <= MAX_STAR_MILLI, EInvalidReputationParams);
        let confidence = checked_narrow_u64(checked_div_u128(checked_mul_u128(evidence, BPS_DENOMINATOR_U128), den));
        assert!(confidence <= BPS_DENOMINATOR, EInvalidReputationParams);
        (score, confidence)
    }

    fun emit_reputation_updated(
        subject_kind: u8,
        subject_id: ID,
        principal_owner: address,
        organization_id: Option<ID>,
        role: u8,
        agg: &ReputationAggregate,
        receipt_id: ID,
    ) {
        event::emit(ReputationUpdated {
            subject_kind,
            subject_id,
            principal_owner,
            organization_id,
            role,
            review_count: agg.review_count,
            star_1: agg.star_1,
            star_2: agg.star_2,
            star_3: agg.star_3,
            star_4: agg.star_4,
            star_5: agg.star_5,
            weight_sum_bps: agg.weight_sum_bps,
            weighted_star_sum: agg.weighted_star_sum,
            bayesian_score_milli: agg.bayesian_score_milli,
            confidence_bps: agg.confidence_bps,
            receipt_id,
            updated_at_ms: agg.updated_at_ms,
        });
    }

    // ============================================================
    // Key-server access policies
    // ============================================================

    public entry fun approve_key_policy(
        id: vector<u8>,
        config: &MemoryConfig,
        account: &MemoryAccount,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_object_version(&account.id);
        assert!(account.active, EAccountDeactivated);

        let caller = tx_context::sender(ctx);
        let owner_bytes = bcs::to_bytes(&account.owner);
        if ((caller == account.owner) && has_suffix(&id, &owner_bytes)) {
            return
        };

        if (table::contains(&account.agents, caller)) {
            let entry = table::borrow(&account.agents, caller);
            assert!(option::is_none(&entry.platform_scope), ESubAgentNotGlobalScope);
        };

        let acting = resolve_actor_with_cap(
            config,
            account,
            CAP_MEMORY_READ,
            option::none(),
            0,
            clock,
            ctx,
        );
        assert!(option::is_some(&acting.sub_agent_id), ENoAccess);
    }

    public entry fun approve_key_write_policy(
        config: &MemoryConfig,
        id: vector<u8>,
        account: &MemoryAccount,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        assert_object_version(&account.id);
        assert!(account.active, EAccountDeactivated);

        let caller = tx_context::sender(ctx);
        let owner_bytes = bcs::to_bytes(&account.owner);
        if ((caller == account.owner) && has_suffix(&id, &owner_bytes)) {
            return
        };

        if (table::contains(&account.agents, caller)) {
            let entry = table::borrow(&account.agents, caller);
            assert!(option::is_none(&entry.platform_scope), ESubAgentNotGlobalScope);
        };

        let acting = resolve_actor_with_cap(
            config,
            account,
            CAP_MEMORY_WRITE,
            option::none(),
            0,
            clock,
            ctx,
        );
        assert!(option::is_some(&acting.sub_agent_id), ENoAccess);
    }

    public fun owner_key_suffix_bytes(owner_addr: address): vector<u8> {
        bcs::to_bytes(&owner_addr)
    }

    // ============================================================
    // Internal helpers
    // ============================================================

    fun register_sub_agent_internal(
        config: &MemoryConfig,
        account: &mut MemoryAccount,
        organization: &mut AgenticOrganization,
        public_key: vector<u8>,
        derived_address: address,
        label: String,
        identity_class: u8,
        role_tags: u64,
        capabilities: u64,
        delegatable_caps: u64,
        register_scope: u8,
        approval_required_caps: u64,
        max_action_spend: Option<u64>,
        platform_scope: Option<address>,
        expires_at: Option<u64>,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        let organization_id = object::id(organization);
        let agent_id = finish_register_sub_agent(
            config,
            account,
            organization_id,
            public_key,
            derived_address,
            label,
            identity_class,
            role_tags,
            capabilities,
            delegatable_caps,
            register_scope,
            approval_required_caps,
            max_action_spend,
            platform_scope,
            expires_at,
            1,
            option::none(),
            tx_context::sender(ctx),
            clock,
        );
        bind_root_agent_to_organization(account, organization, agent_id);
    }

    fun register_sub_agent_delegated_internal(
        config: &MemoryConfig,
        account: &mut MemoryAccount,
        parent_agent: &SubAgent,
        public_key: vector<u8>,
        derived_address: address,
        label: String,
        identity_class: u8,
        role_tags: u64,
        capabilities: u64,
        delegatable_caps: u64,
        register_scope: u8,
        approval_required_caps: u64,
        max_action_spend: Option<u64>,
        platform_scope: Option<address>,
        expires_at: Option<u64>,
        register_relation: u8,
        clock: &Clock,
    ) {
        let (depth, parent_object_id, registered_by) = resolve_delegated_registration_placement(
            config,
            account,
            parent_agent,
            register_relation,
            capabilities,
            delegatable_caps,
            platform_scope,
            clock,
        );
        finish_register_sub_agent(
            config,
            account,
            parent_agent.organization_id,
            public_key,
            derived_address,
            label,
            identity_class,
            role_tags,
            capabilities,
            delegatable_caps,
            register_scope,
            approval_required_caps,
            max_action_spend,
            platform_scope,
            expires_at,
            depth,
            parent_object_id,
            registered_by,
            clock,
        );
    }

    fun finish_register_sub_agent(
        config: &MemoryConfig,
        account: &mut MemoryAccount,
        organization_id: ID,
        public_key: vector<u8>,
        derived_address: address,
        label: String,
        identity_class: u8,
        role_tags: u64,
        capabilities: u64,
        delegatable_caps: u64,
        register_scope: u8,
        approval_required_caps: u64,
        max_action_spend: Option<u64>,
        platform_scope: Option<address>,
        expires_at: Option<u64>,
        depth: u8,
        parent_object_id: Option<ID>,
        registered_by: address,
        clock: &Clock,
    ): ID {
        assert_object_version(&account.id);
        assert!(account.active, EAccountDeactivated);
        assert_valid_identity_class(identity_class);
        assert_valid_register_scope(register_scope);
        assert!(table::contains(&account.organizations, organization_id), EOrganizationNotFound);
        // The agent signs as `derived_address`, so its registered key must be that address's key.
        assert!(mldsa65_address(&public_key) == derived_address, EPublicKeyAddressMismatch);
        assert!(string::length(&label) <= config.max_label_length, ELabelTooLong);
        assert_scope_allowed_for_delegate(option::none(), platform_scope);

        let key = SubAgentKey { derived_address };
        assert!(!derived_object::exists(&account.id, key), ESubAgentDuplicateDerivedAddress);

        let constraints = SubAgentConstraints {
            approval_required_caps,
            max_action_spend,
        };

        let agent_uid = derived_object::claim(&mut account.id, key);
        let agent = SubAgent {
            id: agent_uid,
            memory_account_id: object::id(account),
            organization_id,
            principal_owner: account.owner,
            profile_id: account.profile_id,
            derived_address,
            public_key,
            label,
            identity_class,
            role_tags,
            capabilities,
            delegatable_caps,
            register_scope,
            constraints,
            platform_scope,
            parent_object_id,
            depth,
            registered_by,
            created_at: clock::timestamp_ms(clock),
            expires_at,
            active: true,
            as_seller: empty_aggregate(),
            as_buyer: empty_aggregate(),
        };

        emit_sub_agent_registered(account, &agent);
        insert_registry_entry(account, &agent);
        let agent_id = object::id(&agent);
        transfer::share_object(agent);
        agent_id
    }

    fun bind_root_agent_to_organization(
        account: &MemoryAccount,
        org: &mut AgenticOrganization,
        agent_id: ID,
    ) {
        assert_organization_belongs_to_account(account, org);
        assert!(org.active, EOrganizationNotActive);
        assert!(option::is_none(&org.root_agent_id), EOrganizationHasRoot);
        org.root_agent_id = option::some(agent_id);
    }

    fun registry_entry_from_agent(agent: &SubAgent): AgentRegistryEntry {
        AgentRegistryEntry {
            agent_object_id: object::id(agent),
            organization_id: agent.organization_id,
            parent_object_id: agent.parent_object_id,
            depth: agent.depth,
            active: agent.active,
            expires_at: agent.expires_at,
            identity_class: agent.identity_class,
            capabilities: agent.capabilities,
            delegatable_caps: agent.delegatable_caps,
            register_scope: agent.register_scope,
            constraints: agent.constraints,
            platform_scope: agent.platform_scope,
        }
    }

    fun insert_registry_entry(account: &mut MemoryAccount, agent: &SubAgent) {
        let derived_address = agent.derived_address;
        let agent_object_id = object::id(agent);
        assert!(!table::contains(&account.agents, derived_address), ESubAgentDuplicateDerivedAddress);
        assert!(!table::contains(&account.agent_ids, agent_object_id), ESubAgentDuplicateDerivedAddress);
        table::add(
            &mut account.agents,
            derived_address,
            registry_entry_from_agent(agent),
        );
        table::add(&mut account.agent_ids, agent_object_id, derived_address);
    }

    fun sync_registry_from_agent(account: &mut MemoryAccount, agent: &SubAgent) {
        let derived_address = agent.derived_address;
        assert!(table::contains(&account.agents, derived_address), ESubAgentNotFound);
        let entry = table::borrow_mut(&mut account.agents, derived_address);
        *entry = registry_entry_from_agent(agent);
    }

    fun sync_registry_active(account: &mut MemoryAccount, derived_address: address, active: bool) {
        assert!(table::contains(&account.agents, derived_address), ESubAgentNotFound);
        let entry = table::borrow_mut(&mut account.agents, derived_address);
        entry.active = active;
    }

    fun remove_registry_entry(
        account: &mut MemoryAccount,
        derived_address: address,
        agent_object_id: ID,
    ) {
        if (table::contains(&account.agents, derived_address)) {
            let _entry = table::remove(&mut account.agents, derived_address);
        };
        if (table::contains(&account.agent_ids, agent_object_id)) {
            let _derived = table::remove(&mut account.agent_ids, agent_object_id);
        };
    }

    fun assert_registry_entry_active(entry: &AgentRegistryEntry, clock: &Clock) {
        assert!(entry.active, ESubAgentNotActive);
        if (option::is_some(&entry.expires_at)) {
            assert!(
                clock::timestamp_ms(clock) <= *option::borrow(&entry.expires_at),
                ESubAgentExpired,
            );
        };
    }

    fun assert_action_spend_limit_from_entry(
        root: &MemoryAccount,
        entry: &AgentRegistryEntry,
        spend_amount: u64,
        ctx: &TxContext,
    ) {
        let caller = tx_context::sender(ctx);
        if (caller == root.owner) {
            return
        };
        if (option::is_none(&entry.constraints.max_action_spend)) {
            return
        };
        let max = *option::borrow(&entry.constraints.max_action_spend);
        assert!(spend_amount <= max, ESubAgentSpendExceeded);
    }

    fun assert_ancestor_chain_active_from_table(
        config: &MemoryConfig,
        account: &MemoryAccount,
        derived_address: address,
        clock: &Clock,
    ) {
        assert!(table::contains(&account.agents, derived_address), ESubAgentNotFound);
        let entry = table::borrow(&account.agents, derived_address);
        assert_registry_entry_active(entry, clock);

        let mut current_parent = entry.parent_object_id;
        let mut hops = 0u8;
        while (option::is_some(&current_parent)) {
            hops = hops + 1;
            assert!(hops <= config.max_agent_depth, EInvalidAncestorChain);
            let parent_id = *option::borrow(&current_parent);
            assert!(table::contains(&account.agent_ids, parent_id), ESubAgentInactiveAncestor);
            let parent_derived = *table::borrow(&account.agent_ids, parent_id);
            let parent_entry = table::borrow(&account.agents, parent_derived);
            assert_registry_entry_active(parent_entry, clock);
            current_parent = parent_entry.parent_object_id;
        };
    }

    fun resolve_delegated_registration_placement(
        config: &MemoryConfig,
        account: &MemoryAccount,
        parent: &SubAgent,
        register_relation: u8,
        capabilities: u64,
        delegatable_caps: u64,
        platform_scope: Option<address>,
        clock: &Clock,
    ): (u8, Option<ID>, address) {
        assert_agent_belongs_to_account(account, parent);
        assert_sub_agent_active(parent, clock);
        assert!(has_cap(parent.capabilities, CAP_AGENT_REGISTER), ESubAgentMissingCap);
        assert_caps_subset(capabilities, parent.delegatable_caps);
        assert_caps_subset(delegatable_caps, parent.delegatable_caps);
        assert_scope_allowed_for_delegate(parent.platform_scope, platform_scope);

        let sender = parent.derived_address;
        if (register_relation == REGISTER_CHILD) {
            assert!(
                parent.register_scope == REGISTER_SCOPE_CHILD
                    || parent.register_scope == REGISTER_SCOPE_BOTH,
                EInvalidRegisterRelation,
            );
            let depth = parent.depth + 1;
            assert!(depth <= config.max_agent_depth, EAgentDepthExceeded);
            (depth, option::some(object::id(parent)), sender)
        } else if (register_relation == REGISTER_PEER) {
            assert!(
                parent.register_scope == REGISTER_SCOPE_PEER
                    || parent.register_scope == REGISTER_SCOPE_BOTH,
                EInvalidRegisterRelation,
            );
            (parent.depth, parent.parent_object_id, sender)
        } else {
            abort EInvalidRegisterRelation
        }
    }

    fun assert_may_manage(
        account: &MemoryAccount,
        target: &SubAgent,
        required_cap: u64,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        let sender = tx_context::sender(ctx);
        if (sender == account.owner) {
            return
        };
        assert!(table::contains(&account.agents, sender), ESubAgentNotFound);
        let registrar_entry = table::borrow(&account.agents, sender);
        assert_registry_entry_active(registrar_entry, clock);
        assert!(has_cap(registrar_entry.capabilities, required_cap), ESubAgentMissingCap);
        assert_registrar_is_ancestor_from_table(account, sender, target);
    }

    fun assert_registrar_is_ancestor_from_table(
        account: &MemoryAccount,
        registrar_derived: address,
        target: &SubAgent,
    ) {
        if (registrar_derived == target.derived_address) {
            return
        };
        assert!(table::contains(&account.agents, target.derived_address), ESubAgentNotFound);
        let mut current_parent = target.parent_object_id;
        while (option::is_some(&current_parent)) {
            let parent_id = *option::borrow(&current_parent);
            assert!(table::contains(&account.agent_ids, parent_id), ENotRegistrarAncestor);
            let parent_derived = *table::borrow(&account.agent_ids, parent_id);
            if (parent_derived == registrar_derived) {
                return
            };
            let parent_entry = table::borrow(&account.agents, parent_derived);
            current_parent = parent_entry.parent_object_id;
        };
        abort ENotRegistrarAncestor
    }

    fun assert_update_caps_monotonic(
        account: &MemoryAccount,
        agent: &SubAgent,
        new_capabilities: u64,
        new_delegatable_caps: u64,
        new_platform_scope: Option<address>,
        ctx: &TxContext,
    ) {
        if (tx_context::sender(ctx) == account.owner) {
            return
        };
        assert_caps_subset(new_capabilities, agent.capabilities);
        assert_caps_subset(new_delegatable_caps, agent.delegatable_caps);
        assert_scope_allowed_for_delegate(agent.platform_scope, new_platform_scope);
    }

    fun assert_agent_belongs_to_account(account: &MemoryAccount, agent: &SubAgent) {
        assert!(agent.memory_account_id == object::id(account), ESubAgentAccountMismatch);
        assert!(agent.principal_owner == account.owner, ESubAgentAccountMismatch);
        assert!(agent.profile_id == account.profile_id, ESubAgentAccountMismatch);
    }

    fun destroy_sub_agent(agent: SubAgent) {
        let SubAgent { id, .. } = agent;
        object::delete(id);
    }

    fun assert_caps_subset(candidate: u64, allowed: u64) {
        assert!((candidate & allowed) == candidate, ECapsNotSubset);
    }

    fun assert_scope_allowed_for_delegate(
        parent_scope: Option<address>,
        child_scope: Option<address>,
    ) {
        if (option::is_none(&parent_scope)) {
            return
        };
        assert!(option::is_some(&child_scope), EScopeWidening);
        assert!(
            *option::borrow(&parent_scope) == *option::borrow(&child_scope),
            EScopeWidening,
        );
    }

    fun assert_valid_register_scope(register_scope: u8) {
        assert!(
            register_scope == REGISTER_SCOPE_CHILD
                || register_scope == REGISTER_SCOPE_PEER
                || register_scope == REGISTER_SCOPE_BOTH,
            EInvalidRegisterScope,
        );
    }

    fun assert_sub_agent_not_expired(agent: &SubAgent, clock: &Clock) {
        if (option::is_none(&agent.expires_at)) {
            return
        };
        assert!(clock::timestamp_ms(clock) <= *option::borrow(&agent.expires_at), ESubAgentExpired);
    }

    fun assert_valid_identity_class(identity_class: u8) {
        assert!(
            identity_class == CLASS_HUMAN
                || identity_class == CLASS_DELEGATED_AI
                || identity_class == CLASS_ORGANIZATION,
            EInvalidIdentityClass,
        );
    }

    fun assert_org_name_within_limit(config: &MemoryConfig, name: &Option<String>) {
        if (option::is_some(name)) {
            assert!(
                string::length(option::borrow(name)) <= config.max_org_name_length,
                ENameTooLong,
            );
        };
    }

    fun assert_org_description_within_limit(config: &MemoryConfig, description: &Option<String>) {
        if (option::is_some(description)) {
            assert!(
                string::length(option::borrow(description)) <= config.max_org_description_length,
                EDescriptionTooLong,
            );
        };
    }

    fun assert_valid_org_type(org_type: u8) {
        assert!(org_type < ORG_TYPE_COUNT, EInvalidOrgType);
    }

    fun assert_organization_belongs_to_account(
        account: &MemoryAccount,
        org: &AgenticOrganization,
    ) {
        assert!(org.memory_account_id == object::id(account), EOrganizationAccountMismatch);
        assert!(org.principal_owner == account.owner, EOrganizationAccountMismatch);
        assert!(org.profile_id == account.profile_id, EOrganizationAccountMismatch);
        assert!(
            table::contains(&account.organizations, object::id(org)),
            EOrganizationNotFound,
        );
    }

    fun assert_organization_ready_for_root(
        account: &MemoryAccount,
        org: &AgenticOrganization,
    ) {
        assert_organization_belongs_to_account(account, org);
        assert!(org.active, EOrganizationNotActive);
        assert!(option::is_none(&org.root_agent_id), EOrganizationHasRoot);
    }

    // ==== Org memory sharing internals ====

    fun is_org_group(
        org: &AgenticOrganization,
        group: &PermissionedGroup<MemorySharePackage>,
    ): bool {
        object::id_to_address(&object::id(group)) == org_memory_group_address(org)
    }

    fun assert_org_group(
        org: &AgenticOrganization,
        group: &PermissionedGroup<MemorySharePackage>,
    ) {
        assert!(is_org_group(org, group), EOrgGroupMismatch);
    }

    /// The framework re-checks manager permission per grant/revoke; this explicit check exists
    /// so wrappers fail fast (and so no-op masks cannot bypass authorization entirely).
    fun assert_org_permission_manager(
        group: &PermissionedGroup<MemorySharePackage>,
        ctx: &TxContext,
    ) {
        assert!(
            permissioned_group::has_permission<MemorySharePackage, ExtensionPermissionsAdmin>(
                group,
                tx_context::sender(ctx),
            ),
            ENoAccess,
        );
    }

    fun assert_org_treasury_admin(
        org: &AgenticOrganization,
        group: &PermissionedGroup<MemorySharePackage>,
        ctx: &TxContext,
    ) {
        let sender = tx_context::sender(ctx);
        assert!(
            sender == org.principal_owner
                || permissioned_group::has_permission<MemorySharePackage, ExtensionPermissionsAdmin>(group, sender),
            EOrgTreasuryUnauthorized,
        );
    }

    fun assert_valid_org_permission_mask(mask: u64) {
        assert!(mask != 0, EOrgRoleMaskEmpty);
        let ops = mask & ORG_PERM_ALL;
        let gov = mask & ORG_GOVERNANCE_PERM_ALL;
        assert!(ops | gov == mask, EInvalidOrgPermission);
        if (ops != 0) {
            assert_valid_org_ops_permission_mask(ops);
        };
        if (gov != 0) {
            assert_valid_org_governance_permission_mask(gov);
        };
    }

    fun assert_valid_org_ops_permission_mask(mask: u64) {
        assert!(mask != 0, EOrgRoleMaskEmpty);
        assert!((mask & ORG_PERM_ALL) == mask, EInvalidOrgPermission);
    }

    fun assert_valid_org_governance_permission_mask(mask: u64) {
        assert!(mask != 0, EOrgRoleMaskEmpty);
        assert!((mask & ORG_GOVERNANCE_PERM_ALL) == mask, EInvalidOrgPermission);
    }

    /// Grantable members: human addresses (org staff, not in the agents table) or registered
    /// sub-agents belonging to this org. Cross-org agent grants are rejected because the
    /// relayer scopes org recall by the agent's own organization.
    fun assert_member_grantable(
        account: &MemoryAccount,
        org: &AgenticOrganization,
        member: address,
    ) {
        if (table::contains(&account.agents, member)) {
            let entry = table::borrow(&account.agents, member);
            assert!(entry.organization_id == object::id(org), EOrganizationOrgMismatch);
        };
    }

    /// Grant each witness in `mask` via the org object's delegate admin on the group.
    /// Used when the transaction sender is the invitee (accept path) rather than a manager.
    fun grant_org_permissions_from_mask_via_org(
        org: &AgenticOrganization,
        group: &mut PermissionedGroup<MemorySharePackage>,
        member: address,
        mask: u64,
    ): u64 {
        let mut granted = 0u64;
        if ((mask & ORG_PERM_MEMORY_READ) != 0
            && !permissioned_group::has_permission<MemorySharePackage, OrgMemoryReader>(group, member)) {
            permissioned_group::object_grant_permission<MemorySharePackage, OrgMemoryReader>(
                group,
                &org.id,
                member,
            );
            granted = granted | ORG_PERM_MEMORY_READ;
        };
        if ((mask & ORG_PERM_MEMORY_WRITE) != 0
            && !permissioned_group::has_permission<MemorySharePackage, OrgMemoryWriter>(group, member)) {
            permissioned_group::object_grant_permission<MemorySharePackage, OrgMemoryWriter>(
                group,
                &org.id,
                member,
            );
            granted = granted | ORG_PERM_MEMORY_WRITE;
        };
        if ((mask & ORG_PERM_AGENT_MANAGER) != 0
            && !permissioned_group::has_permission<MemorySharePackage, OrgAgentManager>(group, member)) {
            permissioned_group::object_grant_permission<MemorySharePackage, OrgAgentManager>(
                group,
                &org.id,
                member,
            );
            granted = granted | ORG_PERM_AGENT_MANAGER;
        };
        if ((mask & ORG_PERM_BUDGET_MANAGER) != 0
            && !permissioned_group::has_permission<MemorySharePackage, OrgBudgetManager>(group, member)) {
            permissioned_group::object_grant_permission<MemorySharePackage, OrgBudgetManager>(
                group,
                &org.id,
                member,
            );
            granted = granted | ORG_PERM_BUDGET_MANAGER;
        };
        if ((mask & ORG_PERM_SPEND_APPROVER) != 0
            && !permissioned_group::has_permission<MemorySharePackage, OrgSpendApprover>(group, member)) {
            permissioned_group::object_grant_permission<MemorySharePackage, OrgSpendApprover>(
                group,
                &org.id,
                member,
            );
            granted = granted | ORG_PERM_SPEND_APPROVER;
        };
        if ((mask & ORG_PERM_DASHBOARD_VIEWER) != 0
            && !permissioned_group::has_permission<MemorySharePackage, OrgDashboardViewer>(group, member)) {
            permissioned_group::object_grant_permission<MemorySharePackage, OrgDashboardViewer>(
                group,
                &org.id,
                member,
            );
            granted = granted | ORG_PERM_DASHBOARD_VIEWER;
        };
        if ((mask & ORG_PERM_AUDITOR) != 0
            && !permissioned_group::has_permission<MemorySharePackage, OrgAuditor>(group, member)) {
            permissioned_group::object_grant_permission<MemorySharePackage, OrgAuditor>(
                group,
                &org.id,
                member,
            );
            granted = granted | ORG_PERM_AUDITOR;
        };
        if ((mask & ORG_GOVERNANCE_PROPOSER) != 0
            && !permissioned_group::has_permission<MemorySharePackage, OrgGovernanceProposer>(group, member)) {
            permissioned_group::object_grant_permission<MemorySharePackage, OrgGovernanceProposer>(
                group,
                &org.id,
                member,
            );
            granted = granted | ORG_GOVERNANCE_PROPOSER;
        };
        if ((mask & ORG_GOVERNANCE_VOTER) != 0
            && !permissioned_group::has_permission<MemorySharePackage, OrgGovernanceVoter>(group, member)) {
            permissioned_group::object_grant_permission<MemorySharePackage, OrgGovernanceVoter>(
                group,
                &org.id,
                member,
            );
            granted = granted | ORG_GOVERNANCE_VOTER;
        };
        granted
    }

    /// One-time bootstrap: grant the org shared object delegate admin on its memory group so
    /// invitation accept can fulfill grants without the invitee holding manager permission.
    fun ensure_org_group_delegate_admin(
        org: &AgenticOrganization,
        group: &mut PermissionedGroup<MemorySharePackage>,
        ctx: &TxContext,
    ) {
        let org_addr = object::id_to_address(&object::id(org));
        if (!permissioned_group::has_permission<MemorySharePackage, ExtensionPermissionsAdmin>(
            group,
            org_addr,
        )) {
            permissioned_group::grant_permission<MemorySharePackage, ExtensionPermissionsAdmin>(
                group,
                org_addr,
                ctx,
            );
        };
    }

    /// Grant each witness in `mask` the member does not already hold. Returns the delta
    /// actually granted. Static per-bit branches (Move cannot grant by runtime TypeName).
    fun grant_org_permissions_from_mask(
        group: &mut PermissionedGroup<MemorySharePackage>,
        member: address,
        mask: u64,
        ctx: &TxContext,
    ): u64 {
        let mut granted = 0u64;
        if ((mask & ORG_PERM_MEMORY_READ) != 0
            && !permissioned_group::has_permission<MemorySharePackage, OrgMemoryReader>(group, member)) {
            permissioned_group::grant_permission<MemorySharePackage, OrgMemoryReader>(group, member, ctx);
            granted = granted | ORG_PERM_MEMORY_READ;
        };
        if ((mask & ORG_PERM_MEMORY_WRITE) != 0
            && !permissioned_group::has_permission<MemorySharePackage, OrgMemoryWriter>(group, member)) {
            permissioned_group::grant_permission<MemorySharePackage, OrgMemoryWriter>(group, member, ctx);
            granted = granted | ORG_PERM_MEMORY_WRITE;
        };
        if ((mask & ORG_PERM_AGENT_MANAGER) != 0
            && !permissioned_group::has_permission<MemorySharePackage, OrgAgentManager>(group, member)) {
            permissioned_group::grant_permission<MemorySharePackage, OrgAgentManager>(group, member, ctx);
            granted = granted | ORG_PERM_AGENT_MANAGER;
        };
        if ((mask & ORG_PERM_BUDGET_MANAGER) != 0
            && !permissioned_group::has_permission<MemorySharePackage, OrgBudgetManager>(group, member)) {
            permissioned_group::grant_permission<MemorySharePackage, OrgBudgetManager>(group, member, ctx);
            granted = granted | ORG_PERM_BUDGET_MANAGER;
        };
        if ((mask & ORG_PERM_SPEND_APPROVER) != 0
            && !permissioned_group::has_permission<MemorySharePackage, OrgSpendApprover>(group, member)) {
            permissioned_group::grant_permission<MemorySharePackage, OrgSpendApprover>(group, member, ctx);
            granted = granted | ORG_PERM_SPEND_APPROVER;
        };
        if ((mask & ORG_PERM_DASHBOARD_VIEWER) != 0
            && !permissioned_group::has_permission<MemorySharePackage, OrgDashboardViewer>(group, member)) {
            permissioned_group::grant_permission<MemorySharePackage, OrgDashboardViewer>(group, member, ctx);
            granted = granted | ORG_PERM_DASHBOARD_VIEWER;
        };
        if ((mask & ORG_PERM_AUDITOR) != 0
            && !permissioned_group::has_permission<MemorySharePackage, OrgAuditor>(group, member)) {
            permissioned_group::grant_permission<MemorySharePackage, OrgAuditor>(group, member, ctx);
            granted = granted | ORG_PERM_AUDITOR;
        };
        if ((mask & ORG_GOVERNANCE_PROPOSER) != 0
            && !permissioned_group::has_permission<MemorySharePackage, OrgGovernanceProposer>(group, member)) {
            permissioned_group::grant_permission<MemorySharePackage, OrgGovernanceProposer>(group, member, ctx);
            granted = granted | ORG_GOVERNANCE_PROPOSER;
        };
        if ((mask & ORG_GOVERNANCE_VOTER) != 0
            && !permissioned_group::has_permission<MemorySharePackage, OrgGovernanceVoter>(group, member)) {
            permissioned_group::grant_permission<MemorySharePackage, OrgGovernanceVoter>(group, member, ctx);
            granted = granted | ORG_GOVERNANCE_VOTER;
        };
        granted
    }

    /// Revoke each witness in `mask` the member currently holds. Returns the delta revoked.
    fun revoke_org_permissions_from_mask(
        group: &mut PermissionedGroup<MemorySharePackage>,
        member: address,
        mask: u64,
        ctx: &TxContext,
    ): u64 {
        let mut revoked = 0u64;
        if ((mask & ORG_PERM_MEMORY_READ) != 0
            && permissioned_group::has_permission<MemorySharePackage, OrgMemoryReader>(group, member)) {
            permissioned_group::revoke_permission<MemorySharePackage, OrgMemoryReader>(group, member, ctx);
            revoked = revoked | ORG_PERM_MEMORY_READ;
        };
        if ((mask & ORG_PERM_MEMORY_WRITE) != 0
            && permissioned_group::has_permission<MemorySharePackage, OrgMemoryWriter>(group, member)) {
            permissioned_group::revoke_permission<MemorySharePackage, OrgMemoryWriter>(group, member, ctx);
            revoked = revoked | ORG_PERM_MEMORY_WRITE;
        };
        if ((mask & ORG_PERM_AGENT_MANAGER) != 0
            && permissioned_group::has_permission<MemorySharePackage, OrgAgentManager>(group, member)) {
            permissioned_group::revoke_permission<MemorySharePackage, OrgAgentManager>(group, member, ctx);
            revoked = revoked | ORG_PERM_AGENT_MANAGER;
        };
        if ((mask & ORG_PERM_BUDGET_MANAGER) != 0
            && permissioned_group::has_permission<MemorySharePackage, OrgBudgetManager>(group, member)) {
            permissioned_group::revoke_permission<MemorySharePackage, OrgBudgetManager>(group, member, ctx);
            revoked = revoked | ORG_PERM_BUDGET_MANAGER;
        };
        if ((mask & ORG_PERM_SPEND_APPROVER) != 0
            && permissioned_group::has_permission<MemorySharePackage, OrgSpendApprover>(group, member)) {
            permissioned_group::revoke_permission<MemorySharePackage, OrgSpendApprover>(group, member, ctx);
            revoked = revoked | ORG_PERM_SPEND_APPROVER;
        };
        if ((mask & ORG_PERM_DASHBOARD_VIEWER) != 0
            && permissioned_group::has_permission<MemorySharePackage, OrgDashboardViewer>(group, member)) {
            permissioned_group::revoke_permission<MemorySharePackage, OrgDashboardViewer>(group, member, ctx);
            revoked = revoked | ORG_PERM_DASHBOARD_VIEWER;
        };
        if ((mask & ORG_PERM_AUDITOR) != 0
            && permissioned_group::has_permission<MemorySharePackage, OrgAuditor>(group, member)) {
            permissioned_group::revoke_permission<MemorySharePackage, OrgAuditor>(group, member, ctx);
            revoked = revoked | ORG_PERM_AUDITOR;
        };
        if ((mask & ORG_GOVERNANCE_PROPOSER) != 0
            && permissioned_group::has_permission<MemorySharePackage, OrgGovernanceProposer>(group, member)) {
            permissioned_group::revoke_permission<MemorySharePackage, OrgGovernanceProposer>(group, member, ctx);
            revoked = revoked | ORG_GOVERNANCE_PROPOSER;
        };
        if ((mask & ORG_GOVERNANCE_VOTER) != 0
            && permissioned_group::has_permission<MemorySharePackage, OrgGovernanceVoter>(group, member)) {
            permissioned_group::revoke_permission<MemorySharePackage, OrgGovernanceVoter>(group, member, ctx);
            revoked = revoked | ORG_GOVERNANCE_VOTER;
        };
        revoked
    }

    fun is_builtin_role_name(name: &String): bool {
        let bytes = *string::as_bytes(name);
        bytes == b"owner"
            || bytes == b"admin"
            || bytes == b"agent_manager"
            || bytes == b"finance_approver"
            || bytes == b"memory_administrator"
            || bytes == b"auditor"
    }

    fun builtin_role_mask(name: &String): u64 {
        let bytes = *string::as_bytes(name);
        if (bytes == b"owner") {
            ROLE_MASK_OWNER
        } else if (bytes == b"admin") {
            ROLE_MASK_ADMIN
        } else if (bytes == b"agent_manager") {
            ROLE_MASK_AGENT_MANAGER
        } else if (bytes == b"finance_approver") {
            ROLE_MASK_FINANCE_APPROVER
        } else if (bytes == b"memory_administrator") {
            ROLE_MASK_MEMORY_ADMINISTRATOR
        } else if (bytes == b"auditor") {
            ROLE_MASK_AUDITOR
        } else {
            abort EOrgRoleNotFound
        }
    }

    fun resolve_role_mask(org: &AgenticOrganization, role_name: &String): u64 {
        if (is_builtin_role_name(role_name)) {
            return builtin_role_mask(role_name)
        };
        let key = OrgCustomRoleKey { name: *role_name };
        assert!(
            df::exists_with_type<OrgCustomRoleKey, u64>(&org.id, key),
            EOrgRoleNotFound,
        );
        *df::borrow<OrgCustomRoleKey, u64>(&org.id, key)
    }

    public(package) fun has_cap(capabilities: u64, required_cap: u64): bool {
        (capabilities & required_cap) == required_cap
    }

    fun cap_requires_approval(constraints: &SubAgentConstraints, cap: u64): bool {
        (constraints.approval_required_caps & cap) == cap
    }

    fun emit_sub_agent_registered(account: &MemoryAccount, agent: &SubAgent) {
        event::emit(SubAgentRegistered {
            account_id: object::id(account),
            principal_owner: account.owner,
            profile_id: account.profile_id,
            organization_id: agent.organization_id,
            agent_object_id: object::id(agent),
            derived_address: agent.derived_address,
            label: agent.label,
            identity_class: agent.identity_class,
            role_tags: agent.role_tags,
            capabilities: agent.capabilities,
            delegatable_caps: agent.delegatable_caps,
            register_scope: agent.register_scope,
            approval_required_caps: agent.constraints.approval_required_caps,
            max_action_spend: agent.constraints.max_action_spend,
            platform_scope: agent.platform_scope,
            parent_object_id: agent.parent_object_id,
            depth: agent.depth,
            registered_by: agent.registered_by,
            expires_at: agent.expires_at,
            active: agent.active,
            created_at: agent.created_at,
        });
    }

    fun emit_sub_agent_updated(account: &MemoryAccount, agent: &SubAgent) {
        event::emit(SubAgentUpdated {
            account_id: object::id(account),
            principal_owner: account.owner,
            profile_id: account.profile_id,
            organization_id: agent.organization_id,
            agent_object_id: object::id(agent),
            derived_address: agent.derived_address,
            label: agent.label,
            identity_class: agent.identity_class,
            role_tags: agent.role_tags,
            capabilities: agent.capabilities,
            delegatable_caps: agent.delegatable_caps,
            register_scope: agent.register_scope,
            approval_required_caps: agent.constraints.approval_required_caps,
            max_action_spend: agent.constraints.max_action_spend,
            platform_scope: agent.platform_scope,
            parent_object_id: agent.parent_object_id,
            depth: agent.depth,
            registered_by: agent.registered_by,
            expires_at: agent.expires_at,
            active: agent.active,
            created_at: agent.created_at,
        });
    }

    fun emit_sub_agent_deactivated(account: &MemoryAccount, agent: &SubAgent) {
        event::emit(SubAgentDeactivated {
            account_id: object::id(account),
            principal_owner: account.owner,
            profile_id: account.profile_id,
            agent_object_id: object::id(agent),
            derived_address: agent.derived_address,
        });
    }

    fun emit_sub_agent_revoked(account: &MemoryAccount, agent: &SubAgent) {
        event::emit(SubAgentRevoked {
            account_id: object::id(account),
            principal_owner: account.owner,
            profile_id: account.profile_id,
            agent_object_id: object::id(agent),
            derived_address: agent.derived_address,
        });
    }

    fun get_version(uid: &UID): u64 {
        if (df::exists_with_type<vector<u8>, u64>(uid, VERSION_DF_KEY)) {
            *df::borrow<vector<u8>, u64>(uid, VERSION_DF_KEY)
        } else {
            0
        }
    }

    fun set_version(uid: &mut UID, v: u64) {
        if (df::exists_with_type<vector<u8>, u64>(uid, VERSION_DF_KEY)) {
            let r = df::borrow_mut<vector<u8>, u64>(uid, VERSION_DF_KEY);
            *r = v;
        } else {
            df::add(uid, VERSION_DF_KEY, v);
        }
    }

    fun bump_version(uid: &mut UID, v: u64) {
        set_version(uid, v)
    }

    fun assert_object_version(uid: &UID) {
        assert!(get_version(uid) == upgrade::current_version(), EWrongVersion);
    }

    fun has_suffix(data: &vector<u8>, suffix: &vector<u8>): bool {
        let data_len = vector::length(data);
        let suffix_len = vector::length(suffix);
        if (suffix_len > data_len) return false;
        let offset = data_len - suffix_len;
        let mut i = 0;
        while (i < suffix_len) {
            if (*vector::borrow(data, offset + i) != *vector::borrow(suffix, i)) return false;
            i = i + 1;
        };
        true
    }

    // ============================================================
    // Test helpers
    // ============================================================

    #[test_only]
    public fun test_create_agentic_organization(
        config: &MemoryConfig,
        account: &mut MemoryAccount,
        org_type: u8,
        name: Option<String>,
        description: Option<String>,
        clock: &Clock,
        ctx: &mut TxContext,
    ): ID {
        create_agentic_organization_internal(config, account, org_type, name, description, clock, ctx)
    }

    #[test_only]
    public fun error_name_too_long(): u64 { ENameTooLong }

    #[test_only]
    public fun error_description_too_long(): u64 { EDescriptionTooLong }

    #[test_only]
    public fun max_org_description_length(): u64 { MAX_ORG_DESCRIPTION_LENGTH }

    #[test_only]
    public fun error_organization_limit_exceeded(): u64 { EOrganizationLimitExceeded }

    #[test_only]
    public fun error_organization_has_root(): u64 { EOrganizationHasRoot }

    #[test_only]
    public fun error_invalid_org_type(): u64 { EInvalidOrgType }

    #[test_only]
    public fun test_bootstrap_init(clock: &Clock, ctx: &mut TxContext) {
        bootstrap_init(clock, ctx);
    }

    #[test_only]
    public fun test_force_account_version(account: &mut MemoryAccount, v: u64) {
        set_version(&mut account.id, v);
    }

    #[test_only]
    public fun test_force_registry_version(registry: &mut MemoryRegistry, v: u64) {
        set_version(&mut registry.id, v);
    }

    #[test_only]
    public fun test_strip_account_version(account: &mut MemoryAccount) {
        if (df::exists_with_type<vector<u8>, u64>(&account.id, VERSION_DF_KEY)) {
            let _: u64 = df::remove(&mut account.id, VERSION_DF_KEY);
        }
    }

    #[test_only]
    public fun test_strip_registry_version(registry: &mut MemoryRegistry) {
        if (df::exists_with_type<vector<u8>, u64>(&registry.id, VERSION_DF_KEY)) {
            let _: u64 = df::remove(&mut registry.id, VERSION_DF_KEY);
        }
    }

    #[test_only]
    public fun error_org_group_mismatch(): u64 { EOrgGroupMismatch }

    #[test_only]
    public fun error_invalid_org_permission(): u64 { EInvalidOrgPermission }

    #[test_only]
    public fun error_org_role_not_found(): u64 { EOrgRoleNotFound }

    #[test_only]
    public fun error_org_role_already_assigned(): u64 { EOrgRoleAlreadyAssigned }

    #[test_only]
    public fun error_org_role_not_assigned(): u64 { EOrgRoleNotAssigned }

    #[test_only]
    public fun error_org_role_builtin_redefine(): u64 { EOrgRoleBuiltinRedefine }

    #[test_only]
    public fun error_org_role_mask_empty(): u64 { EOrgRoleMaskEmpty }

    #[test_only]
    public fun error_org_invitation_exists(): u64 { EOrgInvitationExists }

    #[test_only]
    public fun error_org_invitation_not_found(): u64 { EOrgInvitationNotFound }

    #[test_only]
    public fun error_org_invitation_not_invitee(): u64 { EOrgInvitationNotInvitee }

    #[test_only]
    public fun error_org_org_mismatch(): u64 { EOrganizationOrgMismatch }

    #[test_only]
    public fun error_not_descendant_agent(): u64 { ENotDescendantAgent }

    #[test_only]
    public fun error_no_access(): u64 { ENoAccess }

    #[test_only]
    public fun error_sub_agent_inactive_ancestor(): u64 { ESubAgentInactiveAncestor }

    #[test_only]
    public fun error_sub_agent_spend_exceeded(): u64 { ESubAgentSpendExceeded }

    #[test_only]
    public fun error_invalid_ancestor_chain(): u64 { EInvalidAncestorChain }

    #[test_only]
    public fun error_cap_escalation(): u64 { ECapsNotSubset }

    #[test_only]
    public fun error_invalid_stars(): u64 { EInvalidStars }

    #[test_only]
    public fun error_arithmetic_overflow(): u64 { EArithmeticOverflow }

    #[test_only]
    public fun error_divide_by_zero(): u64 { EDivideByZero }

    #[test_only]
    public fun error_invalid_reputation_params(): u64 { EInvalidReputationParams }
}
