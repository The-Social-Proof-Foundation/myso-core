// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

//! Finishes on-chain work that nobody is forced to do: refunds, creator payouts, held exits and
//! insurance clean-up. It runs as a normal queued job because the oracle has a single signer, so
//! only one transaction may be in flight at a time.

use std::sync::Arc;

use anyhow::Context;
use chrono::Utc;
use myso_types::base_types::ObjectID;
use sqlx::PgPool;
use tracing::{info, warn};

use crate::api::AppState;
use crate::blockchain::market_ops::{self, BATCH};
use crate::blockchain::tx::{Arg, ChainClient, INSURANCE_MODULE, SPOT_MODULE};
use crate::blockchain::chain_configured;
use crate::types::OnChainSpotStatus;

pub const JOB_TYPE: &str = "RunKeeper";

/// Limits per run, so urgent jobs such as early closes never wait long.
const MAX_TXS_PER_RUN: usize = 20;
const MARKETS_PER_RUN: i64 = 20;
const POLICIES_PER_RUN: i64 = 50;
const WITHDRAWAL_PAGE: u64 = 200;

// Results of `insurance::pending_action`.
const ACTION_COMPLETE_CANCEL: u8 = 1;
const ACTION_REVERT_CANCEL: u8 = 2;
const ACTION_REFUND_VOID: u8 = 3;
const ACTION_DONE: u8 = 4;

/// Queue a run unless one is already waiting or running.
pub async fn enqueue_if_idle(state: &AppState) -> anyhow::Result<()> {
    if !chain_configured(&state.args) {
        return Ok(());
    }
    sqlx::query(
        r#"
        INSERT INTO spot_jobs (job_type, priority_score, run_after, payload)
        SELECT $1, 5, NOW(), '{}'::jsonb
        WHERE NOT EXISTS (
            SELECT 1 FROM spot_jobs
            WHERE job_type = $1
              AND (status = 'pending'
                   OR (status = 'processing' AND updated_at > NOW() - INTERVAL '10 minutes'))
        )
        "#,
    )
    .bind(JOB_TYPE)
    .execute(state.store.pool())
    .await?;
    Ok(())
}

/// Give unresolved markets a new check when their last job died or was lost in a restart.
pub async fn requeue_stuck_markets(pool: &PgPool) -> anyhow::Result<u64> {
    let result = sqlx::query(
        r#"
        INSERT INTO spot_jobs
            (job_type, market_id, resolver_definition_id, priority_score, run_after, payload)
        SELECT 'ResolveMarket', m.id, m.resolver_definition_id, 50, NOW(), '{}'::jsonb
        FROM markets m
        WHERE m.status IN ('waiting', 'active', 'resolving')
          AND m.resolver_definition_id IS NOT NULL
          AND NOT EXISTS (
              SELECT 1 FROM spot_jobs j
              WHERE j.market_id = m.id
                AND (j.status = 'pending'
                     OR (j.status = 'processing' AND j.updated_at > NOW() - INTERVAL '30 minutes'))
                AND (j.job_type = 'ResolveMarket'
                     OR j.payload->>'tx_kind' IN ('oracle_resolve', 'oracle_close_market_early')
                     -- Every market has a refund queued far ahead; only a due one counts.
                     OR (j.payload->>'tx_kind' = 'refund_unresolved'
                         AND j.run_after <= NOW() + INTERVAL '1 hour'))
          )
        "#,
    )
    .execute(pool)
    .await?;
    Ok(result.rows_affected())
}

/// Markets still unresolved an hour after their deadline.
pub async fn count_overdue_markets(pool: &PgPool) -> anyhow::Result<i64> {
    let count = sqlx::query_scalar::<_, i64>(
        r#"
        SELECT COUNT(*) FROM markets
        WHERE status IN ('waiting', 'active', 'resolving')
          AND resolver_definition_id IS NOT NULL
          AND created_at + resolution_window_ms * INTERVAL '1 millisecond'
              < NOW() - INTERVAL '1 hour'
        "#,
    )
    .fetch_one(pool)
    .await?;
    Ok(count)
}

/// Remember a policy so its cancellation or refund can be finished later.
pub async fn record_policy(
    pool: &PgPool,
    policy_id: &str,
    vault_id: &str,
    market_object_id: &str,
) -> anyhow::Result<()> {
    sqlx::query(
        r#"
        INSERT INTO coverage_policies (policy_id, vault_id, market_object_id)
        VALUES ($1, $2, $3)
        ON CONFLICT (policy_id) DO NOTHING
        "#,
    )
    .bind(policy_id)
    .bind(vault_id)
    .bind(market_object_id)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn run(state: Arc<AppState>) -> anyhow::Result<()> {
    if !chain_configured(&state.args) {
        return Ok(());
    }
    let mut keeper = Keeper {
        client: ChainClient::connect(&state.args).await?,
        treasury: state
            .args
            .ecosystem_treasury_object_id
            .clone()
            .context("SPOT_ORACLE_ECOSYSTEM_TREASURY_OBJECT_ID required for clean-up")?,
        state,
        sent: 0,
    };
    keeper.check_hold().await;
    keeper.markets().await?;
    keeper.policies().await?;
    if keeper.sent > 0 {
        info!(transactions = keeper.sent, "clean-up run finished");
    }
    Ok(())
}

/// How long exits are held, which is how long the oracle has to notice a result.
pub(crate) async fn payout_delay_ms(client: &ChainClient, config_id: &str) -> anyhow::Result<u64> {
    client
        .view_one(SPOT_MODULE, "payout_delay_ms", vec![Arg::shared(config_id)?])
        .await
}

struct Keeper {
    state: Arc<AppState>,
    client: ChainClient,
    treasury: String,
    sent: usize,
}

impl Keeper {
    fn has_budget(&self) -> bool {
        self.sent < MAX_TXS_PER_RUN
    }

    async fn submit(&mut self, module: &str, function: &str, args: Vec<Arg>) -> anyhow::Result<()> {
        self.sent += 1;
        let result = self.client.submit(module, function, args).await;
        let status = if result.is_ok() { "confirmed" } else { "failed" };
        self.state
            .metrics
            .chain_tx_total
            .with_label_values(&[function, status])
            .inc();
        result.map(|_| ())
    }

    async fn check_hold(&self) {
        let Some(config_id) = self.state.args.spot_config_object_id.as_deref() else {
            return;
        };
        match payout_delay_ms(&self.client, config_id).await {
            Ok(delay) => {
                self.state.metrics.payout_delay_seconds.set((delay / 1_000) as i64);
                if delay == 0 {
                    warn!("SPoT payout delay is 0: exits are paid before a result can be noticed");
                }
            }
            Err(err) => warn!(error = %err, "could not read the payout delay"),
        }
    }

    async fn markets(&mut self) -> anyhow::Result<()> {
        // Several posts can share one on-chain market, so work per market object.
        let ids: Vec<(String,)> = sqlx::query_as(
            r#"
            SELECT spot_market_object_id FROM markets
            WHERE spot_market_object_id IS NOT NULL AND chain_settled_at IS NULL
            GROUP BY spot_market_object_id
            ORDER BY MIN(keeper_checked_at) NULLS FIRST
            LIMIT $1
            "#,
        )
        .bind(MARKETS_PER_RUN)
        .fetch_all(self.state.store.pool())
        .await?;

        for (id,) in ids {
            if !self.has_budget() {
                break;
            }
            let settled = match self.market(&id).await {
                Ok(settled) => settled,
                Err(err) => {
                    warn!(market = %id, error = %err, "market clean-up failed; will retry");
                    false
                }
            };
            sqlx::query(
                r#"
                UPDATE markets SET
                    keeper_checked_at = NOW(),
                    chain_settled_at = CASE WHEN $2 THEN NOW() ELSE NULL END
                WHERE spot_market_object_id = $1
                "#,
            )
            .bind(&id)
            .bind(settled)
            .execute(self.state.store.pool())
            .await?;
        }
        Ok(())
    }

    /// Returns true once the market needs nothing more from us.
    async fn market(&mut self, id: &str) -> anyhow::Result<bool> {
        let status = market_ops::market_status(&self.client, id).await?;
        let on_chain = OnChainSpotStatus::from_u8(status)
            .with_context(|| format!("unknown market status {status}"))?;

        if on_chain == OnChainSpotStatus::Open {
            while self.has_budget() && self.flag(id, "has_late_entries").await? {
                self.sent += 1;
                market_ops::clear_late_batch(&self.client, id).await?;
            }
        }
        let exits_done = self.withdrawals(id).await?;

        let label = match on_chain {
            OnChainSpotStatus::Resolved => "resolved",
            OnChainSpotStatus::Refundable => "refunded",
            OnChainSpotStatus::Open | OnChainSpotStatus::DaoRequired => return Ok(false),
        };
        self.sync_status(id, status, label).await?;

        if self.flag(id, "is_refund").await? {
            while self.flag(id, "has_unpaid_refunds").await? {
                if !self.has_budget() {
                    return Ok(false);
                }
                let args = vec![Arg::shared_mut(id)?, Arg::pure(&BATCH)?];
                self.submit(SPOT_MODULE, "pay_refunds", args).await?;
            }
        }
        while self.flag(id, "has_unaccrued_creator_payouts").await? {
            if !self.has_budget() {
                return Ok(false);
            }
            let claim: ObjectID = self
                .client
                .view_one(SPOT_MODULE, "claim_id", vec![Arg::shared(id)?])
                .await?;
            let args = vec![
                Arg::Shared(claim),
                Arg::shared_mut(id)?,
                Arg::pure(&BATCH)?,
            ];
            self.submit(SPOT_MODULE, "accrue_creator_payouts", args).await?;
        }
        Ok(exits_done)
    }

    async fn flag(&self, id: &str, view: &str) -> anyhow::Result<bool> {
        market_ops::market_flag(&self.client, id, view).await
    }

    /// Pay exits whose hold is over. Returns true when none are left waiting.
    async fn withdrawals(&mut self, id: &str) -> anyhow::Result<bool> {
        let len: u64 = self
            .client
            .view_one(SPOT_MODULE, "withdrawals_len", vec![Arg::shared(id)?])
            .await?;
        let now_ms = Utc::now().timestamp_millis() as u64;
        let mut all_paid = true;
        let mut start = 0;
        while start < len {
            let page = self
                .client
                .view(
                    SPOT_MODULE,
                    "pending_withdrawals",
                    vec![
                        Arg::shared(id)?,
                        Arg::pure(&start)?,
                        Arg::pure(&WITHDRAWAL_PAGE)?,
                    ],
                )
                .await?;
            let [ids, platforms, payable] = page.as_slice() else {
                anyhow::bail!("pending_withdrawals returned {} values", page.len());
            };
            let ids: Vec<u64> = bcs::from_bytes(ids)?;
            let platforms: Vec<ObjectID> = bcs::from_bytes(platforms)?;
            let payable: Vec<u64> = bcs::from_bytes(payable)?;

            for ((withdrawal_id, platform), payable_at) in
                ids.into_iter().zip(platforms).zip(payable)
            {
                if payable_at > now_ms {
                    all_paid = false;
                    continue;
                }
                if !self.has_budget() {
                    return Ok(false);
                }
                let args = vec![
                    Arg::shared_mut(id)?,
                    Arg::SharedMut(platform),
                    Arg::shared(&self.treasury)?,
                    Arg::pure(&withdrawal_id)?,
                    Arg::clock()?,
                ];
                // One bad request must not hold up everyone behind it.
                if let Err(err) = self.submit(SPOT_MODULE, "complete_bet_withdrawal", args).await {
                    warn!(market = %id, withdrawal_id, error = %err, "exit payment failed");
                    all_paid = false;
                }
            }
            start += WITHDRAWAL_PAGE;
        }
        Ok(all_paid)
    }

    /// The DAO and other callers can settle a market without going through our own jobs.
    async fn sync_status(&self, id: &str, on_chain: u8, label: &str) -> anyhow::Result<()> {
        let result = sqlx::query(
            r#"
            UPDATE markets SET
                status = $2,
                on_chain_status = $3,
                last_transition_at = NOW(),
                updated_at = NOW()
            WHERE spot_market_object_id = $1 AND status <> $2
            "#,
        )
        .bind(id)
        .bind(label)
        .bind(on_chain as i16)
        .execute(self.state.store.pool())
        .await?;
        if result.rows_affected() > 0 {
            info!(market = %id, status = label, "market status updated from chain");
        }
        Ok(())
    }

    async fn policies(&mut self) -> anyhow::Result<()> {
        let rows: Vec<(String, String, String)> = sqlx::query_as(
            r#"
            SELECT policy_id, vault_id, market_object_id FROM coverage_policies
            WHERE NOT closed
            ORDER BY checked_at NULLS FIRST
            LIMIT $1
            "#,
        )
        .bind(POLICIES_PER_RUN)
        .fetch_all(self.state.store.pool())
        .await?;

        for (policy, vault, market) in rows {
            if !self.has_budget() {
                break;
            }
            let closed = match self.policy(&policy, &vault, &market).await {
                Ok(closed) => closed,
                Err(err) => {
                    warn!(policy = %policy, error = %err, "policy clean-up failed; will retry");
                    false
                }
            };
            sqlx::query(
                "UPDATE coverage_policies SET checked_at = NOW(), closed = $2 WHERE policy_id = $1",
            )
            .bind(&policy)
            .bind(closed)
            .execute(self.state.store.pool())
            .await?;
        }
        Ok(())
    }

    /// Returns true once the policy needs nothing more from us.
    async fn policy(&mut self, policy: &str, vault: &str, market: &str) -> anyhow::Result<bool> {
        let action: u8 = self
            .client
            .view_one(
                INSURANCE_MODULE,
                "pending_action",
                vec![Arg::shared(market)?, Arg::shared(policy)?, Arg::clock()?],
            )
            .await?;
        let (function, args) = match action {
            ACTION_COMPLETE_CANCEL => (
                "complete_cancel_coverage",
                vec![
                    Arg::shared(&self.treasury)?,
                    Arg::shared_mut(vault)?,
                    Arg::shared(market)?,
                    Arg::shared_mut(policy)?,
                    Arg::clock()?,
                ],
            ),
            ACTION_REVERT_CANCEL => (
                "revert_late_cancel",
                vec![
                    Arg::shared_mut(vault)?,
                    Arg::shared(market)?,
                    Arg::shared_mut(policy)?,
                ],
            ),
            ACTION_REFUND_VOID => (
                "refund_void_coverage",
                vec![
                    Arg::shared_mut(vault)?,
                    Arg::shared(market)?,
                    Arg::shared_mut(policy)?,
                ],
            ),
            other => return Ok(other == ACTION_DONE),
        };
        self.submit(INSURANCE_MODULE, function, args).await?;
        // The next run confirms nothing is left.
        Ok(false)
    }
}
