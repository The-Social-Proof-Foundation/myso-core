// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

use diesel::sql_types::{BigInt, Bool, Nullable, SmallInt, Text, Timestamp, Timestamptz};
use diesel::QueryableByName;
use serde::Serialize;

#[derive(Debug, Serialize, QueryableByName)]
pub struct InsuranceConfigInfo {
    #[diesel(sql_type = Text)]
    pub updated_by: String,
    #[diesel(sql_type = Bool)]
    pub insurance_enabled: bool,
    #[diesel(sql_type = BigInt)]
    pub min_coverage_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub max_coverage_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub max_duration_ms: i64,
    #[diesel(sql_type = BigInt)]
    pub fee_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub version: i64,
    #[diesel(sql_type = BigInt)]
    pub updated_at: i64,
    #[diesel(sql_type = Timestamptz)]
    pub time: chrono::DateTime<chrono::Utc>,
    #[diesel(sql_type = Text)]
    pub transaction_id: String,
    #[diesel(sql_type = BigInt)]
    pub min_spot_total_liquidity: i64,
    #[diesel(sql_type = BigInt)]
    pub max_coverage_fraction_of_option_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub max_risk_multiplier_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub min_premium_amount: i64,
    #[diesel(sql_type = BigInt)]
    pub spot_smoothing_per_option: i64,
    #[diesel(sql_type = BigInt)]
    pub implied_prob_floor_bps: i64,
    #[diesel(sql_type = Bool)]
    pub odds_floor_1x: bool,
    #[diesel(sql_type = BigInt)]
    pub odds_cap_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub liq_cap_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub liq_ref_amount: i64,
    #[diesel(sql_type = BigInt)]
    pub exposure_cap_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub exposure_k_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub odds_base_bps: i64,
}

#[derive(Debug, Serialize, QueryableByName)]
pub struct InsuranceRouterConfigInfo {
    #[diesel(sql_type = Text)]
    pub updated_by: String,
    #[diesel(sql_type = Bool)]
    pub paused: bool,
    #[diesel(sql_type = BigInt)]
    pub max_route_reserve_market: i64,
    #[diesel(sql_type = BigInt)]
    pub max_route_reserve_user: i64,
    #[diesel(sql_type = BigInt)]
    pub max_route_reserve_option: i64,
    #[diesel(sql_type = BigInt)]
    pub max_vault_concentration_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub min_vault_health_factor_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub max_route_legs: i64,
    #[diesel(sql_type = BigInt)]
    pub version: i64,
    #[diesel(sql_type = BigInt)]
    pub updated_at: i64,
    #[diesel(sql_type = Timestamptz)]
    pub time: chrono::DateTime<chrono::Utc>,
    #[diesel(sql_type = Text)]
    pub transaction_id: String,
}

/// Combined insurance configuration: flat pricing fields plus a nested `router` section.
#[derive(Debug, Serialize)]
pub struct InsuranceConfigurationResponse {
    #[serde(flatten)]
    pub pricing: InsuranceConfigInfo,
    pub router: Option<InsuranceRouterConfigInfo>,
}

#[derive(Debug, Serialize, QueryableByName)]
pub struct InsuranceVaultInfo {
    #[diesel(sql_type = Text)]
    pub vault_id: String,
    #[diesel(sql_type = Text)]
    pub underwriter: String,
    #[diesel(sql_type = BigInt)]
    pub capital_balance: i64,
    #[diesel(sql_type = BigInt)]
    pub reserved: i64,
    #[diesel(sql_type = BigInt)]
    pub base_rate_bps_per_day: i64,
    #[diesel(sql_type = BigInt)]
    pub utilization_multiplier_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub max_exposure_per_market: i64,
    #[diesel(sql_type = BigInt)]
    pub max_exposure_per_user: i64,
    #[diesel(sql_type = BigInt)]
    pub max_exposure_per_option: i64,
    #[diesel(sql_type = Bool)]
    pub enabled: bool,
    #[diesel(sql_type = Bool)]
    pub paused: bool,
    #[diesel(sql_type = BigInt)]
    pub version: i64,
    #[diesel(sql_type = Timestamp)]
    pub created_at: chrono::NaiveDateTime,
    #[diesel(sql_type = Timestamp)]
    pub updated_at: chrono::NaiveDateTime,
    #[diesel(sql_type = Text)]
    pub transaction_id: String,
}

#[derive(Debug, Serialize, QueryableByName)]
pub struct InsuranceVaultRow {
    #[diesel(sql_type = Text)]
    pub vault_id: String,
    #[diesel(sql_type = Text)]
    pub underwriter: String,
    #[diesel(sql_type = BigInt)]
    pub capital_balance: i64,
    #[diesel(sql_type = BigInt)]
    pub reserved: i64,
    #[diesel(sql_type = BigInt)]
    pub base_rate_bps_per_day: i64,
    #[diesel(sql_type = BigInt)]
    pub utilization_multiplier_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub max_exposure_per_market: i64,
    #[diesel(sql_type = BigInt)]
    pub max_exposure_per_user: i64,
    #[diesel(sql_type = BigInt)]
    pub max_exposure_per_option: i64,
    #[diesel(sql_type = Bool)]
    pub enabled: bool,
    #[diesel(sql_type = Bool)]
    pub paused: bool,
    #[diesel(sql_type = BigInt)]
    pub version: i64,
    #[diesel(sql_type = Timestamp)]
    pub created_at: chrono::NaiveDateTime,
    #[diesel(sql_type = Timestamp)]
    pub updated_at: chrono::NaiveDateTime,
    #[diesel(sql_type = Text)]
    pub transaction_id: String,
}

#[derive(Debug, Serialize, QueryableByName)]
pub struct InsuranceVaultTransactionRow {
    #[diesel(sql_type = Text)]
    pub transaction_type: String,
    #[diesel(sql_type = BigInt)]
    pub amount: i64,
    #[diesel(sql_type = BigInt)]
    pub balance_after: i64,
    #[diesel(sql_type = BigInt)]
    pub timestamp_ms: i64,
}

#[derive(Debug, Serialize, QueryableByName)]
pub struct InsuranceVaultExposureRow {
    #[diesel(sql_type = Text)]
    pub market_id: String,
    #[diesel(sql_type = SmallInt)]
    pub option_id: i16,
    #[diesel(sql_type = BigInt)]
    pub total_exposure: i64,
}

/// `GET /insurance/stats`: market-wide counts for the Insurance explore page.
#[derive(Debug, Serialize, QueryableByName)]
#[serde(rename_all = "camelCase")]
pub struct InsuranceOverview {
    #[diesel(sql_type = BigInt)]
    pub active_policies: i64,
    #[diesel(sql_type = BigInt)]
    pub total_coverage: i64,
    #[diesel(sql_type = BigInt)]
    pub premiums_collected: i64,
    #[diesel(sql_type = BigInt)]
    pub vaults: i64,
    #[diesel(sql_type = BigInt)]
    pub claims: i64,
}

#[derive(Debug, Serialize, QueryableByName)]
pub struct InsurancePolicyInfo {
    #[diesel(sql_type = Text)]
    pub policy_id: String,
    #[diesel(sql_type = Text)]
    pub market_id: String,
    #[diesel(sql_type = Text)]
    pub insured: String,
    #[diesel(sql_type = SmallInt)]
    pub option_id: i16,
    #[diesel(sql_type = BigInt)]
    pub covered_amount: i64,
    #[diesel(sql_type = BigInt)]
    pub coverage_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub premium_paid: i64,
    #[diesel(sql_type = BigInt)]
    pub premium_raw: i64,
    #[diesel(sql_type = BigInt)]
    pub implied_probability_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub risk_multiplier_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub base_premium: i64,
    #[diesel(sql_type = BigInt)]
    pub market_total_amount: i64,
    #[diesel(sql_type = BigInt)]
    pub option_escrow_amount: i64,
    #[diesel(sql_type = BigInt)]
    pub start_time_ms: i64,
    #[diesel(sql_type = BigInt)]
    pub expiry_time_ms: i64,
    #[diesel(sql_type = Text)]
    pub vault_id: String,
    #[diesel(sql_type = SmallInt)]
    pub status: i16,
    #[diesel(sql_type = Nullable<Text>)]
    pub route_id: Option<String>,
    #[diesel(sql_type = Nullable<SmallInt>)]
    pub route_leg_index: Option<i16>,
    #[diesel(sql_type = BigInt)]
    pub backstop_sweep_amount: i64,
}

#[derive(Debug, Serialize, QueryableByName)]
pub struct InsurancePolicyRow {
    #[diesel(sql_type = Text)]
    pub policy_id: String,
    #[diesel(sql_type = Text)]
    pub market_id: String,
    #[diesel(sql_type = Text)]
    pub insured: String,
    #[diesel(sql_type = SmallInt)]
    pub option_id: i16,
    #[diesel(sql_type = BigInt)]
    pub covered_amount: i64,
    #[diesel(sql_type = BigInt)]
    pub coverage_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub premium_paid: i64,
    #[diesel(sql_type = BigInt)]
    pub premium_raw: i64,
    #[diesel(sql_type = BigInt)]
    pub implied_probability_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub risk_multiplier_bps: i64,
    #[diesel(sql_type = BigInt)]
    pub base_premium: i64,
    #[diesel(sql_type = BigInt)]
    pub market_total_amount: i64,
    #[diesel(sql_type = BigInt)]
    pub option_escrow_amount: i64,
    #[diesel(sql_type = SmallInt)]
    pub status: i16,
    #[diesel(sql_type = Nullable<Text>)]
    pub route_id: Option<String>,
    #[diesel(sql_type = Nullable<SmallInt>)]
    pub route_leg_index: Option<i16>,
    #[diesel(sql_type = BigInt)]
    pub backstop_sweep_amount: i64,
}
