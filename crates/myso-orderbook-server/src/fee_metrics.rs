// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

//! Spot-trading fee metrics for Prometheus, aggregated from the indexed `order_fills`,
//! `unrebated_fees_accrued` and `taker_fee_penalty_applied` tables over a trailing 24h window.
//! Prometheus keeps the history, so each poll only reads the window (served by the
//! `checkpoint_timestamp_ms` indexes).

use anyhow::Result;
use diesel::sql_types::{BigInt, Double, SmallInt, Text};
use diesel::QueryableByName;
use diesel_async::RunQueryDsl;
use myso_pg_db::Db;
use prometheus::{
    register_gauge_vec_with_registry, register_histogram_with_registry,
    register_int_counter_with_registry, GaugeVec, Histogram, IntCounter, Registry,
};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

const WINDOW_MS: i64 = 24 * 60 * 60 * 1000;
const POLL_INTERVAL: Duration = Duration::from_secs(60);
const LATENCY_SEC_BUCKETS: &[f64] = &[0.01, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0];

/// `*_fee_asset` codes from `constants::fee_asset`: 0 native MYSO, 1 base, 2 quote.
const FEE_ASSET_MYSO: i16 = 0;
const FEE_ASSET_BASE: i16 = 1;
const FEE_ASSET_QUOTE: i16 = 2;
const MYSO_DECIMALS: i16 = 9;

pub struct FeeMetrics {
    taker_fees: GaugeVec,
    maker_fees: GaugeVec,
    maker_rebates: GaugeVec,
    treasury_fees: GaugeVec,
    rebate_share: GaugeVec,
    fills: GaugeVec,
    quote_volume: GaugeVec,
    penalized_orders: GaugeVec,
    penalty_avg_bps: GaugeVec,
    penalty_max_bps: GaugeVec,
    poll_duration: Histogram,
    poll_errors: IntCounter,
    poll_success: IntCounter,
}

impl FeeMetrics {
    pub fn new(registry: &Registry) -> Arc<Self> {
        let gauge = |name: &str, help: &str, labels: &[&str]| {
            register_gauge_vec_with_registry!(name, help, labels, registry).unwrap()
        };
        Arc::new(Self {
            taker_fees: gauge(
                "spot_taker_fees_24h",
                "Taker fees charged in the last 24h, in whole units of the fee asset",
                &["pool", "asset"],
            ),
            maker_fees: gauge(
                "spot_maker_fees_24h",
                "Maker fees charged in the last 24h, in whole units of the fee asset",
                &["pool", "asset"],
            ),
            maker_rebates: gauge(
                "spot_maker_rebates_24h",
                "Share of taker fees credited to makers in the last 24h, in whole units of the fee asset",
                &["pool", "asset"],
            ),
            treasury_fees: gauge(
                "spot_treasury_fees_24h",
                "Unrebated fees paid to the ecosystem treasury in the last 24h, in whole units",
                &["pool", "asset"],
            ),
            rebate_share: gauge(
                "spot_maker_rebate_share_24h",
                "Maker rebates divided by taker fees over the last 24h (pool default 0.7)",
                &["pool", "asset"],
            ),
            fills: gauge(
                "spot_fills_24h",
                "Fills in the last 24h",
                &["pool"],
            ),
            quote_volume: gauge(
                "spot_quote_volume_24h",
                "Traded volume in the last 24h, in whole units of the quote asset",
                &["pool", "asset"],
            ),
            penalized_orders: gauge(
                "spot_penalized_taker_orders_24h",
                "Taker orders whose fee was raised by the volatility penalty in the last 24h",
                &["pool"],
            ),
            penalty_avg_bps: gauge(
                "spot_taker_penalty_avg_bps_24h",
                "Average taker fee increase from the volatility penalty in the last 24h, in bps",
                &["pool"],
            ),
            penalty_max_bps: gauge(
                "spot_taker_penalty_max_bps_24h",
                "Largest taker fee increase from the volatility penalty in the last 24h, in bps",
                &["pool"],
            ),
            poll_duration: register_histogram_with_registry!(
                "spot_fee_poll_duration",
                "Time taken to aggregate spot fee metrics",
                LATENCY_SEC_BUCKETS.to_vec(),
                registry
            )
            .unwrap(),
            poll_errors: register_int_counter_with_registry!(
                "spot_fee_poll_errors",
                "Failed spot fee metric polls",
                registry
            )
            .unwrap(),
            poll_success: register_int_counter_with_registry!(
                "spot_fee_poll_success",
                "Successful spot fee metric polls",
                registry
            )
            .unwrap(),
        })
    }
}

#[derive(QueryableByName)]
struct PoolRow {
    #[diesel(sql_type = Text)]
    pool_id: String,
    #[diesel(sql_type = Text)]
    pool_name: String,
    #[diesel(sql_type = Text)]
    base_asset_symbol: String,
    #[diesel(sql_type = SmallInt)]
    base_asset_decimals: i16,
    #[diesel(sql_type = Text)]
    quote_asset_symbol: String,
    #[diesel(sql_type = SmallInt)]
    quote_asset_decimals: i16,
}

#[derive(QueryableByName)]
struct FeeRow {
    #[diesel(sql_type = Text)]
    pool_id: String,
    #[diesel(sql_type = SmallInt)]
    asset: i16,
    #[diesel(sql_type = Double)]
    fee: f64,
    #[diesel(sql_type = Double)]
    rebate: f64,
}

#[derive(QueryableByName)]
struct VolumeRow {
    #[diesel(sql_type = Text)]
    pool_id: String,
    #[diesel(sql_type = BigInt)]
    fills: i64,
    #[diesel(sql_type = Double)]
    quote_volume: f64,
}

#[derive(QueryableByName)]
struct TreasuryRow {
    #[diesel(sql_type = Text)]
    pool_id: String,
    #[diesel(sql_type = Double)]
    base_amount: f64,
    #[diesel(sql_type = Double)]
    quote_amount: f64,
    #[diesel(sql_type = Double)]
    myso_amount: f64,
}

#[derive(QueryableByName)]
struct PenaltyRow {
    #[diesel(sql_type = Text)]
    pool_id: String,
    #[diesel(sql_type = BigInt)]
    orders: i64,
    #[diesel(sql_type = Double)]
    avg_bps: f64,
    #[diesel(sql_type = Double)]
    max_bps: f64,
}

/// Labels and decimals for one pool. Pools missing from the `pools` catalog are labelled by
/// id and reported in raw base units, since their decimals are unknown.
struct PoolLabels {
    name: String,
    base: (String, i16),
    quote: (String, i16),
}

impl PoolLabels {
    fn unknown(pool_id: &str) -> Self {
        Self {
            name: pool_id.to_string(),
            base: ("base".to_string(), 0),
            quote: ("quote".to_string(), 0),
        }
    }

    fn fee_asset(&self, code: i16) -> (&str, i16) {
        match code {
            FEE_ASSET_MYSO => ("MYSO", MYSO_DECIMALS),
            FEE_ASSET_BASE => (self.base.0.as_str(), self.base.1),
            _ => (self.quote.0.as_str(), self.quote.1),
        }
    }
}

fn whole(raw: f64, decimals: i16) -> f64 {
    raw / 10_f64.powi(decimals as i32)
}

pub struct FeePoller {
    db: Db,
    metrics: Arc<FeeMetrics>,
    cancellation_token: CancellationToken,
}

impl FeePoller {
    pub fn new(db: Db, metrics: Arc<FeeMetrics>, cancellation_token: CancellationToken) -> Self {
        Self {
            db,
            metrics,
            cancellation_token,
        }
    }

    pub async fn run(self) {
        loop {
            match self.poll_once().await {
                Ok(()) => self.metrics.poll_success.inc(),
                Err(e) => {
                    eprintln!("[fee_poller] Failed to poll spot fee metrics: {e}");
                    self.metrics.poll_errors.inc();
                }
            }
            tokio::select! {
                _ = self.cancellation_token.cancelled() => break,
                _ = tokio::time::sleep(POLL_INTERVAL) => {}
            }
        }
    }

    async fn poll_once(&self) -> Result<()> {
        let _timer = self.metrics.poll_duration.start_timer();
        let mut conn = self.db.connect().await?;
        let since = chrono::Utc::now().timestamp_millis() - WINDOW_MS;

        let mut pools: HashMap<String, PoolLabels> = diesel::sql_query(
            "SELECT pool_id, pool_name, base_asset_symbol, base_asset_decimals, \
                    quote_asset_symbol, quote_asset_decimals FROM pools",
        )
        .load::<PoolRow>(&mut conn)
        .await?
        .into_iter()
        .map(|p| {
            let labels = PoolLabels {
                name: p.pool_name,
                base: (p.base_asset_symbol, p.base_asset_decimals),
                quote: (p.quote_asset_symbol, p.quote_asset_decimals),
            };
            (p.pool_id, labels)
        })
        .collect();

        let taker: Vec<FeeRow> = diesel::sql_query(
            "SELECT pool_id, taker_fee_asset AS asset, SUM(taker_fee)::float8 AS fee, \
                    SUM(maker_rebate)::float8 AS rebate \
             FROM order_fills WHERE checkpoint_timestamp_ms >= $1 \
             GROUP BY pool_id, taker_fee_asset",
        )
        .bind::<BigInt, _>(since)
        .load(&mut conn)
        .await?;

        let maker: Vec<FeeRow> = diesel::sql_query(
            "SELECT pool_id, maker_fee_asset AS asset, SUM(maker_fee)::float8 AS fee, \
                    0::float8 AS rebate \
             FROM order_fills WHERE checkpoint_timestamp_ms >= $1 \
             GROUP BY pool_id, maker_fee_asset",
        )
        .bind::<BigInt, _>(since)
        .load(&mut conn)
        .await?;

        let volume: Vec<VolumeRow> = diesel::sql_query(
            "SELECT pool_id, COUNT(*) AS fills, SUM(quote_quantity)::float8 AS quote_volume \
             FROM order_fills WHERE checkpoint_timestamp_ms >= $1 GROUP BY pool_id",
        )
        .bind::<BigInt, _>(since)
        .load(&mut conn)
        .await?;

        let treasury: Vec<TreasuryRow> = diesel::sql_query(
            "SELECT pool_id, SUM(base_amount)::float8 AS base_amount, \
                    SUM(quote_amount)::float8 AS quote_amount, \
                    SUM(myso_amount)::float8 AS myso_amount \
             FROM unrebated_fees_accrued WHERE checkpoint_timestamp_ms >= $1 GROUP BY pool_id",
        )
        .bind::<BigInt, _>(since)
        .load(&mut conn)
        .await?;

        // Fee rates are scaled by 1e9, so a rate difference / 1e5 is in bps.
        let penalty: Vec<PenaltyRow> = diesel::sql_query(
            "SELECT pool_id, COUNT(*) AS orders, \
                    (AVG(taker_fee - taker_fee_without_penalty) / 100000)::float8 AS avg_bps, \
                    (MAX(taker_fee - taker_fee_without_penalty) / 100000.0)::float8 AS max_bps \
             FROM taker_fee_penalty_applied WHERE checkpoint_timestamp_ms >= $1 \
             GROUP BY pool_id",
        )
        .bind::<BigInt, _>(since)
        .load(&mut conn)
        .await?;

        let active = taker
            .iter()
            .map(|r| &r.pool_id)
            .chain(maker.iter().map(|r| &r.pool_id))
            .chain(volume.iter().map(|r| &r.pool_id))
            .chain(treasury.iter().map(|r| &r.pool_id))
            .chain(penalty.iter().map(|r| &r.pool_id));
        for pool_id in active {
            if !pools.contains_key(pool_id) {
                pools.insert(pool_id.clone(), PoolLabels::unknown(pool_id));
            }
        }

        // All queries finish before the reset, so the gauges are empty only for the in-memory
        // update below. Resetting drops pools and assets with no activity in the window.
        let m = &self.metrics;
        for g in [
            &m.taker_fees,
            &m.maker_fees,
            &m.maker_rebates,
            &m.treasury_fees,
            &m.rebate_share,
            &m.fills,
            &m.quote_volume,
            &m.penalized_orders,
            &m.penalty_avg_bps,
            &m.penalty_max_bps,
        ] {
            g.reset();
        }

        for row in &taker {
            let labels = &pools[&row.pool_id];
            let (asset, decimals) = labels.fee_asset(row.asset);
            let values = [labels.name.as_str(), asset];
            m.taker_fees
                .with_label_values(&values)
                .set(whole(row.fee, decimals));
            m.maker_rebates
                .with_label_values(&values)
                .set(whole(row.rebate, decimals));
            if row.fee > 0.0 {
                m.rebate_share
                    .with_label_values(&values)
                    .set(row.rebate / row.fee);
            }
        }

        for row in &maker {
            let labels = &pools[&row.pool_id];
            let (asset, decimals) = labels.fee_asset(row.asset);
            m.maker_fees
                .with_label_values(&[labels.name.as_str(), asset])
                .set(whole(row.fee, decimals));
        }

        for row in &volume {
            let labels = &pools[&row.pool_id];
            m.fills
                .with_label_values(&[labels.name.as_str()])
                .set(row.fills as f64);
            m.quote_volume
                .with_label_values(&[labels.name.as_str(), labels.quote.0.as_str()])
                .set(whole(row.quote_volume, labels.quote.1));
        }

        for row in &treasury {
            let labels = &pools[&row.pool_id];
            for (code, raw) in [
                (FEE_ASSET_BASE, row.base_amount),
                (FEE_ASSET_QUOTE, row.quote_amount),
                (FEE_ASSET_MYSO, row.myso_amount),
            ] {
                if raw > 0.0 {
                    let (asset, decimals) = labels.fee_asset(code);
                    m.treasury_fees
                        .with_label_values(&[labels.name.as_str(), asset])
                        .set(whole(raw, decimals));
                }
            }
        }

        for row in &penalty {
            let pool = [pools[&row.pool_id].name.as_str()];
            m.penalized_orders
                .with_label_values(&pool)
                .set(row.orders as f64);
            m.penalty_avg_bps.with_label_values(&pool).set(row.avg_bps);
            m.penalty_max_bps.with_label_values(&pool).set(row.max_bps);
        }

        Ok(())
    }
}
