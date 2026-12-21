// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

/// Social Proof Tokens module for the MySocial network.
/// This module provides functionality for creation and trading of both profile tokens
/// and post tokens using an Automated Market Maker (AMM) with a quadratic pricing curve.
/// It includes fee distribution mechanisms for transactions, splitting between profile owner,
/// platform, and ecosystem treasury.
///
/// **SPT amounts (nano-SPT):** `SocialToken.amount`, `TokenInfo.circulating_supply`, pool holder
/// balances, and SPT quantity fields in events are stored in fixed-point **nano-SPT** units:
/// `10^9` nano-SPT = `1.0` display token (same decimal count as native MYSO). MYSO payments and
/// prices remain in MYSO smallest units. Buy/sell cost uses a continuous integral of the marginal
/// price curve over nano-supply to stay well-defined at sub-token precision.
///
/// Use `nano_spt_from_whole_tokens` / `nano_spt_from_whole_and_fraction` to convert display amounts
/// plus optional sub-token nano remainder into the `u64` nano-SPT values passed to buy/sell entrypoints.

#[allow(unused_field, deprecated_usage, unused_const, duplicate_alias, unused_use, lint(public_entry))]
module social_contracts::social_proof_tokens {
    use std::string::{Self, String};
    use std::option::{Self, Option};
    use std::vector;
    use std::u256;

    use myso::{
        object::{Self, UID, ID},
        tx_context::{Self, TxContext},
        transfer,
        event,
        table::{Self, Table},
        coin::{Self, Coin},
        myso::MYSO,
        balance::{Self, Balance},
        clock::{Self, Clock},
        package::{Self, Publisher}
    };
    
    use social_contracts::profile::{Self, Profile, UsernameRegistry, EcosystemTreasury};
    use social_contracts::post::{Self, Post, PostConfig};
    use social_contracts::poc_vault::{Self as poc_vault, PoCBeneficiaryVault};
    use social_contracts::block_list::{Self, BlockListRegistry};
    use social_contracts::platform::{Self, PlatformRegistry};
    use social_contracts::upgrade::{Self, UpgradeAdminCap};
    use social_contracts::memory::{MemoryAccount, MemoryConfig};
    use social_contracts::mydata;
    use social_contracts::media_asset::{Self as media_asset, RevenueManifest};

    // === Error codes ===
    /// Operation can only be performed by the admin
    const ENotAuthorized: u64 = 0;
    /// Invalid fee percentages configuration
    const EInvalidFeeConfig: u64 = 1;
    /// The token already exists
    const ETokenAlreadyExists: u64 = 2;
    /// The token does not exist
    const ETokenNotFound: u64 = 3;
    /// Exceeded maximum token hold percentage
    const EExceededMaxHold: u64 = 4;
    /// Insufficient funds for operation
    const EInsufficientFunds: u64 = 5;
    /// Sender doesn't own any tokens
    const ENoTokensOwned: u64 = 6;
    /// Invalid post or profile ID
    const EInvalidID: u64 = 7;
    /// Insufficient token liquidity
    const EInsufficientLiquidity: u64 = 8;
    /// Token already initialized in pool
    const ETokenAlreadyInitialized: u64 = 9;
    /// Curve parameters must be positive
    const EInvalidCurveParams: u64 = 10;
    /// Invalid token type
    const EInvalidTokenType: u64 = 11;
    /// Viral threshold not met
    const EViralThresholdNotMet: u64 = 12;
    /// Auction already in progress
    const EAuctionInProgress: u64 = 13;
    /// Invalid auction duration
    const EInvalidAuctionDuration: u64 = 14;
    /// Auction not active
    const EAuctionNotActive: u64 = 15;
    /// Auction not ended
    const EAuctionNotEnded: u64 = 16;
    /// Auction already finalized
    const EAuctionAlreadyFinalized: u64 = 17;
    /// No contribution to auction
    const ENoContribution: u64 = 18;
    /// Cannot buy token from a blocked user
    const EBlockedUser: u64 = 19;
    /// Trading is halted by emergency kill switch
    const ETradingHalted: u64 = 20;
    /// Arithmetic overflow detected
    const EOverflow: u64 = 21;
    /// Wrong version - object version mismatch
    const EWrongVersion: u64 = 22;
    /// User has not joined the platform
    const EUserNotJoinedPlatform: u64 = 23;
    /// User is blocked by the platform
    const EUserBlockedByPlatform: u64 = 24;
    /// Reservation pool already converted to token
    const EReservationPoolConverted: u64 = 25;
    /// User already owns tokens for this pool
    const EAlreadyOwnsTokens: u64 = 26;
    /// Too many reservers for conversion (DoS prevention)
    const ETooManyReservers: u64 = 27;
    /// Cannot split token - amount must be positive and less than token amount
    const ECannotSplit: u64 = 28;
    /// Cannot merge tokens - tokens must be from the same pool
    const ECannotMerge: u64 = 29;
    /// This trade requires the vault-routing entrypoint and atomic creator-fee settlement.
    const EPostPoolEscrowTradingBlocked: u64 = 30;
    /// Cannot swap a pool into itself
    const ESamePool: u64 = 31;
    /// Dest fill below `min_dest_amount` slippage bound
    const ESlippageExceeded: u64 = 32;
    /// Cannot transfer SPT to the same address
    const ESelfTransfer: u64 = 33;
    /// Post already has SPT / reservation pool enabled
    const ESptAlreadyEnabled: u64 = 34;
    /// Transfer amount must be positive
    const EInvalidTransferAmount: u64 = 35;
    /// Simple post reserve called when the revenue manifest requires a beneficiary vault
    const EPostReserveRequiresBeneficiaryVault: u64 = 36;
    /// Vault post reserve called when the revenue manifest does not require a vault
    const EPostReserveVaultNotRequired: u64 = 37;
    /// Every escrow payout must be settled before the trade can complete.
    const EUnsettledCreatorFee: u64 = 38;
    /// The supplied vault has no outstanding payout in this settlement.
    const EUnexpectedBeneficiaryVault: u64 = 39;

    /// Linear obligation: no copy/drop/store/key. A PTB cannot commit a trade while
    /// retaining this receipt, skipping a beneficiary, or diverting its fee coins.
    #[allow(lint(coin_field))]
    public struct CreatorFeeSettlement {
        pool_id: address,
        trader: address,
        source_post_id: Option<address>,
        creator_fee: u64,
        wallet_amount: u64,
        vault_amount: u64,
        pending: vector<CreatorFeeVaultPayout>,
        coins: Coin<MYSO>,
    }

    public struct CreatorFeeVaultPayout has drop {
        beneficiary: address,
        amount: u64,
    }

    /// Supplemental routing metadata, NOT another trade/revenue accounting event.
    /// TokenBoughtEvent/TokenSoldEvent remain authoritative for price/supply/fees.
    public struct TokenCreatorFeeSettledEvent has copy, drop {
        pool_id: address,
        trader: address,
        source_post_id: Option<address>,
        creator_fee: u64,
        wallet_amount: u64,
        vault_amount: u64,
    }

    // === Constants ===
    // Token types
    const TOKEN_TYPE_PROFILE: u8 = 1;
    const TOKEN_TYPE_POST: u8 = 2;

    // Default trading fee percentages (in basis points; `BPS_DENOM` = 100%)
    const DEFAULT_TRADING_CREATOR_FEE_BPS: u64 = 100; // 1.0% to creator (profile/post owner)
    const DEFAULT_TRADING_PLATFORM_FEE_BPS: u64 = 25; // 0.25% to platform
    const DEFAULT_TRADING_TREASURY_FEE_BPS: u64 = 25; // 0.25% to ecosystem treasury

    // Default reservation fee percentages (in basis points; `BPS_DENOM` = 100%)
    const DEFAULT_RESERVATION_CREATOR_FEE_BPS: u64 = 100; // 1.0% to creator (profile/post owner)
    const DEFAULT_RESERVATION_PLATFORM_FEE_BPS: u64 = 25; // 0.25% to platform
    const DEFAULT_RESERVATION_TREASURY_FEE_BPS: u64 = 25; // 0.25% to ecosystem treasury

    // Default non-platform fee split: when no platform is associated, the configured platform-fee
    // bucket is split between creator and ecosystem treasury by these bps (must sum to `BPS_DENOM`).
    const DEFAULT_NON_PLATFORM_PLATFORM_TO_CREATOR_BPS: u64 = 5000; // 50% of platform-fee bucket to creator
    const DEFAULT_NON_PLATFORM_PLATFORM_TO_TREASURY_BPS: u64 = 5000; // 50% of platform-fee bucket to ecosystem treasury

    // Maximum single-wallet hold of circulating supply after launch (default **5%** = `500` bps of supply; admin may raise up to `MAX_SPT_ADMIN_PERCENT_BPS`).
    const MAX_HOLD_PERCENT_BPS: u64 = 500;

    // --- Widen bounds: on-chain MYSO / nano-SPT amounts are `u64` ---
    /// **Permyriad / fee scale only:** `10_000` = 100%. Not SPT decimal places (`SPT_DECIMALS` = 9).
    const BPS_DENOM: u64 = 10000;

    /// Numeric value of `MAX_U64`; max storable on-chain amount as `u128` for safe compares / products.
    const MAX_ONCHAIN_U64_U128: u128 = 18446744073709551615u128;

    /// Max `threshold * max_individual_reservation_bps` so `(product / BPS_DENOM)` fits `u64` (equals `MAX_U64 * BPS_DENOM`).
    const MAX_RESERVATION_THRESHOLD_BPS_PRODUCT_U128: u128 =
        MAX_ONCHAIN_U64_U128 * (BPS_DENOM as u128);

    // Package-enforced ceilings on what the admin may store in `SocialProofTokensConfig` (raise via upgrade).
    // Actual `max_hold_percent_bps`, `max_individual_reservation_bps`, and `max_reservers_per_pool` are set
    // via `update_social_proof_tokens_config` with `SocialProofTokensAdminCap`, subject to these caps.
    // Fresh installs still default to **5%** live hold (`MAX_HOLD_PERCENT_BPS`) and **20%** per-reserver reservation (`DEFAULT_MAX_INDIVIDUAL_RESERVATION_BPS`).
    const MAX_SPT_ADMIN_PERCENT_BPS: u64 = 1_000_000;

    const MAX_RESERVERS_PER_POOL_CAP: u64 = 10_000_000;

    /// Display decimals for SPT (matches native MYSO coin metadata).
    const SPT_DECIMALS: u8 = 9;
    /// Nano-SPT per 1.0 whole display token.
    const SPT_SCALE: u64 = 1_000_000_000;

    // Default AMM curve parameters. Launch and the linear curve leg are always 1 MYSO per SPT.
    const FIXED_BASE_PRICE: u64 = SPT_SCALE;
    const DEFAULT_QUADRATIC_COEFFICIENT: u64 = 100_000; // Coefficient for quadratic curve above launch supply

    // Reservation threshold constants for social proof token creation
    const DEFAULT_POST_THRESHOLD: u64 = 1_000_000_000_000; // 1,000 MYSO in smallest units (9 decimals)
    const DEFAULT_PROFILE_THRESHOLD: u64 = 10_000_000_000_000; // 10,000 MYSO in smallest units (9 decimals)
    const DEFAULT_MAX_INDIVIDUAL_RESERVATION_BPS: u64 = 2000; // default **20%** of pool threshold per reserver (`2000` / `BPS_DENOM`)
    const DEFAULT_MAX_RESERVERS_PER_POOL: u64 = 1000;

    // Maximum u64 value for overflow protection
    const MAX_U64: u64 = 18446744073709551615;

    // === Structs ===

    /// Admin capability for the social proof tokens system
    public struct SocialProofTokensAdminCap has key, store {
        id: UID,
    }

    /// Global social proof tokens configuration
    public struct SocialProofTokensConfig has key {
        id: UID,
        /// Version for upgrades
        version: u64,
        /// Creator fee percentage in basis points (for trading)
        trading_creator_fee_bps: u64,
        /// Platform fee percentage in basis points (for trading)
        trading_platform_fee_bps: u64,
        /// Treasury fee percentage in basis points (for trading)
        trading_treasury_fee_bps: u64,
        /// Creator reservation fee percentage in basis points
        reservation_creator_fee_bps: u64,
        /// Platform reservation fee percentage in basis points
        reservation_platform_fee_bps: u64,
        /// Treasury reservation fee percentage in basis points
        reservation_treasury_fee_bps: u64,
        /// Quadratic coefficient for pricing curve (applied above launch supply)
        quadratic_coefficient: u64,
        /// Max fraction of circulating supply one wallet may hold, in basis points (`10_000` = 100%).
        max_hold_percent_bps: u64,
        /// Reservation thresholds for social proof token creation
        post_threshold: u64,
        profile_threshold: u64,
        /// Max MYSO reservation per wallet vs pool threshold, in bps (`10_000` = 100% of threshold).
        max_individual_reservation_bps: u64,
        /// Maximum unique reservers per reservation pool (DoS / gas bound).
        max_reservers_per_pool: u64,
        /// Emergency kill switch - when false, all trading is halted
        trading_enabled: bool,
        /// Non-platform path: share of the platform-fee bucket routed to the creator (bps of that bucket).
        non_platform_platform_to_creator_bps: u64,
        /// Non-platform path: share of the platform-fee bucket routed to the ecosystem treasury (bps of that bucket).
        non_platform_platform_to_treasury_bps: u64,
    }

    /// Registry of all tokens in the exchange
    public struct TokenRegistry has key {
        id: UID,
        /// Table keyed by associated_id (post/profile ID), not pool ID, to token info
        tokens: Table<address, TokenInfo>,
        /// Table from profile/post ID to reservation pool info
        reservation_pools: Table<address, ReservationPool>,
        /// Version for upgrades
        version: u64,
    }

    /// Reservation pool for a specific post or profile
    /// Note: reservers vector is only stored in ReservationPoolObject, not in registry
    public struct ReservationPool has store, drop {
        /// Associated profile or post ID
        associated_id: address,
        /// Token type (1=profile, 2=post)
        token_type: u8,
        /// Owner of the profile/post
        owner: address,
        /// Total MYSO reserved towards this post/profile
        total_reserved: u64,
        /// Required threshold to enable auction creation
        required_threshold: u64,
        /// Creation timestamp
        created_at: u64,
    }

    /// Information about a token
    public struct TokenInfo has store, drop {
        /// The token ID (object ID of the pool)
        id: address,
        /// Type of token (1=profile, 2=post)
        token_type: u8,
        /// Owner/creator of the token
        owner: address,
        /// Associated profile or post ID
        associated_id: address,
        /// Circulating supply in **nano-SPT** (`10^9` per 1.0 token).
        circulating_supply: u64,
        /// Snapshot of the 1 MYSO per SPT constant at launch.
        base_price: u64,
        /// Quadratic coefficient for this token's pricing curve
        quadratic_coefficient: u64,
        /// Nano-SPT minted at launch (`S0`). Price is flat at 1 MYSO/SPT at or below this supply.
        launch_supply: u64,
        /// Creation timestamp
        created_at: u64,
    }

    /// Liquidity pool for a token (key only - not transferable)
    public struct TokenPool has key {
        id: UID,
        /// The token's info
        info: TokenInfo,
        /// MYSO balance in the pool
        myso_balance: Balance<MYSO>,
        /// Holder balances in **nano-SPT**.
        holders: Table<address, u64>,
        /// Cached post revenue manifest for creator-fee routing (post tokens only)
        revenue_manifest: Option<RevenueManifest>,
        /// Version for upgrades
        version: u64,
    }

    /// Social token that represents a user's owned tokens.
    /// Intentionally has only `key` (no `store`) to prevent free P2P transfer: the pool
    /// `holders` table is keyed by transaction sender, so transferring this object between
    /// addresses would permanently desynchronise the on-chain balance state.
    public struct SocialToken has key {
        id: UID,
        /// Token pool ID
        pool_id: address,
        /// Token type (1=profile, 2=post)
        token_type: u8,
        /// Balance in **nano-SPT** (`10^9` per 1.0 token).
        amount: u64,
    }

    /// Reservation pool for collecting MYSO reservations towards posts/profiles
    public struct ReservationPoolObject has key {
        id: UID,
        /// Reservation pool info (without reservers - kept separately below)
        info: ReservationPool,
        /// MYSO balance reserved in this pool
        myso_balance: Balance<MYSO>,
        /// Mapping of reservers' addresses to their reservation amounts
        reservations: Table<address, u64>,
        /// List of all reservers (for efficient iteration) - only in object, not in registry
        reservers: vector<address>,
        /// Flag indicating if this pool has been converted to a token
        converted: bool,
        /// Version for upgrades
        version: u64,
    }

    // === Events ===

    /// Event emitted when a token pool is created
    public struct TokenPoolCreatedEvent has copy, drop {
        id: address,
        token_type: u8,
        owner: address,
        associated_id: address,
        base_price: u64,
        quadratic_coefficient: u64,
        /// Circulating supply in **nano-SPT** (`10^9` per 1.0 token).
        circulating_supply: u64,
        /// MYSO reserved (smallest units).
        total_reserved_at_launch: u64,
        /// Nano-SPT minted at launch (`S0`).
        launch_supply: u64,
    }

    /// Event emitted when a post pool is auto-initialized by SPoT flow
    /// Event emitted when tokens are bought
    public struct TokenBoughtEvent has copy, drop {
        id: address,
        buyer: address,
        /// SPT quantity in **nano-SPT**.
        amount: u64,
        myso_amount: u64,
        fee_amount: u64,
        creator_fee: u64,
        platform_fee: u64,
        treasury_fee: u64,
        new_price: u64,
    }

    /// Event emitted when tokens are sold
    public struct TokenSoldEvent has copy, drop {
        id: address,
        seller: address,
        /// SPT quantity in **nano-SPT**.
        amount: u64,
        myso_amount: u64,
        fee_amount: u64,
        creator_fee: u64,
        platform_fee: u64,
        treasury_fee: u64,
        new_price: u64,
    }

    /// Atomic summary of an SPT→SPT swap (emitted after TokenSoldEvent + TokenBoughtEvent).
    public struct TokenSwappedEvent has copy, drop {
        source_pool_id: address,
        dest_pool_id: address,
        trader: address,
        /// Nano-SPT sold from the source pool.
        sell_amount: u64,
        /// Nano-SPT bought into the dest pool.
        dest_amount: u64,
        sell_myso_gross: u64,
        buy_myso_gross: u64,
        sell_fee_amount: u64,
        buy_fee_amount: u64,
        sell_creator_fee: u64,
        sell_platform_fee: u64,
        sell_treasury_fee: u64,
        buy_creator_fee: u64,
        buy_platform_fee: u64,
        buy_treasury_fee: u64,
        leftover_myso: u64,
        source_new_price: u64,
        dest_new_price: u64,
    }

    /// P2P SPT transfer that updates the pool `holders` ledger.
    public struct TokenTransferredEvent has copy, drop {
        pool_id: address,
        from: address,
        to: address,
        /// Nano-SPT transferred.
        amount: u64,
    }

    /// Event emitted when MYSO is reserved towards a post/profile
    public struct ReservationCreatedEvent has copy, drop {
        associated_id: address,
        token_type: u8,
        reserver: address,
        amount: u64,
        total_reserved: u64,
        threshold_met: bool,
        reserved_at: u64,
        fee_amount: u64,
        creator_fee: u64,
        platform_fee: u64,
        treasury_fee: u64,
    }

    /// Event emitted when MYSO reservation is withdrawn
    public struct ReservationWithdrawnEvent has copy, drop {
        associated_id: address,
        token_type: u8,
        reserver: address,
        amount: u64,
        total_reserved: u64,
        withdrawn_at: u64,
        fee_amount: u64,
        creator_fee: u64,
        platform_fee: u64,
        treasury_fee: u64,
    }

    /// Event emitted when reservation threshold is met for the first time
    public struct ThresholdMetEvent has copy, drop {
        associated_id: address,
        token_type: u8,
        owner: address,
        total_reserved: u64,
        required_threshold: u64,
        timestamp: u64,
    }

    /// Event emitted when a reservation pool is created
    public struct ReservationPoolCreatedEvent has copy, drop {
        associated_id: address,
        token_type: u8,
        owner: address,
        required_threshold: u64,
        pool_object_id: address,
        created_at: u64,
    }

    /// Event emitted when social proof tokens config is updated
    public struct ConfigUpdatedEvent has copy, drop {
        /// Who performed the update
        updated_by: address,
        /// When the update occurred
        timestamp: u64,
        /// Trading fee percentages
        total_fee_bps: u64,
        trading_creator_fee_bps: u64,
        trading_platform_fee_bps: u64,
        trading_treasury_fee_bps: u64,
        /// Reservation fee percentages
        reservation_total_fee_bps: u64,
        reservation_creator_fee_bps: u64,
        reservation_platform_fee_bps: u64,
        reservation_treasury_fee_bps: u64,
        /// Quadratic coefficient (linear launch price is always 1 MYSO per SPT)
        quadratic_coefficient: u64,
        /// Maximum hold percentage
        max_hold_percent_bps: u64,
        /// Reservation thresholds
        post_threshold: u64,
        profile_threshold: u64,
        max_individual_reservation_bps: u64,
        max_reservers_per_pool: u64,
        /// Non-platform split: creator share of platform-fee bucket (bps)
        non_platform_platform_to_creator_bps: u64,
        /// Non-platform split: ecosystem treasury share of platform-fee bucket (bps)
        non_platform_platform_to_treasury_bps: u64,
        /// Whether SPT trading is enabled
        trading_enabled: bool,
    }

    /// Event emitted when tokens are purchased by someone who already has a social token
    public struct TokensAddedEvent has copy, drop {
        owner: address, 
        pool_id: address,
        /// SPT quantity in **nano-SPT**.
        amount: u64,
    }

    /// Event emitted when emergency kill switch is toggled
    public struct EmergencyKillSwitchEvent has copy, drop {
        /// Admin who activated/deactivated the kill switch
        admin: address,
        /// New state of trading (true = enabled, false = halted)
        trading_enabled: bool,
        /// Timestamp of the action
        timestamp: u64,
        /// Reason for the action (optional)
        reason: String,
    }

    /// Event emitted when PoC redirection data is updated for a token pool
    public struct PocRedirectionUpdatedEvent has copy, drop {
        /// Token pool ID
        pool_id: address,
        /// Associated post ID
        post_id: address,
        /// Address to redirect revenue to (None if cleared)
        redirect_to: Option<address>,
        /// Percentage of revenue to redirect (None if cleared)
        redirect_percentage: Option<u64>,
        /// Mirrors post PoC redirect kind (`0` none, `1` wallet, `2` escrow)
        poc_redirection_kind: u8,
        /// Who performed the update
        updated_by: address,
        /// Timestamp of the update
        timestamp: u64,
    }

    // === SocialToken Split and Merge Functions ===

    /// Split a SocialToken into two tokens
    /// Returns a new SocialToken with the specified amount
    /// The original token's amount is reduced by the split amount
    public fun split_social_token(
        token: &mut SocialToken,
        split_amount: u64,
        ctx: &mut TxContext
    ): SocialToken {
        // Validation
        assert!(split_amount > 0, ECannotSplit);
        assert!(token.amount >= split_amount, EInsufficientFunds);
        assert!(split_amount < token.amount, ECannotSplit);
        
        // Update original token
        token.amount = token.amount - split_amount;
        
        // Create new token
        SocialToken {
            id: object::new(ctx),
            pool_id: token.pool_id,
            token_type: token.token_type,
            amount: split_amount,
        }
    }

    /// Merge two SocialTokens from the same pool
    /// Consumes the second token and adds its amount to the first
    /// Both tokens must have the same pool_id and token_type
    public fun merge_social_tokens(
        token1: &mut SocialToken,
        token2: SocialToken
    ) {
        // Validation
        assert!(token1.pool_id == token2.pool_id, ECannotMerge);
        assert!(token1.token_type == token2.token_type, ECannotMerge);
        assert!(token1.amount <= MAX_U64 - token2.amount, EOverflow);
        
        // Merge amounts
        token1.amount = token1.amount + token2.amount;
        
        // Destroy second token's ID
        let SocialToken { id, pool_id: _, token_type: _, amount: _ } = token2;
        object::delete(id);
    }

    /// Entry function to split a SocialToken
    public entry fun split_social_token_entry(
        token: &mut SocialToken,
        split_amount: u64,
        ctx: &mut TxContext
    ) {
        let new_token = split_social_token(token, split_amount, ctx);
        transfer::transfer(new_token, tx_context::sender(ctx));
    }

    /// Entry function to merge two SocialTokens
    public entry fun merge_social_tokens_entry(
        token1: &mut SocialToken,
        token2: SocialToken,
        _ctx: &mut TxContext
    ) {
        merge_social_tokens(token1, token2);
    }

    // === Test Helpers ===

    /// Get the amount of a SocialToken (test only)
    #[test_only]
    public fun amount(token: &SocialToken): u64 {
        token.amount
    }

    /// Get the pool_id of a SocialToken (test only)
    #[test_only]
    public fun pool_id(token: &SocialToken): address {
        token.pool_id
    }

    /// Get the token_type of a SocialToken (test only)
    #[test_only]
    public fun token_type(token: &SocialToken): u8 {
        token.token_type
    }

    /// Create a SocialToken for testing
    #[test_only]
    public fun create_social_token_for_testing(
        pool_id: address,
        token_type: u8,
        amount: u64,
        ctx: &mut TxContext
    ): SocialToken {
        SocialToken {
            id: object::new(ctx),
            pool_id,
            token_type,
            amount,
        }
    }

    /// Transfer a SocialToken to an address from within tests.
    /// Needed because SocialToken has only `key` (no `store`), so external code cannot call
    /// `transfer::public_transfer` on it; this helper delegates to the module-internal variant.
    #[test_only]
    public fun transfer_social_token_for_testing(token: SocialToken, to: address) {
        transfer::transfer(token, to)
    }

    /// Destroy a SocialToken in tests without going through a sell transaction.
    #[test_only]
    public fun destroy_social_token_for_testing(token: SocialToken) {
        let SocialToken { id, pool_id: _, token_type: _, amount: _ } = token;
        object::delete(id)
    }

    /// Bootstrap initialization function - creates the social proof tokens configuration and registry
    public(package) fun bootstrap_init(clock: &Clock, ctx: &mut TxContext) {
        let sender = tx_context::sender(ctx);
        let config = SocialProofTokensConfig {
            id: object::new(ctx),
            version: upgrade::current_version(),
            trading_creator_fee_bps: DEFAULT_TRADING_CREATOR_FEE_BPS,
            trading_platform_fee_bps: DEFAULT_TRADING_PLATFORM_FEE_BPS,
            trading_treasury_fee_bps: DEFAULT_TRADING_TREASURY_FEE_BPS,
            reservation_creator_fee_bps: DEFAULT_RESERVATION_CREATOR_FEE_BPS,
            reservation_platform_fee_bps: DEFAULT_RESERVATION_PLATFORM_FEE_BPS,
            reservation_treasury_fee_bps: DEFAULT_RESERVATION_TREASURY_FEE_BPS,
            quadratic_coefficient: DEFAULT_QUADRATIC_COEFFICIENT,
            max_hold_percent_bps: MAX_HOLD_PERCENT_BPS,
            post_threshold: DEFAULT_POST_THRESHOLD,
            profile_threshold: DEFAULT_PROFILE_THRESHOLD,
            max_individual_reservation_bps: DEFAULT_MAX_INDIVIDUAL_RESERVATION_BPS,
            max_reservers_per_pool: DEFAULT_MAX_RESERVERS_PER_POOL,
            trading_enabled: true,
            non_platform_platform_to_creator_bps: DEFAULT_NON_PLATFORM_PLATFORM_TO_CREATOR_BPS,
            non_platform_platform_to_treasury_bps: DEFAULT_NON_PLATFORM_PLATFORM_TO_TREASURY_BPS,
        };

        // Emit event so indexer can populate spt_exchange_config table
        let total_fee_bps = DEFAULT_TRADING_CREATOR_FEE_BPS + DEFAULT_TRADING_PLATFORM_FEE_BPS + DEFAULT_TRADING_TREASURY_FEE_BPS;
        let reservation_total_fee_bps = DEFAULT_RESERVATION_CREATOR_FEE_BPS + DEFAULT_RESERVATION_PLATFORM_FEE_BPS + DEFAULT_RESERVATION_TREASURY_FEE_BPS;
        event::emit(ConfigUpdatedEvent {
            updated_by: sender,
            timestamp: clock::timestamp_ms(clock),
            total_fee_bps,
            trading_creator_fee_bps: DEFAULT_TRADING_CREATOR_FEE_BPS,
            trading_platform_fee_bps: DEFAULT_TRADING_PLATFORM_FEE_BPS,
            trading_treasury_fee_bps: DEFAULT_TRADING_TREASURY_FEE_BPS,
            reservation_total_fee_bps,
            reservation_creator_fee_bps: DEFAULT_RESERVATION_CREATOR_FEE_BPS,
            reservation_platform_fee_bps: DEFAULT_RESERVATION_PLATFORM_FEE_BPS,
            reservation_treasury_fee_bps: DEFAULT_RESERVATION_TREASURY_FEE_BPS,
            quadratic_coefficient: DEFAULT_QUADRATIC_COEFFICIENT,
            max_hold_percent_bps: MAX_HOLD_PERCENT_BPS,
            post_threshold: DEFAULT_POST_THRESHOLD,
            profile_threshold: DEFAULT_PROFILE_THRESHOLD,
            max_individual_reservation_bps: DEFAULT_MAX_INDIVIDUAL_RESERVATION_BPS,
            max_reservers_per_pool: DEFAULT_MAX_RESERVERS_PER_POOL,
            non_platform_platform_to_creator_bps: DEFAULT_NON_PLATFORM_PLATFORM_TO_CREATOR_BPS,
            non_platform_platform_to_treasury_bps: DEFAULT_NON_PLATFORM_PLATFORM_TO_TREASURY_BPS,
            trading_enabled: true,
        });

        // Create and share social proof tokens config with proper treasury
        transfer::share_object(config);
        
        // Create and share token registry
        transfer::share_object(
            TokenRegistry {
                id: object::new(ctx),
                tokens: table::new(ctx),
                reservation_pools: table::new(ctx),
                version: upgrade::current_version(),
            }
        );
    }

    // === Admin Functions ===

    /// Update social proof tokens configuration
    public entry fun update_social_proof_tokens_config(
        _admin_cap: &SocialProofTokensAdminCap,
        config: &mut SocialProofTokensConfig,
        trading_creator_fee_bps: u64,
        trading_platform_fee_bps: u64,
        trading_treasury_fee_bps: u64,
        reservation_creator_fee_bps: u64,
        reservation_platform_fee_bps: u64,
        reservation_treasury_fee_bps: u64,
        quadratic_coefficient: u64,
        max_hold_percent_bps: u64,
        post_threshold: u64,
        profile_threshold: u64,
        max_individual_reservation_bps: u64,
        max_reservers_per_pool: u64,
        non_platform_platform_to_creator_bps: u64,
        non_platform_platform_to_treasury_bps: u64,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        // Verify curve parameters are valid (launch price is the 1 MYSO constant)
        assert!(quadratic_coefficient > 0, EInvalidCurveParams);
        
        // Validate fee configurations to prevent division by zero and overflow
        // Calculate totals before updating to validate
        let total_fee_bps = trading_creator_fee_bps + trading_platform_fee_bps + trading_treasury_fee_bps;
        let reservation_total_fee_bps = reservation_creator_fee_bps + reservation_platform_fee_bps + reservation_treasury_fee_bps;
        
        // Ensure fee totals are valid (prevent division by zero and overflow)
        assert!(total_fee_bps > 0 && total_fee_bps <= BPS_DENOM, EInvalidFeeConfig);
        assert!(reservation_total_fee_bps > 0 && reservation_total_fee_bps <= BPS_DENOM, EInvalidFeeConfig);
        
        // Validate individual fee components don't exceed 100%
        
        // Hold cap: bps may exceed 10_000 (100%) so whales can hold >100% of supply if policy allows.
        assert!(max_hold_percent_bps > 0 && max_hold_percent_bps <= MAX_SPT_ADMIN_PERCENT_BPS, EInvalidFeeConfig);
        
        // Validate thresholds (must be positive)
        assert!(post_threshold > 0, EInvalidFeeConfig);
        assert!(profile_threshold > 0, EInvalidFeeConfig);
        
        assert!(max_individual_reservation_bps > 0 && max_individual_reservation_bps <= MAX_SPT_ADMIN_PERCENT_BPS, EInvalidFeeConfig);

        // `(threshold * bps) / BPS_DENOM` must fit `u64` (reservation cap in MYSO smallest units).
        assert!(
            (post_threshold as u128) * (max_individual_reservation_bps as u128)
                <= MAX_RESERVATION_THRESHOLD_BPS_PRODUCT_U128,
            EInvalidFeeConfig
        );
        assert!(
            (profile_threshold as u128) * (max_individual_reservation_bps as u128)
                <= MAX_RESERVATION_THRESHOLD_BPS_PRODUCT_U128,
            EInvalidFeeConfig
        );
        
        assert!(
            max_reservers_per_pool > 0 && max_reservers_per_pool <= MAX_RESERVERS_PER_POOL_CAP,
            EInvalidFeeConfig
        );
        
        assert!(trading_creator_fee_bps <= BPS_DENOM, EInvalidFeeConfig);
        assert!(trading_platform_fee_bps <= BPS_DENOM, EInvalidFeeConfig);
        assert!(trading_treasury_fee_bps <= BPS_DENOM, EInvalidFeeConfig);
        assert!(reservation_creator_fee_bps <= BPS_DENOM, EInvalidFeeConfig);
        assert!(reservation_platform_fee_bps <= BPS_DENOM, EInvalidFeeConfig);
        assert!(reservation_treasury_fee_bps <= BPS_DENOM, EInvalidFeeConfig);

        // Non-platform split must partition the platform-fee bucket exactly (sum == BPS_DENOM).
        assert!(non_platform_platform_to_creator_bps <= BPS_DENOM, EInvalidFeeConfig);
        assert!(non_platform_platform_to_treasury_bps <= BPS_DENOM, EInvalidFeeConfig);
        assert!(
            non_platform_platform_to_creator_bps + non_platform_platform_to_treasury_bps == BPS_DENOM,
            EInvalidFeeConfig,
        );
        
        // Update trading fee config
        config.trading_creator_fee_bps = trading_creator_fee_bps;
        config.trading_platform_fee_bps = trading_platform_fee_bps;
        config.trading_treasury_fee_bps = trading_treasury_fee_bps;
        
        // Update reservation fee config
        config.reservation_creator_fee_bps = reservation_creator_fee_bps;
        config.reservation_platform_fee_bps = reservation_platform_fee_bps;
        config.reservation_treasury_fee_bps = reservation_treasury_fee_bps;
        
        // Update curve parameters
        config.quadratic_coefficient = quadratic_coefficient;
        
        // Update max hold percentage
        config.max_hold_percent_bps = max_hold_percent_bps;
        
        // Update reservation thresholds
        config.post_threshold = post_threshold;
        config.profile_threshold = profile_threshold;
        config.max_individual_reservation_bps = max_individual_reservation_bps;
        config.max_reservers_per_pool = max_reservers_per_pool;
        config.non_platform_platform_to_creator_bps = non_platform_platform_to_creator_bps;
        config.non_platform_platform_to_treasury_bps = non_platform_platform_to_treasury_bps;
        
        // Calculate totals for event emission
        let total_fee_bps = calculate_total_fee_bps(config);
        let reservation_total_fee_bps = calculate_reservation_total_fee_bps(config);
        
        // Emit config updated event
        event::emit(ConfigUpdatedEvent {
            updated_by: tx_context::sender(ctx),
            timestamp: clock::timestamp_ms(clock),
            total_fee_bps,
            trading_creator_fee_bps,
            trading_platform_fee_bps,
            trading_treasury_fee_bps,
            reservation_total_fee_bps,
            reservation_creator_fee_bps,
            reservation_platform_fee_bps,
            reservation_treasury_fee_bps,
            quadratic_coefficient,
            max_hold_percent_bps,
            post_threshold,
            profile_threshold,
            max_individual_reservation_bps,
            max_reservers_per_pool,
            non_platform_platform_to_creator_bps,
            non_platform_platform_to_treasury_bps,
            trading_enabled: config.trading_enabled,
        });
    }

    /// Emergency kill switch function - only callable by admin
    /// This function can immediately enable or halt all trading on the platform
    public entry fun toggle_emergency_kill_switch(
        _admin_cap: &SocialProofTokensAdminCap,
        config: &mut SocialProofTokensConfig,
        enable_trading: bool,
        reason: vector<u8>,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        // Update the trading enabled status
        config.trading_enabled = enable_trading;
        
        // Emit event for audit trail
        event::emit(EmergencyKillSwitchEvent {
            admin: tx_context::sender(ctx),
            trading_enabled: enable_trading,
            timestamp: clock::timestamp_ms(clock),
            reason: string::utf8(reason),
        });
    }

    /// Check if trading is currently enabled
    public fun is_trading_enabled(config: &SocialProofTokensConfig): bool {
        config.trading_enabled
    }

    /// Calculate total trading fee from component fees
    public(package) fun calculate_total_fee_bps(config: &SocialProofTokensConfig): u64 {
        config.trading_creator_fee_bps + config.trading_platform_fee_bps + config.trading_treasury_fee_bps
    }

    /// Calculate total reservation fee from component fees
    public(package) fun calculate_reservation_total_fee_bps(config: &SocialProofTokensConfig): u64 {
        config.reservation_creator_fee_bps + config.reservation_platform_fee_bps + config.reservation_treasury_fee_bps
    }

    /// Validate trading fee config before use
    public(package) fun validate_trading_fees(config: &SocialProofTokensConfig) {
        let total_fee_bps = calculate_total_fee_bps(config);
        assert!(total_fee_bps > 0 && total_fee_bps <= BPS_DENOM, EInvalidFeeConfig);
    }

    /// Validate reservation fee config before use
    public(package) fun validate_reservation_fees(config: &SocialProofTokensConfig) {
        let reservation_total_fee_bps = calculate_reservation_total_fee_bps(config);
        assert!(reservation_total_fee_bps > 0 && reservation_total_fee_bps <= BPS_DENOM, EInvalidFeeConfig);
    }

    /// Calculate fee amount with overflow protection
    /// amount * fee_bps can overflow before division, so check first
    public(package) fun calculate_fee_amount_safe(amount: u64, fee_bps: u64): u64 {
        // Overflow protection: amount * fee_bps can overflow before division
        if (amount == 0 || fee_bps == 0) {
            return 0
        };
        assert!(amount <= MAX_U64 / fee_bps, EOverflow);
        (amount * fee_bps) / BPS_DENOM
    }

    /// Calculate component fee from total fee amount
    /// component_fee = (fee_amount * component_bps) / total_bps
    /// With overflow protection
    public(package) fun calculate_component_fee_safe(fee_amount: u64, component_bps: u64, total_bps: u64): u64 {
        if (fee_amount == 0 || component_bps == 0 || total_bps == 0) {
            return 0
        };
        // Overflow protection: fee_amount * component_bps can overflow
        assert!(fee_amount <= MAX_U64 / component_bps, EOverflow);
        (fee_amount * component_bps) / total_bps
    }

    /// Creator-fee amount that reservation fee paths pass through the post revenue manifest.
    fun reservation_creator_fee_for_vault_check(
        config: &SocialProofTokensConfig,
        amount: u64,
        platform: bool
    ): u64 {
        let reservation_total_fee_bps = calculate_reservation_total_fee_bps(config);
        let fee_amount = calculate_fee_amount_safe(amount, reservation_total_fee_bps);
        let creator_fee = calculate_component_fee_safe(
            fee_amount,
            config.reservation_creator_fee_bps,
            reservation_total_fee_bps
        );
        if (platform) {
            creator_fee
        } else {
            let platform_fee = calculate_component_fee_safe(
                fee_amount,
                config.reservation_platform_fee_bps,
                reservation_total_fee_bps
            );
            creator_fee + (platform_fee * config.non_platform_platform_to_creator_bps) / BPS_DENOM
        }
    }

    /// Shared post-reservation bookkeeping after fees have been taken from `remaining_payment`.
    fun finalize_post_reservation(
        registry: &mut TokenRegistry,
        config: &SocialProofTokensConfig,
        reservation_pool_object: &mut ReservationPoolObject,
        reserver: address,
        post_id: address,
        post_owner: address,
        net_amount: u64,
        mut remaining_payment: Coin<MYSO>,
        fee_amount: u64,
        creator_fee: u64,
        platform_fee: u64,
        treasury_fee: u64,
        now: u64,
        ctx: &mut TxContext
    ) {
        let max_individual_reservation = (config.post_threshold * config.max_individual_reservation_bps) / BPS_DENOM;
        let current_reservation = if (table::contains(&reservation_pool_object.reservations, reserver)) {
            *table::borrow(&reservation_pool_object.reservations, reserver)
        } else {
            0
        };
        assert!(current_reservation + net_amount <= max_individual_reservation, EExceededMaxHold);

        let reservation_payment = coin::split(&mut remaining_payment, net_amount, ctx);
        balance::join(&mut reservation_pool_object.myso_balance, coin::into_balance(reservation_payment));

        if (table::contains(&reservation_pool_object.reservations, reserver)) {
            let reservation_balance = table::borrow_mut(&mut reservation_pool_object.reservations, reserver);
            assert!(*reservation_balance <= MAX_U64 - net_amount, EOverflow);
            *reservation_balance = *reservation_balance + net_amount;
        } else {
            let current_reservers_count = vector::length(&reservation_pool_object.reservers);
            assert!(current_reservers_count < config.max_reservers_per_pool, ETooManyReservers);
            table::add(&mut reservation_pool_object.reservations, reserver, net_amount);
            vector::push_back(&mut reservation_pool_object.reservers, reserver);
        };

        assert!(reservation_pool_object.info.total_reserved <= MAX_U64 - net_amount, EOverflow);
        reservation_pool_object.info.total_reserved = reservation_pool_object.info.total_reserved + net_amount;

        if (table::contains(&registry.reservation_pools, post_id)) {
            let registry_pool = table::borrow_mut(&mut registry.reservation_pools, post_id);
            registry_pool.total_reserved = reservation_pool_object.info.total_reserved;
        } else {
            let reservation_pool = ReservationPool {
                associated_id: post_id,
                token_type: TOKEN_TYPE_POST,
                owner: post_owner,
                total_reserved: reservation_pool_object.info.total_reserved,
                required_threshold: config.post_threshold,
                created_at: now,
            };
            table::add(&mut registry.reservation_pools, post_id, reservation_pool);
        };

        let threshold_met = reservation_pool_object.info.total_reserved >= config.post_threshold;
        let was_threshold_met = (reservation_pool_object.info.total_reserved - net_amount) >= config.post_threshold;
        if (threshold_met && !was_threshold_met) {
            event::emit(ThresholdMetEvent {
                associated_id: post_id,
                token_type: TOKEN_TYPE_POST,
                owner: post_owner,
                total_reserved: reservation_pool_object.info.total_reserved,
                required_threshold: config.post_threshold,
                timestamp: now,
            });
        };

        if (coin::value(&remaining_payment) > 0) {
            transfer::public_transfer(remaining_payment, reserver);
        } else {
            coin::destroy_zero(remaining_payment);
        };

        event::emit(ReservationCreatedEvent {
            associated_id: post_id,
            token_type: TOKEN_TYPE_POST,
            reserver,
            amount: net_amount,
            total_reserved: reservation_pool_object.info.total_reserved,
            threshold_met,
            reserved_at: now,
            fee_amount,
            creator_fee,
            platform_fee,
            treasury_fee,
        });
    }

    // === Reservation Functions ===

    /// Reserve MYSO tokens towards a post to support social proof token creation
    /// Anyone can call this function - the post owner is stored in the reservation pool
    /// Reserve MYSO tokens towards a post to support social proof token creation
    /// Non-platform version: platform fees go to ecosystem treasury
    #[allow(lint(self_transfer))]
    public fun reserve_towards_post(
        registry: &mut TokenRegistry,
        config: &SocialProofTokensConfig,
        min_vault_deposit_amount: u64,
        reservation_pool_object: &mut ReservationPoolObject,
        treasury: &EcosystemTreasury,
        post: &Post,
        beneficiary_vault: &mut PoCBeneficiaryVault,
        payment: Coin<MYSO>,
        amount: u64,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        // Check if trading is halted
        assert!(config.trading_enabled, ETradingHalted);
        
        // Prevent reservations after conversion to token
        assert!(!reservation_pool_object.converted, EReservationPoolConverted);
        
        let reserver = tx_context::sender(ctx);
        // Get post ID and owner from reservation pool
        let post_id = reservation_pool_object.info.associated_id;
        let post_owner = reservation_pool_object.info.owner;
        let now = clock::timestamp_ms(clock);
        
        // Verify reservation pool is for a post
        assert!(reservation_pool_object.info.token_type == TOKEN_TYPE_POST, EInvalidTokenType);
        
        // Verify post matches reservation pool
        assert!(post::get_id_address(post) == post_id, EInvalidID);
        
        // Ensure reserver has enough funds
        assert!(coin::value(&payment) >= amount && amount > 0, EInsufficientFunds);
        
        // Calculate fees upfront based on desired reservation amount
        validate_reservation_fees(config);
        let reservation_total_fee_bps = calculate_reservation_total_fee_bps(config);
        let fee_amount = calculate_fee_amount_safe(amount, reservation_total_fee_bps);
        let creator_fee_check = reservation_creator_fee_for_vault_check(config, amount, false);
        assert!(
            post::tip_post_requires_beneficiary_vault_for_amount(post, creator_fee_check),
            EPostReserveVaultNotRequired
        );
        
        // Determine if fees should be on top or deducted from amount
        let fees_on_top = coin::value(&payment) >= amount + fee_amount;
        let net_amount = if (fees_on_top) {
            // User has enough: reserve full amount, fees on top
            amount
        } else {
            // User doesn't have enough for fees on top: deduct fees from amount
            assert!(coin::value(&payment) >= amount, EInsufficientFunds);
            amount - fee_amount
        };
        
        // Calculate and distribute fees (non-platform version)
        // Fee distribution calculates fees from 'amount' and deducts from payment
        // When fees_on_top: payment has amount+fees, after distribution: remaining = amount (correct!)
        // When fees deducted: payment has amount, after distribution: remaining = amount - fees (correct!)
        let (mut remaining_payment, fee_amount, creator_fee, platform_fee, treasury_fee) = distribute_reservation_fees_with_post(
            config,
            min_vault_deposit_amount,
            reservation_pool_object,
            post,
            beneficiary_vault,
            amount,
            payment,
            treasury,
            clock,
            ctx
        );
        
        // Check individual reservation limit (based on net amount)
        let max_individual_reservation = (config.post_threshold * config.max_individual_reservation_bps) / BPS_DENOM;
        let current_reservation = if (table::contains(&reservation_pool_object.reservations, reserver)) {
            *table::borrow(&reservation_pool_object.reservations, reserver)
        } else {
            0
        };
        assert!(current_reservation + net_amount <= max_individual_reservation, EExceededMaxHold);
        
        // Extract net reservation payment
        let reservation_payment = coin::split(&mut remaining_payment, net_amount, ctx);
        balance::join(&mut reservation_pool_object.myso_balance, coin::into_balance(reservation_payment));
        
        // Update reserver's balance in the pool (store net amount)
        if (table::contains(&reservation_pool_object.reservations, reserver)) {
            let reservation_balance = table::borrow_mut(&mut reservation_pool_object.reservations, reserver);
            assert!(*reservation_balance <= MAX_U64 - net_amount, EOverflow);
            *reservation_balance = *reservation_balance + net_amount;
        } else {
            // DoS protection: limit number of unique reservers per pool
            let current_reservers_count = vector::length(&reservation_pool_object.reservers);
            assert!(current_reservers_count < config.max_reservers_per_pool, ETooManyReservers);
            
            table::add(&mut reservation_pool_object.reservations, reserver, net_amount);
            // Add to reservers list for tracking
            vector::push_back(&mut reservation_pool_object.reservers, reserver);
        };

        // Update total reserved (with net amount)

        assert!(reservation_pool_object.info.total_reserved <= MAX_U64 - net_amount, EOverflow);
        reservation_pool_object.info.total_reserved = reservation_pool_object.info.total_reserved + net_amount;

        // Update registry
        if (table::contains(&registry.reservation_pools, post_id)) {
            let registry_pool = table::borrow_mut(&mut registry.reservation_pools, post_id);
            registry_pool.total_reserved = reservation_pool_object.info.total_reserved;
        } else {
            // Create registry entry if it doesn't exist
            let reservation_pool = ReservationPool {
                associated_id: post_id,
                token_type: TOKEN_TYPE_POST,
                owner: post_owner,
                total_reserved: reservation_pool_object.info.total_reserved,
                required_threshold: config.post_threshold,
                created_at: now,
            };
            table::add(&mut registry.reservation_pools, post_id, reservation_pool);
        };
        
        // Check if threshold was just met
        let threshold_met = reservation_pool_object.info.total_reserved >= config.post_threshold;
        let was_threshold_met = (reservation_pool_object.info.total_reserved - net_amount) >= config.post_threshold;
        
        // Emit threshold met event if this reservation pushed us over the threshold
        if (threshold_met && !was_threshold_met) {
            event::emit(ThresholdMetEvent {
                associated_id: post_id,
                token_type: TOKEN_TYPE_POST,
                owner: post_owner,
                total_reserved: reservation_pool_object.info.total_reserved,
                required_threshold: config.post_threshold,
                timestamp: now,
            });
        };
        
        // Return excess payment
        if (coin::value(&remaining_payment) > 0) {
            transfer::public_transfer(remaining_payment, reserver);
        } else {
            coin::destroy_zero(remaining_payment);
        };
        
        // Emit reservation created event
        // amount field represents the actual reserved amount (net_amount)
        event::emit(ReservationCreatedEvent {
            associated_id: post_id,
            token_type: TOKEN_TYPE_POST,
            reserver,
            amount: net_amount,
            total_reserved: reservation_pool_object.info.total_reserved,
            threshold_met,
            reserved_at: now,
            fee_amount,
            creator_fee,
            platform_fee,
            treasury_fee,
        });
    }

    /// Reserve MYSO tokens towards a post to support social proof token creation
    /// Platform version: platform fees go to platform treasury, includes platform validation
    #[allow(lint(self_transfer))]
    public fun reserve_towards_post_with_platform(
        registry: &mut TokenRegistry,
        config: &SocialProofTokensConfig,
        min_vault_deposit_amount: u64,
        reservation_pool_object: &mut ReservationPoolObject,
        treasury: &EcosystemTreasury,
        platform_registry: &PlatformRegistry,
        platform: &mut social_contracts::platform::Platform,
        block_list_registry: &BlockListRegistry,
        post: &Post,
        beneficiary_vault: &mut PoCBeneficiaryVault,
        payment: Coin<MYSO>,
        amount: u64,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        // Check if trading is halted
        assert!(config.trading_enabled, ETradingHalted);
        
        // Prevent reservations after conversion to token
        assert!(!reservation_pool_object.converted, EReservationPoolConverted);
        
        let reserver = tx_context::sender(ctx);
        // Get post ID and owner from reservation pool
        let post_id = reservation_pool_object.info.associated_id;
        let post_owner = reservation_pool_object.info.owner;
        let now = clock::timestamp_ms(clock);
        
        // Verify reservation pool is for a post
        assert!(reservation_pool_object.info.token_type == TOKEN_TYPE_POST, EInvalidTokenType);
        
        // Verify post matches reservation pool
        assert!(post::get_id_address(post) == post_id, EInvalidID);
        
        // Ensure reserver has enough funds
        assert!(coin::value(&payment) >= amount && amount > 0, EInsufficientFunds);
        
        // Platform validation
        let platform_id = object::uid_to_address(platform::id(platform));
        assert!(platform::is_approved(platform_registry, platform_id), ENotAuthorized);
        assert!(platform::has_joined_platform(platform, reserver), EUserNotJoinedPlatform);
        assert!(!block_list::is_blocked(block_list_registry, platform_id, reserver), EUserBlockedByPlatform);
        
        // Calculate fees upfront based on desired reservation amount
        validate_reservation_fees(config);
        let reservation_total_fee_bps = calculate_reservation_total_fee_bps(config);
        let fee_amount = calculate_fee_amount_safe(amount, reservation_total_fee_bps);
        let creator_fee_check = reservation_creator_fee_for_vault_check(config, amount, true);
        assert!(
            post::tip_post_requires_beneficiary_vault_for_amount(post, creator_fee_check),
            EPostReserveVaultNotRequired
        );
        
        // Determine if fees should be on top or deducted from amount
        let fees_on_top = coin::value(&payment) >= amount + fee_amount;
        let net_amount = if (fees_on_top) {
            // User has enough: reserve full amount, fees on top
            amount
        } else {
            // User doesn't have enough for fees on top: deduct fees from amount
            assert!(coin::value(&payment) >= amount, EInsufficientFunds);
            amount - fee_amount
        };
        
        // Calculate and distribute fees (platform version)
        // Fee distribution calculates fees from 'amount' and deducts from payment
        // When fees_on_top: payment has amount+fees, after distribution: remaining = amount (correct!)
        // When fees deducted: payment has amount, after distribution: remaining = amount - fees (correct!)
        let (mut remaining_payment, fee_amount, creator_fee, platform_fee, treasury_fee) = distribute_reservation_fees_with_post_and_platform(
            config,
            min_vault_deposit_amount,
            reservation_pool_object,
            post,
            beneficiary_vault,
            amount,
            payment,
            treasury,
            platform,
            clock,
            ctx
        );
        
        // Check individual reservation limit (based on net amount)
        let max_individual_reservation = (config.post_threshold * config.max_individual_reservation_bps) / BPS_DENOM;
        let current_reservation = if (table::contains(&reservation_pool_object.reservations, reserver)) {
            *table::borrow(&reservation_pool_object.reservations, reserver)
        } else {
            0
        };
        assert!(current_reservation + net_amount <= max_individual_reservation, EExceededMaxHold);
        
        // Extract net reservation payment
        let reservation_payment = coin::split(&mut remaining_payment, net_amount, ctx);
        balance::join(&mut reservation_pool_object.myso_balance, coin::into_balance(reservation_payment));
        
        // Update reserver's balance in the pool (store net amount)
        if (table::contains(&reservation_pool_object.reservations, reserver)) {
            let reservation_balance = table::borrow_mut(&mut reservation_pool_object.reservations, reserver);
            assert!(*reservation_balance <= MAX_U64 - net_amount, EOverflow);
            *reservation_balance = *reservation_balance + net_amount;
        } else {
            // DoS protection: limit number of unique reservers per pool
            let current_reservers_count = vector::length(&reservation_pool_object.reservers);
            assert!(current_reservers_count < config.max_reservers_per_pool, ETooManyReservers);
            
            table::add(&mut reservation_pool_object.reservations, reserver, net_amount);
            // Add to reservers list for tracking
            vector::push_back(&mut reservation_pool_object.reservers, reserver);
        };

        // Update total reserved (with net amount)
        assert!(reservation_pool_object.info.total_reserved <= MAX_U64 - net_amount, EOverflow);
        reservation_pool_object.info.total_reserved = reservation_pool_object.info.total_reserved + net_amount;

        // Update registry
        if (table::contains(&registry.reservation_pools, post_id)) {
            let registry_pool = table::borrow_mut(&mut registry.reservation_pools, post_id);
            registry_pool.total_reserved = reservation_pool_object.info.total_reserved;
        } else {
            // Create registry entry if it doesn't exist
            let reservation_pool = ReservationPool {
                associated_id: post_id,
                token_type: TOKEN_TYPE_POST,
                owner: post_owner,
                total_reserved: reservation_pool_object.info.total_reserved,
                required_threshold: config.post_threshold,
                created_at: now,
            };
            table::add(&mut registry.reservation_pools, post_id, reservation_pool);
        };
        
        // Check if threshold was just met
        let threshold_met = reservation_pool_object.info.total_reserved >= config.post_threshold;
        let was_threshold_met = (reservation_pool_object.info.total_reserved - net_amount) >= config.post_threshold;
        
        // Emit threshold met event if this reservation pushed us over the threshold
        if (threshold_met && !was_threshold_met) {
            event::emit(ThresholdMetEvent {
                associated_id: post_id,
                token_type: TOKEN_TYPE_POST,
                owner: post_owner,
                total_reserved: reservation_pool_object.info.total_reserved,
                required_threshold: config.post_threshold,
                timestamp: now,
            });
        };
        
        // Return excess payment
        if (coin::value(&remaining_payment) > 0) {
            transfer::public_transfer(remaining_payment, reserver);
        } else {
            coin::destroy_zero(remaining_payment);
        };
        
        // Emit reservation created event
        // amount field represents the actual reserved amount (net_amount)
        event::emit(ReservationCreatedEvent {
            associated_id: post_id,
            token_type: TOKEN_TYPE_POST,
            reserver,
            amount: net_amount,
            total_reserved: reservation_pool_object.info.total_reserved,
            threshold_met,
            reserved_at: now,
            fee_amount,
            creator_fee,
            platform_fee,
            treasury_fee,
        });
    }

    /// Post reserve when the revenue manifest has no escrow slice. No beneficiary vault arg.
    #[allow(lint(self_transfer))]
    public fun reserve_towards_post_simple(
        registry: &mut TokenRegistry,
        config: &SocialProofTokensConfig,
        reservation_pool_object: &mut ReservationPoolObject,
        treasury: &EcosystemTreasury,
        post: &Post,
        payment: Coin<MYSO>,
        amount: u64,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        assert!(config.trading_enabled, ETradingHalted);
        assert!(!reservation_pool_object.converted, EReservationPoolConverted);

        let reserver = tx_context::sender(ctx);
        let post_id = reservation_pool_object.info.associated_id;
        let post_owner = reservation_pool_object.info.owner;
        let now = clock::timestamp_ms(clock);

        assert!(reservation_pool_object.info.token_type == TOKEN_TYPE_POST, EInvalidTokenType);
        assert!(post::get_id_address(post) == post_id, EInvalidID);
        assert!(coin::value(&payment) >= amount && amount > 0, EInsufficientFunds);

        validate_reservation_fees(config);
        let reservation_total_fee_bps = calculate_reservation_total_fee_bps(config);
        let fee_amount = calculate_fee_amount_safe(amount, reservation_total_fee_bps);
        let creator_fee_check = reservation_creator_fee_for_vault_check(config, amount, false);
        assert!(
            !post::tip_post_requires_beneficiary_vault_for_amount(post, creator_fee_check),
            EPostReserveRequiresBeneficiaryVault
        );

        let fees_on_top = coin::value(&payment) >= amount + fee_amount;
        let net_amount = if (fees_on_top) {
            amount
        } else {
            assert!(coin::value(&payment) >= amount, EInsufficientFunds);
            amount - fee_amount
        };

        let (remaining_payment, fee_amount, creator_fee, platform_fee, treasury_fee) =
            distribute_reservation_fees_with_post_no_vault(
                config,
                reservation_pool_object,
                post,
                amount,
                payment,
                treasury,
                ctx
            );

        finalize_post_reservation(
            registry,
            config,
            reservation_pool_object,
            reserver,
            post_id,
            post_owner,
            net_amount,
            remaining_payment,
            fee_amount,
            creator_fee,
            platform_fee,
            treasury_fee,
            now,
            ctx
        );
    }

    /// Platform post reserve when the revenue manifest has no escrow slice. No beneficiary vault arg.
    #[allow(lint(self_transfer))]
    public fun reserve_towards_post_with_platform_simple(
        registry: &mut TokenRegistry,
        config: &SocialProofTokensConfig,
        reservation_pool_object: &mut ReservationPoolObject,
        treasury: &EcosystemTreasury,
        platform_registry: &PlatformRegistry,
        platform: &mut social_contracts::platform::Platform,
        block_list_registry: &BlockListRegistry,
        post: &Post,
        payment: Coin<MYSO>,
        amount: u64,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        assert!(config.trading_enabled, ETradingHalted);
        assert!(!reservation_pool_object.converted, EReservationPoolConverted);

        let reserver = tx_context::sender(ctx);
        let post_id = reservation_pool_object.info.associated_id;
        let post_owner = reservation_pool_object.info.owner;
        let now = clock::timestamp_ms(clock);

        assert!(reservation_pool_object.info.token_type == TOKEN_TYPE_POST, EInvalidTokenType);
        assert!(post::get_id_address(post) == post_id, EInvalidID);
        assert!(coin::value(&payment) >= amount && amount > 0, EInsufficientFunds);

        let platform_id = object::uid_to_address(platform::id(platform));
        assert!(platform::is_approved(platform_registry, platform_id), ENotAuthorized);
        assert!(platform::has_joined_platform(platform, reserver), EUserNotJoinedPlatform);
        assert!(!block_list::is_blocked(block_list_registry, platform_id, reserver), EUserBlockedByPlatform);

        validate_reservation_fees(config);
        let reservation_total_fee_bps = calculate_reservation_total_fee_bps(config);
        let fee_amount = calculate_fee_amount_safe(amount, reservation_total_fee_bps);
        let creator_fee_check = reservation_creator_fee_for_vault_check(config, amount, true);
        assert!(
            !post::tip_post_requires_beneficiary_vault_for_amount(post, creator_fee_check),
            EPostReserveRequiresBeneficiaryVault
        );

        let fees_on_top = coin::value(&payment) >= amount + fee_amount;
        let net_amount = if (fees_on_top) {
            amount
        } else {
            assert!(coin::value(&payment) >= amount, EInsufficientFunds);
            amount - fee_amount
        };

        let (remaining_payment, fee_amount, creator_fee, platform_fee, treasury_fee) =
            distribute_reservation_fees_with_post_and_platform_no_vault(
                config,
                reservation_pool_object,
                post,
                amount,
                payment,
                treasury,
                platform,
                clock,
                ctx
            );

        finalize_post_reservation(
            registry,
            config,
            reservation_pool_object,
            reserver,
            post_id,
            post_owner,
            net_amount,
            remaining_payment,
            fee_amount,
            creator_fee,
            platform_fee,
            treasury_fee,
            now,
            ctx
        );
    }

    /// Reserve MYSO tokens towards a profile to support social proof token creation
    /// Non-platform version: platform fees go to ecosystem treasury
    /// Anyone can call this function - the profile owner is stored in the reservation pool
    #[allow(lint(self_transfer))]
    public fun reserve_towards_profile(
        registry: &mut TokenRegistry,
        config: &SocialProofTokensConfig,
        reservation_pool_object: &mut ReservationPoolObject,
        treasury: &EcosystemTreasury,
        payment: Coin<MYSO>,
        amount: u64,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        // Check if trading is halted
        assert!(config.trading_enabled, ETradingHalted);
        
        // Prevent reservations after conversion to token
        assert!(!reservation_pool_object.converted, EReservationPoolConverted);
        
        let reserver = tx_context::sender(ctx);
        // Get profile ID and owner from reservation pool
        let profile_id = reservation_pool_object.info.associated_id;
        let profile_owner = reservation_pool_object.info.owner;
        let now = clock::timestamp_ms(clock);
        
        // Verify reservation pool is for a profile
        assert!(reservation_pool_object.info.token_type == TOKEN_TYPE_PROFILE, EInvalidTokenType);
        
        // Ensure reserver has enough funds
        assert!(coin::value(&payment) >= amount && amount > 0, EInsufficientFunds);
        
        // Calculate fees upfront based on desired reservation amount
        validate_reservation_fees(config);
        let reservation_total_fee_bps = calculate_reservation_total_fee_bps(config);
        let fee_amount = calculate_fee_amount_safe(amount, reservation_total_fee_bps);
        
        // Determine if fees should be on top or deducted from amount
        let fees_on_top = coin::value(&payment) >= amount + fee_amount;
        let net_amount = if (fees_on_top) {
            // User has enough: reserve full amount, fees on top
            amount
        } else {
            // User doesn't have enough for fees on top: deduct fees from amount
            assert!(coin::value(&payment) >= amount, EInsufficientFunds);
            amount - fee_amount
        };
        
        // Calculate and distribute fees (non-platform version, no PoC for profiles)
        // Fee distribution calculates fees from 'amount' and deducts from payment
        // When fees_on_top: payment has amount+fees, after distribution: remaining = amount (correct!)
        // When fees deducted: payment has amount, after distribution: remaining = amount - fees (correct!)
        let (mut remaining_payment, fee_amount, creator_fee, platform_fee, treasury_fee) = distribute_reservation_fees_no_poc(
            config,
            reservation_pool_object,
            amount,
            payment,
            treasury,
            ctx
        );
        
        // Check individual reservation limit (based on net amount)
        let max_individual_reservation = (config.profile_threshold * config.max_individual_reservation_bps) / BPS_DENOM;
        let current_reservation = if (table::contains(&reservation_pool_object.reservations, reserver)) {
            *table::borrow(&reservation_pool_object.reservations, reserver)
        } else {
            0
        };
        assert!(current_reservation + net_amount <= max_individual_reservation, EExceededMaxHold);
        
        // Extract net reservation payment
        let reservation_payment = coin::split(&mut remaining_payment, net_amount, ctx);
        balance::join(&mut reservation_pool_object.myso_balance, coin::into_balance(reservation_payment));

        // Update reserver's balance in the pool (store net amount)
        if (table::contains(&reservation_pool_object.reservations, reserver)) {
            let reservation_balance = table::borrow_mut(&mut reservation_pool_object.reservations, reserver);
            assert!(*reservation_balance <= MAX_U64 - net_amount, EOverflow);
            *reservation_balance = *reservation_balance + net_amount;
        } else {
            // DoS protection: limit number of unique reservers per pool
            let current_reservers_count = vector::length(&reservation_pool_object.reservers);
            assert!(current_reservers_count < config.max_reservers_per_pool, ETooManyReservers);
            
            table::add(&mut reservation_pool_object.reservations, reserver, net_amount);
            // Add to reservers list for tracking
            vector::push_back(&mut reservation_pool_object.reservers, reserver);
        };

        // Update total reserved (with net amount)

        assert!(reservation_pool_object.info.total_reserved <= MAX_U64 - net_amount, EOverflow);
        reservation_pool_object.info.total_reserved = reservation_pool_object.info.total_reserved + net_amount;

        // Update registry
        if (table::contains(&registry.reservation_pools, profile_id)) {
            let registry_pool = table::borrow_mut(&mut registry.reservation_pools, profile_id);
            registry_pool.total_reserved = reservation_pool_object.info.total_reserved;
        } else {
            // Create registry entry if it doesn't exist
            let reservation_pool = ReservationPool {
                associated_id: profile_id,
                token_type: TOKEN_TYPE_PROFILE,
                owner: profile_owner,
                total_reserved: reservation_pool_object.info.total_reserved,
                required_threshold: config.profile_threshold,
                created_at: now,
            };
            table::add(&mut registry.reservation_pools, profile_id, reservation_pool);
        };
        
        // Check if threshold was just met
        let threshold_met = reservation_pool_object.info.total_reserved >= config.profile_threshold;
        let was_threshold_met = (reservation_pool_object.info.total_reserved - net_amount) >= config.profile_threshold;
        
        // Emit threshold met event if this reservation pushed us over the threshold
        if (threshold_met && !was_threshold_met) {
            event::emit(ThresholdMetEvent {
                associated_id: profile_id,
                token_type: TOKEN_TYPE_PROFILE,
                owner: profile_owner,
                total_reserved: reservation_pool_object.info.total_reserved,
                required_threshold: config.profile_threshold,
                timestamp: now,
            });
        };
        
        // Return excess payment
        if (coin::value(&remaining_payment) > 0) {
            transfer::public_transfer(remaining_payment, reserver);
        } else {
            coin::destroy_zero(remaining_payment);
        };
        
        // Emit reservation created event
        // amount field represents the actual reserved amount (net_amount)
        event::emit(ReservationCreatedEvent {
            associated_id: profile_id,
            token_type: TOKEN_TYPE_PROFILE,
            reserver,
            amount: net_amount,
            total_reserved: reservation_pool_object.info.total_reserved,
            threshold_met,
            reserved_at: now,
            fee_amount,
            creator_fee,
            platform_fee,
            treasury_fee,
        });
    }

    /// Reserve MYSO tokens towards a profile to support social proof token creation
    /// Platform version: platform fees go to platform treasury, includes platform validation
    /// Anyone can call this function - the profile owner is stored in the reservation pool
    #[allow(lint(self_transfer))]
    public fun reserve_towards_profile_with_platform(
        registry: &mut TokenRegistry,
        config: &SocialProofTokensConfig,
        reservation_pool_object: &mut ReservationPoolObject,
        treasury: &EcosystemTreasury,
        platform_registry: &PlatformRegistry,
        platform: &mut social_contracts::platform::Platform,
        block_list_registry: &BlockListRegistry,
        payment: Coin<MYSO>,
        amount: u64,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        // Check if trading is halted
        assert!(config.trading_enabled, ETradingHalted);
        
        // Prevent reservations after conversion to token
        assert!(!reservation_pool_object.converted, EReservationPoolConverted);
        
        let reserver = tx_context::sender(ctx);
        // Get profile ID and owner from reservation pool
        let profile_id = reservation_pool_object.info.associated_id;
        let profile_owner = reservation_pool_object.info.owner;
        let now = clock::timestamp_ms(clock);
        
        // Verify reservation pool is for a profile
        assert!(reservation_pool_object.info.token_type == TOKEN_TYPE_PROFILE, EInvalidTokenType);
        
        // Ensure reserver has enough funds
        assert!(coin::value(&payment) >= amount && amount > 0, EInsufficientFunds);
        
        // Platform validation
        let platform_id = object::uid_to_address(platform::id(platform));
        assert!(platform::is_approved(platform_registry, platform_id), ENotAuthorized);
        assert!(platform::has_joined_platform(platform, reserver), EUserNotJoinedPlatform);
        assert!(!block_list::is_blocked(block_list_registry, platform_id, reserver), EUserBlockedByPlatform);
        
        // Calculate fees upfront based on desired reservation amount
        validate_reservation_fees(config);
        let reservation_total_fee_bps = calculate_reservation_total_fee_bps(config);
        let fee_amount = calculate_fee_amount_safe(amount, reservation_total_fee_bps);
        
        // Determine if fees should be on top or deducted from amount
        let fees_on_top = coin::value(&payment) >= amount + fee_amount;
        let net_amount = if (fees_on_top) {
            // User has enough: reserve full amount, fees on top
            amount
        } else {
            // User doesn't have enough for fees on top: deduct fees from amount
            assert!(coin::value(&payment) >= amount, EInsufficientFunds);
            amount - fee_amount
        };
        
        // Calculate and distribute fees (platform version, no PoC for profiles)
        // Fee distribution calculates fees from 'amount' and deducts from payment
        // When fees_on_top: payment has amount+fees, after distribution: remaining = amount (correct!)
        // When fees deducted: payment has amount, after distribution: remaining = amount - fees (correct!)
        let (mut remaining_payment, fee_amount, creator_fee, platform_fee, treasury_fee) = distribute_reservation_fees_no_poc_with_platform(
            config,
            reservation_pool_object,
            amount,
            payment,
            treasury,
            platform,
            clock,
            ctx
        );
        
        // Check individual reservation limit (based on net amount)
        let max_individual_reservation = (config.profile_threshold * config.max_individual_reservation_bps) / BPS_DENOM;
        let current_reservation = if (table::contains(&reservation_pool_object.reservations, reserver)) {
            *table::borrow(&reservation_pool_object.reservations, reserver)
        } else {
            0
        };
        assert!(current_reservation + net_amount <= max_individual_reservation, EExceededMaxHold);
        
        // Extract net reservation payment
        let reservation_payment = coin::split(&mut remaining_payment, net_amount, ctx);
        balance::join(&mut reservation_pool_object.myso_balance, coin::into_balance(reservation_payment));

        // Update reserver's balance in the pool (store net amount)
        if (table::contains(&reservation_pool_object.reservations, reserver)) {
            let reservation_balance = table::borrow_mut(&mut reservation_pool_object.reservations, reserver);
            assert!(*reservation_balance <= MAX_U64 - net_amount, EOverflow);
            *reservation_balance = *reservation_balance + net_amount;
        } else {
            // DoS protection: limit number of unique reservers per pool
            let current_reservers_count = vector::length(&reservation_pool_object.reservers);
            assert!(current_reservers_count < config.max_reservers_per_pool, ETooManyReservers);
            
            table::add(&mut reservation_pool_object.reservations, reserver, net_amount);
            // Add to reservers list for tracking
            vector::push_back(&mut reservation_pool_object.reservers, reserver);
        };

        // Update total reserved (with net amount)
        assert!(reservation_pool_object.info.total_reserved <= MAX_U64 - net_amount, EOverflow);
        reservation_pool_object.info.total_reserved = reservation_pool_object.info.total_reserved + net_amount;

        // Update registry
        if (table::contains(&registry.reservation_pools, profile_id)) {
            let registry_pool = table::borrow_mut(&mut registry.reservation_pools, profile_id);
            registry_pool.total_reserved = reservation_pool_object.info.total_reserved;
        } else {
            // Create registry entry if it doesn't exist
            let reservation_pool = ReservationPool {
                associated_id: profile_id,
                token_type: TOKEN_TYPE_PROFILE,
                owner: profile_owner,
                total_reserved: reservation_pool_object.info.total_reserved,
                required_threshold: config.profile_threshold,
                created_at: now,
            };
            table::add(&mut registry.reservation_pools, profile_id, reservation_pool);
        };
        
        // Check if threshold was just met
        let threshold_met = reservation_pool_object.info.total_reserved >= config.profile_threshold;
        let was_threshold_met = (reservation_pool_object.info.total_reserved - net_amount) >= config.profile_threshold;
        
        // Emit threshold met event if this reservation pushed us over the threshold
        if (threshold_met && !was_threshold_met) {
            event::emit(ThresholdMetEvent {
                associated_id: profile_id,
                token_type: TOKEN_TYPE_PROFILE,
                owner: profile_owner,
                total_reserved: reservation_pool_object.info.total_reserved,
                required_threshold: config.profile_threshold,
                timestamp: now,
            });
        };
        
        // Return excess payment
        if (coin::value(&remaining_payment) > 0) {
            transfer::public_transfer(remaining_payment, reserver);
        } else {
            coin::destroy_zero(remaining_payment);
        };
        
        // Emit reservation created event
        // amount field represents the actual reserved amount (net_amount)
        event::emit(ReservationCreatedEvent {
            associated_id: profile_id,
            token_type: TOKEN_TYPE_PROFILE,
            reserver,
            amount: net_amount,
            total_reserved: reservation_pool_object.info.total_reserved,
            threshold_met,
            reserved_at: now,
            fee_amount,
            creator_fee,
            platform_fee,
            treasury_fee,
        });
    }

    /// Deduct gross withdrawal from reservation ledger and registry mirror.
    fun apply_reservation_withdrawal_ledger(
        registry: &mut TokenRegistry,
        reservation_pool_object: &mut ReservationPoolObject,
        reserver: address,
        associated_id: address,
        amount: u64,
    ) {
        let current_reservation = *table::borrow(&reservation_pool_object.reservations, reserver);
        assert!(current_reservation >= amount, EInsufficientLiquidity);
        if (current_reservation == amount) {
            table::remove(&mut reservation_pool_object.reservations, reserver);
            let mut i = 0;
            let len = vector::length(&reservation_pool_object.reservers);
            while (i < len) {
                if (*vector::borrow(&reservation_pool_object.reservers, i) == reserver) {
                    vector::remove(&mut reservation_pool_object.reservers, i);
                    break
                };
                i = i + 1;
            };
        } else {
            let reservation_balance = table::borrow_mut(&mut reservation_pool_object.reservations, reserver);
            *reservation_balance = *reservation_balance - amount;
        };
        reservation_pool_object.info.total_reserved = reservation_pool_object.info.total_reserved - amount;
        if (table::contains(&registry.reservation_pools, associated_id)) {
            let registry_pool = table::borrow_mut(&mut registry.reservation_pools, associated_id);
            registry_pool.total_reserved = reservation_pool_object.info.total_reserved;
        };
    }

    fun reservation_withdrawal_fee_split(
        config: &SocialProofTokensConfig,
        amount: u64
    ): (u64, u64, u64, u64, u64) {
        validate_reservation_fees(config);
        let reservation_total_fee_bps = calculate_reservation_total_fee_bps(config);
        let fee_amount = calculate_fee_amount_safe(amount, reservation_total_fee_bps);
        let creator_fee = calculate_component_fee_safe(
            fee_amount,
            config.reservation_creator_fee_bps,
            reservation_total_fee_bps
        );
        let platform_fee = calculate_component_fee_safe(
            fee_amount,
            config.reservation_platform_fee_bps,
            reservation_total_fee_bps
        );
        let treasury_fee = fee_amount - creator_fee - platform_fee;
        let net_refund = amount - fee_amount;
        (fee_amount, creator_fee, platform_fee, treasury_fee, net_refund)
    }

    /// Non-platform post withdrawal: split configured platform fee between PoC-aware creator
    /// routing and ecosystem per `config.non_platform_platform_to_*_bps` (defaults 50/50).
    fun distribute_reservation_withdraw_fees_non_platform_post(
        config: &SocialProofTokensConfig,
        min_vault_deposit_amount: u64,
        pool_owner: address,
        post: &Post,
        beneficiary_vault: &mut PoCBeneficiaryVault,
        treasury: &EcosystemTreasury,
        creator_fee: u64,
        platform_fee: u64,
        treasury_fee: u64,
        pool_balance: &mut Balance<MYSO>,
        clock: &Clock,
        ctx: &mut TxContext
    ): (u64, u64, u64) {
        let platform_fee_to_creator = (platform_fee * config.non_platform_platform_to_creator_bps) / BPS_DENOM;
        let platform_fee_to_treasury = platform_fee - platform_fee_to_creator;
        let creator_total = creator_fee + platform_fee_to_creator;
        let treasury_total = treasury_fee + platform_fee_to_treasury;
        if (creator_total > 0) {
            let mut creator_coin = coin::from_balance(balance::split(pool_balance, creator_total), ctx);
            distribute_reservation_creator_fee_with_owner(
                pool_owner,
                post,
                beneficiary_vault,
                creator_total,
                &mut creator_coin,
                min_vault_deposit_amount,
                clock,
                ctx
            );
            coin::destroy_zero(creator_coin);
        };
        if (treasury_total > 0) {
            let treasury_coin = coin::from_balance(balance::split(pool_balance, treasury_total), ctx);
            transfer::public_transfer(treasury_coin, profile::get_treasury_address(treasury));
        };
        (creator_total, 0, treasury_total)
    }

    /// Same as [`distribute_reservation_withdraw_fees_non_platform_post`] when no escrow slice exists.
    fun distribute_reservation_withdraw_fees_non_platform_post_no_vault(
        config: &SocialProofTokensConfig,
        pool_owner: address,
        post: &Post,
        treasury: &EcosystemTreasury,
        creator_fee: u64,
        platform_fee: u64,
        treasury_fee: u64,
        pool_balance: &mut Balance<MYSO>,
        ctx: &mut TxContext
    ): (u64, u64, u64) {
        let platform_fee_to_creator = (platform_fee * config.non_platform_platform_to_creator_bps) / BPS_DENOM;
        let platform_fee_to_treasury = platform_fee - platform_fee_to_creator;
        let creator_total = creator_fee + platform_fee_to_creator;
        let treasury_total = treasury_fee + platform_fee_to_treasury;
        if (creator_total > 0) {
            let mut creator_coin = coin::from_balance(balance::split(pool_balance, creator_total), ctx);
            distribute_reservation_creator_fee_without_vault(
                pool_owner,
                post,
                creator_total,
                &mut creator_coin,
                ctx
            );
            coin::destroy_zero(creator_coin);
        };
        if (treasury_total > 0) {
            let treasury_coin = coin::from_balance(balance::split(pool_balance, treasury_total), ctx);
            transfer::public_transfer(treasury_coin, profile::get_treasury_address(treasury));
        };
        (creator_total, 0, treasury_total)
    }

    /// Non-platform profile withdrawal: same 50/50 platform-fee convention as
    /// `distribute_reservation_fees_no_poc`.
    fun distribute_reservation_withdraw_fees_non_platform_profile(
        config: &SocialProofTokensConfig,
        pool_owner: address,
        treasury: &EcosystemTreasury,
        creator_fee: u64,
        platform_fee: u64,
        treasury_fee: u64,
        pool_balance: &mut Balance<MYSO>,
        ctx: &mut TxContext
    ): (u64, u64, u64) {
        let platform_fee_to_creator = (platform_fee * config.non_platform_platform_to_creator_bps) / BPS_DENOM;
        let platform_fee_to_treasury = platform_fee - platform_fee_to_creator;
        let creator_total = creator_fee + platform_fee_to_creator;
        let treasury_total = treasury_fee + platform_fee_to_treasury;
        if (creator_total > 0) {
            let mut creator_coin = coin::from_balance(balance::split(pool_balance, creator_total), ctx);
            distribute_reservation_creator_fee_no_poc_with_owner(
                pool_owner,
                creator_total,
                &mut creator_coin,
                ctx
            );
            coin::destroy_zero(creator_coin);
        };
        if (treasury_total > 0) {
            let treasury_coin = coin::from_balance(balance::split(pool_balance, treasury_total), ctx);
            transfer::public_transfer(treasury_coin, profile::get_treasury_address(treasury));
        };
        (creator_total, 0, treasury_total)
    }

    fun distribute_reservation_withdraw_fees_platform_post(
        pool_owner: address,
        post: &Post,
        beneficiary_vault: &mut PoCBeneficiaryVault,
        treasury: &EcosystemTreasury,
        platform: &mut social_contracts::platform::Platform,
        creator_fee: u64,
        platform_fee: u64,
        treasury_fee: u64,
        pool_balance: &mut Balance<MYSO>,
        min_vault_deposit_amount: u64,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        if (creator_fee > 0) {
            let mut creator_coin = coin::from_balance(balance::split(pool_balance, creator_fee), ctx);
            distribute_reservation_creator_fee_with_owner(
                pool_owner,
                post,
                beneficiary_vault,
                creator_fee,
                &mut creator_coin,
                min_vault_deposit_amount,
                clock,
                ctx
            );
            coin::destroy_zero(creator_coin);
        };
        if (platform_fee > 0) {
            let mut platform_fee_coin = coin::from_balance(balance::split(pool_balance, platform_fee), ctx);
            social_contracts::platform::add_to_treasury(platform, &mut platform_fee_coin, platform_fee, clock, ctx);
            coin::destroy_zero(platform_fee_coin);
        };
        if (treasury_fee > 0) {
            let treasury_coin = coin::from_balance(balance::split(pool_balance, treasury_fee), ctx);
            transfer::public_transfer(treasury_coin, profile::get_treasury_address(treasury));
        };
    }

    /// Same as [`distribute_reservation_withdraw_fees_platform_post`] when no escrow slice exists.
    fun distribute_reservation_withdraw_fees_platform_post_no_vault(
        pool_owner: address,
        post: &Post,
        treasury: &EcosystemTreasury,
        platform: &mut social_contracts::platform::Platform,
        creator_fee: u64,
        platform_fee: u64,
        treasury_fee: u64,
        pool_balance: &mut Balance<MYSO>,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        if (creator_fee > 0) {
            let mut creator_coin = coin::from_balance(balance::split(pool_balance, creator_fee), ctx);
            distribute_reservation_creator_fee_without_vault(
                pool_owner,
                post,
                creator_fee,
                &mut creator_coin,
                ctx
            );
            coin::destroy_zero(creator_coin);
        };
        if (platform_fee > 0) {
            let mut platform_fee_coin = coin::from_balance(balance::split(pool_balance, platform_fee), ctx);
            social_contracts::platform::add_to_treasury(platform, &mut platform_fee_coin, platform_fee, clock, ctx);
            coin::destroy_zero(platform_fee_coin);
        };
        if (treasury_fee > 0) {
            let treasury_coin = coin::from_balance(balance::split(pool_balance, treasury_fee), ctx);
            transfer::public_transfer(treasury_coin, profile::get_treasury_address(treasury));
        };
    }

    fun distribute_reservation_withdraw_fees_platform_profile(
        pool_owner: address,
        treasury: &EcosystemTreasury,
        platform: &mut social_contracts::platform::Platform,
        creator_fee: u64,
        platform_fee: u64,
        treasury_fee: u64,
        pool_balance: &mut Balance<MYSO>,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        if (creator_fee > 0) {
            let mut creator_coin = coin::from_balance(balance::split(pool_balance, creator_fee), ctx);
            distribute_reservation_creator_fee_no_poc_with_owner(
                pool_owner,
                creator_fee,
                &mut creator_coin,
                ctx
            );
            coin::destroy_zero(creator_coin);
        };
        if (platform_fee > 0) {
            let mut platform_fee_coin = coin::from_balance(balance::split(pool_balance, platform_fee), ctx);
            social_contracts::platform::add_to_treasury(platform, &mut platform_fee_coin, platform_fee, clock, ctx);
            coin::destroy_zero(platform_fee_coin);
        };
        if (treasury_fee > 0) {
            let treasury_coin = coin::from_balance(balance::split(pool_balance, treasury_fee), ctx);
            transfer::public_transfer(treasury_coin, profile::get_treasury_address(treasury));
        };
    }

    /// Withdraw MYSO reservation for a **post** pool (non-platform).
    /// `amount` is gross ledger reduction; caller receives `amount - reservation_fees`.
    /// Matches non-platform reserve fee routing (50/50 platform share; PoC on creator path).
    #[allow(lint(self_transfer))]
    public fun withdraw_reservation_for_post(
        registry: &mut TokenRegistry,
        config: &SocialProofTokensConfig,
        min_vault_deposit_amount: u64,
        reservation_pool_object: &mut ReservationPoolObject,
        treasury: &EcosystemTreasury,
        post: &Post,
        beneficiary_vault: &mut PoCBeneficiaryVault,
        amount: u64,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        let reserver = tx_context::sender(ctx);
        let associated_id = reservation_pool_object.info.associated_id;
        let now = clock::timestamp_ms(clock);

        assert!(!reservation_pool_object.converted, EReservationPoolConverted);
        assert!(amount > 0, EInsufficientFunds);
        assert!(reservation_pool_object.info.token_type == TOKEN_TYPE_POST, EInvalidTokenType);
        assert!(post::get_id_address(post) == associated_id, EInvalidID);

        assert!(table::contains(&reservation_pool_object.reservations, reserver), ENoTokensOwned);
        let current_reservation = *table::borrow(&reservation_pool_object.reservations, reserver);
        let pool_owner = reservation_pool_object.info.owner;

        let (fee_amount, creator_fee, platform_fee, treasury_fee, net_refund) =
            reservation_withdrawal_fee_split(config, amount);

        assert!(current_reservation >= amount, EInsufficientLiquidity);
        assert!(balance::value(&reservation_pool_object.myso_balance) >= amount, EInsufficientLiquidity);

        apply_reservation_withdrawal_ledger(registry, reservation_pool_object, reserver, associated_id, amount);

        let (ev_creator, ev_platform, ev_treasury) = if (fee_amount > 0) {
            distribute_reservation_withdraw_fees_non_platform_post(
                config,
                min_vault_deposit_amount,
                pool_owner,
                post,
                beneficiary_vault,
                treasury,
                creator_fee,
                platform_fee,
                treasury_fee,
                &mut reservation_pool_object.myso_balance,
                clock,
                ctx
            )
        } else {
            (0, 0, 0)
        };

        let refund_balance = balance::split(&mut reservation_pool_object.myso_balance, net_refund);
        let refund_coin = coin::from_balance(refund_balance, ctx);
        transfer::public_transfer(refund_coin, reserver);

        event::emit(ReservationWithdrawnEvent {
            associated_id,
            token_type: reservation_pool_object.info.token_type,
            reserver,
            amount,
            total_reserved: reservation_pool_object.info.total_reserved,
            withdrawn_at: now,
            fee_amount,
            creator_fee: ev_creator,
            platform_fee: ev_platform,
            treasury_fee: ev_treasury,
        });
    }

    /// Like [`withdraw_reservation_for_post`] but without a `PoCBeneficiaryVault` argument.
    /// Only for posts where [`post::tip_post_requires_beneficiary_vault_for_amount`] is false
    /// for the creator-fee slice. If an escrow deposit is required, aborts with
    /// [`EPostReserveRequiresBeneficiaryVault`].
    #[allow(lint(self_transfer))]
    public fun withdraw_reservation_for_post_simple(
        registry: &mut TokenRegistry,
        config: &SocialProofTokensConfig,
        reservation_pool_object: &mut ReservationPoolObject,
        treasury: &EcosystemTreasury,
        post: &Post,
        amount: u64,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        let reserver = tx_context::sender(ctx);
        let associated_id = reservation_pool_object.info.associated_id;
        let now = clock::timestamp_ms(clock);

        assert!(!reservation_pool_object.converted, EReservationPoolConverted);
        assert!(amount > 0, EInsufficientFunds);
        assert!(reservation_pool_object.info.token_type == TOKEN_TYPE_POST, EInvalidTokenType);
        assert!(post::get_id_address(post) == associated_id, EInvalidID);

        let creator_fee_check = reservation_creator_fee_for_vault_check(config, amount, false);
        assert!(
            !post::tip_post_requires_beneficiary_vault_for_amount(post, creator_fee_check),
            EPostReserveRequiresBeneficiaryVault
        );

        assert!(table::contains(&reservation_pool_object.reservations, reserver), ENoTokensOwned);
        let current_reservation = *table::borrow(&reservation_pool_object.reservations, reserver);
        let pool_owner = reservation_pool_object.info.owner;

        let (fee_amount, creator_fee, platform_fee, treasury_fee, net_refund) =
            reservation_withdrawal_fee_split(config, amount);

        assert!(current_reservation >= amount, EInsufficientLiquidity);
        assert!(balance::value(&reservation_pool_object.myso_balance) >= amount, EInsufficientLiquidity);

        apply_reservation_withdrawal_ledger(registry, reservation_pool_object, reserver, associated_id, amount);

        let (ev_creator, ev_platform, ev_treasury) = if (fee_amount > 0) {
            distribute_reservation_withdraw_fees_non_platform_post_no_vault(
                config,
                pool_owner,
                post,
                treasury,
                creator_fee,
                platform_fee,
                treasury_fee,
                &mut reservation_pool_object.myso_balance,
                ctx
            )
        } else {
            (0, 0, 0)
        };

        let refund_balance = balance::split(&mut reservation_pool_object.myso_balance, net_refund);
        let refund_coin = coin::from_balance(refund_balance, ctx);
        transfer::public_transfer(refund_coin, reserver);

        event::emit(ReservationWithdrawnEvent {
            associated_id,
            token_type: reservation_pool_object.info.token_type,
            reserver,
            amount,
            total_reserved: reservation_pool_object.info.total_reserved,
            withdrawn_at: now,
            fee_amount,
            creator_fee: ev_creator,
            platform_fee: ev_platform,
            treasury_fee: ev_treasury,
        });
    }

    /// Withdraw MYSO reservation for a **profile** pool (non-platform).
    #[allow(lint(self_transfer))]
    public fun withdraw_reservation_for_profile(
        registry: &mut TokenRegistry,
        config: &SocialProofTokensConfig,
        reservation_pool_object: &mut ReservationPoolObject,
        treasury: &EcosystemTreasury,
        amount: u64,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        let reserver = tx_context::sender(ctx);
        let associated_id = reservation_pool_object.info.associated_id;
        let now = clock::timestamp_ms(clock);

        assert!(!reservation_pool_object.converted, EReservationPoolConverted);
        assert!(amount > 0, EInsufficientFunds);
        assert!(reservation_pool_object.info.token_type == TOKEN_TYPE_PROFILE, EInvalidTokenType);

        assert!(table::contains(&reservation_pool_object.reservations, reserver), ENoTokensOwned);
        let current_reservation = *table::borrow(&reservation_pool_object.reservations, reserver);
        let pool_owner = reservation_pool_object.info.owner;

        let (fee_amount, creator_fee, platform_fee, treasury_fee, net_refund) =
            reservation_withdrawal_fee_split(config, amount);

        assert!(current_reservation >= amount, EInsufficientLiquidity);
        assert!(balance::value(&reservation_pool_object.myso_balance) >= amount, EInsufficientLiquidity);

        apply_reservation_withdrawal_ledger(registry, reservation_pool_object, reserver, associated_id, amount);

        let (ev_creator, ev_platform, ev_treasury) = if (fee_amount > 0) {
            distribute_reservation_withdraw_fees_non_platform_profile(
                config,
                pool_owner,
                treasury,
                creator_fee,
                platform_fee,
                treasury_fee,
                &mut reservation_pool_object.myso_balance,
                ctx
            )
        } else {
            (0, 0, 0)
        };

        let refund_balance = balance::split(&mut reservation_pool_object.myso_balance, net_refund);
        let refund_coin = coin::from_balance(refund_balance, ctx);
        transfer::public_transfer(refund_coin, reserver);

        event::emit(ReservationWithdrawnEvent {
            associated_id,
            token_type: reservation_pool_object.info.token_type,
            reserver,
            amount,
            total_reserved: reservation_pool_object.info.total_reserved,
            withdrawn_at: now,
            fee_amount,
            creator_fee: ev_creator,
            platform_fee: ev_platform,
            treasury_fee: ev_treasury,
        });
    }

    /// Withdraw from a **post** reservation pool via an approved platform (PoC-aware creator fees).
    #[allow(lint(self_transfer))]
    public fun withdraw_reservation_with_platform_for_post(
        registry: &mut TokenRegistry,
        config: &SocialProofTokensConfig,
        min_vault_deposit_amount: u64,
        reservation_pool_object: &mut ReservationPoolObject,
        treasury: &EcosystemTreasury,
        platform_registry: &PlatformRegistry,
        platform: &mut social_contracts::platform::Platform,
        block_list_registry: &BlockListRegistry,
        post: &Post,
        beneficiary_vault: &mut PoCBeneficiaryVault,
        amount: u64,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        let reserver = tx_context::sender(ctx);
        let associated_id = reservation_pool_object.info.associated_id;
        let now = clock::timestamp_ms(clock);

        assert!(!reservation_pool_object.converted, EReservationPoolConverted);
        assert!(amount > 0, EInsufficientFunds);
        assert!(reservation_pool_object.info.token_type == TOKEN_TYPE_POST, EInvalidTokenType);
        assert!(post::get_id_address(post) == associated_id, EInvalidID);

        let platform_id = object::uid_to_address(platform::id(platform));
        assert!(platform::is_approved(platform_registry, platform_id), ENotAuthorized);
        assert!(platform::has_joined_platform(platform, reserver), EUserNotJoinedPlatform);
        assert!(!block_list::is_blocked(block_list_registry, platform_id, reserver), EUserBlockedByPlatform);

        assert!(table::contains(&reservation_pool_object.reservations, reserver), ENoTokensOwned);
        let current_reservation = *table::borrow(&reservation_pool_object.reservations, reserver);
        let pool_owner = reservation_pool_object.info.owner;

        let (fee_amount, creator_fee, platform_fee, treasury_fee, net_refund) =
            reservation_withdrawal_fee_split(config, amount);

        assert!(current_reservation >= amount, EInsufficientLiquidity);
        assert!(balance::value(&reservation_pool_object.myso_balance) >= amount, EInsufficientLiquidity);

        apply_reservation_withdrawal_ledger(registry, reservation_pool_object, reserver, associated_id, amount);

        if (fee_amount > 0) {
            distribute_reservation_withdraw_fees_platform_post(
                pool_owner,
                post,
                beneficiary_vault,
                treasury,
                platform,
                creator_fee,
                platform_fee,
                treasury_fee,
                &mut reservation_pool_object.myso_balance,
                min_vault_deposit_amount,
                clock,
                ctx
            );
        };

        let refund_balance = balance::split(&mut reservation_pool_object.myso_balance, net_refund);
        let refund_coin = coin::from_balance(refund_balance, ctx);
        transfer::public_transfer(refund_coin, reserver);

        event::emit(ReservationWithdrawnEvent {
            associated_id,
            token_type: reservation_pool_object.info.token_type,
            reserver,
            amount,
            total_reserved: reservation_pool_object.info.total_reserved,
            withdrawn_at: now,
            fee_amount,
            creator_fee,
            platform_fee,
            treasury_fee,
        });
    }

    /// Like [`withdraw_reservation_with_platform_for_post`] but without a `PoCBeneficiaryVault`.
    /// Only for posts where [`post::tip_post_requires_beneficiary_vault_for_amount`] is false
    /// for the creator-fee slice. If an escrow deposit is required, aborts with
    /// [`EPostReserveRequiresBeneficiaryVault`].
    #[allow(lint(self_transfer))]
    public fun withdraw_reservation_with_platform_for_post_simple(
        registry: &mut TokenRegistry,
        config: &SocialProofTokensConfig,
        reservation_pool_object: &mut ReservationPoolObject,
        treasury: &EcosystemTreasury,
        platform_registry: &PlatformRegistry,
        platform: &mut social_contracts::platform::Platform,
        block_list_registry: &BlockListRegistry,
        post: &Post,
        amount: u64,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        let reserver = tx_context::sender(ctx);
        let associated_id = reservation_pool_object.info.associated_id;
        let now = clock::timestamp_ms(clock);

        assert!(!reservation_pool_object.converted, EReservationPoolConverted);
        assert!(amount > 0, EInsufficientFunds);
        assert!(reservation_pool_object.info.token_type == TOKEN_TYPE_POST, EInvalidTokenType);
        assert!(post::get_id_address(post) == associated_id, EInvalidID);

        let platform_id = object::uid_to_address(platform::id(platform));
        assert!(platform::is_approved(platform_registry, platform_id), ENotAuthorized);
        assert!(platform::has_joined_platform(platform, reserver), EUserNotJoinedPlatform);
        assert!(!block_list::is_blocked(block_list_registry, platform_id, reserver), EUserBlockedByPlatform);

        let creator_fee_check = reservation_creator_fee_for_vault_check(config, amount, true);
        assert!(
            !post::tip_post_requires_beneficiary_vault_for_amount(post, creator_fee_check),
            EPostReserveRequiresBeneficiaryVault
        );

        assert!(table::contains(&reservation_pool_object.reservations, reserver), ENoTokensOwned);
        let current_reservation = *table::borrow(&reservation_pool_object.reservations, reserver);
        let pool_owner = reservation_pool_object.info.owner;

        let (fee_amount, creator_fee, platform_fee, treasury_fee, net_refund) =
            reservation_withdrawal_fee_split(config, amount);

        assert!(current_reservation >= amount, EInsufficientLiquidity);
        assert!(balance::value(&reservation_pool_object.myso_balance) >= amount, EInsufficientLiquidity);

        apply_reservation_withdrawal_ledger(registry, reservation_pool_object, reserver, associated_id, amount);

        if (fee_amount > 0) {
            distribute_reservation_withdraw_fees_platform_post_no_vault(
                pool_owner,
                post,
                treasury,
                platform,
                creator_fee,
                platform_fee,
                treasury_fee,
                &mut reservation_pool_object.myso_balance,
                clock,
                ctx
            );
        };

        let refund_balance = balance::split(&mut reservation_pool_object.myso_balance, net_refund);
        let refund_coin = coin::from_balance(refund_balance, ctx);
        transfer::public_transfer(refund_coin, reserver);

        event::emit(ReservationWithdrawnEvent {
            associated_id,
            token_type: reservation_pool_object.info.token_type,
            reserver,
            amount,
            total_reserved: reservation_pool_object.info.total_reserved,
            withdrawn_at: now,
            fee_amount,
            creator_fee,
            platform_fee,
            treasury_fee,
        });
    }

    /// Withdraw from a **profile** reservation pool via an approved platform.
    #[allow(lint(self_transfer))]
    public fun withdraw_reservation_with_platform_for_profile(
        registry: &mut TokenRegistry,
        config: &SocialProofTokensConfig,
        reservation_pool_object: &mut ReservationPoolObject,
        treasury: &EcosystemTreasury,
        platform_registry: &PlatformRegistry,
        platform: &mut social_contracts::platform::Platform,
        block_list_registry: &BlockListRegistry,
        amount: u64,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        let reserver = tx_context::sender(ctx);
        let associated_id = reservation_pool_object.info.associated_id;
        let now = clock::timestamp_ms(clock);

        assert!(!reservation_pool_object.converted, EReservationPoolConverted);
        assert!(amount > 0, EInsufficientFunds);
        assert!(reservation_pool_object.info.token_type == TOKEN_TYPE_PROFILE, EInvalidTokenType);

        let platform_id = object::uid_to_address(platform::id(platform));
        assert!(platform::is_approved(platform_registry, platform_id), ENotAuthorized);
        assert!(platform::has_joined_platform(platform, reserver), EUserNotJoinedPlatform);
        assert!(!block_list::is_blocked(block_list_registry, platform_id, reserver), EUserBlockedByPlatform);

        assert!(table::contains(&reservation_pool_object.reservations, reserver), ENoTokensOwned);
        let current_reservation = *table::borrow(&reservation_pool_object.reservations, reserver);
        let pool_owner = reservation_pool_object.info.owner;

        let (fee_amount, creator_fee, platform_fee, treasury_fee, net_refund) =
            reservation_withdrawal_fee_split(config, amount);

        assert!(current_reservation >= amount, EInsufficientLiquidity);
        assert!(balance::value(&reservation_pool_object.myso_balance) >= amount, EInsufficientLiquidity);

        apply_reservation_withdrawal_ledger(registry, reservation_pool_object, reserver, associated_id, amount);

        if (fee_amount > 0) {
            distribute_reservation_withdraw_fees_platform_profile(
                pool_owner,
                treasury,
                platform,
                creator_fee,
                platform_fee,
                treasury_fee,
                &mut reservation_pool_object.myso_balance,
                clock,
                ctx
            );
        };

        let refund_balance = balance::split(&mut reservation_pool_object.myso_balance, net_refund);
        let refund_coin = coin::from_balance(refund_balance, ctx);
        transfer::public_transfer(refund_coin, reserver);

        event::emit(ReservationWithdrawnEvent {
            associated_id,
            token_type: reservation_pool_object.info.token_type,
            reserver,
            amount,
            total_reserved: reservation_pool_object.info.total_reserved,
            withdrawn_at: now,
            fee_amount,
            creator_fee,
            platform_fee,
            treasury_fee,
        });
    }

    /// Shared pool-creation logic for create-with-SPT and late-enable entries.
    public(package) fun bootstrap_reservation_pool_for_post_id(
        registry: &mut TokenRegistry,
        config: &SocialProofTokensConfig,
        associated_id: address,
        owner: address,
        clock: &Clock,
        ctx: &mut TxContext,
    ): address {
        assert!(config.trading_enabled, ETradingHalted);
        assert!(!table::contains(&registry.reservation_pools, associated_id), ETokenAlreadyExists);

        let now = clock::timestamp_ms(clock);
        let required_threshold = config.post_threshold;

        let reservation_pool = ReservationPool {
            associated_id,
            token_type: TOKEN_TYPE_POST,
            owner,
            total_reserved: 0,
            required_threshold,
            created_at: now,
        };

        let reservation_pool_object = ReservationPoolObject {
            id: object::new(ctx),
            info: reservation_pool,
            myso_balance: balance::zero(),
            reservations: table::new(ctx),
            reservers: vector::empty(),
            converted: false,
            version: upgrade::current_version(),
        };

        let pool_info = ReservationPool {
            associated_id: reservation_pool_object.info.associated_id,
            token_type: reservation_pool_object.info.token_type,
            owner: reservation_pool_object.info.owner,
            total_reserved: reservation_pool_object.info.total_reserved,
            required_threshold: reservation_pool_object.info.required_threshold,
            created_at: reservation_pool_object.info.created_at,
        };
        table::add(&mut registry.reservation_pools, associated_id, pool_info);

        let pool_object_id = object::uid_to_address(&reservation_pool_object.id);

        event::emit(ReservationPoolCreatedEvent {
            associated_id,
            token_type: TOKEN_TYPE_POST,
            owner,
            required_threshold,
            pool_object_id,
            created_at: now,
        });

        transfer::share_object(reservation_pool_object);
        pool_object_id
    }

    /// Create a post and bootstrap its SPT reservation pool in one transaction.
    public entry fun create_post_with_reservation_pool(
        token_registry: &mut TokenRegistry,
        spt_config: &SocialProofTokensConfig,
        registry: &UsernameRegistry,
        platform_registry: &PlatformRegistry,
        platform: &platform::Platform,
        block_list_registry: &BlockListRegistry,
        post_config: &PostConfig,
        memory_config: &MemoryConfig,
        content: String,
        media_urls: Option<vector<String>>,
        mentions: Option<vector<address>>,
        metadata_json: Option<String>,
        allow_comments: Option<bool>,
        allow_reactions: Option<bool>,
        allow_reposts: Option<bool>,
        allow_quotes: Option<bool>,
        allow_tips: Option<bool>,
        access_kind: u8,
        subscription_service_id: Option<ID>,
        linked_mydata_id: Option<ID>,
        subscription_min_tier_level: Option<u64>,
        mydata_registry: &mydata::MyDataRegistry,
        memory_account: &MemoryAccount,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        assert!(spt_config.trading_enabled, ETradingHalted);
        let access = post::post_access_from_parts(
            access_kind,
            subscription_service_id,
            linked_mydata_id,
            subscription_min_tier_level,
        );
        let post = post::create_post_object_for_spt(
            registry,
            platform_registry,
            platform,
            block_list_registry,
            post_config,
            memory_config,
            content,
            vector[],
            media_urls,
            mentions,
            metadata_json,
            allow_comments,
            allow_reactions,
            allow_reposts,
            allow_quotes,
            allow_tips,
            access,
            mydata_registry,
            memory_account,
            clock,
            ctx,
        );
        let associated_id = post::get_id_address(&post);
        let owner = post::get_post_owner(&post);
        let pool_object_id = bootstrap_reservation_pool_for_post_id(
            token_registry,
            spt_config,
            associated_id,
            owner,
            clock,
            ctx,
        );
        let _post_id = post::share_and_emit_spt_post(post, pool_object_id, clock);
    }

    /// Late-enable SPT on an existing post that is not already SPT-enabled.
    /// Replaces the old `create_reservation_pool_for_post` entry.
    public entry fun enable_spt_for_post(
        registry: &mut TokenRegistry,
        config: &SocialProofTokensConfig,
        post: &mut Post,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        let caller = tx_context::sender(ctx);
        let associated_id = post::get_id_address(post);
        let owner = post::get_post_owner(post);

        assert!(caller == owner, ENotAuthorized);
        post::assert_not_deleted(post);
        assert!(option::is_none(post::get_spt_id(post)), ESptAlreadyEnabled);
        assert!(!table::contains(&registry.reservation_pools, associated_id), ESptAlreadyEnabled);
        assert!(!table::contains(&registry.tokens, associated_id), ESptAlreadyEnabled);

        let pool_object_id = bootstrap_reservation_pool_for_post_id(
            registry,
            config,
            associated_id,
            owner,
            clock,
            ctx,
        );
        post::set_enable_spt(post, true);
        post::set_spt_id(post, pool_object_id);
    }

    /// Create a new reservation pool for a profile
    public entry fun create_reservation_pool_for_profile(
        registry: &mut TokenRegistry,
        config: &SocialProofTokensConfig,
        profile: &Profile,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        // Check if trading is halted
        assert!(config.trading_enabled, ETradingHalted);
        
        let caller = tx_context::sender(ctx);
        let associated_id = profile::get_id_address(profile);
        let owner = profile::owner(profile);
        
        // Verify caller is the actual profile owner
        assert!(caller == owner, ENotAuthorized);
        
        // Verify profile ID matches
        assert!(associated_id == profile::get_id_address(profile), EInvalidID);
        
        // Check if reservation pool already exists
        assert!(!table::contains(&registry.reservation_pools, associated_id), ETokenAlreadyExists);
        
        let now = clock::timestamp_ms(clock);
        let required_threshold = config.profile_threshold;
        
        // Create reservation pool info (without reservers vector - only in ReservationPoolObject)
        let reservation_pool = ReservationPool {
            associated_id,
            token_type: TOKEN_TYPE_PROFILE,
            owner,
            total_reserved: 0,
            required_threshold,
            created_at: now,
        };
        
        // Create reservation pool object first (before moving reservation_pool)
        let reservation_pool_object = ReservationPoolObject {
            id: object::new(ctx),
            info: reservation_pool,
            myso_balance: balance::zero(),
            reservations: table::new(ctx),
            reservers: vector::empty(),
            converted: false,
            version: upgrade::current_version(),
        };
        
        // Add to registry (reconstruct ReservationPool from object's info since original was moved)
        let pool_info = ReservationPool {
            associated_id: reservation_pool_object.info.associated_id,
            token_type: reservation_pool_object.info.token_type,
            owner: reservation_pool_object.info.owner,
            total_reserved: reservation_pool_object.info.total_reserved,
            required_threshold: reservation_pool_object.info.required_threshold,
            created_at: reservation_pool_object.info.created_at,
        };
        table::add(&mut registry.reservation_pools, associated_id, pool_info);
        
        let pool_object_id = object::uid_to_address(&reservation_pool_object.id);
        
        // Emit reservation pool created event
        event::emit(ReservationPoolCreatedEvent {
            associated_id,
            token_type: TOKEN_TYPE_PROFILE,
            owner,
            required_threshold,
            pool_object_id,
            created_at: now,
        });
        
        transfer::share_object(reservation_pool_object);
    }

    /// Check if reservation threshold is met for auction creation
    public fun can_create_auction(
        registry: &TokenRegistry,
        config: &SocialProofTokensConfig,
        associated_id: address
    ): bool {
        if (!table::contains(&registry.reservation_pools, associated_id)) {
            return false
        };
        
        let reservation_pool = table::borrow(&registry.reservation_pools, associated_id);
        let required_threshold = if (reservation_pool.token_type == TOKEN_TYPE_PROFILE) {
            config.profile_threshold
        } else {
            config.post_threshold
        };
        reservation_pool.total_reserved >= required_threshold
    }
    
    /// Create a social proof token directly from a reservation pool once threshold is met
    /// This replaces the auction system - only the post/profile owner can call this
    public entry fun create_social_proof_token(
        registry: &mut TokenRegistry,
        config: &SocialProofTokensConfig,
        reservation_pool_object: &mut ReservationPoolObject,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        // Check if trading is halted
        assert!(config.trading_enabled, ETradingHalted);
        
        let caller = tx_context::sender(ctx);
        let associated_id = reservation_pool_object.info.associated_id;
        
        // Verify caller is the owner of the post/profile
        assert!(caller == reservation_pool_object.info.owner, ENotAuthorized);
        
        // Check if reservation threshold has been met
        assert!(can_create_auction(registry, config, associated_id), EViralThresholdNotMet);
        
        // Verify token has not already been created
        assert!(!table::contains(&registry.tokens, associated_id), ETokenAlreadyExists);
        
        // 1 MYSO net reserved = 1 SPT. `S0 = total_reserved` (nano-MYSO = nano-SPT).
        let total_reserved = reservation_pool_object.info.total_reserved;
        assert!(total_reserved > 0, ENoContribution);
        let initial_token_supply = total_reserved;
        
        // Create token info
        let token_info = TokenInfo {
            id: @0x0, // Temporary, will be updated
            token_type: reservation_pool_object.info.token_type,
            owner: reservation_pool_object.info.owner,
            associated_id,
            circulating_supply: initial_token_supply,
            base_price: FIXED_BASE_PRICE,
            quadratic_coefficient: config.quadratic_coefficient,
            launch_supply: initial_token_supply,
            created_at: clock::timestamp_ms(clock),
        };
        
        // Create token pool
        let pool_id = object::new(ctx);
        let pool_address = object::uid_to_address(&pool_id);
        
        // Update token info with actual pool address
        let mut updated_token_info = token_info;
        updated_token_info.id = pool_address;
        
        // Create a copy of token info for the pool (since TokenInfo doesn't have copy, we'll reconstruct)
        let pool_token_info = TokenInfo {
            id: updated_token_info.id,
            token_type: updated_token_info.token_type,
            owner: updated_token_info.owner,
            associated_id: updated_token_info.associated_id,
            circulating_supply: updated_token_info.circulating_supply,
            base_price: updated_token_info.base_price,
            quadratic_coefficient: updated_token_info.quadratic_coefficient,
            launch_supply: updated_token_info.launch_supply,
            created_at: updated_token_info.created_at,
        };
        
        let mut token_pool = TokenPool {
            id: pool_id,
            info: pool_token_info,
            myso_balance: balance::zero(),
            holders: table::new(ctx),
            revenue_manifest: option::none(),
            version: upgrade::current_version(),
        };
        
        // Distribute tokens to reservers proportionally
        // Limit number of reservers to prevent DoS via gas exhaustion
        let reservers = &reservation_pool_object.reservers;
        let num_reservers = vector::length(reservers);
        assert!(num_reservers <= config.max_reservers_per_pool, ETooManyReservers);
        
        let mut distributed_total = 0;
        let mut i = 0;
        while (i < num_reservers) {
            let reserver = *vector::borrow(reservers, i);
            let reservation_amount = *table::borrow(&reservation_pool_object.reservations, reserver);
            
            // Calculate token amount based on reserver's proportion of total reservation
            // Use u128 to avoid overflow when reservation_amount * initial_token_supply exceeds u64
            let token_amount = (((reservation_amount as u128) * (initial_token_supply as u128)) / (total_reserved as u128)) as u64;
            
            if (token_amount > 0) {
                // Update holder's balance in the pool
                // Handle duplicate reservers: if already exists, add to existing balance
                if (table::contains(&token_pool.holders, reserver)) {
                    let existing_balance = table::borrow_mut(&mut token_pool.holders, reserver);
                    assert!(*existing_balance <= MAX_U64 - token_amount, EOverflow);
                    *existing_balance = *existing_balance + token_amount;
                } else {
                    table::add(&mut token_pool.holders, reserver, token_amount);
                };
                
                // Track distributed tokens to ensure accurate circulating supply
                assert!(distributed_total <= MAX_U64 - token_amount, EOverflow);
                distributed_total = distributed_total + token_amount;
                
                // Create social token for the reserver
                let social_token = SocialToken {
                    id: object::new(ctx),
                    pool_id: pool_address,
                    token_type: reservation_pool_object.info.token_type,
                    amount: token_amount,
                };
                
                // Transfer social token to reserver
                transfer::transfer(social_token, reserver);
            };
            
            i = i + 1;
        };
        
        // Handle rounding remainder: allocate any undistributed tokens to the owner
        let remainder = initial_token_supply - distributed_total;
        if (remainder > 0) {
            // Allocate remainder to the owner
            if (table::contains(&token_pool.holders, reservation_pool_object.info.owner)) {
                let owner_balance = table::borrow_mut(&mut token_pool.holders, reservation_pool_object.info.owner);
                assert!(*owner_balance <= MAX_U64 - remainder, EOverflow);
                *owner_balance = *owner_balance + remainder;
            } else {
                table::add(&mut token_pool.holders, reservation_pool_object.info.owner, remainder);
            };
            distributed_total = distributed_total + remainder;
        };
        
        // Update circulating supply to match actually distributed tokens
        token_pool.info.circulating_supply = distributed_total;
        updated_token_info.circulating_supply = distributed_total;
        token_pool.info.launch_supply = distributed_total;
        updated_token_info.launch_supply = distributed_total;
        
        // Transfer all reserved MYSO to the token pool as initial liquidity
        balance::join(&mut token_pool.myso_balance, balance::withdraw_all(&mut reservation_pool_object.myso_balance));
        
        // Snapshot for event (denominator for indexer proportional split) before clearing on-chain state
        let total_reserved_at_launch = reservation_pool_object.info.total_reserved;

        // Mark reservation pool as converted and clear total reserved
        reservation_pool_object.converted = true;
        reservation_pool_object.info.total_reserved = 0;
        
        // Update registry reservation pool entry to reflect conversion
        if (table::contains(&registry.reservation_pools, associated_id)) {
            let registry_pool = table::borrow_mut(&mut registry.reservation_pools, associated_id);
            registry_pool.total_reserved = 0;
        };
        
        // Add to registry (use updated_token_info which has the correct circulating_supply)
        table::add(&mut registry.tokens, associated_id, updated_token_info);
        
        // Emit token created event (use token_pool.info which has the final state)
        event::emit(TokenPoolCreatedEvent {
            id: pool_address,
            token_type: token_pool.info.token_type,
            owner: token_pool.info.owner,
            associated_id: token_pool.info.associated_id,
            base_price: token_pool.info.base_price,
            quadratic_coefficient: token_pool.info.quadratic_coefficient,
            circulating_supply: token_pool.info.circulating_supply,
            total_reserved_at_launch,
            launch_supply: token_pool.info.launch_supply,
        });
        
        // Share the token pool
        transfer::share_object(token_pool);
    }

    // === PoC Revenue Redirection Functions ===

    /// Copy `post::revenue_manifest` into a matching POST `TokenPool` and emit `PocRedirectionUpdatedEvent`.
    public(package) fun sync_token_pool_manifest_from_post(
        registry: &TokenRegistry,
        pool: &mut TokenPool,
        post: &Post,
        updated_by: address,
        clock: &Clock,
        _ctx: &TxContext,
    ) {
        assert!(pool.info.token_type == TOKEN_TYPE_POST, EInvalidTokenType);
        let post_id = post::get_id_address(post);
        assert!(post_id == pool.info.associated_id, EInvalidID);
        assert!(token_exists(registry, post_id), ETokenNotFound);

        pool.revenue_manifest = post::revenue_manifest(post);

        event::emit(PocRedirectionUpdatedEvent {
            pool_id: object::uid_to_address(&pool.id),
            post_id,
            redirect_to: option::none(),
            redirect_percentage: option::none(),
            poc_redirection_kind: 0,
            updated_by,
            timestamp: clock::timestamp_ms(clock),
        });
    }

    /// Legacy alias for manifest sync callers during migration.
    public(package) fun sync_token_pool_poc_from_post(
        registry: &TokenRegistry,
        pool: &mut TokenPool,
        post: &Post,
        updated_by: address,
        clock: &Clock,
        ctx: &TxContext,
    ) {
        sync_token_pool_manifest_from_post(registry, pool, post, updated_by, clock, ctx);
    }

    /// Update PoC redirection data for a token pool (called by PoC system)
    /// This function copies PoC data from a post into the corresponding token pool
    public entry fun update_token_poc_data(
        registry: &TokenRegistry,
        pool: &mut TokenPool,
        post: &Post,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        let caller = tx_context::sender(ctx);
        assert!(caller == post::get_post_owner(post), ENotAuthorized);
        sync_token_pool_manifest_from_post(registry, pool, post, caller, clock, ctx);
    }

    fun pool_manifest_has_escrow_payout(pool: &TokenPool, amount: u64): bool {
        if (amount == 0 || option::is_none(&pool.revenue_manifest)) {
            return false
        };
        media_asset::manifest_has_escrow_payout(option::borrow(&pool.revenue_manifest), amount)
    }

    fun should_apply_pool_revenue_manifest(pool: &TokenPool): bool {
        pool.info.token_type == TOKEN_TYPE_POST && option::is_some(&pool.revenue_manifest)
    }

    fun apply_pool_revenue_manifest_coin(
        pool: &TokenPool,
        intended_recipient: address,
        amount: u64,
        coins: &mut Coin<MYSO>,
        ctx: &mut TxContext
    ) {
        let manifest = option::borrow(&pool.revenue_manifest);
        let entries = media_asset::manifest_entries(manifest);
        let len = vector::length(entries);
        let bps_total = media_asset::manifest_bps_total();

        let mut fee_coins = coin::split(coins, amount, ctx);
        let mut i = 0;
        while (i < len) {
            let e = vector::borrow(entries, i);
            let slice = (amount * media_asset::manifest_entry_share_bps(e)) / bps_total;
            if (slice > 0) {
                let pay_coins = coin::split(&mut fee_coins, slice, ctx);
                assert!(media_asset::manifest_entry_payout_mode(e) == media_asset::payout_wallet(), EPostPoolEscrowTradingBlocked);
                transfer::public_transfer(pay_coins, media_asset::manifest_entry_beneficiary(e));
            };
            i = i + 1;
        };

        let remainder = coin::value(&fee_coins);
        if (remainder > 0) {
            transfer::public_transfer(fee_coins, intended_recipient);
        } else {
            coin::destroy_zero(fee_coins);
        };
    }

    fun apply_post_revenue_manifest_coin(
        post: &Post,
        beneficiary_vault: &mut PoCBeneficiaryVault,
        intended_recipient: address,
        amount: u64,
        coins: &mut Coin<MYSO>,
        object_id: address,
        min_vault_deposit_amount: u64,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        if (!post::monetization_enabled(post)) {
            let fee_coin = coin::split(coins, amount, ctx);
            transfer::public_transfer(fee_coin, intended_recipient);
            return
        };

        let manifest_opt = post::revenue_manifest(post);
        if (option::is_none(&manifest_opt)) {
            let fee_coin = coin::split(coins, amount, ctx);
            transfer::public_transfer(fee_coin, intended_recipient);
            return
        };

        let manifest = option::borrow(&manifest_opt);
        let entries = media_asset::manifest_entries(manifest);
        let len = vector::length(entries);
        let bps_total = media_asset::manifest_bps_total();

        let mut fee_coins = coin::split(coins, amount, ctx);
        let mut i = 0;
        while (i < len) {
            let e = vector::borrow(entries, i);
            let slice = (amount * media_asset::manifest_entry_share_bps(e)) / bps_total;
            if (slice > 0) {
                let pay_coins = coin::split(&mut fee_coins, slice, ctx);
                if (media_asset::manifest_entry_payout_mode(e) == media_asset::payout_escrow()) {
                    assert!(poc_vault::beneficiary_address(beneficiary_vault) == media_asset::manifest_entry_beneficiary(e), EInvalidFeeConfig);
                    poc_vault::deposit_coin<MYSO>(
                        beneficiary_vault,
                        media_asset::manifest_entry_beneficiary(e),
                        pay_coins,
                        option::some(object_id),
                        min_vault_deposit_amount,
                        clock,
                        ctx
                    );
                } else {
                    transfer::public_transfer(pay_coins, media_asset::manifest_entry_beneficiary(e));
                };
            };
            i = i + 1;
        };

        let remainder = coin::value(&fee_coins);
        if (remainder > 0) {
            transfer::public_transfer(fee_coins, intended_recipient);
        } else {
            coin::destroy_zero(fee_coins);
        };
    }

    /// Same as [`apply_post_revenue_manifest_coin`] when no escrow slice exists for `amount`.
    fun apply_post_revenue_manifest_coin_without_vault(
        post: &Post,
        intended_recipient: address,
        amount: u64,
        coins: &mut Coin<MYSO>,
        ctx: &mut TxContext
    ) {
        if (!post::monetization_enabled(post)) {
            let fee_coin = coin::split(coins, amount, ctx);
            transfer::public_transfer(fee_coin, intended_recipient);
            return
        };

        let manifest_opt = post::revenue_manifest(post);
        if (option::is_none(&manifest_opt)) {
            let fee_coin = coin::split(coins, amount, ctx);
            transfer::public_transfer(fee_coin, intended_recipient);
            return
        };

        let manifest = option::borrow(&manifest_opt);
        let entries = media_asset::manifest_entries(manifest);
        let len = vector::length(entries);
        let bps_total = media_asset::manifest_bps_total();

        let mut fee_coins = coin::split(coins, amount, ctx);
        let mut i = 0;
        while (i < len) {
            let e = vector::borrow(entries, i);
            let slice = (amount * media_asset::manifest_entry_share_bps(e)) / bps_total;
            if (slice > 0) {
                if (media_asset::manifest_entry_payout_mode(e) == media_asset::payout_escrow()) {
                    abort EPostReserveRequiresBeneficiaryVault
                };
                let pay_coins = coin::split(&mut fee_coins, slice, ctx);
                transfer::public_transfer(pay_coins, media_asset::manifest_entry_beneficiary(e));
            };
            i = i + 1;
        };

        let remainder = coin::value(&fee_coins);
        if (remainder > 0) {
            transfer::public_transfer(fee_coins, intended_recipient);
        } else {
            coin::destroy_zero(fee_coins);
        };
    }

    fun distribute_reservation_creator_fee_without_vault(
        pool_owner: address,
        post: &Post,
        creator_fee_amount: u64,
        creator_fee_coin: &mut Coin<MYSO>,
        ctx: &mut TxContext
    ) {
        if (creator_fee_amount == 0) {
            return
        };

        if (post::monetization_enabled(post) && option::is_some(&post::revenue_manifest(post))) {
            apply_post_revenue_manifest_coin_without_vault(
                post,
                pool_owner,
                creator_fee_amount,
                creator_fee_coin,
                ctx
            );
        } else {
            let fee_coin = coin::split(creator_fee_coin, creator_fee_amount, ctx);
            transfer::public_transfer(fee_coin, pool_owner);
        };
    }

    /// Non-platform reservation fees for posts that do not require a beneficiary vault.
    public(package) fun distribute_reservation_fees_with_post_no_vault(
        config: &SocialProofTokensConfig,
        reservation_pool: &ReservationPoolObject,
        post: &Post,
        amount: u64,
        mut payment: Coin<MYSO>,
        treasury: &EcosystemTreasury,
        ctx: &mut TxContext
    ): (Coin<MYSO>, u64, u64, u64, u64) {
        validate_reservation_fees(config);
        let reservation_total_fee_bps = calculate_reservation_total_fee_bps(config);
        let fee_amount = calculate_fee_amount_safe(amount, reservation_total_fee_bps);
        let creator_fee = calculate_component_fee_safe(fee_amount, config.reservation_creator_fee_bps, reservation_total_fee_bps);
        let platform_fee = calculate_component_fee_safe(fee_amount, config.reservation_platform_fee_bps, reservation_total_fee_bps);
        let treasury_fee = fee_amount - creator_fee - platform_fee;

        let platform_fee_to_creator = (platform_fee * config.non_platform_platform_to_creator_bps) / BPS_DENOM;
        let platform_fee_to_treasury = platform_fee - platform_fee_to_creator;

        if (fee_amount > 0) {
            let creator_total = creator_fee + platform_fee_to_creator;
            if (creator_total > 0) {
                distribute_reservation_creator_fee_without_vault(
                    reservation_pool.info.owner,
                    post,
                    creator_total,
                    &mut payment,
                    ctx
                );
            };
            let treasury_total = treasury_fee + platform_fee_to_treasury;
            if (treasury_total > 0) {
                let treasury_fee_coin = coin::split(&mut payment, treasury_total, ctx);
                transfer::public_transfer(treasury_fee_coin, profile::get_treasury_address(treasury));
            };
        };

        (payment, fee_amount, creator_fee + platform_fee_to_creator, 0, treasury_fee + platform_fee_to_treasury)
    }

    /// Platform reservation fees for posts that do not require a beneficiary vault.
    public(package) fun distribute_reservation_fees_with_post_and_platform_no_vault(
        config: &SocialProofTokensConfig,
        reservation_pool: &ReservationPoolObject,
        post: &Post,
        amount: u64,
        mut payment: Coin<MYSO>,
        treasury: &EcosystemTreasury,
        platform: &mut social_contracts::platform::Platform,
        clock: &Clock,
        ctx: &mut TxContext
    ): (Coin<MYSO>, u64, u64, u64, u64) {
        validate_reservation_fees(config);
        let reservation_total_fee_bps = calculate_reservation_total_fee_bps(config);
        let fee_amount = calculate_fee_amount_safe(amount, reservation_total_fee_bps);
        let creator_fee = calculate_component_fee_safe(fee_amount, config.reservation_creator_fee_bps, reservation_total_fee_bps);
        let platform_fee = calculate_component_fee_safe(fee_amount, config.reservation_platform_fee_bps, reservation_total_fee_bps);
        let treasury_fee = fee_amount - creator_fee - platform_fee;

        if (fee_amount > 0) {
            if (creator_fee > 0) {
                distribute_reservation_creator_fee_without_vault(
                    reservation_pool.info.owner,
                    post,
                    creator_fee,
                    &mut payment,
                    ctx
                );
            };
            if (platform_fee > 0) {
                let mut platform_fee_coin = coin::split(&mut payment, platform_fee, ctx);
                social_contracts::platform::add_to_treasury(platform, &mut platform_fee_coin, platform_fee, clock, ctx);
                coin::destroy_zero(platform_fee_coin);
            };
            if (treasury_fee > 0) {
                let treasury_fee_coin = coin::split(&mut payment, treasury_fee, ctx);
                transfer::public_transfer(treasury_fee_coin, profile::get_treasury_address(treasury));
            };
        };

        (payment, fee_amount, creator_fee, platform_fee, treasury_fee)
    }

    /// Distribute creator fees with automatic manifest-based revenue routing
    fun distribute_creator_fee(
        pool: &TokenPool,
        creator_fee_amount: u64,
        creator_fee_coin: &mut Coin<MYSO>,
        ctx: &mut TxContext
    ) {
        if (creator_fee_amount == 0) {
            return
        };

        assert!(
            !(pool.info.token_type == TOKEN_TYPE_POST && pool_manifest_has_escrow_payout(pool, creator_fee_amount)),
            EPostPoolEscrowTradingBlocked
        );

        if (should_apply_pool_revenue_manifest(pool)) {
            apply_pool_revenue_manifest_coin(pool, pool.info.owner, creator_fee_amount, creator_fee_coin, ctx);
        } else {
            let fee_coin = coin::split(creator_fee_coin, creator_fee_amount, ctx);
            transfer::public_transfer(fee_coin, pool.info.owner);
        };
    }

    /// Distribute creator fees from pool balance with manifest-based revenue routing
    fun distribute_creator_fee_from_pool(
        pool: &mut TokenPool,
        creator_fee: u64,
        ctx: &mut TxContext
    ) {
        if (creator_fee == 0) {
            return
        };

        assert!(
            !(pool.info.token_type == TOKEN_TYPE_POST && pool_manifest_has_escrow_payout(pool, creator_fee)),
            EPostPoolEscrowTradingBlocked
        );

        if (should_apply_pool_revenue_manifest(pool)) {
            let mut fee_coin = coin::from_balance(balance::split(&mut pool.myso_balance, creator_fee), ctx);
            apply_pool_revenue_manifest_coin(pool, pool.info.owner, creator_fee, &mut fee_coin, ctx);
            coin::destroy_zero(fee_coin);
        } else {
            let fee_coin = coin::from_balance(balance::split(&mut pool.myso_balance, creator_fee), ctx);
            transfer::public_transfer(fee_coin, pool.info.owner);
        };
    }

    // === Reservation Fee Distribution Functions ===

    /// Legacy alias retained for package callers during migration.
    public(package) fun apply_post_poc_redirection(
        _post: &Post,
        amount: u64
    ): (u64, u64) {
        (0, amount)
    }

    /// PoC-aware post reservation creator fee using an explicit pool owner (avoids borrow conflicts
    /// when paying from `&mut reservation_pool_object.myso_balance` during withdrawal).
    fun distribute_reservation_creator_fee_with_owner(
        pool_owner: address,
        post: &Post,
        beneficiary_vault: &mut PoCBeneficiaryVault,
        creator_fee_amount: u64,
        creator_fee_coin: &mut Coin<MYSO>,
        min_vault_deposit_amount: u64,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        if (creator_fee_amount == 0) {
            return
        };

        if (post::monetization_enabled(post) && option::is_some(&post::revenue_manifest(post))) {
            apply_post_revenue_manifest_coin(
                post,
                beneficiary_vault,
                pool_owner,
                creator_fee_amount,
                creator_fee_coin,
                post::get_id_address(post),
                min_vault_deposit_amount,
                clock,
                ctx
            );
        } else {
            let fee_coin = coin::split(creator_fee_coin, creator_fee_amount, ctx);
            transfer::public_transfer(fee_coin, pool_owner);
        };
    }

    /// Distribute creator fees with PoC redirection from post (reuses existing pattern)
    /// This follows the same logic as distribute_creator_fee but works with Post instead of TokenPool
    public(package) fun distribute_reservation_creator_fee(
        reservation_pool: &ReservationPoolObject,
        post: &Post,
        beneficiary_vault: &mut PoCBeneficiaryVault,
        creator_fee_amount: u64,
        creator_fee_coin: &mut Coin<MYSO>,
        min_vault_deposit_amount: u64,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        distribute_reservation_creator_fee_with_owner(
            reservation_pool.info.owner,
            post,
            beneficiary_vault,
            creator_fee_amount,
            creator_fee_coin,
            min_vault_deposit_amount,
            clock,
            ctx
        );
    }

    fun distribute_reservation_creator_fee_no_poc_with_owner(
        pool_owner: address,
        creator_fee_amount: u64,
        creator_fee_coin: &mut Coin<MYSO>,
        ctx: &mut TxContext
    ) {
        if (creator_fee_amount == 0) {
            return
        };

        let fee_coin = coin::split(creator_fee_coin, creator_fee_amount, ctx);
        transfer::public_transfer(fee_coin, pool_owner);
    }

    /// Distribute creator fees without PoC (for profile reservations)
    public(package) fun distribute_reservation_creator_fee_no_poc(
        reservation_pool: &ReservationPoolObject,
        creator_fee_amount: u64,
        creator_fee_coin: &mut Coin<MYSO>,
        ctx: &mut TxContext
    ) {
        distribute_reservation_creator_fee_no_poc_with_owner(
            reservation_pool.info.owner,
            creator_fee_amount,
            creator_fee_coin,
            ctx
        );
    }

    /// Calculate and distribute all reservation fees (for post reservations with PoC)
    /// Non-platform version: split platform fee 50/50 between creator and treasury; emit platform_fee 0
    public(package) fun distribute_reservation_fees_with_post(
        config: &SocialProofTokensConfig,
        min_vault_deposit_amount: u64,
        reservation_pool: &ReservationPoolObject,
        post: &Post,
        beneficiary_vault: &mut PoCBeneficiaryVault,
        amount: u64,
        mut payment: Coin<MYSO>,
        treasury: &EcosystemTreasury,
        clock: &Clock,
        ctx: &mut TxContext
    ): (Coin<MYSO>, u64, u64, u64, u64) {
        // Validate fees and calculate with overflow protection
        validate_reservation_fees(config);
        let reservation_total_fee_bps = calculate_reservation_total_fee_bps(config);
        let fee_amount = calculate_fee_amount_safe(amount, reservation_total_fee_bps);
        let creator_fee = calculate_component_fee_safe(fee_amount, config.reservation_creator_fee_bps, reservation_total_fee_bps);
        let platform_fee = calculate_component_fee_safe(fee_amount, config.reservation_platform_fee_bps, reservation_total_fee_bps);
        let treasury_fee = fee_amount - creator_fee - platform_fee;

        let platform_fee_to_creator = (platform_fee * config.non_platform_platform_to_creator_bps) / BPS_DENOM;
        let platform_fee_to_treasury = platform_fee - platform_fee_to_creator;

        if (fee_amount > 0) {
            let creator_total = creator_fee + platform_fee_to_creator;
            if (creator_total > 0) {
                distribute_reservation_creator_fee(
                    reservation_pool,
                    post,
                    beneficiary_vault,
                    creator_total,
                    &mut payment,
                    min_vault_deposit_amount,
                    clock,
                    ctx
                );
            };
            let treasury_total = treasury_fee + platform_fee_to_treasury;
            if (treasury_total > 0) {
                let treasury_fee_coin = coin::split(&mut payment, treasury_total, ctx);
                transfer::public_transfer(treasury_fee_coin, profile::get_treasury_address(treasury));
            };
        };

        (payment, fee_amount, creator_fee + platform_fee_to_creator, 0, treasury_fee + platform_fee_to_treasury)
    }

    /// Calculate and distribute all reservation fees (for post reservations with PoC)
    /// Platform version: routes platform fees to platform treasury
    public(package) fun distribute_reservation_fees_with_post_and_platform(
        config: &SocialProofTokensConfig,
        min_vault_deposit_amount: u64,
        reservation_pool: &ReservationPoolObject,
        post: &Post,
        beneficiary_vault: &mut PoCBeneficiaryVault,
        amount: u64,
        mut payment: Coin<MYSO>,
        treasury: &EcosystemTreasury,
        platform: &mut social_contracts::platform::Platform,
        clock: &Clock,
        ctx: &mut TxContext
    ): (Coin<MYSO>, u64, u64, u64, u64) {
        // Validate fees and calculate with overflow protection
        validate_reservation_fees(config);
        let reservation_total_fee_bps = calculate_reservation_total_fee_bps(config);
        let fee_amount = calculate_fee_amount_safe(amount, reservation_total_fee_bps);
        let creator_fee = calculate_component_fee_safe(fee_amount, config.reservation_creator_fee_bps, reservation_total_fee_bps);
        let platform_fee = calculate_component_fee_safe(fee_amount, config.reservation_platform_fee_bps, reservation_total_fee_bps);
        let treasury_fee = fee_amount - creator_fee - platform_fee;
        
        // Distribute fees (same pattern as trading fees)
        if (fee_amount > 0) {
            // Send creator fee with PoC redirection support
            if (creator_fee > 0) {
                distribute_reservation_creator_fee(
                    reservation_pool,
                    post,
                    beneficiary_vault,
                    creator_fee,
                    &mut payment,
                    min_vault_deposit_amount,
                    clock,
                    ctx
                );
            };
            
            // Send platform fee to platform treasury
            if (platform_fee > 0) {
                let mut platform_fee_coin = coin::split(&mut payment, platform_fee, ctx);
                social_contracts::platform::add_to_treasury(platform, &mut platform_fee_coin, platform_fee, clock, ctx);
                coin::destroy_zero(platform_fee_coin);
            };
            
            // Send treasury fee
            if (treasury_fee > 0) {
                let treasury_fee_coin = coin::split(&mut payment, treasury_fee, ctx);
                transfer::public_transfer(treasury_fee_coin, profile::get_treasury_address(treasury));
            };
        };
        
        // Return remaining payment and fee amounts
        (payment, fee_amount, creator_fee, platform_fee, treasury_fee)
    }

    /// Calculate and distribute all reservation fees (for profile reservations without PoC)
    /// Non-platform version: split platform fee between creator and treasury per config; emit platform_fee 0
    public(package) fun distribute_reservation_fees_no_poc(
        config: &SocialProofTokensConfig,
        reservation_pool: &ReservationPoolObject,
        amount: u64,
        mut payment: Coin<MYSO>,
        treasury: &EcosystemTreasury,
        ctx: &mut TxContext
    ): (Coin<MYSO>, u64, u64, u64, u64) {
        // Validate fees and calculate with overflow protection
        validate_reservation_fees(config);
        let reservation_total_fee_bps = calculate_reservation_total_fee_bps(config);
        let fee_amount = calculate_fee_amount_safe(amount, reservation_total_fee_bps);
        let creator_fee = calculate_component_fee_safe(fee_amount, config.reservation_creator_fee_bps, reservation_total_fee_bps);
        let platform_fee = calculate_component_fee_safe(fee_amount, config.reservation_platform_fee_bps, reservation_total_fee_bps);
        let treasury_fee = fee_amount - creator_fee - platform_fee;

        let platform_fee_to_creator = (platform_fee * config.non_platform_platform_to_creator_bps) / BPS_DENOM;
        let platform_fee_to_treasury = platform_fee - platform_fee_to_creator;

        if (fee_amount > 0) {
            let creator_total = creator_fee + platform_fee_to_creator;
            if (creator_total > 0) {
                distribute_reservation_creator_fee_no_poc(reservation_pool, creator_total, &mut payment, ctx);
            };
            let treasury_total = treasury_fee + platform_fee_to_treasury;
            if (treasury_total > 0) {
                let treasury_fee_coin = coin::split(&mut payment, treasury_total, ctx);
                transfer::public_transfer(treasury_fee_coin, profile::get_treasury_address(treasury));
            };
        };

        (payment, fee_amount, creator_fee + platform_fee_to_creator, 0, treasury_fee + platform_fee_to_treasury)
    }

    /// Calculate and distribute all reservation fees (for profile reservations without PoC)
    /// Platform version: routes platform fees to platform treasury
    public(package) fun distribute_reservation_fees_no_poc_with_platform(
        config: &SocialProofTokensConfig,
        reservation_pool: &ReservationPoolObject,
        amount: u64,
        mut payment: Coin<MYSO>,
        treasury: &EcosystemTreasury,
        platform: &mut social_contracts::platform::Platform,
        clock: &Clock,
        ctx: &mut TxContext
    ): (Coin<MYSO>, u64, u64, u64, u64) {
        // Validate fees and calculate with overflow protection
        validate_reservation_fees(config);
        let reservation_total_fee_bps = calculate_reservation_total_fee_bps(config);
        let fee_amount = calculate_fee_amount_safe(amount, reservation_total_fee_bps);
        let creator_fee = calculate_component_fee_safe(fee_amount, config.reservation_creator_fee_bps, reservation_total_fee_bps);
        let platform_fee = calculate_component_fee_safe(fee_amount, config.reservation_platform_fee_bps, reservation_total_fee_bps);
        let treasury_fee = fee_amount - creator_fee - platform_fee;
        
        // Distribute fees (same pattern as trading fees)
        if (fee_amount > 0) {
            // Send creator fee without PoC redirection
            if (creator_fee > 0) {
                distribute_reservation_creator_fee_no_poc(reservation_pool, creator_fee, &mut payment, ctx);
            };
            
            // Send platform fee to platform treasury
            if (platform_fee > 0) {
                let mut platform_fee_coin = coin::split(&mut payment, platform_fee, ctx);
                social_contracts::platform::add_to_treasury(platform, &mut platform_fee_coin, platform_fee, clock, ctx);
                coin::destroy_zero(platform_fee_coin);
            };
            
            // Send treasury fee
            if (treasury_fee > 0) {
                let treasury_fee_coin = coin::split(&mut payment, treasury_fee, ctx);
                transfer::public_transfer(treasury_fee_coin, profile::get_treasury_address(treasury));
            };
        };
        
        // Return remaining payment and fee amounts
        (payment, fee_amount, creator_fee, platform_fee, treasury_fee)
    }

    // === Atomic creator-fee settlement ===

    fun begin_creator_fee_settlement(
        pool: &TokenPool,
        mut coins: Coin<MYSO>,
        ctx: &mut TxContext
    ): CreatorFeeSettlement {
        let creator_fee = coin::value(&coins);
        let mut pending = vector[];
        let mut vault_amount = 0;
        if (creator_fee > 0 && should_apply_pool_revenue_manifest(pool)) {
            let entries = media_asset::manifest_entries(option::borrow(&pool.revenue_manifest));
            let mut i = 0;
            while (i < vector::length(entries)) {
                let entry = vector::borrow(entries, i);
                let amount = (((creator_fee as u128) * (media_asset::manifest_entry_share_bps(entry) as u128)) / (BPS_DENOM as u128)) as u64;
                if (amount > 0) {
                    let beneficiary = media_asset::manifest_entry_beneficiary(entry);
                    if (media_asset::manifest_entry_payout_mode(entry) == media_asset::payout_escrow()) {
                        vector::push_back(&mut pending, CreatorFeeVaultPayout { beneficiary, amount });
                        vault_amount = vault_amount + amount;
                    } else {
                        assert!(media_asset::manifest_entry_payout_mode(entry) == media_asset::payout_wallet(), EInvalidFeeConfig);
                        transfer::public_transfer(coin::split(&mut coins, amount, ctx), beneficiary);
                    };
                };
                i = i + 1;
            };
        };
        // Preserve existing rounding policy: the undistributed remainder goes to the owner.
        let remainder = coin::value(&coins) - vault_amount;
        if (remainder > 0) {
            transfer::public_transfer(coin::split(&mut coins, remainder, ctx), pool.info.owner);
        };
        CreatorFeeSettlement {
            pool_id: object::uid_to_address(&pool.id),
            trader: tx_context::sender(ctx),
            source_post_id: if (pool.info.token_type == TOKEN_TYPE_POST) { option::some(pool.info.associated_id) } else { option::none() },
            creator_fee,
            wallet_amount: creator_fee - vault_amount,
            vault_amount,
            pending,
            coins,
        }
    }

    /// Pays all outstanding slices for this beneficiary. A wrong or duplicate vault
    /// aborts; deposit events retain the originating post id for the social indexer.
    public(package) fun settle_creator_fee_vault(
        settlement: &mut CreatorFeeSettlement,
        min_deposit: u64,
        vault: &mut PoCBeneficiaryVault,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        let beneficiary = poc_vault::beneficiary_address(vault);
        let mut matched = false;
        let mut i = 0;
        while (i < vector::length(&settlement.pending)) {
            if (vector::borrow(&settlement.pending, i).beneficiary == beneficiary) {
                let CreatorFeeVaultPayout { beneficiary: _, amount } = vector::remove(&mut settlement.pending, i);
                poc_vault::deposit_spt_coin<MYSO>(
                    vault, beneficiary, coin::split(&mut settlement.coins, amount, ctx),
                    settlement.source_post_id, min_deposit, clock, ctx
                );
                matched = true;
            } else {
                i = i + 1;
            };
        };
        assert!(matched, EUnexpectedBeneficiaryVault);
    }

    /// Public PTB adapter for agents and third-party trading clients. The settlement
    /// stays linear and must still be consumed by `finish_creator_fee_settlement` in
    /// the same transaction; this only exposes the package settlement step.
    public fun settle_creator_fee_vault_public(
        settlement: &mut CreatorFeeSettlement,
        min_deposit: u64,
        vault: &mut PoCBeneficiaryVault,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        settle_creator_fee_vault(settlement, min_deposit, vault, clock, ctx)
    }

    /// Mandatory final step. Even a zero-fee trade must consume its receipt.
    public fun finish_creator_fee_settlement(settlement: CreatorFeeSettlement) {
        let CreatorFeeSettlement {
            pool_id, trader, source_post_id, creator_fee, wallet_amount, vault_amount,
            pending, coins,
        } = settlement;
        assert!(vector::is_empty(&pending), EUnsettledCreatorFee);
        vector::destroy_empty(pending);
        coin::destroy_zero(coins);
        event::emit(TokenCreatorFeeSettledEvent {
            pool_id, trader, source_post_id, creator_fee, wallet_amount, vault_amount,
        });
    }

    // === Trading Functions ===

    /// Buy tokens from the pool - first purchase
    /// Non-platform version: platform fees go to ecosystem treasury
    /// This function handles buying tokens for first-time buyers of a specific token
    #[allow(lint(self_transfer))]
    public fun buy_tokens(
        _registry: &TokenRegistry,
        pool: &mut TokenPool,
        config: &SocialProofTokensConfig,
        treasury: &EcosystemTreasury,
        profile_registry: &UsernameRegistry,
        block_list_registry: &BlockListRegistry,
        payment: Coin<MYSO>,
        amount: u64,
        ctx: &mut TxContext
    ) {
        let mut creator_payment = buy_tokens_impl(_registry, pool, config, treasury, profile_registry, block_list_registry, payment, amount, ctx);
        let amount = coin::value(&creator_payment);
        distribute_creator_fee(pool, amount, &mut creator_payment, ctx);
        coin::destroy_zero(creator_payment);
    }

    /// Vault-aware trade. Settle every escrow beneficiary and finish the returned receipt
    /// in the SAME programmable transaction; an unfinished receipt cannot be dropped or stored.
    public fun buy_tokens_with_vault_routing(
        _registry: &TokenRegistry,
        pool: &mut TokenPool,
        config: &SocialProofTokensConfig,
        treasury: &EcosystemTreasury,
        profile_registry: &UsernameRegistry,
        block_list_registry: &BlockListRegistry,
        payment: Coin<MYSO>,
        amount: u64,
        ctx: &mut TxContext
    ): CreatorFeeSettlement {
        let creator_payment = buy_tokens_impl(_registry, pool, config, treasury, profile_registry, block_list_registry, payment, amount, ctx);
        begin_creator_fee_settlement(pool, creator_payment, ctx)
    }

    /// Budget buy: one MYSO payment `P`. Largest `q` with `curve(q) + fee(curve(q)) <= P`.
    /// `min_tokens` is optional slippage (`0` = none). Returns `(q, curve, fee, creator, platform, treasury)`.
    fun resolve_budget_buy(
        pool: &TokenPool,
        config: &SocialProofTokensConfig,
        payment_value: u64,
        min_tokens: u64,
    ): (u64, u64, u64, u64, u64, u64) {
        validate_trading_fees(config);
        let total_fee_bps = calculate_total_fee_bps(config);
        let (q, curve) = calculate_max_buy_amount(
            pool.info.quadratic_coefficient,
            pool.info.launch_supply,
            pool.info.circulating_supply,
            payment_value,
            total_fee_bps,
        );
        assert!(q > 0 && curve > 0, EInsufficientFunds);
        if (min_tokens > 0) {
            assert!(q >= min_tokens, ESlippageExceeded);
        };
        let fee_amount = calculate_fee_amount_safe(curve, total_fee_bps);
        assert!(payment_value >= curve, EInsufficientFunds);
        assert!(curve <= MAX_U64 - fee_amount, EOverflow);
        assert!(payment_value >= curve + fee_amount, EInsufficientFunds);
        let creator_fee = calculate_component_fee_safe(fee_amount, config.trading_creator_fee_bps, total_fee_bps);
        let platform_fee = calculate_component_fee_safe(fee_amount, config.trading_platform_fee_bps, total_fee_bps);
        let treasury_fee = fee_amount - creator_fee - platform_fee;
        (q, curve, fee_amount, creator_fee, platform_fee, treasury_fee)
    }

    #[allow(lint(self_transfer))]
    fun buy_tokens_impl(
        _registry: &TokenRegistry,
        pool: &mut TokenPool,
        config: &SocialProofTokensConfig,
        treasury: &EcosystemTreasury,
        profile_registry: &UsernameRegistry,
        block_list_registry: &BlockListRegistry,
        mut payment: Coin<MYSO>,
        amount: u64,
        ctx: &mut TxContext
    ): Coin<MYSO> {
        // Check version compatibility
        assert!(pool.version == upgrade::current_version(), EWrongVersion);
        
        // Check if trading is halted
        assert!(config.trading_enabled, ETradingHalted);
        
        let buyer = tx_context::sender(ctx);
        
        // Look up the buyer's profile ID
        let profile_id_option = profile::lookup_profile_by_owner(profile_registry, buyer);
        assert!(option::is_some(&profile_id_option), ENotAuthorized);
        
        // Check if token owner is blocked by the buyer
        assert!(!block_list::is_blocked(block_list_registry, buyer, pool.info.owner), EBlockedUser);
        
        let (amount, price, fee_amount, creator_fee, platform_fee, treasury_fee) = resolve_budget_buy(
            pool,
            config,
            coin::value(&payment),
            amount,
        );
        
        let creator_payment = coin::split(&mut payment, creator_fee, ctx);

        // Extract payment and distribute fees with PoC redirection support
        if (fee_amount > 0) {
            
            // Send platform fee to ecosystem treasury (no platform involved)
            if (platform_fee > 0) {
                let platform_fee_coin = coin::split(&mut payment, platform_fee, ctx);
                transfer::public_transfer(platform_fee_coin, profile::get_treasury_address(treasury));
            };
            
            // Send treasury fee
            if (treasury_fee > 0) {
                let treasury_fee_coin = coin::split(&mut payment, treasury_fee, ctx);
                transfer::public_transfer(treasury_fee_coin, profile::get_treasury_address(treasury));
            };
        };
        
        // Deposit the full curve reserve; fee is skimmed from the same budget
        let pool_payment = coin::split(&mut payment, price, ctx);
        balance::join(&mut pool.myso_balance, coin::into_balance(pool_payment));
        
        // Refund any excess payment
        if (coin::value(&payment) > 0) {
            transfer::public_transfer(payment, buyer);
        } else {
            coin::destroy_zero(payment);
        };
        
        // Update holder's balance with overflow protection
        // First check addition overflow
        assert!(pool.info.circulating_supply <= MAX_U64 - amount, EOverflow);
        let new_supply = pool.info.circulating_supply + amount;
        
        // Then check multiplication overflow for max_hold calculation
        assert!(new_supply == 0 || new_supply <= MAX_U64 / config.max_hold_percent_bps, EOverflow);
        let max_hold = (new_supply * config.max_hold_percent_bps) / BPS_DENOM;
        let current_hold = if (table::contains(&pool.holders, buyer)) {
            *table::borrow(&pool.holders, buyer)
        } else {
            0
        };
        
        // Check max holding limit with overflow protection
        assert!(current_hold <= MAX_U64 - amount, EOverflow);
        assert!(current_hold + amount <= max_hold, EExceededMaxHold);
        
        // Check that this is the first purchase (user must not already own tokens)
        assert!(current_hold == 0, EAlreadyOwnsTokens);
        
        // Update holder's balance
        table::add(&mut pool.holders, buyer, amount);

        // Update circulating supply

        assert!(pool.info.circulating_supply <= MAX_U64 - amount, EOverflow);
        pool.info.circulating_supply = pool.info.circulating_supply + amount;
        
        // Mint new social token for the user
        let social_token = SocialToken {
            id: object::new(ctx),
            pool_id: object::uid_to_address(&pool.id),
            token_type: pool.info.token_type,
            amount,
        };
        transfer::transfer(social_token, buyer);
        
        // Calculate the new price after purchase
        let new_price = calculate_token_price(
            pool.info.quadratic_coefficient,
            pool.info.launch_supply,
            pool.info.circulating_supply
        );
        
        // Emit buy event
        event::emit(TokenBoughtEvent {
            id: object::uid_to_address(&pool.id),
            buyer,
            amount,
            myso_amount: price,
            fee_amount,
            creator_fee,
            platform_fee,
            treasury_fee,
            new_price,
        });
        creator_payment
    }

    /// Buy tokens from the pool - first purchase
    /// Platform version: platform fees go to platform treasury, includes platform validation
    /// This function handles buying tokens for first-time buyers of a specific token
    #[allow(lint(self_transfer))]
    public fun buy_tokens_with_platform(
        _registry: &TokenRegistry,
        pool: &mut TokenPool,
        config: &SocialProofTokensConfig,
        treasury: &EcosystemTreasury,
        platform_registry: &PlatformRegistry,
        profile_registry: &UsernameRegistry,
        block_list_registry: &BlockListRegistry,
        platform: &mut social_contracts::platform::Platform,
        payment: Coin<MYSO>,
        amount: u64,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        let mut creator_payment = buy_tokens_with_platform_impl(_registry, pool, config, treasury, platform_registry, profile_registry, block_list_registry, platform, payment, amount, clock, ctx);
        let amount = coin::value(&creator_payment);
        distribute_creator_fee(pool, amount, &mut creator_payment, ctx);
        coin::destroy_zero(creator_payment);
    }

    /// Vault-aware trade. Settle every escrow beneficiary and finish the returned receipt
    /// in the SAME programmable transaction; an unfinished receipt cannot be dropped or stored.
    public fun buy_tokens_with_platform_with_vault_routing(
        _registry: &TokenRegistry,
        pool: &mut TokenPool,
        config: &SocialProofTokensConfig,
        treasury: &EcosystemTreasury,
        platform_registry: &PlatformRegistry,
        profile_registry: &UsernameRegistry,
        block_list_registry: &BlockListRegistry,
        platform: &mut social_contracts::platform::Platform,
        payment: Coin<MYSO>,
        amount: u64,
        clock: &Clock,
        ctx: &mut TxContext
    ): CreatorFeeSettlement {
        let creator_payment = buy_tokens_with_platform_impl(_registry, pool, config, treasury, platform_registry, profile_registry, block_list_registry, platform, payment, amount, clock, ctx);
        begin_creator_fee_settlement(pool, creator_payment, ctx)
    }

    #[allow(lint(self_transfer))]
    fun buy_tokens_with_platform_impl(
        _registry: &TokenRegistry,
        pool: &mut TokenPool,
        config: &SocialProofTokensConfig,
        treasury: &EcosystemTreasury,
        platform_registry: &PlatformRegistry,
        profile_registry: &UsernameRegistry,
        block_list_registry: &BlockListRegistry,
        platform: &mut social_contracts::platform::Platform,
        mut payment: Coin<MYSO>,
        amount: u64,
        clock: &Clock,
        ctx: &mut TxContext
    ): Coin<MYSO> {
        // Check version compatibility
        assert!(pool.version == upgrade::current_version(), EWrongVersion);
        
        // Check if trading is halted
        assert!(config.trading_enabled, ETradingHalted);
        
        let buyer = tx_context::sender(ctx);
        
        // Look up the buyer's profile ID
        let profile_id_option = profile::lookup_profile_by_owner(profile_registry, buyer);
        assert!(option::is_some(&profile_id_option), ENotAuthorized);
        
        // Platform validation
        let platform_id = object::uid_to_address(platform::id(platform));
        assert!(platform::is_approved(platform_registry, platform_id), ENotAuthorized);
        assert!(platform::has_joined_platform(platform, buyer), EUserNotJoinedPlatform);
        assert!(!block_list::is_blocked(block_list_registry, platform_id, buyer), EUserBlockedByPlatform);
        
        // Check if token owner is blocked by the buyer
        assert!(!block_list::is_blocked(block_list_registry, buyer, pool.info.owner), EBlockedUser);
        
        let (amount, price, fee_amount, creator_fee, platform_fee, treasury_fee) = resolve_budget_buy(
            pool,
            config,
            coin::value(&payment),
            amount,
        );
        
        let creator_payment = coin::split(&mut payment, creator_fee, ctx);

        // Extract payment and distribute fees with PoC redirection support
        if (fee_amount > 0) {
            
            // Send platform fee to platform treasury
            if (platform_fee > 0) {
                let mut platform_fee_coin = coin::split(&mut payment, platform_fee, ctx);
                social_contracts::platform::add_to_treasury(platform, &mut platform_fee_coin, platform_fee, clock, ctx);
                coin::destroy_zero(platform_fee_coin);
            };
            
            // Send treasury fee
            if (treasury_fee > 0) {
                let treasury_fee_coin = coin::split(&mut payment, treasury_fee, ctx);
                transfer::public_transfer(treasury_fee_coin, profile::get_treasury_address(treasury));
            };
        };
        
        // Deposit the full curve reserve; fee is skimmed from the same budget
        let pool_payment = coin::split(&mut payment, price, ctx);
        balance::join(&mut pool.myso_balance, coin::into_balance(pool_payment));
        
        // Refund any excess payment
        if (coin::value(&payment) > 0) {
            transfer::public_transfer(payment, buyer);
        } else {
            coin::destroy_zero(payment);
        };
        
        // Update holder's balance with overflow protection
        // First check addition overflow
        assert!(pool.info.circulating_supply <= MAX_U64 - amount, EOverflow);
        let new_supply = pool.info.circulating_supply + amount;
        
        // Then check multiplication overflow for max_hold calculation
        assert!(new_supply == 0 || new_supply <= MAX_U64 / config.max_hold_percent_bps, EOverflow);
        let max_hold = (new_supply * config.max_hold_percent_bps) / BPS_DENOM;
        let current_hold = if (table::contains(&pool.holders, buyer)) {
            *table::borrow(&pool.holders, buyer)
        } else {
            0
        };
        
        // Check max holding limit with overflow protection
        assert!(current_hold <= MAX_U64 - amount, EOverflow);
        assert!(current_hold + amount <= max_hold, EExceededMaxHold);
        
        // Check that this is the first purchase (user must not already own tokens)
        assert!(current_hold == 0, EAlreadyOwnsTokens);
        
        // Update holder's balance
        table::add(&mut pool.holders, buyer, amount);

        // Update circulating supply
        assert!(pool.info.circulating_supply <= MAX_U64 - amount, EOverflow);
        pool.info.circulating_supply = pool.info.circulating_supply + amount;
        
        // Mint new social token for the user
        let social_token = SocialToken {
            id: object::new(ctx),
            pool_id: object::uid_to_address(&pool.id),
            token_type: pool.info.token_type,
            amount,
        };
        transfer::transfer(social_token, buyer);
        
        // Calculate the new price after purchase
        let new_price = calculate_token_price(
            pool.info.quadratic_coefficient,
            pool.info.launch_supply,
            pool.info.circulating_supply
        );
        
        // Emit buy event
        event::emit(TokenBoughtEvent {
            id: object::uid_to_address(&pool.id),
            buyer,
            amount,
            myso_amount: price,
            fee_amount,
            creator_fee,
            platform_fee,
            treasury_fee,
            new_price,
        });
        creator_payment
    }

    /// Buy more tokens when you already have a social token
    /// Non-platform version: platform fees go to ecosystem treasury
    /// This function allows users to add to their existing token holdings using MYSO Coin
    #[allow(lint(self_transfer))]
    public fun buy_more_tokens(
        _registry: &TokenRegistry,
        pool: &mut TokenPool,
        config: &SocialProofTokensConfig,
        treasury: &EcosystemTreasury,
        profile_registry: &UsernameRegistry,
        block_list_registry: &BlockListRegistry,
        payment: Coin<MYSO>,
        amount: u64,
        social_token: &mut SocialToken,
        ctx: &mut TxContext
    ) {
        let mut creator_payment = buy_more_tokens_impl(_registry, pool, config, treasury, profile_registry, block_list_registry, payment, amount, social_token, ctx);
        let amount = coin::value(&creator_payment);
        distribute_creator_fee(pool, amount, &mut creator_payment, ctx);
        coin::destroy_zero(creator_payment);
    }

    /// Vault-aware trade. Settle every escrow beneficiary and finish the returned receipt
    /// in the SAME programmable transaction; an unfinished receipt cannot be dropped or stored.
    public fun buy_more_tokens_with_vault_routing(
        _registry: &TokenRegistry,
        pool: &mut TokenPool,
        config: &SocialProofTokensConfig,
        treasury: &EcosystemTreasury,
        profile_registry: &UsernameRegistry,
        block_list_registry: &BlockListRegistry,
        payment: Coin<MYSO>,
        amount: u64,
        social_token: &mut SocialToken,
        ctx: &mut TxContext
    ): CreatorFeeSettlement {
        let creator_payment = buy_more_tokens_impl(_registry, pool, config, treasury, profile_registry, block_list_registry, payment, amount, social_token, ctx);
        begin_creator_fee_settlement(pool, creator_payment, ctx)
    }

    #[allow(lint(self_transfer))]
    fun buy_more_tokens_impl(
        _registry: &TokenRegistry,
        pool: &mut TokenPool,
        config: &SocialProofTokensConfig,
        treasury: &EcosystemTreasury,
        profile_registry: &UsernameRegistry,
        block_list_registry: &BlockListRegistry,
        mut payment: Coin<MYSO>,
        amount: u64,
        social_token: &mut SocialToken,
        ctx: &mut TxContext
    ): Coin<MYSO> {
        // Check version compatibility
        assert!(pool.version == upgrade::current_version(), EWrongVersion);
        
        // Check if trading is halted
        assert!(config.trading_enabled, ETradingHalted);
        
        let buyer = tx_context::sender(ctx);
        
        // Look up the buyer's profile ID
        let profile_id_option = profile::lookup_profile_by_owner(profile_registry, buyer);
        assert!(option::is_some(&profile_id_option), ENotAuthorized);
        
        // Check if token owner is blocked by the buyer
        assert!(!block_list::is_blocked(block_list_registry, buyer, pool.info.owner), EBlockedUser);
        
        // Verify social token matches the pool and is an active position
        assert!(social_token.pool_id == object::uid_to_address(&pool.id), EInvalidID);
        assert!(social_token.amount > 0, ENoTokensOwned);
        
        let (amount, price, fee_amount, creator_fee, platform_fee, treasury_fee) = resolve_budget_buy(
            pool,
            config,
            coin::value(&payment),
            amount,
        );
        
        let creator_payment = coin::split(&mut payment, creator_fee, ctx);

        // Extract payment and distribute fees with PoC redirection support
        if (fee_amount > 0) {
            
            // Send platform fee to ecosystem treasury (no platform involved)
            if (platform_fee > 0) {
                let platform_fee_coin = coin::split(&mut payment, platform_fee, ctx);
                transfer::public_transfer(platform_fee_coin, profile::get_treasury_address(treasury));
            };
            
            // Send treasury fee
            if (treasury_fee > 0) {
                let treasury_fee_coin = coin::split(&mut payment, treasury_fee, ctx);
                transfer::public_transfer(treasury_fee_coin, profile::get_treasury_address(treasury));
            };
        };
        
        // Deposit the full curve reserve; fee is skimmed from the same budget
        let pool_payment = coin::split(&mut payment, price, ctx);
        balance::join(&mut pool.myso_balance, coin::into_balance(pool_payment));
        
        // Refund any excess payment
        if (coin::value(&payment) > 0) {
            transfer::public_transfer(payment, buyer);
        } else {
            coin::destroy_zero(payment);
        };
        
        // Update holder's balance with overflow protection
        // First check addition overflow
        assert!(pool.info.circulating_supply <= MAX_U64 - amount, EOverflow);
        let new_supply = pool.info.circulating_supply + amount;
        
        // Then check multiplication overflow for max_hold calculation
        assert!(new_supply == 0 || new_supply <= MAX_U64 / config.max_hold_percent_bps, EOverflow);
        let max_hold = (new_supply * config.max_hold_percent_bps) / BPS_DENOM;
        let current_hold = if (table::contains(&pool.holders, buyer)) {
            *table::borrow(&pool.holders, buyer)
        } else {
            0
        };
        
        // Check max holding limit with overflow protection
        assert!(current_hold <= MAX_U64 - amount, EOverflow);
        assert!(current_hold + amount <= max_hold, EExceededMaxHold);
        
        // Update holder's balance
        if (table::contains(&pool.holders, buyer)) {
            let holder_balance = table::borrow_mut(&mut pool.holders, buyer);
            assert!(*holder_balance <= MAX_U64 - amount, EOverflow);
            *holder_balance = *holder_balance + amount;
        } else {
            table::add(&mut pool.holders, buyer, amount);
        };

        // Update circulating supply
        assert!(pool.info.circulating_supply <= MAX_U64 - amount, EOverflow);
        pool.info.circulating_supply = pool.info.circulating_supply + amount;

        // Update the user's social token

        assert!(social_token.amount <= MAX_U64 - amount, EOverflow);
        social_token.amount = social_token.amount + amount;
        
        // Calculate the new price after purchase
        let new_price = calculate_token_price(
            pool.info.quadratic_coefficient,
            pool.info.launch_supply,
            pool.info.circulating_supply
        );
        
        // Emit buy event
        event::emit(TokenBoughtEvent {
            id: object::uid_to_address(&pool.id),
            buyer,
            amount,
            myso_amount: price,
            fee_amount,
            creator_fee,
            platform_fee,
            treasury_fee,
            new_price,
        });
        creator_payment
    }

    /// Buy more tokens when you already have a social token
    /// Platform version: platform fees go to platform treasury, includes platform validation
    /// This function allows users to add to their existing token holdings using MYSO Coin
    #[allow(lint(self_transfer))]
    public fun buy_more_tokens_with_platform(
        _registry: &TokenRegistry,
        pool: &mut TokenPool,
        config: &SocialProofTokensConfig,
        treasury: &EcosystemTreasury,
        platform_registry: &PlatformRegistry,
        profile_registry: &UsernameRegistry,
        block_list_registry: &BlockListRegistry,
        platform: &mut social_contracts::platform::Platform,
        payment: Coin<MYSO>,
        amount: u64,
        social_token: &mut SocialToken,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        let mut creator_payment = buy_more_tokens_with_platform_impl(_registry, pool, config, treasury, platform_registry, profile_registry, block_list_registry, platform, payment, amount, social_token, clock, ctx);
        let amount = coin::value(&creator_payment);
        distribute_creator_fee(pool, amount, &mut creator_payment, ctx);
        coin::destroy_zero(creator_payment);
    }

    /// Vault-aware trade. Settle every escrow beneficiary and finish the returned receipt
    /// in the SAME programmable transaction; an unfinished receipt cannot be dropped or stored.
    public fun buy_more_tokens_with_platform_with_vault_routing(
        _registry: &TokenRegistry,
        pool: &mut TokenPool,
        config: &SocialProofTokensConfig,
        treasury: &EcosystemTreasury,
        platform_registry: &PlatformRegistry,
        profile_registry: &UsernameRegistry,
        block_list_registry: &BlockListRegistry,
        platform: &mut social_contracts::platform::Platform,
        payment: Coin<MYSO>,
        amount: u64,
        social_token: &mut SocialToken,
        clock: &Clock,
        ctx: &mut TxContext
    ): CreatorFeeSettlement {
        let creator_payment = buy_more_tokens_with_platform_impl(_registry, pool, config, treasury, platform_registry, profile_registry, block_list_registry, platform, payment, amount, social_token, clock, ctx);
        begin_creator_fee_settlement(pool, creator_payment, ctx)
    }

    #[allow(lint(self_transfer))]
    fun buy_more_tokens_with_platform_impl(
        _registry: &TokenRegistry,
        pool: &mut TokenPool,
        config: &SocialProofTokensConfig,
        treasury: &EcosystemTreasury,
        platform_registry: &PlatformRegistry,
        profile_registry: &UsernameRegistry,
        block_list_registry: &BlockListRegistry,
        platform: &mut social_contracts::platform::Platform,
        mut payment: Coin<MYSO>,
        amount: u64,
        social_token: &mut SocialToken,
        clock: &Clock,
        ctx: &mut TxContext
    ): Coin<MYSO> {
        // Check version compatibility
        assert!(pool.version == upgrade::current_version(), EWrongVersion);
        
        // Check if trading is halted
        assert!(config.trading_enabled, ETradingHalted);
        
        let buyer = tx_context::sender(ctx);
        
        // Look up the buyer's profile ID
        let profile_id_option = profile::lookup_profile_by_owner(profile_registry, buyer);
        assert!(option::is_some(&profile_id_option), ENotAuthorized);
        
        // Platform validation
        let platform_id = object::uid_to_address(platform::id(platform));
        assert!(platform::is_approved(platform_registry, platform_id), ENotAuthorized);
        assert!(platform::has_joined_platform(platform, buyer), EUserNotJoinedPlatform);
        assert!(!block_list::is_blocked(block_list_registry, platform_id, buyer), EUserBlockedByPlatform);
        
        // Check if token owner is blocked by the buyer
        assert!(!block_list::is_blocked(block_list_registry, buyer, pool.info.owner), EBlockedUser);
        
        // Verify social token matches the pool and is an active position
        assert!(social_token.pool_id == object::uid_to_address(&pool.id), EInvalidID);
        assert!(social_token.amount > 0, ENoTokensOwned);
        
        let (amount, price, fee_amount, creator_fee, platform_fee, treasury_fee) = resolve_budget_buy(
            pool,
            config,
            coin::value(&payment),
            amount,
        );
        
        let creator_payment = coin::split(&mut payment, creator_fee, ctx);

        // Extract payment and distribute fees with PoC redirection support
        if (fee_amount > 0) {
            
            // Send platform fee to platform treasury
            if (platform_fee > 0) {
                let mut platform_fee_coin = coin::split(&mut payment, platform_fee, ctx);
                social_contracts::platform::add_to_treasury(platform, &mut platform_fee_coin, platform_fee, clock, ctx);
                coin::destroy_zero(platform_fee_coin);
            };
            
            // Send treasury fee
            if (treasury_fee > 0) {
                let treasury_fee_coin = coin::split(&mut payment, treasury_fee, ctx);
                transfer::public_transfer(treasury_fee_coin, profile::get_treasury_address(treasury));
            };
        };
        
        // Deposit the full curve reserve; fee is skimmed from the same budget
        let pool_payment = coin::split(&mut payment, price, ctx);
        balance::join(&mut pool.myso_balance, coin::into_balance(pool_payment));
        
        // Refund any excess payment
        if (coin::value(&payment) > 0) {
            transfer::public_transfer(payment, buyer);
        } else {
            coin::destroy_zero(payment);
        };
        
        // Update holder's balance with overflow protection
        // First check addition overflow
        assert!(pool.info.circulating_supply <= MAX_U64 - amount, EOverflow);
        let new_supply = pool.info.circulating_supply + amount;
        
        // Then check multiplication overflow for max_hold calculation
        assert!(new_supply == 0 || new_supply <= MAX_U64 / config.max_hold_percent_bps, EOverflow);
        let max_hold = (new_supply * config.max_hold_percent_bps) / BPS_DENOM;
        let current_hold = if (table::contains(&pool.holders, buyer)) {
            *table::borrow(&pool.holders, buyer)
        } else {
            0
        };
        
        // Check max holding limit with overflow protection
        assert!(current_hold <= MAX_U64 - amount, EOverflow);
        assert!(current_hold + amount <= max_hold, EExceededMaxHold);
        
        // Update holder's balance
        if (table::contains(&pool.holders, buyer)) {
            let holder_balance = table::borrow_mut(&mut pool.holders, buyer);
            assert!(*holder_balance <= MAX_U64 - amount, EOverflow);
            *holder_balance = *holder_balance + amount;
        } else {
            table::add(&mut pool.holders, buyer, amount);
        };

        // Update circulating supply
        assert!(pool.info.circulating_supply <= MAX_U64 - amount, EOverflow);
        pool.info.circulating_supply = pool.info.circulating_supply + amount;

        // Update the user's social token
        assert!(social_token.amount <= MAX_U64 - amount, EOverflow);
        social_token.amount = social_token.amount + amount;
        
        // Calculate the new price after purchase
        let new_price = calculate_token_price(
            pool.info.quadratic_coefficient,
            pool.info.launch_supply,
            pool.info.circulating_supply
        );
        
        // Emit buy event
        event::emit(TokenBoughtEvent {
            id: object::uid_to_address(&pool.id),
            buyer,
            amount,
            myso_amount: price,
            fee_amount,
            creator_fee,
            platform_fee,
            treasury_fee,
            new_price,
        });
        creator_payment
    }

    /// Sell tokens back to the pool
    /// Non-platform version: platform fees go to ecosystem treasury
    /// Consumes the SocialToken by value. On a partial sell a new remainder token is minted and
    /// transferred back to the seller; on a full sell the object is deleted — no zombie tokens.
    #[allow(lint(self_transfer))]
    public fun sell_tokens(
        _registry: &TokenRegistry,
        pool: &mut TokenPool,
        config: &SocialProofTokensConfig,
        treasury: &EcosystemTreasury,
        profile_registry: &UsernameRegistry,
        _block_list_registry: &BlockListRegistry,
        social_token: SocialToken,
        amount: u64,
        ctx: &mut TxContext
    ) {
        let mut creator_payment = sell_tokens_impl(_registry, pool, config, treasury, profile_registry, _block_list_registry, social_token, amount, ctx);
        let amount = coin::value(&creator_payment);
        distribute_creator_fee(pool, amount, &mut creator_payment, ctx);
        coin::destroy_zero(creator_payment);
    }

    /// Vault-aware trade. Settle every escrow beneficiary and finish the returned receipt
    /// in the SAME programmable transaction; an unfinished receipt cannot be dropped or stored.
    public fun sell_tokens_with_vault_routing(
        _registry: &TokenRegistry,
        pool: &mut TokenPool,
        config: &SocialProofTokensConfig,
        treasury: &EcosystemTreasury,
        profile_registry: &UsernameRegistry,
        _block_list_registry: &BlockListRegistry,
        social_token: SocialToken,
        amount: u64,
        ctx: &mut TxContext
    ): CreatorFeeSettlement {
        let creator_payment = sell_tokens_impl(_registry, pool, config, treasury, profile_registry, _block_list_registry, social_token, amount, ctx);
        begin_creator_fee_settlement(pool, creator_payment, ctx)
    }

    /// Slippage-protected vault-aware sell. `min_receive` is the minimum net MYSO
    /// returned after trading fees; callers still settle creator vault payouts and
    /// finish the linear receipt in the same programmable transaction.
    public fun sell_tokens_with_vault_routing_min(
        _registry: &TokenRegistry,
        pool: &mut TokenPool,
        config: &SocialProofTokensConfig,
        treasury: &EcosystemTreasury,
        profile_registry: &UsernameRegistry,
        block_list_registry: &BlockListRegistry,
        social_token: SocialToken,
        amount: u64,
        min_receive: u64,
        ctx: &mut TxContext
    ): CreatorFeeSettlement {
        let creator_payment = sell_tokens_impl(_registry, pool, config, treasury, profile_registry, block_list_registry, social_token, amount, ctx);
        assert!(coin::value(&creator_payment) >= min_receive, ESlippageExceeded);
        begin_creator_fee_settlement(pool, creator_payment, ctx)
    }

    #[allow(lint(self_transfer))]
    fun sell_tokens_impl(
        _registry: &TokenRegistry,
        pool: &mut TokenPool,
        config: &SocialProofTokensConfig,
        treasury: &EcosystemTreasury,
        profile_registry: &UsernameRegistry,
        _block_list_registry: &BlockListRegistry,
        social_token: SocialToken,
        amount: u64,
        ctx: &mut TxContext
    ): Coin<MYSO> {
        // Check version compatibility
        assert!(pool.version == upgrade::current_version(), EWrongVersion);

        // Check if trading is halted
        assert!(config.trading_enabled, ETradingHalted);

        let seller = tx_context::sender(ctx);
        let pool_id = object::uid_to_address(&pool.id);

        // Look up the seller's profile ID
        let profile_id_option = profile::lookup_profile_by_owner(profile_registry, seller);
        assert!(option::is_some(&profile_id_option), ENotAuthorized);

        // Verify social token matches the pool and has sufficient balance
        assert!(social_token.pool_id == pool_id, EInvalidID);
        assert!(social_token.amount >= amount, EInsufficientLiquidity);

        // Calculate the sell price based on quadratic curve
        let (refund_amount, _) = calculate_sell_price(
            pool.info.quadratic_coefficient,
            pool.info.launch_supply,
            pool.info.circulating_supply,
            amount
        );

        // Validate fees and calculate with overflow protection
        validate_trading_fees(config);
        let total_fee_bps = calculate_total_fee_bps(config);
        let fee_amount = calculate_fee_amount_safe(refund_amount, total_fee_bps);
        let creator_fee = calculate_component_fee_safe(fee_amount, config.trading_creator_fee_bps, total_fee_bps);
        let platform_fee = calculate_component_fee_safe(fee_amount, config.trading_platform_fee_bps, total_fee_bps);
        let treasury_fee = fee_amount - creator_fee - platform_fee;

        // Calculate net refund
        let net_refund = refund_amount - fee_amount;

        // Ensure pool has enough liquidity for refund + all fees
        assert!(balance::value(&pool.myso_balance) >= refund_amount, EInsufficientLiquidity);

        // Verify seller has tokens in the pool
        assert!(table::contains(&pool.holders, seller), ENoTokensOwned);

        // Update holder balance
        let holder_balance = table::borrow_mut(&mut pool.holders, seller);
        if (*holder_balance == amount) {
            // Remove holder completely if selling all tokens
            table::remove(&mut pool.holders, seller);
        } else {
            // Reduce balance
            *holder_balance = *holder_balance - amount;
        };

        // Consume the social token: on partial sell mint a remainder token; on full sell delete.
        let remainder = social_token.amount - amount;
        let SocialToken { id, pool_id: token_pool_id, token_type, amount: _ } = social_token;
        object::delete(id);
        if (remainder > 0) {
            let remainder_token = SocialToken {
                id: object::new(ctx),
                pool_id: token_pool_id,
                token_type,
                amount: remainder,
            };
            transfer::transfer(remainder_token, seller);
        };

        // Update circulating supply
        pool.info.circulating_supply = pool.info.circulating_supply - amount;

        // Extract net refund from pool
        let refund_balance = balance::split(&mut pool.myso_balance, net_refund);

        let creator_payment = coin::from_balance(balance::split(&mut pool.myso_balance, creator_fee), ctx);

        // Process and distribute fees with PoC redirection support
        if (fee_amount > 0) {

            // Send platform fee to ecosystem treasury (no platform involved)
            if (platform_fee > 0) {
                let platform_fee_coin = coin::from_balance(balance::split(&mut pool.myso_balance, platform_fee), ctx);
                transfer::public_transfer(platform_fee_coin, profile::get_treasury_address(treasury));
            };

            // Send fee to treasury
            if (treasury_fee > 0) {
                let treasury_fee_coin = coin::from_balance(balance::split(&mut pool.myso_balance, treasury_fee), ctx);
                transfer::public_transfer(treasury_fee_coin, profile::get_treasury_address(treasury));
            };
        };

        // Transfer refund to seller
        let refund_coin = coin::from_balance(refund_balance, ctx);
        transfer::public_transfer(refund_coin, seller);

        // Calculate the new price after sale
        let new_price = calculate_token_price(
            pool.info.quadratic_coefficient,
            pool.info.launch_supply,
            pool.info.circulating_supply
        );

        // Emit sell event
        event::emit(TokenSoldEvent {
            id: pool_id,
            seller,
            amount,
            myso_amount: refund_amount,
            fee_amount,
            creator_fee,
            platform_fee,
            treasury_fee,
            new_price,
        });
        creator_payment
    }

    /// Sell tokens back to the pool
    /// Platform version: platform fees go to platform treasury, includes platform validation.
    /// Consumes the SocialToken by value. On a partial sell a new remainder token is minted and
    /// transferred back to the seller; on a full sell the object is deleted — no zombie tokens.
    #[allow(lint(self_transfer))]
    public fun sell_tokens_with_platform(
        _registry: &TokenRegistry,
        pool: &mut TokenPool,
        config: &SocialProofTokensConfig,
        treasury: &EcosystemTreasury,
        platform_registry: &PlatformRegistry,
        profile_registry: &UsernameRegistry,
        block_list_registry: &BlockListRegistry,
        platform: &mut social_contracts::platform::Platform,
        social_token: SocialToken,
        amount: u64,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        let mut creator_payment = sell_tokens_with_platform_impl(_registry, pool, config, treasury, platform_registry, profile_registry, block_list_registry, platform, social_token, amount, clock, ctx);
        let amount = coin::value(&creator_payment);
        distribute_creator_fee(pool, amount, &mut creator_payment, ctx);
        coin::destroy_zero(creator_payment);
    }

    /// Vault-aware trade. Settle every escrow beneficiary and finish the returned receipt
    /// in the SAME programmable transaction; an unfinished receipt cannot be dropped or stored.
    public fun sell_tokens_with_platform_with_vault_routing(
        _registry: &TokenRegistry,
        pool: &mut TokenPool,
        config: &SocialProofTokensConfig,
        treasury: &EcosystemTreasury,
        platform_registry: &PlatformRegistry,
        profile_registry: &UsernameRegistry,
        block_list_registry: &BlockListRegistry,
        platform: &mut social_contracts::platform::Platform,
        social_token: SocialToken,
        amount: u64,
        clock: &Clock,
        ctx: &mut TxContext
    ): CreatorFeeSettlement {
        let creator_payment = sell_tokens_with_platform_impl(_registry, pool, config, treasury, platform_registry, profile_registry, block_list_registry, platform, social_token, amount, clock, ctx);
        begin_creator_fee_settlement(pool, creator_payment, ctx)
    }

    #[allow(lint(self_transfer))]
    fun sell_tokens_with_platform_impl(
        _registry: &TokenRegistry,
        pool: &mut TokenPool,
        config: &SocialProofTokensConfig,
        treasury: &EcosystemTreasury,
        platform_registry: &PlatformRegistry,
        profile_registry: &UsernameRegistry,
        block_list_registry: &BlockListRegistry,
        platform: &mut social_contracts::platform::Platform,
        social_token: SocialToken,
        amount: u64,
        clock: &Clock,
        ctx: &mut TxContext
    ): Coin<MYSO> {
        // Check version compatibility
        assert!(pool.version == upgrade::current_version(), EWrongVersion);

        // Check if trading is halted
        assert!(config.trading_enabled, ETradingHalted);

        let seller = tx_context::sender(ctx);
        let pool_id = object::uid_to_address(&pool.id);

        // Look up the seller's profile ID
        let profile_id_option = profile::lookup_profile_by_owner(profile_registry, seller);
        assert!(option::is_some(&profile_id_option), ENotAuthorized);

        // Platform validation
        let platform_id = object::uid_to_address(platform::id(platform));
        assert!(platform::is_approved(platform_registry, platform_id), ENotAuthorized);
        assert!(platform::has_joined_platform(platform, seller), EUserNotJoinedPlatform);
        assert!(!block_list::is_blocked(block_list_registry, platform_id, seller), EUserBlockedByPlatform);

        // Verify social token matches the pool and has sufficient balance
        assert!(social_token.pool_id == pool_id, EInvalidID);
        assert!(social_token.amount >= amount, EInsufficientLiquidity);

        // Calculate the sell price based on quadratic curve
        let (refund_amount, _) = calculate_sell_price(
            pool.info.quadratic_coefficient,
            pool.info.launch_supply,
            pool.info.circulating_supply,
            amount
        );

        // Validate fees and calculate with overflow protection
        validate_trading_fees(config);
        let total_fee_bps = calculate_total_fee_bps(config);
        let fee_amount = calculate_fee_amount_safe(refund_amount, total_fee_bps);
        let creator_fee = calculate_component_fee_safe(fee_amount, config.trading_creator_fee_bps, total_fee_bps);
        let platform_fee = calculate_component_fee_safe(fee_amount, config.trading_platform_fee_bps, total_fee_bps);
        let treasury_fee = fee_amount - creator_fee - platform_fee;

        // Calculate net refund
        let net_refund = refund_amount - fee_amount;

        // Ensure pool has enough liquidity for refund + all fees
        assert!(balance::value(&pool.myso_balance) >= refund_amount, EInsufficientLiquidity);

        // Verify seller has tokens in the pool
        assert!(table::contains(&pool.holders, seller), ENoTokensOwned);

        // Update holder balance
        let holder_balance = table::borrow_mut(&mut pool.holders, seller);
        if (*holder_balance == amount) {
            // Remove holder completely if selling all tokens
            table::remove(&mut pool.holders, seller);
        } else {
            // Reduce balance
            *holder_balance = *holder_balance - amount;
        };

        // Consume the social token: on partial sell mint a remainder token; on full sell delete.
        let remainder = social_token.amount - amount;
        let SocialToken { id, pool_id: token_pool_id, token_type, amount: _ } = social_token;
        object::delete(id);
        if (remainder > 0) {
            let remainder_token = SocialToken {
                id: object::new(ctx),
                pool_id: token_pool_id,
                token_type,
                amount: remainder,
            };
            transfer::transfer(remainder_token, seller);
        };

        // Update circulating supply
        pool.info.circulating_supply = pool.info.circulating_supply - amount;

        // Extract net refund from pool
        let refund_balance = balance::split(&mut pool.myso_balance, net_refund);

        let creator_payment = coin::from_balance(balance::split(&mut pool.myso_balance, creator_fee), ctx);

        // Process and distribute fees with PoC redirection support
        if (fee_amount > 0) {

            // Send platform fee to platform treasury
            if (platform_fee > 0) {
                let mut platform_fee_coin = coin::from_balance(balance::split(&mut pool.myso_balance, platform_fee), ctx);
                social_contracts::platform::add_to_treasury(platform, &mut platform_fee_coin, platform_fee, clock, ctx);
                coin::destroy_zero(platform_fee_coin);
            };

            // Send fee to treasury
            if (treasury_fee > 0) {
                let treasury_fee_coin = coin::from_balance(balance::split(&mut pool.myso_balance, treasury_fee), ctx);
                transfer::public_transfer(treasury_fee_coin, profile::get_treasury_address(treasury));
            };
        };

        // Transfer refund to seller
        let refund_coin = coin::from_balance(refund_balance, ctx);
        transfer::public_transfer(refund_coin, seller);

        // Calculate the new price after sale
        let new_price = calculate_token_price(
            pool.info.quadratic_coefficient,
            pool.info.launch_supply,
            pool.info.circulating_supply
        );

        // Emit sell event
        event::emit(TokenSoldEvent {
            id: pool_id,
            seller,
            amount,
            myso_amount: refund_amount,
            fee_amount,
            creator_fee,
            platform_fee,
            treasury_fee,
            new_price,
        });
        creator_payment
    }

    /// Transfer a `SocialToken` to another address and update the pool `holders` ledger.
    /// Split first if only part of a balance should be sent.
    public entry fun transfer_tokens(
        pool: &mut TokenPool,
        config: &SocialProofTokensConfig,
        token: SocialToken,
        recipient: address,
        ctx: &mut TxContext
    ) {
        assert!(config.trading_enabled, ETradingHalted);
        assert!(pool.version == upgrade::current_version(), EWrongVersion);

        let sender = tx_context::sender(ctx);
        assert!(recipient != sender, ESelfTransfer);

        let pool_id = object::uid_to_address(&pool.id);
        assert!(token.pool_id == pool_id, EInvalidID);

        let amount = token.amount;
        assert!(amount > 0, EInvalidTransferAmount);

        assert!(table::contains(&pool.holders, sender), ENoTokensOwned);
        let sender_balance = table::borrow_mut(&mut pool.holders, sender);
        assert!(*sender_balance >= amount, EInsufficientLiquidity);
        if (*sender_balance == amount) {
            table::remove(&mut pool.holders, sender);
        } else {
            *sender_balance = *sender_balance - amount;
        };

        let recipient_hold = if (table::contains(&pool.holders, recipient)) {
            *table::borrow(&pool.holders, recipient)
        } else {
            0
        };
        let supply = pool.info.circulating_supply;
        assert!(supply == 0 || supply <= MAX_U64 / config.max_hold_percent_bps, EOverflow);
        let max_hold = (supply * config.max_hold_percent_bps) / BPS_DENOM;
        assert!(recipient_hold <= MAX_U64 - amount, EOverflow);
        assert!(recipient_hold + amount <= max_hold, EExceededMaxHold);

        if (table::contains(&pool.holders, recipient)) {
            let recipient_balance = table::borrow_mut(&mut pool.holders, recipient);
            *recipient_balance = *recipient_balance + amount;
        } else {
            table::add(&mut pool.holders, recipient, amount);
        };

        event::emit(TokenTransferredEvent {
            pool_id,
            from: sender,
            to: recipient,
            amount,
        });
        transfer::transfer(token, recipient);
    }

    /// Exact-in SPT→SPT swap for a first dest position (mints a new dest `SocialToken`).
    /// Non-platform: platform fee legs go to the ecosystem treasury.
    #[allow(lint(self_transfer))]
    public fun swap_tokens(
        _registry: &TokenRegistry,
        source_pool: &mut TokenPool,
        dest_pool: &mut TokenPool,
        config: &SocialProofTokensConfig,
        treasury: &EcosystemTreasury,
        profile_registry: &UsernameRegistry,
        block_list_registry: &BlockListRegistry,
        source_token: SocialToken,
        sell_amount: u64,
        min_dest_amount: u64,
        ctx: &mut TxContext
    ) {
        execute_swap_non_platform(
            source_pool,
            dest_pool,
            config,
            treasury,
            profile_registry,
            block_list_registry,
            source_token,
            sell_amount,
            min_dest_amount,
            false,
            ctx
        );
    }

    /// Exact-in SPT→SPT swap when the trader already holds dest tokens.
    #[allow(lint(self_transfer))]
    public fun swap_more_tokens(
        _registry: &TokenRegistry,
        source_pool: &mut TokenPool,
        dest_pool: &mut TokenPool,
        config: &SocialProofTokensConfig,
        treasury: &EcosystemTreasury,
        profile_registry: &UsernameRegistry,
        block_list_registry: &BlockListRegistry,
        source_token: SocialToken,
        dest_token: &mut SocialToken,
        sell_amount: u64,
        min_dest_amount: u64,
        ctx: &mut TxContext
    ) {
        assert!(dest_token.pool_id == object::uid_to_address(&dest_pool.id), EInvalidID);
        let dest_amount = execute_swap_non_platform(
            source_pool,
            dest_pool,
            config,
            treasury,
            profile_registry,
            block_list_registry,
            source_token,
            sell_amount,
            min_dest_amount,
            true,
            ctx
        );
        dest_token.amount = dest_token.amount + dest_amount;
    }

    /// Exact-in SPT→SPT swap (mint dest) with platform fee routing.
    #[allow(lint(self_transfer))]
    public fun swap_tokens_with_platform(
        _registry: &TokenRegistry,
        source_pool: &mut TokenPool,
        dest_pool: &mut TokenPool,
        config: &SocialProofTokensConfig,
        treasury: &EcosystemTreasury,
        platform_registry: &PlatformRegistry,
        profile_registry: &UsernameRegistry,
        block_list_registry: &BlockListRegistry,
        platform: &mut social_contracts::platform::Platform,
        source_token: SocialToken,
        sell_amount: u64,
        min_dest_amount: u64,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        let trader = tx_context::sender(ctx);
        let platform_id = object::uid_to_address(platform::id(platform));
        assert!(platform::is_approved(platform_registry, platform_id), ENotAuthorized);
        assert!(platform::has_joined_platform(platform, trader), EUserNotJoinedPlatform);
        assert!(!block_list::is_blocked(block_list_registry, platform_id, trader), EUserBlockedByPlatform);

        execute_swap_with_platform(
            source_pool,
            dest_pool,
            config,
            treasury,
            profile_registry,
            block_list_registry,
            platform,
            source_token,
            sell_amount,
            min_dest_amount,
            false,
            clock,
            ctx
        );
    }

    /// Exact-in SPT→SPT swap (credit dest) with platform fee routing.
    #[allow(lint(self_transfer))]
    public fun swap_more_tokens_with_platform(
        _registry: &TokenRegistry,
        source_pool: &mut TokenPool,
        dest_pool: &mut TokenPool,
        config: &SocialProofTokensConfig,
        treasury: &EcosystemTreasury,
        platform_registry: &PlatformRegistry,
        profile_registry: &UsernameRegistry,
        block_list_registry: &BlockListRegistry,
        platform: &mut social_contracts::platform::Platform,
        source_token: SocialToken,
        dest_token: &mut SocialToken,
        sell_amount: u64,
        min_dest_amount: u64,
        clock: &Clock,
        ctx: &mut TxContext
    ) {
        assert!(dest_token.pool_id == object::uid_to_address(&dest_pool.id), EInvalidID);
        let trader = tx_context::sender(ctx);
        let platform_id = object::uid_to_address(platform::id(platform));
        assert!(platform::is_approved(platform_registry, platform_id), ENotAuthorized);
        assert!(platform::has_joined_platform(platform, trader), EUserNotJoinedPlatform);
        assert!(!block_list::is_blocked(block_list_registry, platform_id, trader), EUserBlockedByPlatform);

        let dest_amount = execute_swap_with_platform(
            source_pool,
            dest_pool,
            config,
            treasury,
            profile_registry,
            block_list_registry,
            platform,
            source_token,
            sell_amount,
            min_dest_amount,
            true,
            clock,
            ctx
        );
        dest_token.amount = dest_token.amount + dest_amount;
    }

    /// Returns dest nano-SPT purchased. When `credit_existing` is false, mints a new SocialToken.
    /// When true, only updates holders/supply; caller must credit `&mut SocialToken`.
    #[allow(lint(self_transfer))]
    fun execute_swap_non_platform(
        source_pool: &mut TokenPool,
        dest_pool: &mut TokenPool,
        config: &SocialProofTokensConfig,
        treasury: &EcosystemTreasury,
        profile_registry: &UsernameRegistry,
        block_list_registry: &BlockListRegistry,
        source_token: SocialToken,
        sell_amount: u64,
        min_dest_amount: u64,
        credit_existing: bool,
        ctx: &mut TxContext
    ): u64 {
        assert!(source_pool.version == upgrade::current_version(), EWrongVersion);
        assert!(dest_pool.version == upgrade::current_version(), EWrongVersion);
        assert!(config.trading_enabled, ETradingHalted);

        let trader = tx_context::sender(ctx);
        let source_pool_id = object::uid_to_address(&source_pool.id);
        let dest_pool_id = object::uid_to_address(&dest_pool.id);
        assert!(source_pool_id != dest_pool_id, ESamePool);

        let profile_id_option = profile::lookup_profile_by_owner(profile_registry, trader);
        assert!(option::is_some(&profile_id_option), ENotAuthorized);
        assert!(!block_list::is_blocked(block_list_registry, trader, dest_pool.info.owner), EBlockedUser);

        assert!(source_token.pool_id == source_pool_id, EInvalidID);
        assert!(sell_amount > 0, EInsufficientFunds);
        assert!(source_token.amount >= sell_amount, EInsufficientLiquidity);

        validate_trading_fees(config);
        let total_fee_bps = calculate_total_fee_bps(config);

        let (sell_gross, sell_fee_amount, net_bridge) = calculate_swap_proceeds(
            source_pool.info.quadratic_coefficient,
            source_pool.info.launch_supply,
            source_pool.info.circulating_supply,
            sell_amount,
            total_fee_bps
        );
        let sell_creator_fee = calculate_component_fee_safe(sell_fee_amount, config.trading_creator_fee_bps, total_fee_bps);
        let sell_platform_fee = calculate_component_fee_safe(sell_fee_amount, config.trading_platform_fee_bps, total_fee_bps);
        let sell_treasury_fee = sell_fee_amount - sell_creator_fee - sell_platform_fee;

        assert!(balance::value(&source_pool.myso_balance) >= sell_gross, EInsufficientLiquidity);
        assert!(table::contains(&source_pool.holders, trader), ENoTokensOwned);

        let holder_balance = table::borrow_mut(&mut source_pool.holders, trader);
        if (*holder_balance == sell_amount) {
            table::remove(&mut source_pool.holders, trader);
        } else {
            *holder_balance = *holder_balance - sell_amount;
        };

        let remainder = source_token.amount - sell_amount;
        let SocialToken { id, pool_id: token_pool_id, token_type, amount: _ } = source_token;
        object::delete(id);
        if (remainder > 0) {
            transfer::transfer(SocialToken {
                id: object::new(ctx),
                pool_id: token_pool_id,
                token_type,
                amount: remainder,
            }, trader);
        };

        source_pool.info.circulating_supply = source_pool.info.circulating_supply - sell_amount;

        let mut bridge = balance::split(&mut source_pool.myso_balance, net_bridge);
        if (sell_fee_amount > 0) {
            if (sell_creator_fee > 0) {
                distribute_creator_fee_from_pool(source_pool, sell_creator_fee, ctx);
            };
            if (sell_platform_fee > 0) {
                let c = coin::from_balance(balance::split(&mut source_pool.myso_balance, sell_platform_fee), ctx);
                transfer::public_transfer(c, profile::get_treasury_address(treasury));
            };
            if (sell_treasury_fee > 0) {
                let c = coin::from_balance(balance::split(&mut source_pool.myso_balance, sell_treasury_fee), ctx);
                transfer::public_transfer(c, profile::get_treasury_address(treasury));
            };
        };

        let source_new_price = calculate_token_price(
            source_pool.info.quadratic_coefficient,
            source_pool.info.launch_supply,
            source_pool.info.circulating_supply
        );
        event::emit(TokenSoldEvent {
            id: source_pool_id,
            seller: trader,
            amount: sell_amount,
            myso_amount: sell_gross,
            fee_amount: sell_fee_amount,
            creator_fee: sell_creator_fee,
            platform_fee: sell_platform_fee,
            treasury_fee: sell_treasury_fee,
            new_price: source_new_price,
        });

        let bridge_value = balance::value(&bridge);
        let (dest_amount, buy_gross) = calculate_max_buy_amount(
            dest_pool.info.quadratic_coefficient,
            dest_pool.info.launch_supply,
            dest_pool.info.circulating_supply,
            bridge_value,
            total_fee_bps
        );
        assert!(dest_amount >= min_dest_amount, ESlippageExceeded);
        assert!(dest_amount > 0, EInsufficientFunds);
        let buy_fee_amount = calculate_fee_amount_safe(buy_gross, total_fee_bps);
        assert!(buy_gross <= MAX_U64 - buy_fee_amount, EOverflow);
        assert!(bridge_value >= buy_gross + buy_fee_amount, EInsufficientFunds);
        let buy_creator_fee = calculate_component_fee_safe(buy_fee_amount, config.trading_creator_fee_bps, total_fee_bps);
        let buy_platform_fee = calculate_component_fee_safe(buy_fee_amount, config.trading_platform_fee_bps, total_fee_bps);
        let buy_treasury_fee = buy_fee_amount - buy_creator_fee - buy_platform_fee;
        let mut payment = coin::from_balance(balance::split(&mut bridge, buy_gross + buy_fee_amount), ctx);
        if (buy_fee_amount > 0) {
            if (buy_creator_fee > 0) {
                distribute_creator_fee(dest_pool, buy_creator_fee, &mut payment, ctx);
            };
            if (buy_platform_fee > 0) {
                let c = coin::split(&mut payment, buy_platform_fee, ctx);
                transfer::public_transfer(c, profile::get_treasury_address(treasury));
            };
            if (buy_treasury_fee > 0) {
                let c = coin::split(&mut payment, buy_treasury_fee, ctx);
                transfer::public_transfer(c, profile::get_treasury_address(treasury));
            };
        };
        let pool_payment = coin::split(&mut payment, buy_gross, ctx);
        balance::join(&mut dest_pool.myso_balance, coin::into_balance(pool_payment));
        coin::destroy_zero(payment);

        let leftover_myso = balance::value(&bridge);
        if (leftover_myso > 0) {
            transfer::public_transfer(coin::from_balance(bridge, ctx), trader);
        } else {
            balance::destroy_zero(bridge);
        };

        assert!(dest_pool.info.circulating_supply <= MAX_U64 - dest_amount, EOverflow);
        let new_supply = dest_pool.info.circulating_supply + dest_amount;
        assert!(new_supply == 0 || new_supply <= MAX_U64 / config.max_hold_percent_bps, EOverflow);
        let max_hold = (new_supply * config.max_hold_percent_bps) / BPS_DENOM;
        let current_hold = if (table::contains(&dest_pool.holders, trader)) {
            *table::borrow(&dest_pool.holders, trader)
        } else {
            0
        };
        assert!(current_hold <= MAX_U64 - dest_amount, EOverflow);
        assert!(current_hold + dest_amount <= max_hold, EExceededMaxHold);

        if (credit_existing) {
            assert!(current_hold > 0, ENoTokensOwned);
            *table::borrow_mut(&mut dest_pool.holders, trader) = current_hold + dest_amount;
        } else {
            assert!(current_hold == 0, EAlreadyOwnsTokens);
            table::add(&mut dest_pool.holders, trader, dest_amount);
            transfer::transfer(SocialToken {
                id: object::new(ctx),
                pool_id: dest_pool_id,
                token_type: dest_pool.info.token_type,
                amount: dest_amount,
            }, trader);
        };

        dest_pool.info.circulating_supply = new_supply;
        let dest_new_price = calculate_token_price(
            dest_pool.info.quadratic_coefficient,
            dest_pool.info.launch_supply,
            dest_pool.info.circulating_supply
        );
        event::emit(TokenBoughtEvent {
            id: dest_pool_id,
            buyer: trader,
            amount: dest_amount,
            myso_amount: buy_gross,
            fee_amount: buy_fee_amount,
            creator_fee: buy_creator_fee,
            platform_fee: buy_platform_fee,
            treasury_fee: buy_treasury_fee,
            new_price: dest_new_price,
        });
        event::emit(TokenSwappedEvent {
            source_pool_id,
            dest_pool_id,
            trader,
            sell_amount,
            dest_amount,
            sell_myso_gross: sell_gross,
            buy_myso_gross: buy_gross,
            sell_fee_amount,
            buy_fee_amount,
            sell_creator_fee,
            sell_platform_fee,
            sell_treasury_fee,
            buy_creator_fee,
            buy_platform_fee,
            buy_treasury_fee,
            leftover_myso,
            source_new_price,
            dest_new_price,
        });
        dest_amount
    }

    #[allow(lint(self_transfer))]
    fun execute_swap_with_platform(
        source_pool: &mut TokenPool,
        dest_pool: &mut TokenPool,
        config: &SocialProofTokensConfig,
        treasury: &EcosystemTreasury,
        profile_registry: &UsernameRegistry,
        block_list_registry: &BlockListRegistry,
        platform: &mut social_contracts::platform::Platform,
        source_token: SocialToken,
        sell_amount: u64,
        min_dest_amount: u64,
        credit_existing: bool,
        clock: &Clock,
        ctx: &mut TxContext
    ): u64 {
        assert!(source_pool.version == upgrade::current_version(), EWrongVersion);
        assert!(dest_pool.version == upgrade::current_version(), EWrongVersion);
        assert!(config.trading_enabled, ETradingHalted);

        let trader = tx_context::sender(ctx);
        let source_pool_id = object::uid_to_address(&source_pool.id);
        let dest_pool_id = object::uid_to_address(&dest_pool.id);
        assert!(source_pool_id != dest_pool_id, ESamePool);

        let profile_id_option = profile::lookup_profile_by_owner(profile_registry, trader);
        assert!(option::is_some(&profile_id_option), ENotAuthorized);
        assert!(!block_list::is_blocked(block_list_registry, trader, dest_pool.info.owner), EBlockedUser);

        assert!(source_token.pool_id == source_pool_id, EInvalidID);
        assert!(sell_amount > 0, EInsufficientFunds);
        assert!(source_token.amount >= sell_amount, EInsufficientLiquidity);

        validate_trading_fees(config);
        let total_fee_bps = calculate_total_fee_bps(config);

        let (sell_gross, sell_fee_amount, net_bridge) = calculate_swap_proceeds(
            source_pool.info.quadratic_coefficient,
            source_pool.info.launch_supply,
            source_pool.info.circulating_supply,
            sell_amount,
            total_fee_bps
        );
        let sell_creator_fee = calculate_component_fee_safe(sell_fee_amount, config.trading_creator_fee_bps, total_fee_bps);
        let sell_platform_fee = calculate_component_fee_safe(sell_fee_amount, config.trading_platform_fee_bps, total_fee_bps);
        let sell_treasury_fee = sell_fee_amount - sell_creator_fee - sell_platform_fee;

        assert!(balance::value(&source_pool.myso_balance) >= sell_gross, EInsufficientLiquidity);
        assert!(table::contains(&source_pool.holders, trader), ENoTokensOwned);

        let holder_balance = table::borrow_mut(&mut source_pool.holders, trader);
        if (*holder_balance == sell_amount) {
            table::remove(&mut source_pool.holders, trader);
        } else {
            *holder_balance = *holder_balance - sell_amount;
        };

        let remainder = source_token.amount - sell_amount;
        let SocialToken { id, pool_id: token_pool_id, token_type, amount: _ } = source_token;
        object::delete(id);
        if (remainder > 0) {
            transfer::transfer(SocialToken {
                id: object::new(ctx),
                pool_id: token_pool_id,
                token_type,
                amount: remainder,
            }, trader);
        };

        source_pool.info.circulating_supply = source_pool.info.circulating_supply - sell_amount;

        let mut bridge = balance::split(&mut source_pool.myso_balance, net_bridge);
        if (sell_fee_amount > 0) {
            if (sell_creator_fee > 0) {
                distribute_creator_fee_from_pool(source_pool, sell_creator_fee, ctx);
            };
            if (sell_platform_fee > 0) {
                let mut c = coin::from_balance(balance::split(&mut source_pool.myso_balance, sell_platform_fee), ctx);
                social_contracts::platform::add_to_treasury(platform, &mut c, sell_platform_fee, clock, ctx);
                coin::destroy_zero(c);
            };
            if (sell_treasury_fee > 0) {
                let c = coin::from_balance(balance::split(&mut source_pool.myso_balance, sell_treasury_fee), ctx);
                transfer::public_transfer(c, profile::get_treasury_address(treasury));
            };
        };

        let source_new_price = calculate_token_price(
            source_pool.info.quadratic_coefficient,
            source_pool.info.launch_supply,
            source_pool.info.circulating_supply
        );
        event::emit(TokenSoldEvent {
            id: source_pool_id,
            seller: trader,
            amount: sell_amount,
            myso_amount: sell_gross,
            fee_amount: sell_fee_amount,
            creator_fee: sell_creator_fee,
            platform_fee: sell_platform_fee,
            treasury_fee: sell_treasury_fee,
            new_price: source_new_price,
        });

        let bridge_value = balance::value(&bridge);
        let (dest_amount, buy_gross) = calculate_max_buy_amount(
            dest_pool.info.quadratic_coefficient,
            dest_pool.info.launch_supply,
            dest_pool.info.circulating_supply,
            bridge_value,
            total_fee_bps
        );
        assert!(dest_amount >= min_dest_amount, ESlippageExceeded);
        assert!(dest_amount > 0, EInsufficientFunds);
        let buy_fee_amount = calculate_fee_amount_safe(buy_gross, total_fee_bps);
        assert!(buy_gross <= MAX_U64 - buy_fee_amount, EOverflow);
        assert!(bridge_value >= buy_gross + buy_fee_amount, EInsufficientFunds);
        let buy_creator_fee = calculate_component_fee_safe(buy_fee_amount, config.trading_creator_fee_bps, total_fee_bps);
        let buy_platform_fee = calculate_component_fee_safe(buy_fee_amount, config.trading_platform_fee_bps, total_fee_bps);
        let buy_treasury_fee = buy_fee_amount - buy_creator_fee - buy_platform_fee;
        let mut payment = coin::from_balance(balance::split(&mut bridge, buy_gross + buy_fee_amount), ctx);
        if (buy_fee_amount > 0) {
            if (buy_creator_fee > 0) {
                distribute_creator_fee(dest_pool, buy_creator_fee, &mut payment, ctx);
            };
            if (buy_platform_fee > 0) {
                let mut c = coin::split(&mut payment, buy_platform_fee, ctx);
                social_contracts::platform::add_to_treasury(platform, &mut c, buy_platform_fee, clock, ctx);
                coin::destroy_zero(c);
            };
            if (buy_treasury_fee > 0) {
                let c = coin::split(&mut payment, buy_treasury_fee, ctx);
                transfer::public_transfer(c, profile::get_treasury_address(treasury));
            };
        };
        let pool_payment = coin::split(&mut payment, buy_gross, ctx);
        balance::join(&mut dest_pool.myso_balance, coin::into_balance(pool_payment));
        coin::destroy_zero(payment);

        let leftover_myso = balance::value(&bridge);
        if (leftover_myso > 0) {
            transfer::public_transfer(coin::from_balance(bridge, ctx), trader);
        } else {
            balance::destroy_zero(bridge);
        };

        assert!(dest_pool.info.circulating_supply <= MAX_U64 - dest_amount, EOverflow);
        let new_supply = dest_pool.info.circulating_supply + dest_amount;
        assert!(new_supply == 0 || new_supply <= MAX_U64 / config.max_hold_percent_bps, EOverflow);
        let max_hold = (new_supply * config.max_hold_percent_bps) / BPS_DENOM;
        let current_hold = if (table::contains(&dest_pool.holders, trader)) {
            *table::borrow(&dest_pool.holders, trader)
        } else {
            0
        };
        assert!(current_hold <= MAX_U64 - dest_amount, EOverflow);
        assert!(current_hold + dest_amount <= max_hold, EExceededMaxHold);

        if (credit_existing) {
            assert!(current_hold > 0, ENoTokensOwned);
            *table::borrow_mut(&mut dest_pool.holders, trader) = current_hold + dest_amount;
        } else {
            assert!(current_hold == 0, EAlreadyOwnsTokens);
            table::add(&mut dest_pool.holders, trader, dest_amount);
            transfer::transfer(SocialToken {
                id: object::new(ctx),
                pool_id: dest_pool_id,
                token_type: dest_pool.info.token_type,
                amount: dest_amount,
            }, trader);
        };

        dest_pool.info.circulating_supply = new_supply;
        let dest_new_price = calculate_token_price(
            dest_pool.info.quadratic_coefficient,
            dest_pool.info.launch_supply,
            dest_pool.info.circulating_supply
        );
        event::emit(TokenBoughtEvent {
            id: dest_pool_id,
            buyer: trader,
            amount: dest_amount,
            myso_amount: buy_gross,
            fee_amount: buy_fee_amount,
            creator_fee: buy_creator_fee,
            platform_fee: buy_platform_fee,
            treasury_fee: buy_treasury_fee,
            new_price: dest_new_price,
        });
        event::emit(TokenSwappedEvent {
            source_pool_id,
            dest_pool_id,
            trader,
            sell_amount,
            dest_amount,
            sell_myso_gross: sell_gross,
            buy_myso_gross: buy_gross,
            sell_fee_amount,
            buy_fee_amount,
            sell_creator_fee,
            sell_platform_fee,
            sell_treasury_fee,
            buy_creator_fee,
            buy_platform_fee,
            buy_treasury_fee,
            leftover_myso,
            source_new_price,
            dest_new_price,
        });
        dest_amount
    }

    // --- Wide `u256` AMM math (`u256::max_value!()` in stdlib); avoids overflowing `coeff * cube_diff` ---

    fun unwrap_u256_opt(o: Option<u256>): u256 {
        assert!(option::is_some(&o), EOverflow);
        option::destroy_some(o)
    }

    /// Returns `(sum mod 2^256, carry)` where carry is `0` or `1`.
    fun u256_add_with_carry(a: u256, b: u256): (u256, u256) {
        let s = u256::checked_add(a, b);
        if (option::is_some(&s)) {
            (option::destroy_some(s), 0u256)
        } else {
            let max = u256::max_value!();
            let t = unwrap_u256_opt(u256::checked_sub(max, b));
            let u = unwrap_u256_opt(u256::checked_add(t, 1u256));
            let low = unwrap_u256_opt(u256::checked_sub(a, u));
            (low, 1u256)
        }
    }

    fun u256_mul_widen(x: u256, y: u256): (u256, u256) {
        let b128 = 1u256 << 128;
        let mask = b128 - 1u256;
        let xl = x & mask;
        let xh = x >> 128;
        let yl = y & mask;
        let yh = y >> 128;
        let p0 = xl * yl;
        let p1 = xh * yl;
        let p2 = xl * yh;
        let p3 = xh * yh;
        let p1_lo = p1 & mask;
        let p1_hi = p1 >> 128;
        let p2_lo = p2 & mask;
        let p2_hi = p2 >> 128;
        let t_lo = p1_lo + p2_lo;
        let carry_tl = t_lo >> 128;
        let t_lo_final = t_lo & mask;
        let t_hi = p1_hi + p2_hi + carry_tl;
        let shift_part = t_lo_final * b128;
        let (w0, c0) = u256_add_with_carry(p0, shift_part);
        let (t_sum, c1) = u256_add_with_carry(p3, t_hi);
        let (hi_acc, c2) = u256_add_with_carry(t_sum, c0);
        assert!(c1 == 0u256 && c2 == 0u256, EOverflow);
        (hi_acc, w0)
    }

    fun u512_bit(n_hi: u256, n_lo: u256, i: u64): bool {
        if (i < 256) {
            ((n_lo >> (i as u8)) & 1u256) != 0u256
        } else {
            let j = i - 256;
            ((n_hi >> (j as u8)) & 1u256) != 0u256
        }
    }

    fun u512_shl1_or_bit(r_hi: u256, r_lo: u256, bit: bool): (u256, u256) {
        let carry = r_lo >> 255;
        let nl_lo = (r_lo << 1) | (if (bit) { 1u256 } else { 0u256 });
        let nl_hi = (r_hi << 1) | carry;
        (nl_hi, nl_lo)
    }

    fun u512_ge_u256(r_hi: u256, r_lo: u256, d: u256): bool {
        r_hi > 0u256 || r_lo >= d
    }

    fun u512_sub_u256(r_hi: u256, r_lo: u256, d: u256): (u256, u256) {
        let sub_lo = u256::checked_sub(r_lo, d);
        if (option::is_some(&sub_lo)) {
            (r_hi, option::destroy_some(sub_lo))
        } else {
            let new_hi = unwrap_u256_opt(u256::checked_sub(r_hi, 1u256));
            let bump = u256::max_value!() - d + 1u256;
            let new_lo = unwrap_u256_opt(u256::checked_add(r_lo, bump));
            (new_hi, new_lo)
        }
    }

    /// `floor((n_hi*2^256 + n_lo) / d)` for `d > 0`.
    fun u512_div_u256_floor(n_hi: u256, n_lo: u256, d: u256): u256 {
        assert!(d > 0u256, EInvalidCurveParams);
        if (n_hi == 0u256) {
            return n_lo / d
        };
        let mut r_hi = 0u256;
        let mut r_lo = 0u256;
        let mut q = 0u256;
        let mut i = 512u64;
        while (i > 0) {
            i = i - 1;
            let bit = u512_bit(n_hi, n_lo, i);
            let (nr_hi, nr_lo) = u512_shl1_or_bit(r_hi, r_lo, bit);
            r_hi = nr_hi;
            r_lo = nr_lo;
            if (u512_ge_u256(r_hi, r_lo, d)) {
                let (sr_hi, sr_lo) = u512_sub_u256(r_hi, r_lo, d);
                r_hi = sr_hi;
                r_lo = sr_lo;
                let inc = 1u256 << (i as u8);
                q = unwrap_u256_opt(u256::checked_add(q, inc));
            };
        };
        q
    }

    /// `3*s*s + 3*s*a + a*a` for buy integral `(s+a)^3 - s^3 = a * poly`.
    fun quad_poly_buy(s: u256, a: u256): u256 {
        let s2 = unwrap_u256_opt(u256::checked_mul(s, s));
        let three_s2 = unwrap_u256_opt(u256::checked_mul(3u256, s2));
        let sa = unwrap_u256_opt(u256::checked_mul(s, a));
        let three_sa = unwrap_u256_opt(u256::checked_mul(3u256, sa));
        let a2 = unwrap_u256_opt(u256::checked_mul(a, a));
        let t = unwrap_u256_opt(u256::checked_add(three_s2, three_sa));
        unwrap_u256_opt(u256::checked_add(t, a2))
    }

    /// `3*s*s - 3*s*a + a*a` for sell integral `s^3 - (s-a)^3 = a * poly`.
    fun quad_poly_sell(s: u256, a: u256): u256 {
        let s2 = unwrap_u256_opt(u256::checked_mul(s, s));
        let three_s2 = unwrap_u256_opt(u256::checked_mul(3u256, s2));
        let sa = unwrap_u256_opt(u256::checked_mul(s, a));
        let three_sa = unwrap_u256_opt(u256::checked_mul(3u256, sa));
        let a2 = unwrap_u256_opt(u256::checked_mul(a, a));
        let t = unwrap_u256_opt(u256::checked_sub(three_s2, three_sa));
        unwrap_u256_opt(u256::checked_add(t, a2))
    }

    fun quad_integral_leg_mist(coeff: u256, s: u256, a: u256, scale: u256, is_buy: bool): u256 {
        let poly = if (is_buy) {
            quad_poly_buy(s, a)
        } else {
            quad_poly_sell(s, a)
        };
        let ca = unwrap_u256_opt(u256::checked_mul(coeff, a));
        let (numer_hi, numer_lo) = u256_mul_widen(ca, poly);
        let denom = unwrap_u256_opt(u256::checked_mul(
            30000u256,
            unwrap_u256_opt(u256::checked_mul(scale, unwrap_u256_opt(u256::checked_mul(scale, scale))))
        ));
        u512_div_u256_floor(numer_hi, numer_lo, denom)
    }

    /// MYSO amounts on-chain are `u64` (smallest units). Abort `EOverflow` if `x` does not fit.
    fun mist_amount_u256_to_u64(x: u256): u64 {
        let o = u256::try_as_u64(x);
        assert!(option::is_some(&o), EOverflow);
        option::destroy_some(o)
    }

    // === Utility Functions ===

    /// Cumulative reserve `R(S)` in nano-MYSO as `u256`. `R(0) = 0`.
    /// Linear (`R = S`) at or below launch supply; linear plus quadratic integral on `S - S0` above.
    /// Differences of this value are the trade curve; the full `R` may exceed `u64`.
    fun reserve_myso_u256(
        quadratic_coefficient: u64,
        launch_supply: u64,
        supply: u64
    ): u256 {
        if (supply == 0) {
            return 0u256
        };
        if (supply <= launch_supply) {
            return supply as u256
        };
        let excess = (supply - launch_supply) as u256;
        let quad = quad_integral_leg_mist(
            quadratic_coefficient as u256,
            0u256,
            excess,
            SPT_SCALE as u256,
            true
        );
        unwrap_u256_opt(u256::checked_add(supply as u256, quad))
    }

    /// Cumulative reserve `R(S)` in nano-MYSO. `R(0) = 0`.
    /// Linear (`R = S`) at or below launch supply; linear plus quadratic integral on `S - S0` above.
    /// Aborts `EOverflow` if `R(S)` does not fit `u64`.
    public fun reserve_myso(
        quadratic_coefficient: u64,
        launch_supply: u64,
        supply: u64
    ): u64 {
        mist_amount_u256_to_u64(reserve_myso_u256(quadratic_coefficient, launch_supply, supply))
    }

    fun curve_cost(
        quadratic_coefficient: u64,
        launch_supply: u64,
        current_supply: u64,
        amount: u64
    ): u64 {
        if (amount == 0) {
            return 0
        };
        assert!(current_supply <= MAX_U64 - amount, EOverflow);
        let r_after = reserve_myso_u256(
            quadratic_coefficient,
            launch_supply,
            current_supply + amount
        );
        let r_before = reserve_myso_u256(quadratic_coefficient, launch_supply, current_supply);
        assert!(r_after >= r_before, EOverflow);
        mist_amount_u256_to_u64(r_after - r_before)
    }

    fun curve_refund(
        quadratic_coefficient: u64,
        launch_supply: u64,
        current_supply: u64,
        amount: u64
    ): u64 {
        if (amount == 0) {
            return 0
        };
        assert!(current_supply >= amount, EInsufficientLiquidity);
        let r_before = reserve_myso_u256(quadratic_coefficient, launch_supply, current_supply);
        let r_after = reserve_myso_u256(
            quadratic_coefficient,
            launch_supply,
            current_supply - amount
        );
        assert!(r_before >= r_after, EOverflow);
        mist_amount_u256_to_u64(r_before - r_after)
    }

    fun all_in_buy_cost(curve: u64, total_fee_bps: u64): u64 {
        let fee = calculate_fee_amount_safe(curve, total_fee_bps);
        assert!(curve <= MAX_U64 - fee, EOverflow);
        curve + fee
    }

    /// Marginal MYSO price for the next infinitesimal nano-SPT at `supply_nano`.
    /// Flat at 1 MYSO per SPT at or below `launch_supply`; then `1 + quad((s-S0)/scale)`.
    public fun calculate_token_price(
        quadratic_coefficient: u64,
        launch_supply: u64,
        supply_nano: u64
    ): u64 {
        if (supply_nano <= launch_supply) {
            return FIXED_BASE_PRICE
        };
        let excess = (supply_nano - launch_supply) as u256;
        let coeff = quadratic_coefficient as u256;
        let scale = SPT_SCALE as u256;
        let scale2 = unwrap_u256_opt(u256::checked_mul(scale, scale));
        let denom = unwrap_u256_opt(u256::checked_mul(scale2, BPS_DENOM as u256));
        assert!(denom > 0u256, EInvalidCurveParams);
        let s2 = unwrap_u256_opt(u256::checked_mul(excess, excess));
        let coeff_s2 = unwrap_u256_opt(u256::checked_mul(coeff, s2));
        let quad = coeff_s2 / denom;
        let total = unwrap_u256_opt(u256::checked_add(FIXED_BASE_PRICE as u256, quad));
        mist_amount_u256_to_u64(total)
    }

    /// Total MYSO curve cost to buy `amount_nano` nano-SPT (`R(S+q) - R(S)`).
    /// Returns `(total_mysos, avg_mysos_per_nano_unit)`.
    public fun calculate_buy_price(
        quadratic_coefficient: u64,
        launch_supply: u64,
        current_supply_nano: u64,
        amount_nano: u64
    ): (u64, u64) {
        if (amount_nano == 0) {
            return (0, 0)
        };
        let total_u64 = curve_cost(
            quadratic_coefficient,
            launch_supply,
            current_supply_nano,
            amount_nano
        );
        let avg_u64 = mist_amount_u256_to_u64((total_u64 as u256) / (amount_nano as u256));
        (total_u64, avg_u64)
    }

    /// MYSO refund for selling `amount_nano` nano-SPT (`R(S) - R(S-q)`).
    /// Returns `(total_refund_mysos, avg_mysos_per_nano_unit)`.
    public fun calculate_sell_price(
        quadratic_coefficient: u64,
        launch_supply: u64,
        current_supply_nano: u64,
        amount_nano: u64
    ): (u64, u64) {
        if (amount_nano == 0) {
            return (0, 0)
        };
        let total_u64 = curve_refund(
            quadratic_coefficient,
            launch_supply,
            current_supply_nano,
            amount_nano
        );
        let avg_u64 = mist_amount_u256_to_u64((total_u64 as u256) / (amount_nano as u256));
        (total_u64, avg_u64)
    }

    /// Gross MYSO proceeds, sell fee, and net MYSO after selling `sell_amount` nano-SPT.
    public fun calculate_swap_proceeds(
        quadratic_coefficient: u64,
        launch_supply: u64,
        current_supply_nano: u64,
        sell_amount: u64,
        total_fee_bps: u64
    ): (u64, u64, u64) {
        let (sell_gross, _) = calculate_sell_price(
            quadratic_coefficient,
            launch_supply,
            current_supply_nano,
            sell_amount
        );
        let sell_fee = calculate_fee_amount_safe(sell_gross, total_fee_bps);
        assert!(sell_gross >= sell_fee, EOverflow);
        (sell_gross, sell_fee, sell_gross - sell_fee)
    }

    /// Largest nano-SPT buy whose curve + fee fits `myso_budget` (binary search).
    /// Returns `(dest_amount, buy_curve)`.
    public fun calculate_max_buy_amount(
        quadratic_coefficient: u64,
        launch_supply: u64,
        current_supply_nano: u64,
        myso_budget: u64,
        total_fee_bps: u64
    ): (u64, u64) {
        if (myso_budget == 0) {
            return (0, 0)
        };

        let (cost1, _) = calculate_buy_price(
            quadratic_coefficient,
            launch_supply,
            current_supply_nano,
            1
        );
        if (cost1 == 0 || all_in_buy_cost(cost1, total_fee_bps) > myso_budget) {
            return (0, 0)
        };

        let mut lo: u64 = 1;
        let mut lo_cost: u64 = cost1;
        let mut hi: u64 = 2;
        let mut guard = 0u64;
        while (guard < 63) {
            let (cost, _) = calculate_buy_price(
                quadratic_coefficient,
                launch_supply,
                current_supply_nano,
                hi
            );
            if (cost == 0 || all_in_buy_cost(cost, total_fee_bps) > myso_budget) {
                break
            };
            lo = hi;
            lo_cost = cost;
            if (hi > MAX_U64 / 2) {
                return (lo, lo_cost)
            };
            hi = hi * 2;
            guard = guard + 1;
        };

        while (lo + 1 < hi) {
            let mid = lo + (hi - lo) / 2;
            let (cost, _) = calculate_buy_price(
                quadratic_coefficient,
                launch_supply,
                current_supply_nano,
                mid
            );
            if (cost > 0 && all_in_buy_cost(cost, total_fee_bps) <= myso_budget) {
                lo = mid;
                lo_cost = cost;
            } else {
                hi = mid;
            };
        };
        (lo, lo_cost)
    }

    /// Quote an exact-in swap: sell `sell_amount` from source curve into dest curve.
    /// Dest fill is fee-inclusive. Returns `(dest_amount, sell_gross, buy_curve, net_bridge, leftover_myso)`.
    public fun calculate_swap_quote(
        source_quadratic_coefficient: u64,
        source_launch_supply: u64,
        source_supply_nano: u64,
        dest_quadratic_coefficient: u64,
        dest_launch_supply: u64,
        dest_supply_nano: u64,
        sell_amount: u64,
        total_fee_bps: u64
    ): (u64, u64, u64, u64, u64) {
        let (sell_gross, _sell_fee, net_bridge) = calculate_swap_proceeds(
            source_quadratic_coefficient,
            source_launch_supply,
            source_supply_nano,
            sell_amount,
            total_fee_bps
        );
        let (dest_amount, buy_gross) = calculate_max_buy_amount(
            dest_quadratic_coefficient,
            dest_launch_supply,
            dest_supply_nano,
            net_bridge,
            total_fee_bps
        );
        let buy_all_in = if (buy_gross == 0) { 0 } else { all_in_buy_cost(buy_gross, total_fee_bps) };
        assert!(net_bridge >= buy_all_in, EOverflow);
        (dest_amount, sell_gross, buy_gross, net_bridge, net_bridge - buy_all_in)
    }

    /// `10^9` nano-SPT per 1.0 display token (for clients / indexers).
    public fun spt_amount_scale(): u64 {
        SPT_SCALE
    }

    /// Display decimals for SPT quantities (matches native MYSO).
    public fun spt_amount_decimals(): u8 {
        SPT_DECIMALS
    }

    /// Whole display tokens → nano-SPT (`whole * SPT_SCALE`). Aborts with `EOverflow` if the product does not fit `u64`.
    public fun nano_spt_from_whole_tokens(whole: u64): u64 {
        let p = (whole as u128) * (SPT_SCALE as u128);
        assert!(p <= MAX_ONCHAIN_U64_U128, EOverflow);
        p as u64
    }

    /// `whole` display tokens plus `fraction_nano` nano-SPT remainder (`fraction_nano < SPT_SCALE`).
    public fun nano_spt_from_whole_and_fraction(whole: u64, fraction_nano: u64): u64 {
        assert!(fraction_nano < SPT_SCALE, EInvalidCurveParams);
        let w = nano_spt_from_whole_tokens(whole);
        assert!(w <= MAX_U64 - fraction_nano, EOverflow);
        w + fraction_nano
    }

    /// Get token info from registry by associated_id (post/profile ID), not pool ID
    /// Returns a reference since TokenInfo no longer has copy ability
    public fun get_token_info(registry: &TokenRegistry, id: address): &TokenInfo {
        assert!(table::contains(&registry.tokens, id), ETokenNotFound);
        table::borrow(&registry.tokens, id)
    }

    /// Circulating supply (nano-SPT) from a `TokenInfo` reference.
    public fun token_info_circulating_supply(info: &TokenInfo): u64 {
        info.circulating_supply
    }

    /// Launch supply `S0` (nano-SPT) from a `TokenInfo` reference.
    public fun token_info_launch_supply(info: &TokenInfo): u64 {
        info.launch_supply
    }

    /// Check if a token exists in the registry
    public fun token_exists(registry: &TokenRegistry, id: address): bool {
        table::contains(&registry.tokens, id)
    }

    /// Get token owner's address
    public fun get_token_owner(registry: &TokenRegistry, id: address): address {
        let info = get_token_info(registry, id);
        info.owner
    }

    /// Get current token price for a specific pool
    public fun get_pool_price(pool: &TokenPool): u64 {
        calculate_token_price(
            pool.info.quadratic_coefficient,
            pool.info.launch_supply,
            pool.info.circulating_supply
        )
    }

    /// Get user's token balance
    public fun get_user_balance(pool: &TokenPool, user: address): u64 {
        if (table::contains(&pool.holders, user)) {
            *table::borrow(&pool.holders, user)
        } else {
            0
        }
    }

    /// Get cached revenue manifest from token pool
    public fun get_revenue_manifest(pool: &TokenPool): &Option<RevenueManifest> {
        &pool.revenue_manifest
    }

    /// Legacy alias — true when a cached revenue manifest is present.
    public fun has_poc_redirection(pool: &TokenPool): bool {
        option::is_some(&pool.revenue_manifest)
    }

    /// Legacy compat — first non-owner manifest beneficiary.
    public fun get_poc_redirect_to(pool: &TokenPool): Option<address> {
        if (option::is_none(&pool.revenue_manifest)) {
            return option::none()
        };
        media_asset::manifest_redirect_beneficiary(
            option::borrow(&pool.revenue_manifest),
            pool.info.owner,
        )
    }

    /// Legacy compat — redirect share as whole-number percent (e.g. 75 = 75%).
    public fun get_poc_redirect_percentage(pool: &TokenPool): Option<u64> {
        if (option::is_none(&pool.revenue_manifest)) {
            return option::none()
        };
        media_asset::manifest_redirect_percentage(
            option::borrow(&pool.revenue_manifest),
            pool.info.owner,
        )
    }

    /// Get the associated ID (post/profile ID) from a token pool
    public fun get_pool_associated_id(pool: &TokenPool): address {
        pool.info.associated_id
    }

    public(package) fun set_revenue_manifest(pool: &mut TokenPool, manifest: Option<RevenueManifest>) {
        pool.revenue_manifest = manifest;
    }

    /// Build or clear cached manifest from legacy redirect parameters.
    public(package) fun set_poc_redirection(
        pool: &mut TokenPool,
        redirect_to: Option<address>,
        redirect_percentage: Option<u64>,
        poc_redirection_kind: u8,
    ) {
        if (poc_redirection_kind == 0) {
            pool.revenue_manifest = option::none();
            return
        };
        assert!(
            option::is_some(&redirect_to) && option::is_some(&redirect_percentage),
            EInvalidFeeConfig,
        );
        let redirect_to_addr = *option::borrow(&redirect_to);
        let redirect_pct = *option::borrow(&redirect_percentage);
        assert!(redirect_pct > 0 && redirect_pct <= 100, EInvalidFeeConfig);
        let redirect_bps = redirect_pct * 100;
        let owner_bps = media_asset::manifest_bps_total() - redirect_bps;
        let owner = pool.info.owner;
        let redirect_payout_mode = if (poc_redirection_kind == 2) {
            media_asset::payout_escrow()
        } else {
            media_asset::payout_wallet()
        };
        let mut entries = vector[];
        if (redirect_bps > 0) {
            vector::push_back(
                &mut entries,
                media_asset::new_manifest_entry(
                    redirect_to_addr,
                    redirect_bps,
                    redirect_payout_mode,
                ),
            );
        };
        if (owner_bps > 0) {
            vector::push_back(
                &mut entries,
                media_asset::new_manifest_entry(
                    owner,
                    owner_bps,
                    media_asset::payout_wallet(),
                ),
            );
        };
        let manifest = media_asset::new_revenue_manifest(entries);
        media_asset::validate_revenue_manifest(&manifest);
        pool.revenue_manifest = option::some(manifest);
    }
    
    /// Entry function to set PoC redirection (requires pool owner)
    public entry fun set_poc_redirection_entry(
        registry: &TokenRegistry,
        pool: &mut TokenPool,
        redirect_to: Option<address>,
        redirect_percentage: Option<u64>,
        poc_redirection_kind: u8,
        ctx: &mut TxContext
    ) {
        let caller = tx_context::sender(ctx);
        let token_info = get_token_info(registry, pool.info.associated_id);
        
        // Require caller to be pool owner
        assert!(caller == token_info.owner, ENotAuthorized);
        
        set_poc_redirection(pool, redirect_to, redirect_percentage, poc_redirection_kind);
    }
    
    /// Admin entry function to set PoC redirection (requires admin cap)
    public entry fun set_poc_redirection_admin(
        _registry: &TokenRegistry,
        pool: &mut TokenPool,
        _admin_cap: &SocialProofTokensAdminCap,
        redirect_to: Option<address>,
        redirect_percentage: Option<u64>,
        poc_redirection_kind: u8,
        _ctx: &mut TxContext
    ) {
        // Admin can set redirection for any pool
        set_poc_redirection(pool, redirect_to, redirect_percentage, poc_redirection_kind);
    }

    /// Clear cached revenue manifest from a token pool.
    public(package) fun clear_poc_redirection(pool: &mut TokenPool) {
        pool.revenue_manifest = option::none();
    }


    // Test-only functions
    #[test_only]
    public fun register_token_info_for_testing(
        registry: &mut TokenRegistry,
        token_key: address,
        info: TokenInfo,
    ) {
        assert!(!table::contains(&registry.tokens, token_key), ETokenAlreadyExists);
        table::add(&mut registry.tokens, token_key, info);
    }

    #[test_only]
    public fun poc_redirection_kind_for_testing(pool: &TokenPool): u8 {
        if (option::is_none(&pool.revenue_manifest)) {
            0
        } else if (
            media_asset::manifest_uses_escrow_redirect(option::borrow(&pool.revenue_manifest))
        ) {
            2
        } else {
            1
        }
    }

    #[test_only]
    /// Initialize the social proof tokens system for testing
    /// In testing, we create admin caps directly for convenience
    public fun init_for_testing(ctx: &mut TxContext) {
        let sender = tx_context::sender(ctx);
        
        // Create and transfer admin capability to the transaction sender
        transfer::public_transfer(
            SocialProofTokensAdminCap {
                id: object::new(ctx),
            },
            sender
        );
        
        // Create and share social proof tokens config (same as production init)
        transfer::share_object(
            SocialProofTokensConfig {
                id: object::new(ctx),
                version: upgrade::current_version(),
                trading_creator_fee_bps: DEFAULT_TRADING_CREATOR_FEE_BPS,
                trading_platform_fee_bps: DEFAULT_TRADING_PLATFORM_FEE_BPS,
                trading_treasury_fee_bps: DEFAULT_TRADING_TREASURY_FEE_BPS,
                reservation_creator_fee_bps: DEFAULT_RESERVATION_CREATOR_FEE_BPS,
                reservation_platform_fee_bps: DEFAULT_RESERVATION_PLATFORM_FEE_BPS,
                reservation_treasury_fee_bps: DEFAULT_RESERVATION_TREASURY_FEE_BPS,
                quadratic_coefficient: DEFAULT_QUADRATIC_COEFFICIENT,
                max_hold_percent_bps: MAX_HOLD_PERCENT_BPS,
                post_threshold: DEFAULT_POST_THRESHOLD,
                profile_threshold: DEFAULT_PROFILE_THRESHOLD,
                max_individual_reservation_bps: DEFAULT_MAX_INDIVIDUAL_RESERVATION_BPS,
                max_reservers_per_pool: DEFAULT_MAX_RESERVERS_PER_POOL,
                trading_enabled: true,
                non_platform_platform_to_creator_bps: DEFAULT_NON_PLATFORM_PLATFORM_TO_CREATOR_BPS,
                non_platform_platform_to_treasury_bps: DEFAULT_NON_PLATFORM_PLATFORM_TO_TREASURY_BPS,
            }
        );
        
        // Create and share token registry
        transfer::share_object(
            TokenRegistry {
                id: object::new(ctx),
                tokens: table::new(ctx),
                reservation_pools: table::new(ctx),
                version: upgrade::current_version(),
            }
        );
    }
    /// Create a new SocialProofTokensAdminCap for testing
    #[test_only]
    public fun create_admin_cap_for_testing(ctx: &mut TxContext): SocialProofTokensAdminCap {
        SocialProofTokensAdminCap {
            id: object::new(ctx)
        }
    }

    /// Create a mock TokenInfo for testing
    #[test_only]
    public fun create_mock_token_info(
        id: address,
        token_type: u8,
        owner: address,
        associated_id: address,
        circulating_supply: u64,
        _base_price: u64,
        quadratic_coefficient: u64,
        created_at: u64
    ): TokenInfo {
        TokenInfo {
            id,
            token_type,
            owner,
            associated_id,
            circulating_supply,
            base_price: FIXED_BASE_PRICE,
            quadratic_coefficient,
            launch_supply: circulating_supply,
            created_at,
        }
    }

    /// Create a mock TokenPool for testing
    #[test_only]
    public fun create_mock_token_pool(
        token_info: TokenInfo,
        ctx: &mut TxContext
    ): TokenPool {
        TokenPool {
            id: object::new(ctx),
            info: token_info,
            myso_balance: balance::zero(),
            holders: table::new(ctx),
            revenue_manifest: option::none(),
            version: upgrade::current_version(),
        }
    }

    /// Fund a mock pool's MYSO liquidity for sell/swap integration tests.
    #[test_only]
    public fun set_pool_manifest_for_testing(pool: &mut TokenPool, manifest: RevenueManifest) {
        media_asset::validate_revenue_manifest(&manifest);
        pool.revenue_manifest = option::some(manifest);
    }

    #[test_only]
    public fun pool_balance_for_testing(pool: &TokenPool): u64 {
        balance::value(&pool.myso_balance)
    }

    #[test_only]
    public fun fund_token_pool_for_testing(pool: &mut TokenPool, payment: Coin<MYSO>) {
        balance::join(&mut pool.myso_balance, coin::into_balance(payment));
    }

    /// Seed a holder balance (nano-SPT) without going through buy entrypoints.
    #[test_only]
    public fun seed_pool_holder_for_testing(pool: &mut TokenPool, holder: address, amount: u64) {
        if (table::contains(&pool.holders, holder)) {
            let bal = table::borrow_mut(&mut pool.holders, holder);
            *bal = *bal + amount;
        } else {
            table::add(&mut pool.holders, holder, amount);
        };
        assert!(pool.info.circulating_supply <= MAX_U64 - amount, EOverflow);
        pool.info.circulating_supply = pool.info.circulating_supply + amount;
    }

    /// Pool object id for tests.
    #[test_only]
    public fun pool_id_for_testing(pool: &TokenPool): address {
        object::uid_to_address(&pool.id)
    }

    /// Exposes the same-pool swap guard for unit tests (Move cannot mutably borrow one pool twice).
    #[test_only]
    public fun assert_distinct_swap_pools_for_testing(source_pool_id: address, dest_pool_id: address) {
        assert!(source_pool_id != dest_pool_id, ESamePool);
    }

    /// Share a TokenPool for test cleanup (TokenPool is not transferable)
    #[test_only]
    public fun share_token_pool_for_testing(pool: TokenPool) {
        transfer::share_object(pool);
    }

    // === Versioning Functions ===

    /// Get the version of the token registry
    public fun registry_version(registry: &TokenRegistry): u64 {
        registry.version
    }

    /// Get a mutable reference to the registry version (for upgrade module)
    public(package) fun borrow_registry_version_mut(registry: &mut TokenRegistry): &mut u64 {
        &mut registry.version
    }

    /// Get the version of a token pool
    public fun pool_version(pool: &TokenPool): u64 {
        pool.version
    }

    /// Get a mutable reference to the pool version (for upgrade module)
    public(package) fun borrow_pool_version_mut(pool: &mut TokenPool): &mut u64 {
        &mut pool.version
    }

    /// Get the version of a reservation pool
    public fun reservation_pool_version(pool: &ReservationPoolObject): u64 {
        pool.version
    }

    #[test_only]
    public fun reservation_pool_total_reserved_for_testing(pool: &ReservationPoolObject): u64 {
        pool.info.total_reserved
    }

    #[test_only]
    public fun reservation_pool_myso_balance_value_for_testing(pool: &ReservationPoolObject): u64 {
        balance::value(&pool.myso_balance)
    }

    /// Get a mutable reference to the reservation pool version (for upgrade module)
    public(package) fun borrow_reservation_pool_version_mut(pool: &mut ReservationPoolObject): &mut u64 {
        &mut pool.version
    }

    /// Get the version of the social proof tokens config
    public fun config_version(config: &SocialProofTokensConfig): u64 {
        config.version
    }

    /// Get a mutable reference to the config version (for upgrade module)
    public(package) fun borrow_config_version_mut(config: &mut SocialProofTokensConfig): &mut u64 {
        &mut config.version
    }

    /// Migration function for TokenRegistry
    public entry fun migrate_token_registry(
        registry: &mut TokenRegistry,
        _: &UpgradeAdminCap,
        ctx: &mut TxContext
    ) {
        let current_version = upgrade::current_version();
        
        // Verify this is an upgrade (new version > current version)
        assert!(registry.version < current_version, EInvalidFeeConfig);
        
        // Remember old version and update to new version
        let old_version = registry.version;
        registry.version = current_version;
        
        // Emit event for object migration
        let registry_id = object::id(registry);
        upgrade::emit_migration_event(
            registry_id,
            string::utf8(b"TokenRegistry"),
            old_version,
            tx_context::sender(ctx)
        );
        
        // Any migration logic can be added here for future upgrades
    }

    /// Migration function for TokenPool
    public entry fun migrate_token_pool(
        pool: &mut TokenPool,
        _: &UpgradeAdminCap,
        ctx: &mut TxContext
    ) {
        let current_version = upgrade::current_version();
        
        // Verify this is an upgrade (new version > current version)
        assert!(pool.version < current_version, EInvalidFeeConfig);
        
        // Remember old version and update to new version
        let old_version = pool.version;
        pool.version = current_version;
        
        // Emit event for object migration
        let pool_id = object::id(pool);
        upgrade::emit_migration_event(
            pool_id,
            string::utf8(b"TokenPool"),
            old_version,
            tx_context::sender(ctx)
        );
        
        // Any migration logic can be added here for future upgrades
    }

    /// Migration function for ReservationPoolObject
    public entry fun migrate_reservation_pool(
        pool: &mut ReservationPoolObject,
        _: &UpgradeAdminCap,
        ctx: &mut TxContext
    ) {
        let current_version = upgrade::current_version();
        
        // Verify this is an upgrade (new version > current version)
        assert!(pool.version < current_version, EInvalidFeeConfig);
        
        // Remember old version and update to new version
        let old_version = pool.version;
        pool.version = current_version;
        
        // Emit event for object migration
        let pool_id = object::id(pool);
        upgrade::emit_migration_event(
            pool_id,
            string::utf8(b"ReservationPoolObject"),
            old_version,
            tx_context::sender(ctx)
        );
        
        // Any migration logic can be added here for future upgrades
    }

    /// Migration function for SocialProofTokensConfig
    public entry fun migrate_social_proof_tokens_config(
        config: &mut SocialProofTokensConfig,
        _: &UpgradeAdminCap,
        ctx: &mut TxContext
    ) {
        let current_version = upgrade::current_version();
        
        // Verify this is an upgrade (new version > current version)
        assert!(config.version < current_version, EWrongVersion);
        
        // Remember old version and update to new version
        let old_version = config.version;
        config.version = current_version;
        
        // Emit event for object migration
        let config_id = object::id(config);
        upgrade::emit_migration_event(
            config_id,
            string::utf8(b"SocialProofTokensConfig"),
            old_version,
            tx_context::sender(ctx)
        );
        
        // Any migration logic can be added here for future upgrades
    }
    
    /// Create a SocialProofTokensAdminCap for bootstrap (package visibility only)
    /// This function is only callable by other modules in the same package
    public(package) fun create_social_proof_tokens_admin_cap(ctx: &mut TxContext): SocialProofTokensAdminCap {
        SocialProofTokensAdminCap {
            id: object::new(ctx)
        }
    }
} 
