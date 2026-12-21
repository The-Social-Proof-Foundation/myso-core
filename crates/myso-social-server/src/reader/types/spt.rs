// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

use diesel::sql_types::{BigInt, Bool, Double, Integer, Nullable, SmallInt, Text, Timestamptz};
use diesel::QueryableByName;
use serde::Serialize;

use crate::json_serde::{json_string_i64, json_string_opt_i64};

#[derive(Debug, Serialize, QueryableByName)]
pub struct SptPoolRow {
    #[diesel(sql_type = Text)]
    pub pool_id: String,
    #[diesel(sql_type = SmallInt)]
    pub token_type: i16,
    #[diesel(sql_type = Text)]
    pub owner: String,
    #[diesel(sql_type = Text)]
    pub associated_id: String,
    /// Nano-SPT on-chain units (`10^9` per display token).
    #[serde(serialize_with = "json_string_i64::serialize")]
    #[diesel(sql_type = BigInt)]
    pub circulating_supply: i64,
    #[serde(serialize_with = "json_string_i64::serialize")]
    #[diesel(sql_type = BigInt)]
    pub launch_supply: i64,
    #[diesel(sql_type = BigInt)]
    pub base_price: i64,
    #[diesel(sql_type = BigInt)]
    pub quadratic_coefficient: i64,
    #[diesel(sql_type = BigInt)]
    pub created_at: i64,
    #[diesel(sql_type = Timestamptz)]
    pub time: chrono::DateTime<chrono::Utc>,
    #[diesel(sql_type = Text)]
    pub transaction_id: String,
}

#[derive(Debug, Serialize, QueryableByName)]
pub struct SptTransactionRow {
    #[diesel(sql_type = Text)]
    pub pool_id: String,
    #[diesel(sql_type = Text)]
    pub transaction_type: String,
    #[diesel(sql_type = Text)]
    pub sender: String,
    #[serde(serialize_with = "json_string_i64::serialize")]
    #[diesel(sql_type = BigInt)]
    pub amount: i64,
    #[diesel(sql_type = BigInt)]
    pub myso_amount: i64,
    #[diesel(sql_type = BigInt)]
    pub fee_amount: i64,
    #[diesel(sql_type = BigInt)]
    pub creator_fee: i64,
    #[diesel(sql_type = BigInt)]
    pub platform_fee: i64,
    #[diesel(sql_type = BigInt)]
    pub treasury_fee: i64,
    #[diesel(sql_type = BigInt)]
    pub price: i64,
    #[diesel(sql_type = BigInt)]
    pub created_at: i64,
    #[diesel(sql_type = Timestamptz)]
    pub time: chrono::DateTime<chrono::Utc>,
    #[diesel(sql_type = Text)]
    pub transaction_id: String,
    /// Opposite pool when this row is one leg of an SPT→SPT swap.
    #[diesel(sql_type = Nullable<Text>)]
    pub counterparty_pool_id: Option<String>,
    /// `true` when this BUY/SELL row is one leg of an SPT→SPT swap.
    #[diesel(sql_type = Bool)]
    pub is_swap_leg: bool,
}

/// One atomic SPT→SPT swap summary (`spt_swaps`).
#[derive(Debug, Serialize, QueryableByName)]
pub struct SptSwapRow {
    #[diesel(sql_type = Text)]
    pub transaction_id: String,
    #[diesel(sql_type = Text)]
    pub trader: String,
    #[diesel(sql_type = Text)]
    pub source_pool_id: String,
    #[diesel(sql_type = Text)]
    pub dest_pool_id: String,
    /// Nano-SPT sold from the source pool.
    #[serde(serialize_with = "json_string_i64::serialize")]
    #[diesel(sql_type = BigInt)]
    pub sell_amount: i64,
    /// Nano-SPT bought into the dest pool.
    #[serde(serialize_with = "json_string_i64::serialize")]
    #[diesel(sql_type = BigInt)]
    pub dest_amount: i64,
    #[serde(serialize_with = "json_string_i64::serialize")]
    #[diesel(sql_type = BigInt)]
    pub sell_myso_gross: i64,
    #[serde(serialize_with = "json_string_i64::serialize")]
    #[diesel(sql_type = BigInt)]
    pub buy_myso_gross: i64,
    #[serde(serialize_with = "json_string_i64::serialize")]
    #[diesel(sql_type = BigInt)]
    pub sell_fee_amount: i64,
    #[serde(serialize_with = "json_string_i64::serialize")]
    #[diesel(sql_type = BigInt)]
    pub buy_fee_amount: i64,
    #[serde(serialize_with = "json_string_i64::serialize")]
    #[diesel(sql_type = BigInt)]
    pub sell_creator_fee: i64,
    #[serde(serialize_with = "json_string_i64::serialize")]
    #[diesel(sql_type = BigInt)]
    pub sell_platform_fee: i64,
    #[serde(serialize_with = "json_string_i64::serialize")]
    #[diesel(sql_type = BigInt)]
    pub sell_treasury_fee: i64,
    #[serde(serialize_with = "json_string_i64::serialize")]
    #[diesel(sql_type = BigInt)]
    pub buy_creator_fee: i64,
    #[serde(serialize_with = "json_string_i64::serialize")]
    #[diesel(sql_type = BigInt)]
    pub buy_platform_fee: i64,
    #[serde(serialize_with = "json_string_i64::serialize")]
    #[diesel(sql_type = BigInt)]
    pub buy_treasury_fee: i64,
    #[serde(serialize_with = "json_string_i64::serialize")]
    #[diesel(sql_type = BigInt)]
    pub leftover_myso: i64,
    #[diesel(sql_type = BigInt)]
    pub source_new_price: i64,
    #[diesel(sql_type = BigInt)]
    pub dest_new_price: i64,
    #[diesel(sql_type = BigInt)]
    pub created_at: i64,
    #[diesel(sql_type = Timestamptz)]
    pub time: chrono::DateTime<chrono::Utc>,
}

/// One P2P SPT transfer (`spt_transfers`).
#[derive(Debug, Serialize, QueryableByName)]
pub struct SptTransferRow {
    #[diesel(sql_type = Text)]
    pub transaction_id: String,
    #[diesel(sql_type = Text)]
    pub pool_id: String,
    #[diesel(sql_type = Text)]
    pub from_address: String,
    #[diesel(sql_type = Text)]
    pub to_address: String,
    /// Nano-SPT transferred.
    #[serde(serialize_with = "json_string_i64::serialize")]
    #[diesel(sql_type = BigInt)]
    pub amount: i64,
    #[diesel(sql_type = BigInt)]
    pub created_at: i64,
    #[diesel(sql_type = Timestamptz)]
    pub time: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Serialize, QueryableByName)]
pub struct SptHoldingRow {
    #[diesel(sql_type = Text)]
    pub holder_address: String,
    #[serde(serialize_with = "json_string_i64::serialize")]
    #[diesel(sql_type = BigInt)]
    pub balance: i64,
}

#[derive(Debug, Serialize, QueryableByName)]
pub struct SptPriceHistoryRow {
    #[diesel(sql_type = Text)]
    pub pool_id: String,
    #[diesel(sql_type = BigInt)]
    pub price: i64,
    #[serde(serialize_with = "json_string_i64::serialize")]
    #[diesel(sql_type = BigInt)]
    pub circulating_supply: i64,
    #[diesel(sql_type = Timestamptz)]
    pub time: chrono::DateTime<chrono::Utc>,
    #[diesel(sql_type = Text)]
    pub transaction_id: String,
}

#[derive(Debug, Serialize, QueryableByName)]
pub struct SptExchangeConfigRow {
    #[diesel(sql_type = Text)]
    pub updated_by: String,
    #[diesel(sql_type = BigInt)]
    pub post_threshold: i64,
    #[diesel(sql_type = BigInt)]
    pub profile_threshold: i64,
    #[diesel(sql_type = BigInt)]
    pub max_individual_reservation_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub total_fee_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub creator_fee_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub platform_fee_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub treasury_fee_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub trading_creator_fee_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub trading_platform_fee_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub trading_treasury_fee_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub reservation_creator_fee_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub reservation_platform_fee_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub reservation_treasury_fee_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub max_reservers_per_pool: i64,
    #[diesel(sql_type = BigInt)]
    pub base_price: i64,
    #[diesel(sql_type = BigInt)]
    pub quadratic_coefficient: i64,
    #[diesel(sql_type = BigInt)]
    pub max_hold_percent_bps: i64,
    #[diesel(sql_type = Bool)]
    pub trading_enabled: bool,
    #[diesel(sql_type = BigInt)]
    pub non_platform_platform_to_creator_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub non_platform_platform_to_treasury_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub updated_at: i64,
    #[diesel(sql_type = Timestamptz)]
    pub time: chrono::DateTime<chrono::Utc>,
    #[diesel(sql_type = Text)]
    pub transaction_id: String,
}

#[derive(Debug, Serialize, QueryableByName)]
pub struct SptReservationPoolRow {
    #[diesel(sql_type = Text)]
    pub pool_id: String,
    #[diesel(sql_type = Text)]
    pub associated_id: String,
    #[diesel(sql_type = SmallInt)]
    pub token_type: i16,
    #[diesel(sql_type = Text)]
    pub owner: String,
    #[diesel(sql_type = BigInt)]
    pub total_reserved: i64,
    #[diesel(sql_type = BigInt)]
    pub required_threshold: i64,
    #[diesel(sql_type = Text)]
    pub status: String,
    #[diesel(sql_type = BigInt)]
    pub created_at: i64,
    #[diesel(sql_type = Timestamptz)]
    pub time: chrono::DateTime<chrono::Utc>,
    #[diesel(sql_type = Text)]
    pub transaction_id: String,
}

#[derive(Debug, Serialize, QueryableByName)]
pub struct SptReservationPoolWithDisplayRow {
    #[diesel(sql_type = Integer)]
    pub id: i32,
    #[diesel(sql_type = Text)]
    pub pool_id: String,
    #[diesel(sql_type = Text)]
    pub associated_id: String,
    #[diesel(sql_type = SmallInt)]
    pub token_type: i16,
    #[diesel(sql_type = Text)]
    pub owner: String,
    #[diesel(sql_type = BigInt)]
    pub total_reserved: i64,
    #[diesel(sql_type = BigInt)]
    pub required_threshold: i64,
    #[diesel(sql_type = Text)]
    pub status: String,
    #[diesel(sql_type = BigInt)]
    pub created_at_epoch: i64,
    #[diesel(sql_type = Timestamptz)]
    pub created_at: chrono::DateTime<chrono::Utc>,
    #[diesel(sql_type = Text)]
    pub transaction_id: String,
    #[diesel(sql_type = Nullable<Text>)]
    pub icon: Option<String>,
    #[diesel(sql_type = Nullable<Text>)]
    pub primary_label: Option<String>,
    #[diesel(sql_type = Nullable<Text>)]
    pub secondary_label: Option<String>,
    /// The post behind this pool was deleted. The pool still accepts withdrawals and reservations.
    #[diesel(sql_type = Bool)]
    pub post_deleted: bool,
    #[diesel(sql_type = BigInt)]
    pub volume_24h: i64,
    #[diesel(sql_type = BigInt)]
    pub volume_change_24h: i64,
    #[diesel(sql_type = Nullable<Double>)]
    pub volume_change_percent_24h: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SptUserHoldingItem {
    pub pool_id: String,
    /// nano-SPT balance (`10^9` per display token); string JSON for JS integer safety.
    #[serde(serialize_with = "json_string_i64::serialize")]
    pub amount: i64,
    pub acquired_at: i64,
    pub source: String,
    /// `1` = profile SPT, `2` = post SPT (same as on-chain / indexer).
    pub token_type: i16,
    /// Profile or post object id for this pool (subject of the token).
    pub associated_id: String,
    /// Pool owner wallet (profile subject), when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile_address: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile_photo: Option<String>,
    /// Pool-level nano-MYSO reserved (reservation rows only).
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "json_string_opt_i64::serialize"
    )]
    pub total_reserved: Option<i64>,
    /// Pool-level nano-MYSO threshold to mint (reservation rows only).
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "json_string_opt_i64::serialize"
    )]
    pub required_threshold: Option<i64>,
    /// Filled progress 0…100: `total_reserved / required_threshold * 100`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reservation_percentage: Option<f64>,
    /// Remaining until mintable: `max(0, 100 - reservation_percentage)`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remaining_percentage: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub threshold_met: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pool_status: Option<String>,
}

#[derive(Debug, Serialize, QueryableByName)]
pub struct SptReservationVolumeBucketRow {
    /// `date_trunc` bucket start, Unix epoch seconds (UTC).
    #[diesel(sql_type = BigInt)]
    pub bucket_start: i64,
    /// Exclusive bucket end, Unix epoch seconds (UTC).
    #[diesel(sql_type = BigInt)]
    pub bucket_end: i64,
    /// Earliest reservation row time in bucket, Unix epoch seconds (UTC).
    #[diesel(sql_type = BigInt)]
    pub earliest_at: i64,
    /// Latest reservation row time in bucket, Unix epoch seconds (UTC).
    #[diesel(sql_type = BigInt)]
    pub latest_at: i64,
    #[diesel(sql_type = BigInt)]
    pub deposit_volume: i64,
    #[diesel(sql_type = BigInt)]
    pub withdrawal_volume: i64,
    #[diesel(sql_type = BigInt)]
    pub deposit_count: i64,
    #[diesel(sql_type = BigInt)]
    pub withdrawal_count: i64,
}

#[derive(Debug, Serialize, QueryableByName)]
pub struct SptReservationRow {
    #[diesel(sql_type = Text)]
    pub pool_id: String,
    #[diesel(sql_type = Text)]
    pub reserver_address: String,
    /// Nano-MYSO: 10^9 units per display MYSO. Serialised as a JSON string for JS precision safety.
    #[serde(serialize_with = "json_string_i64::serialize")]
    #[diesel(sql_type = BigInt)]
    pub amount: i64,
    #[diesel(sql_type = BigInt)]
    pub reserved_at: i64,
    #[diesel(sql_type = BigInt)]
    pub created_at: i64,
    #[serde(serialize_with = "json_string_opt_i64::serialize")]
    #[diesel(sql_type = Nullable<BigInt>)]
    pub fee_amount: Option<i64>,
    #[serde(serialize_with = "json_string_opt_i64::serialize")]
    #[diesel(sql_type = Nullable<BigInt>)]
    pub creator_fee: Option<i64>,
    #[serde(serialize_with = "json_string_opt_i64::serialize")]
    #[diesel(sql_type = Nullable<BigInt>)]
    pub platform_fee: Option<i64>,
    #[serde(serialize_with = "json_string_opt_i64::serialize")]
    #[diesel(sql_type = Nullable<BigInt>)]
    pub treasury_fee: Option<i64>,
    #[diesel(sql_type = Timestamptz)]
    pub time: chrono::DateTime<chrono::Utc>,
    #[diesel(sql_type = Text)]
    pub transaction_id: String,
}

#[derive(Debug, Serialize, QueryableByName)]
pub struct SptRevenueRow {
    #[diesel(sql_type = Text)]
    pub pool_id: String,
    #[diesel(sql_type = Text)]
    pub transaction_type: String,
    #[diesel(sql_type = Text)]
    pub trader: String,
    #[diesel(sql_type = Text)]
    pub creator_address: String,
    #[diesel(sql_type = Text)]
    pub platform_address: String,
    #[diesel(sql_type = Text)]
    pub treasury_address: String,
    #[diesel(sql_type = BigInt)]
    pub creator_fee: i64,
    #[diesel(sql_type = BigInt)]
    pub platform_fee: i64,
    #[diesel(sql_type = BigInt)]
    pub treasury_fee: i64,
    #[diesel(sql_type = BigInt)]
    pub total_fee: i64,
    #[diesel(sql_type = BigInt)]
    pub token_amount: i64,
    #[diesel(sql_type = BigInt)]
    pub myso_amount: i64,
    #[diesel(sql_type = BigInt)]
    pub token_price: i64,
    #[diesel(sql_type = BigInt)]
    pub revenue_time: i64,
    #[diesel(sql_type = Timestamptz)]
    pub time: chrono::DateTime<chrono::Utc>,
    #[diesel(sql_type = Text)]
    pub transaction_id: String,
}

/// One wallet SPT position snapshot for portfolio history (`/spt/users/:address/position-history`).
/// Before `start_ms` only each pool's latest snapshot is returned (the opening position).
#[derive(Debug, Serialize, QueryableByName)]
pub struct SptPositionHistoryRow {
    #[diesel(sql_type = Text)]
    pub pool_id: String,
    #[diesel(sql_type = BigInt)]
    pub time_ms: i64,
    /// Nano-SPT held after this event.
    #[serde(serialize_with = "json_string_i64::serialize")]
    #[diesel(sql_type = BigInt)]
    pub token_balance: i64,
    /// MYSO mist still reserved toward this pool (reservation pools only carry value here).
    #[serde(serialize_with = "json_string_i64::serialize")]
    #[diesel(sql_type = BigInt)]
    pub reservation_cost_myso: i64,
    #[diesel(sql_type = Text)]
    pub event_type: String,
    #[diesel(sql_type = Text)]
    pub transaction_id: String,
    /// Profile / post id the pool belongs to; links a reservation to the pool it launches into.
    #[diesel(sql_type = Text)]
    pub associated_id: String,
    /// True for a reservation pool key (valued as its reserved MYSO, never by a price).
    #[diesel(sql_type = Bool)]
    pub is_reservation_pool: bool,
}

/// Last bonding-curve price per pool per bucket (opening price first), MYSO mist per whole token.
#[derive(Debug, Serialize, QueryableByName)]
pub struct SptPositionPriceRow {
    #[diesel(sql_type = Text)]
    pub pool_id: String,
    #[diesel(sql_type = BigInt)]
    pub time_ms: i64,
    #[serde(serialize_with = "json_string_i64::serialize")]
    #[diesel(sql_type = BigInt)]
    pub price: i64,
}

#[derive(Debug, Serialize)]
pub struct SptPositionHistory {
    pub positions: Vec<SptPositionHistoryRow>,
    pub prices: Vec<SptPositionPriceRow>,
    /// A row cap was hit; the oldest in-range rows are kept.
    pub truncated: bool,
}
