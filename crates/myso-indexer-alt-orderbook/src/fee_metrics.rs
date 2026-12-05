//! Prometheus counters for spot-trading fees, recorded as fee events are committed.
//!
//! Counters only advance for rows the commit actually inserted, so checkpoints that a
//! concurrent pipeline replays after a restart are not counted twice. Amounts are raw on-chain
//! units; dashboards divide by each coin's decimals. Use `increase()`/`rate()` for any window,
//! and the Postgres tables for all-time totals.

use std::sync::OnceLock;

use bigdecimal::ToPrimitive;
use myso_indexer_alt_orderbook_schema::models::{
    OrderFill, TakerFeePenaltyApplied, UnrebatedFeesAccrued,
};
use prometheus::{
    register_histogram_vec_with_registry, register_int_counter_vec_with_registry, HistogramVec,
    IntCounterVec, Registry,
};

const MYSO_COIN_TYPE: &str =
    "0x0000000000000000000000000000000000000000000000000000000000000002::myso::MYSO";

/// Fee rates are scaled by 1e9, so a rate difference / 1e5 is in bps.
const RATE_UNITS_PER_BPS: f64 = 100_000.0;
const PENALTY_BPS_BUCKETS: &[f64] = &[0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0];

static FEE_METRICS: OnceLock<FeeMetrics> = OnceLock::new();

struct FeeMetrics {
    treasury_fees: IntCounterVec,
    taker_fees: IntCounterVec,
    maker_fees: IntCounterVec,
    maker_rebates: IntCounterVec,
    fills: IntCounterVec,
    quote_volume: IntCounterVec,
    penalized_orders: IntCounterVec,
    taker_penalty_bps: HistogramVec,
}

/// Registers the counters once per process; later calls (e.g. a second indexer build in the
/// same process) reuse them.
pub fn init(registry: &Registry) -> anyhow::Result<()> {
    if FEE_METRICS.get().is_some() {
        return Ok(());
    }
    let counter = |name: &str, help: &str, labels: &[&str]| {
        register_int_counter_vec_with_registry!(name, help, labels, registry)
    };
    let metrics = FeeMetrics {
        treasury_fees: counter(
            "spot_treasury_fees_total",
            "Unrebated fees paid to the ecosystem treasury, in raw units of coin_type",
            &["pool_id", "coin_type"],
        )?,
        taker_fees: counter(
            "spot_taker_fees_total",
            "Taker fees charged, in raw units of the fee asset (myso, base or quote)",
            &["pool_id", "fee_asset"],
        )?,
        maker_fees: counter(
            "spot_maker_fees_total",
            "Maker fees charged, in raw units of the fee asset (myso, base or quote)",
            &["pool_id", "fee_asset"],
        )?,
        maker_rebates: counter(
            "spot_maker_rebates_total",
            "Share of taker fees credited to makers, in raw units of the taker fee asset",
            &["pool_id", "fee_asset"],
        )?,
        fills: counter("spot_fills_total", "Order fills", &["pool_id"])?,
        quote_volume: counter(
            "spot_quote_volume_total",
            "Traded volume in raw units of the pool's quote asset",
            &["pool_id"],
        )?,
        penalized_orders: counter(
            "spot_penalized_taker_orders_total",
            "Taker orders whose fee was raised by the volatility penalty",
            &["pool_id"],
        )?,
        taker_penalty_bps: register_histogram_vec_with_registry!(
            "spot_taker_penalty_bps",
            "Taker fee increase from the volatility penalty, in bps",
            &["pool_id"],
            PENALTY_BPS_BUCKETS.to_vec(),
            registry
        )?,
    };
    let _ = FEE_METRICS.set(metrics);
    Ok(())
}

/// `*_fee_asset` codes from `constants::fee_asset`.
fn fee_asset_label(code: i16) -> &'static str {
    match code {
        0 => "myso",
        1 => "base",
        _ => "quote",
    }
}

fn add(counter: &IntCounterVec, labels: &[&str], amount: i64) {
    if amount > 0 {
        counter.with_label_values(labels).inc_by(amount as u64);
    }
}

/// Move `TypeName`s are emitted without the `0x` prefix.
fn coin_type_label(name: &str) -> String {
    if name.starts_with("0x") {
        name.to_string()
    } else {
        format!("0x{name}")
    }
}

pub(crate) fn record_fills(rows: &[&OrderFill]) {
    let Some(m) = FEE_METRICS.get() else { return };
    for row in rows {
        let pool = row.pool_id.as_str();
        let taker_asset = fee_asset_label(row.taker_fee_asset);
        m.fills.with_label_values(&[pool]).inc();
        add(&m.quote_volume, &[pool], row.quote_quantity);
        add(&m.taker_fees, &[pool, taker_asset], row.taker_fee);
        add(&m.maker_rebates, &[pool, taker_asset], row.maker_rebate);
        add(
            &m.maker_fees,
            &[pool, fee_asset_label(row.maker_fee_asset)],
            row.maker_fee,
        );
    }
}

pub(crate) fn record_treasury(rows: &[&UnrebatedFeesAccrued]) {
    let Some(m) = FEE_METRICS.get() else { return };
    for row in rows {
        let pool = row.pool_id.as_str();
        let base = coin_type_label(&row.base_type);
        let quote = coin_type_label(&row.quote_type);
        for (coin_type, amount) in [
            (base.as_str(), &row.base_amount),
            (quote.as_str(), &row.quote_amount),
            (MYSO_COIN_TYPE, &row.myso_amount),
        ] {
            if let Some(amount) = amount.to_u64().filter(|a| *a > 0) {
                m.treasury_fees
                    .with_label_values(&[pool, coin_type])
                    .inc_by(amount);
            }
        }
    }
}

pub(crate) fn record_penalties(rows: &[&TakerFeePenaltyApplied]) {
    let Some(m) = FEE_METRICS.get() else { return };
    for row in rows {
        let pool = row.pool_id.as_str();
        m.penalized_orders.with_label_values(&[pool]).inc();
        let increase = (row.taker_fee - row.taker_fee_without_penalty).max(0);
        m.taker_penalty_bps
            .with_label_values(&[pool])
            .observe(increase as f64 / RATE_UNITS_PER_BPS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        assert_eq!(fee_asset_label(0), "myso");
        assert_eq!(fee_asset_label(1), "base");
        assert_eq!(fee_asset_label(2), "quote");
        assert_eq!(coin_type_label("02::myso::MYSO"), "0x02::myso::MYSO");
        assert_eq!(coin_type_label("0x2::myso::MYSO"), "0x2::myso::MYSO");
    }
}
