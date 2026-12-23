// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

//! Profile cash-flow P&L from indexed social tables.
//!
//! All amounts are **blockchain MYSO base units** (same as `BIGINT` columns in Postgres).
//!
//! # Semantics
//! - **Not** mark-to-market or FIFO realized P&L; this is **wallet cash-flow** over a time window.
//! - **Swaps** ([`spt_transactions`](myso_indexer_alt_social_schema::schema::spt_transactions)):
//!   net MYSO for the trader is `SUM(-myso_amount)` (buys store positive `myso_amount`, sells negative).
//!   Atomic SPT→SPT swaps emit BUY+SELL legs here; [`spt_swaps`](myso_indexer_alt_social_schema::schema::spt_swaps)
//!   is summary-only and must **not** be double-counted in this aggregate.
//! - **Reservations** ([`spt_reservations`](myso_indexer_alt_social_schema::schema::spt_reservations)):
//!   net MYSO for the reserver is `SUM(-amount)` (deposits positive, withdrawals negative).
//! - **Unified revenue** ([`unified_revenue`](myso_indexer_alt_social_schema::schema::unified_revenue)):
//!   inbound payouts use `recipient_address = profile owner`; rows are split into non-overlapping buckets
//!   by `revenue_source` / `revenue_type`.
//!
//! - **Feature nets** (`*_net_myso`): MYSO received minus MYSO paid per feature, from both sides of
//!   `unified_revenue`. Paid messages are escrowed before the revenue row exists (and that row has
//!   no payer), so the paying side comes from
//!   [`paid_message_escrows`](myso_indexer_alt_social_schema::schema::paid_message_escrows).
//!   Rows in other coins are left out: their base units can't be added to MYSO.
//!
//! Time filtering uses each table's hypertable `time` column (`TIMESTAMPTZ`), consistent with other readers.

use diesel::QueryableByName;
use diesel::sql_types::BigInt;
use diesel_async::RunQueryDsl;
use myso_pg_db::Connection;
use serde::{Deserialize, Serialize};

/// Rolling window (or all time) for P&L aggregates. Cutoffs use **database** `NOW()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfilePnLWindow {
    Days7,
    Days30,
    Days180,
    Days365,
    All,
}

impl ProfilePnLWindow {
    /// Days for `time >= NOW() - N days`; `-1` means no lower bound (all time).
    pub fn days_parameter(self) -> i64 {
        match self {
            ProfilePnLWindow::Days7 => 7,
            ProfilePnLWindow::Days30 => 30,
            ProfilePnLWindow::Days180 => 180,
            ProfilePnLWindow::Days365 => 365,
            ProfilePnLWindow::All => -1,
        }
    }
}

/// One window's aggregate buckets plus derived totals.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProfilePnLWindowResult {
    pub window: ProfilePnLWindow,
    /// Net MYSO from SPT swaps for the profile owner (`SUM(-myso_amount)`).
    pub swap_net_myso: i64,
    /// Net MYSO from reservation deposits/withdrawals (`SUM(-amount)`).
    pub reservation_net_myso: i64,
    /// SPT creator fee share credited in unified revenue (`revenue_source = spt`, `revenue_type = creator_fee`).
    pub spt_creator_fees_myso: i64,
    /// Tips (`revenue_source = tips`), including `post_tip` and `comment_tip` revenue types.
    pub tips_myso: i64,
    /// Subscriptions (`revenue_source = subscription`).
    pub subscriptions_myso: i64,
    /// MyData / IP sales (`revenue_source` in `my_ip`, `mydata`).
    pub mydata_myso: i64,
    /// Post monetization (`revenue_source = posts` and monetization types).
    pub posts_monetization_myso: i64,
    /// Paid messaging inbound revenue (`revenue_source = messaging`).
    pub messaging_myso: i64,
    /// Username marketplace seller proceeds (`revenue_source = username_marketplace`, `revenue_type = seller_net`).
    pub username_marketplace_myso: i64,
    /// Unified revenue rows to this recipient not covered by the explicit buckets above.
    pub other_inbound_myso: i64,
    /// Sum of inbound unified-revenue buckets (creator fees + tips + subscriptions + mydata + posts + other).
    pub gross_inbound_myso: i64,
    /// `swap_net_myso + reservation_net_myso + gross_inbound_myso`.
    pub net_cash_flow_myso: i64,
    /// Tips received minus tips sent.
    pub tips_net_myso: i64,
    /// Subscription income minus subscriptions paid for.
    pub subscriptions_net_myso: i64,
    /// MyData sales minus MyData bought.
    pub mydata_net_myso: i64,
    /// Paid messages answered minus paid messages sent (refunds returned).
    pub messaging_net_myso: i64,
    /// Paid for viewing promoted posts minus spent on promoting posts.
    pub advertising_net_myso: i64,
    /// Everything else outside SPT and orderbook trading, in minus out.
    pub other_net_myso: i64,
}

#[derive(Debug, Clone, QueryableByName)]
struct FeatureNetRow {
    #[diesel(sql_type = BigInt)]
    tips_net_myso: i64,
    #[diesel(sql_type = BigInt)]
    subscriptions_net_myso: i64,
    #[diesel(sql_type = BigInt)]
    mydata_net_myso: i64,
    #[diesel(sql_type = BigInt)]
    messaging_net_myso: i64,
    #[diesel(sql_type = BigInt)]
    advertising_net_myso: i64,
    #[diesel(sql_type = BigInt)]
    other_net_myso: i64,
}

#[derive(Debug, Clone, QueryableByName)]
struct ProfilePnLRawRow {
    #[diesel(sql_type = BigInt)]
    swap_net_myso: i64,
    #[diesel(sql_type = BigInt)]
    reservation_net_myso: i64,
    #[diesel(sql_type = BigInt)]
    spt_creator_fees_myso: i64,
    #[diesel(sql_type = BigInt)]
    tips_myso: i64,
    #[diesel(sql_type = BigInt)]
    subscriptions_myso: i64,
    #[diesel(sql_type = BigInt)]
    mydata_myso: i64,
    #[diesel(sql_type = BigInt)]
    posts_monetization_myso: i64,
    #[diesel(sql_type = BigInt)]
    messaging_myso: i64,
    #[diesel(sql_type = BigInt)]
    username_marketplace_myso: i64,
    #[diesel(sql_type = BigInt)]
    other_inbound_myso: i64,
}

/// Load P&L for each requested window (two SQL round-trips per window).
pub async fn get_profile_pnl_for_windows(
    conn: &mut Connection<'_>,
    owner_address: &str,
    windows: &[ProfilePnLWindow],
) -> anyhow::Result<Vec<ProfilePnLWindowResult>> {
    let mut out = Vec::with_capacity(windows.len());
    for &window in windows {
        let days = window.days_parameter();
        let row = profile_pnl_one_window(conn, owner_address, days).await?;
        let nets = feature_nets_one_window(conn, owner_address, days).await?;
        let gross_inbound_myso = row
            .spt_creator_fees_myso
            .saturating_add(row.tips_myso)
            .saturating_add(row.subscriptions_myso)
            .saturating_add(row.mydata_myso)
            .saturating_add(row.posts_monetization_myso)
            .saturating_add(row.messaging_myso)
            .saturating_add(row.username_marketplace_myso)
            .saturating_add(row.other_inbound_myso);
        let net_cash_flow_myso = row
            .swap_net_myso
            .saturating_add(row.reservation_net_myso)
            .saturating_add(gross_inbound_myso);
        out.push(ProfilePnLWindowResult {
            window,
            swap_net_myso: row.swap_net_myso,
            reservation_net_myso: row.reservation_net_myso,
            spt_creator_fees_myso: row.spt_creator_fees_myso,
            tips_myso: row.tips_myso,
            subscriptions_myso: row.subscriptions_myso,
            mydata_myso: row.mydata_myso,
            posts_monetization_myso: row.posts_monetization_myso,
            messaging_myso: row.messaging_myso,
            username_marketplace_myso: row.username_marketplace_myso,
            other_inbound_myso: row.other_inbound_myso,
            gross_inbound_myso,
            net_cash_flow_myso,
            tips_net_myso: nets.tips_net_myso,
            subscriptions_net_myso: nets.subscriptions_net_myso,
            mydata_net_myso: nets.mydata_net_myso,
            messaging_net_myso: nets.messaging_net_myso,
            advertising_net_myso: nets.advertising_net_myso,
            other_net_myso: nets.other_net_myso,
        });
    }
    Ok(out)
}

async fn profile_pnl_one_window(
    conn: &mut Connection<'_>,
    owner_address: &str,
    days: i64,
) -> anyhow::Result<ProfilePnLRawRow> {
    let query = r#"
        SELECT
            (SELECT COALESCE(SUM(-myso_amount), 0)::bigint FROM spt_transactions
             WHERE sender = $1
               AND transaction_type IN ('BUY', 'SELL')
               AND ($2::bigint < 0 OR time >= (NOW() - ($2::bigint * INTERVAL '1 day')))) AS swap_net_myso,
            (SELECT COALESCE(SUM(-amount), 0)::bigint FROM spt_reservations
             WHERE reserver_address = $1
               AND ($2::bigint < 0 OR time >= (NOW() - ($2::bigint * INTERVAL '1 day')))) AS reservation_net_myso,
            (SELECT COALESCE(SUM(amount), 0)::bigint FROM unified_revenue
             WHERE recipient_address = $1
               AND ($2::bigint < 0 OR time >= (NOW() - ($2::bigint * INTERVAL '1 day')))
               AND revenue_source = 'spt' AND revenue_type = 'creator_fee') AS spt_creator_fees_myso,
            (SELECT COALESCE(SUM(amount), 0)::bigint FROM unified_revenue
             WHERE recipient_address = $1
               AND ($2::bigint < 0 OR time >= (NOW() - ($2::bigint * INTERVAL '1 day')))
               AND revenue_source = 'tips') AS tips_myso,
            (SELECT COALESCE(SUM(amount), 0)::bigint FROM unified_revenue
             WHERE recipient_address = $1
               AND ($2::bigint < 0 OR time >= (NOW() - ($2::bigint * INTERVAL '1 day')))
               AND revenue_source = 'subscription'
               AND revenue_type NOT IN ('platform_fee', 'ecosystem_fee')
               AND currency = '0x2::myso::MYSO') AS subscriptions_myso,
            (SELECT COALESCE(SUM(amount), 0)::bigint FROM unified_revenue
             WHERE recipient_address = $1
               AND ($2::bigint < 0 OR time >= (NOW() - ($2::bigint * INTERVAL '1 day')))
               AND revenue_source IN ('my_ip', 'mydata')
               AND revenue_type NOT IN ('platform_fee', 'ecosystem_fee')) AS mydata_myso,
            (SELECT COALESCE(SUM(amount), 0)::bigint FROM unified_revenue
             WHERE recipient_address = $1
               AND ($2::bigint < 0 OR time >= (NOW() - ($2::bigint * INTERVAL '1 day')))
               AND revenue_source = 'posts'
               AND revenue_type IN ('post_monetization', 'premium_content')) AS posts_monetization_myso,
            (SELECT COALESCE(SUM(amount), 0)::bigint FROM unified_revenue
             WHERE recipient_address = $1
               AND ($2::bigint < 0 OR time >= (NOW() - ($2::bigint * INTERVAL '1 day')))
               AND revenue_source = 'messaging') AS messaging_myso,
            (SELECT COALESCE(SUM(amount), 0)::bigint FROM unified_revenue
             WHERE recipient_address = $1
               AND ($2::bigint < 0 OR time >= (NOW() - ($2::bigint * INTERVAL '1 day')))
               AND revenue_source = 'username_marketplace'
               AND revenue_type = 'seller_net') AS username_marketplace_myso,
            (SELECT COALESCE(SUM(amount), 0)::bigint FROM unified_revenue
             WHERE recipient_address = $1
               AND ($2::bigint < 0 OR time >= (NOW() - ($2::bigint * INTERVAL '1 day')))
               AND NOT (revenue_source = 'spt' AND revenue_type = 'creator_fee')
               AND NOT (revenue_source = 'tips')
               AND NOT (revenue_source = 'subscription')
               AND NOT (revenue_source IN ('my_ip', 'mydata'))
               AND NOT (revenue_source = 'posts' AND revenue_type IN ('post_monetization', 'premium_content'))
               AND NOT (revenue_source = 'messaging')
               AND NOT (revenue_source = 'username_marketplace')
            ) AS other_inbound_myso
    "#;

    diesel::sql_query(query)
        .bind::<diesel::sql_types::Text, _>(owner_address)
        .bind::<BigInt, _>(days)
        .get_result::<ProfilePnLRawRow>(conn)
        .await
        .map_err(Into::into)
}

const FEATURE_NETS_QUERY: &str = r#"
    WITH flows AS (
        SELECT revenue_source, revenue_type,
               amount * ((recipient_address = $1)::int - (payer_address = $1)::int) AS net
        FROM unified_revenue
        WHERE (recipient_address = $1 OR payer_address = $1)
          AND ($2::bigint < 0 OR time >= (NOW() - ($2::bigint * INTERVAL '1 day')))
          AND (currency = 'MYSO' OR lower(currency) LIKE '%::myso::myso')
    ),
    sent_messages AS (
        SELECT COALESCE(SUM(CASE status
                   WHEN 'escrowed' THEN -amount
                   WHEN 'refunded' THEN amount
                   ELSE 0 END), 0) AS net
        FROM paid_message_escrows
        WHERE payer = $1
          AND ($2::bigint < 0 OR time >= (NOW() - ($2::bigint * INTERVAL '1 day')))
    )
    SELECT
        COALESCE(SUM(net) FILTER (WHERE revenue_source = 'tips'), 0)::bigint AS tips_net_myso,
        COALESCE(SUM(net) FILTER (WHERE revenue_source = 'subscription'), 0)::bigint
            AS subscriptions_net_myso,
        COALESCE(SUM(net) FILTER (WHERE revenue_source IN ('my_ip', 'mydata')), 0)::bigint
            AS mydata_net_myso,
        (COALESCE(SUM(net) FILTER (WHERE revenue_source = 'messaging'), 0)
            + (SELECT net FROM sent_messages))::bigint AS messaging_net_myso,
        COALESCE(SUM(net) FILTER (
            WHERE revenue_source = 'posts' AND revenue_type LIKE 'promotion%'), 0)::bigint
            AS advertising_net_myso,
        COALESCE(SUM(net) FILTER (
            WHERE revenue_source NOT IN
                    ('tips', 'subscription', 'my_ip', 'mydata', 'messaging', 'spt', 'orderbook')
              AND NOT (revenue_source = 'posts' AND revenue_type LIKE 'promotion%')), 0)::bigint
            AS other_net_myso
    FROM flows
"#;

async fn feature_nets_one_window(
    conn: &mut Connection<'_>,
    owner_address: &str,
    days: i64,
) -> anyhow::Result<FeatureNetRow> {
    diesel::sql_query(FEATURE_NETS_QUERY)
        .bind::<diesel::sql_types::Text, _>(owner_address)
        .bind::<BigInt, _>(days)
        .get_result::<FeatureNetRow>(conn)
        .await
        .map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::ProfilePnLWindow;

    #[test]
    fn window_days_parameter_all_time_negative_one() {
        assert_eq!(ProfilePnLWindow::All.days_parameter(), -1);
        assert_eq!(ProfilePnLWindow::Days7.days_parameter(), 7);
        assert_eq!(ProfilePnLWindow::Days365.days_parameter(), 365);
    }
}
