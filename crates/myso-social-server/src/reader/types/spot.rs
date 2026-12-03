// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

use diesel::sql_types::{BigInt, Bool, Nullable, SmallInt, Text, Timestamptz};
use diesel::QueryableByName;
use serde::Serialize;

#[derive(Debug, Serialize, QueryableByName)]
pub struct PendingSpotPostRow {
    #[diesel(sql_type = Text)]
    pub post_id: String,
    #[diesel(sql_type = Text)]
    pub owner: String,
    #[diesel(sql_type = Text)]
    pub content: String,
    #[diesel(sql_type = BigInt)]
    pub created_at: i64,
    #[diesel(sql_type = Nullable<Text>)]
    pub post_type: Option<String>,
}

/// `GET /spot/stats`: market-wide counts for the Social Proof of Truth page.
#[derive(Debug, Serialize, QueryableByName)]
#[serde(rename_all = "camelCase")]
pub struct SpotOverview {
    #[diesel(sql_type = BigInt)]
    pub active_markets: i64,
    #[diesel(sql_type = BigInt)]
    pub total_bets: i64,
    #[diesel(sql_type = BigInt)]
    pub escrow_amount: i64,
    #[diesel(sql_type = BigInt)]
    pub resolutions: i64,
    /// Agreement between the oracle proposal and the settled outcome, in basis points.
    #[diesel(sql_type = BigInt)]
    pub oracle_confidence_bps: i64,
}

/// One row of `GET /spot/records`.
#[derive(Debug, Serialize, QueryableByName)]
#[serde(rename_all = "camelCase")]
pub struct SpotMarketListRow {
    #[diesel(sql_type = Text)]
    pub market_object_id: String,
    #[diesel(sql_type = Text)]
    pub primary_post_id: String,
    #[diesel(sql_type = Text)]
    pub owner: String,
    #[diesel(sql_type = Text)]
    pub content: String,
    #[diesel(sql_type = SmallInt)]
    pub status: i16,
    #[diesel(sql_type = BigInt)]
    pub created_at_ms: i64,
    #[diesel(sql_type = BigInt)]
    pub yes_total: i64,
    #[diesel(sql_type = BigInt)]
    pub no_total: i64,
}

#[derive(Debug, Serialize)]
pub struct SpotRecordResponse {
    pub post_id: String,
    pub status: i16,
    pub outcome: Option<i16>,
    pub betting_options: Vec<String>,
    pub option_escrow: std::collections::HashMap<String, i64>,
    pub resolution_window_ms: Option<i64>,
    pub max_resolution_window_ms: Option<i64>,
    pub created_at_ms: i64,
    pub last_resolution_at_ms: Option<i64>,
    pub record_object_id: Option<String>,
    pub active_proposal_id: Option<String>,
    pub oracle_proposed_outcome: Option<i16>,
    pub proposed_outcome: Option<i16>,
    pub dao_escalated_at_ms: Option<i64>,
}

#[derive(Debug, Serialize, QueryableByName)]
pub struct SpotBetRow {
    #[diesel(sql_type = Text)]
    pub post_id: String,
    #[diesel(sql_type = Text)]
    pub user_address: String,
    #[diesel(sql_type = SmallInt)]
    pub option_id: i16,
    #[diesel(sql_type = BigInt)]
    pub escrow_amount: i64,
    #[diesel(sql_type = BigInt)]
    pub amm_amount: i64,
    #[diesel(sql_type = BigInt)]
    pub timestamp_ms: i64,
}

#[derive(Debug, Serialize, QueryableByName)]
pub struct SpotTransferRow {
    #[diesel(sql_type = Text)]
    pub user_address: String,
    #[diesel(sql_type = BigInt)]
    pub amount: i64,
    #[diesel(sql_type = BigInt)]
    pub timestamp_ms: i64,
}

#[derive(Debug, Serialize, QueryableByName)]
pub struct SpotConfigInfo {
    #[diesel(sql_type = Text)]
    pub updated_by: String,
    #[diesel(sql_type = Bool)]
    pub truth_enabled: bool,
    #[diesel(sql_type = BigInt)]
    pub confidence_threshold_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub resolution_window_ms: i64,
    #[diesel(sql_type = BigInt)]
    pub max_resolution_window_ms: i64,
    #[diesel(sql_type = BigInt)]
    pub payout_delay_ms: i64,
    #[diesel(sql_type = BigInt)]
    pub platform_fee_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub ecosystem_fee_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub creator_fee_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub creator_claim_window_ms: i64,
    #[diesel(sql_type = BigInt)]
    pub expired_creator_ecosystem_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub min_betting_options: i64,
    #[diesel(sql_type = BigInt)]
    pub max_betting_options: i64,
    #[diesel(sql_type = BigInt)]
    pub min_reasoning_length: i64,
    #[diesel(sql_type = BigInt)]
    pub max_reasoning_length: i64,
    #[diesel(sql_type = BigInt)]
    pub max_evidence_urls: i64,
    #[diesel(sql_type = Text)]
    pub oracle_address: String,
    #[diesel(sql_type = BigInt)]
    pub max_single_bet: i64,
    #[diesel(sql_type = BigInt)]
    pub max_bets_per_record: i64,
    #[diesel(sql_type = BigInt)]
    pub max_claim_per_post: i64,
    #[diesel(sql_type = Nullable<Text>)]
    pub spot_governance_registry_id: Option<String>,
    #[diesel(sql_type = BigInt)]
    pub version: i64,
    #[diesel(sql_type = BigInt)]
    pub updated_at: i64,
    #[diesel(sql_type = Timestamptz)]
    pub time: chrono::DateTime<chrono::Utc>,
    #[diesel(sql_type = Text)]
    pub transaction_id: String,
}

#[derive(Debug, Serialize, QueryableByName)]
pub struct SpotRouteResponse {
    #[diesel(sql_type = Text)]
    pub post_id: String,
    #[diesel(sql_type = Nullable<Text>)]
    pub claim_object_id: Option<String>,
    #[diesel(sql_type = Nullable<Text>)]
    pub target_market_id: Option<String>,
    #[diesel(sql_type = Nullable<Text>)]
    pub link_kind: Option<String>,
    #[diesel(sql_type = Text)]
    pub routing_reason: String,
}

#[derive(Debug, Serialize, QueryableByName)]
pub struct SpotPendingCreatorPayoutRow {
    #[diesel(sql_type = BigInt)]
    pub payout_id: i64,
    #[diesel(sql_type = Text)]
    pub market_object_id: String,
    #[diesel(sql_type = Text)]
    pub creator: String,
    #[diesel(sql_type = Text)]
    pub referrer_post_id: String,
    #[diesel(sql_type = BigInt)]
    pub amount: i64,
    #[diesel(sql_type = BigInt)]
    pub expires_at_ms: i64,
}

#[derive(Debug, Serialize, QueryableByName)]
pub struct SpotCreatorStatsResponse {
    #[diesel(sql_type = Text)]
    pub creator: String,
    #[diesel(sql_type = BigInt)]
    pub lifetime_earnings: i64,
    #[diesel(sql_type = BigInt)]
    pub earnings_last_30d: i64,
    #[diesel(sql_type = BigInt)]
    pub pending_earnings: i64,
}
