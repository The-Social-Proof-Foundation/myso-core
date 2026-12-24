// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

//! Personal SPT investment performance (WAC). Not token price % change.
//! Window rankings use window P/L / capital-at-risk, never delta lifetime ROI.

use diesel::QueryableByName;
use diesel::sql_types::{BigInt, Bool, Double, Text, Timestamptz};
use diesel_async::RunQueryDsl;
use serde::{Deserialize, Serialize};

use myso_pg_db::Connection;

use crate::metrics::DbReaderMetrics;

/// Default min capital (MYSO nano) to appear on leaderboards (1 MYSO). Reservation deposits count,
/// so pre-launch reservers qualify; the floor only filters dust positions.
pub const MIN_LEADERBOARD_CAPITAL_MYSO: i64 = 1_000_000_000;

/// Nano-SPT per whole SPT. Balances are nano-SPT; prices are nano-MYSO per whole SPT.
const SPT_SCALE: i128 = 1_000_000_000;

/// Nano-MYSO value of a nano-SPT balance.
fn mark_value_myso(token_balance: i64, price: i64) -> i64 {
    clamp_i64(token_balance as i128 * price.max(0) as i128 / SPT_SCALE)
}

/// Nano-MYSO per whole SPT.
fn price_per_token(myso: i64, token_qty: i64) -> Option<i64> {
    (token_qty > 0).then(|| clamp_i64(myso as i128 * SPT_SCALE / token_qty as i128))
}

fn clamp_i64(value: i128) -> i64 {
    value.clamp(i64::MIN as i128, i64::MAX as i128) as i64
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SptReturnWindow {
    Hours24,
    Days7,
    Days30,
    Days180,
    Days365,
    All,
}

impl SptReturnWindow {
    pub fn days_parameter(self) -> i64 {
        match self {
            Self::Hours24 => 0,
            Self::Days7 => 7,
            Self::Days30 => 30,
            Self::Days180 => 180,
            Self::Days365 => 365,
            Self::All => -1,
        }
    }

    pub fn hours_parameter(self) -> i64 {
        match self {
            Self::Hours24 => 24,
            Self::Days7 => 7 * 24,
            Self::Days30 => 30 * 24,
            Self::Days180 => 180 * 24,
            Self::Days365 => 365 * 24,
            Self::All => -1,
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "24h" | "hours_24" | "hours24" => Some(Self::Hours24),
            "7d" | "days_7" | "days7" => Some(Self::Days7),
            "30d" | "days_30" | "days30" => Some(Self::Days30),
            "180d" | "days_180" | "days180" => Some(Self::Days180),
            "365d" | "days_365" | "1y" => Some(Self::Days365),
            "all" | "all_time" => Some(Self::All),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TraderReturnSort {
    HighestLifetimeRoi,
    HighestLifetimeNetPl,
    HighestWindowNetPl,
    HighestWindowReturnPct,
    HighestRealizedPlInWindow,
    LargestPortfolioValue,
    LowestWindowReturnPct,
}

impl TraderReturnSort {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "highest_lifetime_roi" | "lifetime_roi" => Some(Self::HighestLifetimeRoi),
            "highest_lifetime_net_pl" | "lifetime_net_pl" => Some(Self::HighestLifetimeNetPl),
            "highest_window_net_pl" | "window_net_pl" => Some(Self::HighestWindowNetPl),
            "highest_window_return_pct" | "window_return_pct" => Some(Self::HighestWindowReturnPct),
            "highest_realized_pl_in_window" | "realized_pl_window" => {
                Some(Self::HighestRealizedPlInWindow)
            }
            "largest_portfolio_value" | "portfolio_value" => Some(Self::LargestPortfolioValue),
            "lowest_window_return_pct" | "worst_window_return_pct" => {
                Some(Self::LowestWindowReturnPct)
            }
            _ => None,
        }
    }

    pub fn metric_label(self) -> &'static str {
        match self {
            Self::HighestLifetimeRoi => "lifetimeRoiPct",
            Self::HighestLifetimeNetPl => "lifetimeNetPlMyso",
            Self::HighestWindowNetPl => "windowPlMyso",
            Self::HighestWindowReturnPct | Self::LowestWindowReturnPct => "windowReturnPct",
            Self::HighestRealizedPlInWindow => "windowRealizedPlMyso",
            Self::LargestPortfolioValue => "currentValueMyso",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SptPositionMetrics {
    pub pool_id: String,
    pub token_balance: i64,
    pub supply_pct: Option<f64>,
    pub current_value_myso: i64,
    pub avg_entry_price: Option<i64>,
    pub avg_exit_price: Option<i64>,
    pub unrealized_pl_myso: i64,
    pub unrealized_roi_pct: Option<f64>,
    pub realized_pl_myso: i64,
    pub realized_roi_pct: Option<f64>,
    pub disposed_cost_basis_myso: i64,
    pub total_invested_myso: i64,
    pub total_returned_myso: i64,
    pub lifetime_net_pl_myso: i64,
    pub lifetime_roi_pct: Option<f64>,
    pub cost_basis_unknown: bool,
    /// Window P/L (realized + mark-to-market). Default window is 24h.
    pub window_pl_myso: i64,
    /// Cost basis at window start plus net buys in window. Not lifetime invested.
    pub window_capital_at_risk_myso: i64,
    /// `window_pl_myso / window_capital_at_risk_myso`. Not delta lifetime ROI.
    pub window_return_pct: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SptPortfolioMetrics {
    pub holder_address: String,
    pub current_value_myso: i64,
    pub total_invested_myso: i64,
    pub total_returned_myso: i64,
    pub realized_pl_myso: i64,
    pub disposed_cost_basis_myso: i64,
    pub unrealized_pl_myso: i64,
    pub lifetime_net_pl_myso: i64,
    pub lifetime_roi_pct: Option<f64>,
    pub realized_roi_pct: Option<f64>,
    pub positions: Vec<SptPositionMetrics>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SptPositionTimeSeriesPoint {
    pub time: chrono::DateTime<chrono::Utc>,
    pub token_balance: i64,
    pub supply_pct: Option<f64>,
    pub mark_value_myso: i64,
    pub unrealized_roi_pct: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraderReturnLeaderboardEntry {
    pub rank: i64,
    pub wallet: String,
    pub sort_value: f64,
    pub sort_metric: String,
    pub metrics: SptPortfolioMetrics,
}

#[derive(QueryableByName)]
struct PositionRow {
    #[diesel(sql_type = Text)]
    pool_id: String,
    #[diesel(sql_type = BigInt)]
    token_balance: i64,
    #[diesel(sql_type = BigInt)]
    cost_basis_myso: i64,
    #[diesel(sql_type = BigInt)]
    total_invested_myso: i64,
    #[diesel(sql_type = BigInt)]
    total_returned_myso: i64,
    #[diesel(sql_type = BigInt)]
    realized_myso: i64,
    #[diesel(sql_type = BigInt)]
    disposed_cost_basis_myso: i64,
    #[diesel(sql_type = BigInt)]
    sold_token_qty: i64,
    #[diesel(sql_type = BigInt)]
    exit_proceeds_myso: i64,
    #[diesel(sql_type = Bool)]
    cost_basis_unknown: bool,
    #[diesel(sql_type = BigInt)]
    latest_price: i64,
    #[diesel(sql_type = BigInt)]
    circulating_supply: i64,
}

fn metrics_from_row(r: &PositionRow) -> SptPositionMetrics {
    let mark = mark_value_myso(r.token_balance, r.latest_price);
    let unrealized = mark.saturating_sub(r.cost_basis_myso);
    let supply_pct = if r.circulating_supply > 0 {
        Some(r.token_balance as f64 / r.circulating_supply as f64)
    } else {
        None
    };
    let avg_entry = price_per_token(r.cost_basis_myso, r.token_balance);
    let avg_exit = price_per_token(r.exit_proceeds_myso, r.sold_token_qty);
    let realized_roi = if r.disposed_cost_basis_myso > 0 {
        Some((r.realized_myso as f64 / r.disposed_cost_basis_myso as f64) * 100.0)
    } else {
        None
    };
    let unrealized_roi = if r.cost_basis_myso > 0 {
        Some((unrealized as f64 / r.cost_basis_myso as f64) * 100.0)
    } else {
        None
    };
    let lifetime_net = r.realized_myso.saturating_add(unrealized);
    let lifetime_roi = if r.total_invested_myso > 0 {
        Some((lifetime_net as f64 / r.total_invested_myso as f64) * 100.0)
    } else {
        None
    };
    SptPositionMetrics {
        pool_id: r.pool_id.clone(),
        token_balance: r.token_balance,
        supply_pct,
        current_value_myso: mark,
        avg_entry_price: avg_entry,
        avg_exit_price: avg_exit,
        unrealized_pl_myso: unrealized,
        unrealized_roi_pct: unrealized_roi,
        realized_pl_myso: r.realized_myso,
        realized_roi_pct: realized_roi,
        disposed_cost_basis_myso: r.disposed_cost_basis_myso,
        total_invested_myso: r.total_invested_myso,
        total_returned_myso: r.total_returned_myso,
        lifetime_net_pl_myso: lifetime_net,
        lifetime_roi_pct: lifetime_roi,
        cost_basis_unknown: r.cost_basis_unknown,
        window_pl_myso: 0,
        window_capital_at_risk_myso: 0,
        window_return_pct: None,
    }
}

/// One side (window start or now) of a position for [`position_window_from_snaps`].
#[derive(Debug, Clone, Copy, Default)]
pub struct WindowSnap {
    pub balance: i64,
    pub cost: i64,
    pub reserved: i64,
    pub realized: i64,
    pub price: i64,
}

/// Snapshot-diff window math used by position reads and trader boards.
/// Capital-at-risk = start committed + net additions in window (not lifetime invested), where
/// committed = cost basis + pre-launch reservation deposits. Reservations are excluded from the
/// mark-to-market term: launch moves them into cost basis, so committed capital stays continuous.
pub fn position_window_from_snaps(now: WindowSnap, start: WindowSnap) -> (i64, i64, Option<f64>) {
    let window_realized = now.realized.saturating_sub(start.realized);
    let now_mark = mark_value_myso(now.balance, now.price) as i128;
    let start_mark = mark_value_myso(start.balance, start.price) as i128;
    let cost_delta = now.cost as i128 - start.cost as i128;
    let window_mtm = (now_mark - start_mark - cost_delta) as i64;
    let window_pl = window_realized.saturating_add(window_mtm);
    let now_committed = now.cost.saturating_add(now.reserved);
    let start_committed = start.cost.saturating_add(start.reserved);
    let added = now_committed.saturating_sub(start_committed).max(0);
    let capital = start_committed.saturating_add(added);
    let pct = if capital > 0 {
        Some((window_pl as f64 / capital as f64) * 100.0)
    } else {
        None
    };
    (window_pl, capital, pct)
}

fn portfolio_from_positions(
    holder: &str,
    positions: Vec<SptPositionMetrics>,
) -> SptPortfolioMetrics {
    let current_value_myso: i64 = positions.iter().map(|p| p.current_value_myso).sum();
    let total_invested_myso: i64 = positions.iter().map(|p| p.total_invested_myso).sum();
    let total_returned_myso: i64 = positions.iter().map(|p| p.total_returned_myso).sum();
    let realized_pl_myso: i64 = positions.iter().map(|p| p.realized_pl_myso).sum();
    let disposed_cost_basis_myso: i64 = positions.iter().map(|p| p.disposed_cost_basis_myso).sum();
    let unrealized_pl_myso: i64 = positions.iter().map(|p| p.unrealized_pl_myso).sum();
    let lifetime_net_pl_myso = realized_pl_myso.saturating_add(unrealized_pl_myso);
    let lifetime_roi_pct = if total_invested_myso > 0 {
        Some((lifetime_net_pl_myso as f64 / total_invested_myso as f64) * 100.0)
    } else {
        None
    };
    let realized_roi_pct = if disposed_cost_basis_myso > 0 {
        Some((realized_pl_myso as f64 / disposed_cost_basis_myso as f64) * 100.0)
    } else {
        None
    };
    SptPortfolioMetrics {
        holder_address: holder.to_string(),
        current_value_myso,
        total_invested_myso,
        total_returned_myso,
        realized_pl_myso,
        disposed_cost_basis_myso,
        unrealized_pl_myso,
        lifetime_net_pl_myso,
        lifetime_roi_pct,
        realized_roi_pct,
        positions,
    }
}

const POSITION_SQL: &str = r#"
    SELECT
        s.pool_id, s.token_balance, s.cost_basis_myso,
        s.total_invested_myso, s.total_returned_myso, s.realized_myso,
        s.disposed_cost_basis_myso, s.sold_token_qty, s.exit_proceeds_myso,
        s.cost_basis_unknown,
        COALESCE(m.price, 0)::bigint AS latest_price,
        COALESCE(m.circulating_supply, 0)::bigint AS circulating_supply
    FROM user_spt_position_state s
    LEFT JOIN spt_pool_mark m ON m.pool_id = s.pool_id
"#;

pub async fn get_user_spt_positions(
    conn: &mut Connection<'_>,
    holder: &str,
    limit: i64,
    offset: i64,
    metrics: &DbReaderMetrics,
) -> anyhow::Result<Vec<SptPositionMetrics>> {
    metrics.requests_received.inc();
    let _guard = metrics.latency.start_timer();
    let sql = format!(
        "{POSITION_SQL} WHERE s.holder_address = $1 ORDER BY s.updated_at DESC LIMIT $2 OFFSET $3"
    );
    let rows: Vec<PositionRow> = diesel::sql_query(sql)
        .bind::<Text, _>(holder)
        .bind::<BigInt, _>(limit)
        .bind::<BigInt, _>(offset)
        .load(conn)
        .await?;
    let mut positions: Vec<SptPositionMetrics> = rows.iter().map(metrics_from_row).collect();
    attach_window_metrics(conn, holder, &mut positions, SptReturnWindow::Hours24).await?;
    Ok(positions)
}

#[derive(QueryableByName)]
struct WindowSnapRow {
    #[diesel(sql_type = Text)]
    pool_id: String,
    #[diesel(sql_type = BigInt)]
    now_balance: i64,
    #[diesel(sql_type = BigInt)]
    now_cost: i64,
    #[diesel(sql_type = BigInt)]
    now_reserved: i64,
    #[diesel(sql_type = BigInt)]
    now_realized: i64,
    #[diesel(sql_type = BigInt)]
    now_price: i64,
    #[diesel(sql_type = BigInt)]
    start_balance: i64,
    #[diesel(sql_type = BigInt)]
    start_cost: i64,
    #[diesel(sql_type = BigInt)]
    start_reserved: i64,
    #[diesel(sql_type = BigInt)]
    start_realized: i64,
    #[diesel(sql_type = BigInt)]
    start_price: i64,
}

async fn attach_window_metrics(
    conn: &mut Connection<'_>,
    holder: &str,
    positions: &mut [SptPositionMetrics],
    window: SptReturnWindow,
) -> anyhow::Result<()> {
    if positions.is_empty() {
        return Ok(());
    }
    let hours = window.hours_parameter();
    let rows: Vec<WindowSnapRow> = diesel::sql_query(
        r#"
        WITH snap_now AS (
            SELECT DISTINCT ON (pool_id)
                pool_id, token_balance, cost_basis_myso, reservation_cost_myso, realized_myso
            FROM user_spt_position_snapshots
            WHERE holder_address = $1
            ORDER BY pool_id, time DESC
        ),
        snap_start AS (
            SELECT DISTINCT ON (pool_id)
                pool_id, token_balance, cost_basis_myso, reservation_cost_myso, realized_myso
            FROM user_spt_position_snapshots
            WHERE holder_address = $1
              AND ($2::bigint < 0 OR time <= NOW() - ($2::bigint * INTERVAL '1 hour'))
            ORDER BY pool_id, time DESC
        ),
        prices AS (
            SELECT pool_id, price FROM spt_pool_mark
        ),
        start_prices AS (
            SELECT DISTINCT ON (pool_id) pool_id, price
            FROM spt_price_history
            WHERE $2::bigint < 0 OR time <= NOW() - ($2::bigint * INTERVAL '1 hour')
            ORDER BY pool_id, time DESC
        )
        SELECT
            n.pool_id,
            n.token_balance AS now_balance,
            n.cost_basis_myso AS now_cost,
            n.reservation_cost_myso AS now_reserved,
            n.realized_myso AS now_realized,
            COALESCE(pn.price, 0)::bigint AS now_price,
            COALESCE(st.token_balance, 0)::bigint AS start_balance,
            COALESCE(st.cost_basis_myso, 0)::bigint AS start_cost,
            COALESCE(st.reservation_cost_myso, 0)::bigint AS start_reserved,
            COALESCE(st.realized_myso, 0)::bigint AS start_realized,
            COALESCE(ps.price, 0)::bigint AS start_price
        FROM snap_now n
        LEFT JOIN snap_start st ON st.pool_id = n.pool_id
        LEFT JOIN prices pn ON pn.pool_id = n.pool_id
        LEFT JOIN start_prices ps ON ps.pool_id = n.pool_id
        "#,
    )
    .bind::<Text, _>(holder)
    .bind::<BigInt, _>(hours)
    .load(conn)
    .await?;

    let mut by_pool = std::collections::HashMap::with_capacity(rows.len());
    for row in rows {
        let (pl, capital, pct) = position_window_from_snaps(
            WindowSnap {
                balance: row.now_balance,
                cost: row.now_cost,
                reserved: row.now_reserved,
                realized: row.now_realized,
                price: row.now_price,
            },
            WindowSnap {
                balance: row.start_balance,
                cost: row.start_cost,
                reserved: row.start_reserved,
                realized: row.start_realized,
                price: row.start_price,
            },
        );
        by_pool.insert(row.pool_id, (pl, capital, pct));
    }
    for position in positions.iter_mut() {
        if let Some((pl, capital, pct)) = by_pool.get(&position.pool_id) {
            position.window_pl_myso = *pl;
            position.window_capital_at_risk_myso = *capital;
            position.window_return_pct = *pct;
        }
    }
    Ok(())
}

pub async fn get_user_spt_portfolio(
    conn: &mut Connection<'_>,
    holder: &str,
    metrics: &DbReaderMetrics,
) -> anyhow::Result<SptPortfolioMetrics> {
    let positions = get_user_spt_positions(conn, holder, 500, 0, metrics).await?;
    Ok(portfolio_from_positions(holder, positions))
}

pub async fn get_user_spt_position_timeseries(
    conn: &mut Connection<'_>,
    holder: &str,
    pool_id: &str,
    window: SptReturnWindow,
    metrics: &DbReaderMetrics,
) -> anyhow::Result<Vec<SptPositionTimeSeriesPoint>> {
    metrics.requests_received.inc();
    let _guard = metrics.latency.start_timer();
    let hours = window.hours_parameter();
    #[derive(QueryableByName)]
    struct SnapRow {
        #[diesel(sql_type = Timestamptz)]
        time: chrono::DateTime<chrono::Utc>,
        #[diesel(sql_type = BigInt)]
        token_balance: i64,
        #[diesel(sql_type = BigInt)]
        circulating_supply: i64,
        #[diesel(sql_type = BigInt)]
        cost_basis_myso: i64,
        #[diesel(sql_type = BigInt)]
        price: i64,
    }
    let rows: Vec<SnapRow> = diesel::sql_query(
        r#"
        SELECT
            s.time, s.token_balance, s.circulating_supply, s.cost_basis_myso,
            COALESCE((
                SELECT ph.price FROM spt_price_history ph
                WHERE ph.pool_id = s.pool_id AND ph.time <= s.time
                ORDER BY ph.time DESC LIMIT 1
            ), 0)::bigint AS price
        FROM user_spt_position_snapshots s
        WHERE s.holder_address = $1 AND s.pool_id = $2
          AND ($3::bigint < 0 OR s.time >= NOW() - ($3::bigint * INTERVAL '1 hour'))
        ORDER BY s.time ASC
        "#,
    )
    .bind::<Text, _>(holder)
    .bind::<Text, _>(pool_id)
    .bind::<BigInt, _>(hours)
    .load(conn)
    .await?;

    Ok(rows
        .into_iter()
        .map(|r| {
            let mark = mark_value_myso(r.token_balance, r.price);
            let supply_pct = if r.circulating_supply > 0 {
                Some(r.token_balance as f64 / r.circulating_supply as f64)
            } else {
                None
            };
            let unrealized_roi_pct = if r.cost_basis_myso > 0 {
                Some(((mark - r.cost_basis_myso) as f64 / r.cost_basis_myso as f64) * 100.0)
            } else {
                None
            };
            SptPositionTimeSeriesPoint {
                time: r.time,
                token_balance: r.token_balance,
                supply_pct,
                mark_value_myso: mark,
                unrealized_roi_pct,
            }
        })
        .collect())
}

#[derive(QueryableByName)]
struct LeaderRow {
    #[diesel(sql_type = Text)]
    holder_address: String,
    #[diesel(sql_type = Double)]
    sort_value: f64,
}

pub async fn get_trader_return_leaderboard(
    conn: &mut Connection<'_>,
    window: SptReturnWindow,
    sort: TraderReturnSort,
    limit: i64,
    offset: i64,
    min_capital: i64,
    metrics: &DbReaderMetrics,
) -> anyhow::Result<Vec<TraderReturnLeaderboardEntry>> {
    metrics.requests_received.inc();
    let _guard = metrics.latency.start_timer();
    let hours = window.hours_parameter();
    let sql: std::borrow::Cow<'static, str> = match sort {
        TraderReturnSort::HighestLifetimeRoi => {
            r#"
            WITH priced AS (
                SELECT s.holder_address,
                       SUM(s.total_invested_myso)::bigint AS invested,
                       SUM(s.realized_myso + (s.token_balance::numeric * COALESCE(m.price, 0) / 1000000000
                           - s.cost_basis_myso))::bigint AS net
                FROM user_spt_position_state s
                LEFT JOIN spt_pool_mark m ON m.pool_id = s.pool_id
                GROUP BY s.holder_address
                HAVING SUM(s.total_invested_myso) >= $3
            )
            SELECT holder_address, CASE WHEN invested > 0 THEN (net::float8 / invested::float8) * 100.0 ELSE 0 END AS sort_value
            FROM priced
            ORDER BY sort_value DESC NULLS LAST, invested DESC, holder_address
            LIMIT $1 OFFSET $2
            "#
            .into()
        }
        TraderReturnSort::HighestLifetimeNetPl | TraderReturnSort::LargestPortfolioValue => {
            r#"
            SELECT s.holder_address,
                   SUM(CASE WHEN $4 = 1
                       -- Reserved MYSO is held capital too; pools issue no tokens until they launch.
                       THEN s.token_balance::numeric * COALESCE(m.price, 0) / 1000000000 + s.reservation_cost_myso
                       ELSE s.realized_myso + (s.token_balance::numeric * COALESCE(m.price, 0) / 1000000000
                           - s.cost_basis_myso)
                   END)::float8 AS sort_value
            FROM user_spt_position_state s
            LEFT JOIN spt_pool_mark m ON m.pool_id = s.pool_id
            GROUP BY s.holder_address
            HAVING SUM(s.total_invested_myso) >= $3
            ORDER BY sort_value DESC NULLS LAST, SUM(s.total_invested_myso) DESC, s.holder_address
            LIMIT $1 OFFSET $2
            "#
            .into()
        }
        TraderReturnSort::HighestWindowNetPl
        | TraderReturnSort::HighestWindowReturnPct
        | TraderReturnSort::HighestRealizedPlInWindow
        | TraderReturnSort::LowestWindowReturnPct => {
            let sql = r#"
            WITH snap_now AS (
                SELECT DISTINCT ON (holder_address, pool_id)
                    holder_address, pool_id, token_balance, cost_basis_myso, reservation_cost_myso,
                    realized_myso
                FROM user_spt_position_snapshots
                ORDER BY holder_address, pool_id, time DESC
            ),
            snap_start AS (
                SELECT DISTINCT ON (holder_address, pool_id)
                    holder_address, pool_id, token_balance, cost_basis_myso, reservation_cost_myso,
                    realized_myso
                FROM user_spt_position_snapshots
                WHERE $5::bigint < 0 OR time <= NOW() - ($5::bigint * INTERVAL '1 hour')
                ORDER BY holder_address, pool_id, time DESC
            ),
            prices AS (
                SELECT pool_id, price FROM spt_pool_mark
            ),
            start_prices AS (
                SELECT DISTINCT ON (pool_id) pool_id, price
                FROM spt_price_history
                WHERE $5::bigint < 0 OR time <= NOW() - ($5::bigint * INTERVAL '1 hour')
                ORDER BY pool_id, time DESC
            ),
            agg AS (
                SELECT
                    n.holder_address,
                    SUM(n.realized_myso - COALESCE(st.realized_myso, 0))::bigint AS window_realized,
                    SUM(
                        (n.token_balance::numeric * COALESCE(pn.price, 0) / 1000000000)
                        - (COALESCE(st.token_balance, 0)::numeric * COALESCE(ps.price, 0) / 1000000000)
                        - (n.cost_basis_myso - COALESCE(st.cost_basis_myso, 0))
                    )::bigint AS window_mtm,
                    SUM(
                        (COALESCE(st.cost_basis_myso, 0) + COALESCE(st.reservation_cost_myso, 0))
                        + GREATEST(
                            (n.cost_basis_myso + n.reservation_cost_myso)
                            - (COALESCE(st.cost_basis_myso, 0) + COALESCE(st.reservation_cost_myso, 0)),
                            0
                        )
                    )::bigint AS capital_at_risk
                FROM snap_now n
                LEFT JOIN snap_start st ON st.holder_address = n.holder_address AND st.pool_id = n.pool_id
                LEFT JOIN prices pn ON pn.pool_id = n.pool_id
                LEFT JOIN start_prices ps ON ps.pool_id = n.pool_id
                GROUP BY n.holder_address
            )
            SELECT holder_address,
                   CASE
                     WHEN $4 = 2 THEN window_realized::float8
                     WHEN $4 = 3 THEN (window_realized + window_mtm)::float8
                     ELSE CASE WHEN capital_at_risk > 0
                          THEN ((window_realized + window_mtm)::float8 / capital_at_risk::float8) * 100.0
                          ELSE 0 END
                   END AS sort_value
            FROM agg
            WHERE capital_at_risk >= $3 __LOSS_FILTER__
            ORDER BY sort_value __ORDER__ NULLS LAST, capital_at_risk DESC, holder_address
            LIMIT $1 OFFSET $2
            "#;
            // Worst traders: only wallets that lost money in the window, biggest loss first.
            if sort == TraderReturnSort::LowestWindowReturnPct {
                sql.replace("__LOSS_FILTER__", "AND (window_realized + window_mtm) < 0")
                    .replace("__ORDER__", "ASC")
                    .into()
            } else {
                sql.replace("__LOSS_FILTER__", "")
                    .replace("__ORDER__", "DESC")
                    .into()
            }
        }
    };

    let mode: i64 = match sort {
        TraderReturnSort::LargestPortfolioValue => 1,
        TraderReturnSort::HighestRealizedPlInWindow => 2,
        TraderReturnSort::HighestWindowNetPl => 3,
        _ => 0,
    };

    let rows: Vec<LeaderRow> = diesel::sql_query(sql.as_ref())
        .bind::<BigInt, _>(limit)
        .bind::<BigInt, _>(offset)
        .bind::<BigInt, _>(min_capital)
        .bind::<BigInt, _>(mode)
        .bind::<BigInt, _>(hours)
        .load(conn)
        .await?;

    let mut out = Vec::with_capacity(rows.len());
    for (i, row) in rows.into_iter().enumerate() {
        let metrics_row = get_user_spt_portfolio(conn, &row.holder_address, metrics).await?;
        out.push(TraderReturnLeaderboardEntry {
            rank: offset + i as i64 + 1,
            wallet: row.holder_address,
            sort_value: row.sort_value,
            sort_metric: sort.metric_label().to_string(),
            metrics: metrics_row,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod window_math_tests {
    use super::{PositionRow, TraderReturnSort, WindowSnap, metrics_from_row};

    const WHOLE: i64 = 1_000_000_000;

    fn snap(tokens: i64, cost: i64, reserved: i64, price: i64) -> WindowSnap {
        WindowSnap {
            balance: tokens * WHOLE,
            cost,
            reserved,
            realized: 0,
            price,
        }
    }

    #[test]
    fn position_pl_is_in_nano_myso() {
        // Bought 100 SPT at 2 MYSO, sold 40 at 3, now marked at 5: 60 left.
        let m = metrics_from_row(&PositionRow {
            pool_id: "0xpool".into(),
            token_balance: 60 * WHOLE,
            cost_basis_myso: 120 * WHOLE,
            total_invested_myso: 200 * WHOLE,
            total_returned_myso: 120 * WHOLE,
            realized_myso: 40 * WHOLE,
            disposed_cost_basis_myso: 80 * WHOLE,
            sold_token_qty: 40 * WHOLE,
            exit_proceeds_myso: 120 * WHOLE,
            cost_basis_unknown: false,
            latest_price: 5 * WHOLE,
            circulating_supply: 1_000 * WHOLE,
        });
        assert_eq!(m.current_value_myso, 300 * WHOLE);
        assert_eq!(m.unrealized_pl_myso, 180 * WHOLE);
        assert_eq!(m.realized_pl_myso, 40 * WHOLE);
        assert_eq!(m.lifetime_net_pl_myso, 220 * WHOLE);
        assert_eq!(m.avg_entry_price, Some(2 * WHOLE));
        assert_eq!(m.avg_exit_price, Some(3 * WHOLE));
        assert_eq!(m.unrealized_roi_pct, Some(150.0));
    }

    #[test]
    fn lowest_window_return_sort_parses() {
        assert_eq!(
            TraderReturnSort::parse("lowest_window_return_pct"),
            Some(TraderReturnSort::LowestWindowReturnPct)
        );
        assert_eq!(
            TraderReturnSort::LowestWindowReturnPct.metric_label(),
            "windowReturnPct"
        );
    }

    #[test]
    fn window_sort_is_not_delta_lifetime_roi() {
        assert_eq!(
            TraderReturnSort::HighestWindowReturnPct.metric_label(),
            "windowReturnPct"
        );
        assert_ne!(
            TraderReturnSort::HighestWindowReturnPct.metric_label(),
            "lifetimeRoiPct"
        );
    }

    #[test]
    fn position_window_is_pl_over_capital_not_delta_roi() {
        // Open 100 cost, mark 150 (lifetime 50%). Then add 900, mark +10 on the new capital.
        // Window: start mark 150 / cost 100; now mark 1060 / cost 1000; realized unchanged.
        // window_mtm = 1060 - 150 - 900 = 10; capital = 100 + 900 = 1000; pct = 1%.
        let (pl, capital, pct) =
            super::position_window_from_snaps(snap(1060, 1000, 0, 1), snap(150, 100, 0, 1));
        assert_eq!(pl, 10);
        assert_eq!(capital, 1000);
        let pct = pct.expect("capital");
        assert!((pct - 1.0).abs() < 0.01);
        let delta_lifetime = 6.0 - 50.0;
        assert!((pct - delta_lifetime).abs() > 40.0);
    }

    #[test]
    fn reservation_counts_as_capital_and_launch_keeps_it_continuous() {
        // Reserved 500 inside the window, no tokens yet: 0 P/L on 500 capital.
        let (pl, capital, pct) =
            super::position_window_from_snaps(snap(0, 0, 500, 0), WindowSnap::default());
        assert_eq!((pl, capital), (0, 500));
        assert_eq!(pct, Some(0.0));

        // Launch inside the window converts the 500 reservation into cost basis for 100 tokens
        // marked at 6: P/L = 600 - 500 = 100, capital still 500 (not double counted).
        let (pl, capital, _) =
            super::position_window_from_snaps(snap(100, 500, 0, 6), snap(0, 0, 500, 0));
        assert_eq!((pl, capital), (100, 500));
    }
}
