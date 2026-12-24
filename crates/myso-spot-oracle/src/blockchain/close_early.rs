// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

//! Submits `oracle_close_market_early`, then queues `oracle_resolve`.
//!
//! These are two transactions on purpose. Resolving aborts until every late bet is cleared, and in
//! a shared transaction that would undo the close and leave a decided market open for betting.

use std::sync::Arc;

use anyhow::Context;
use tracing::info;

use crate::api::AppState;
use crate::blockchain::tx::{Arg, ChainClient, SPOT_MODULE};
use crate::blockchain::{chain_configured, market_ops};
use crate::config::OracleArgs;
use crate::store::jobs::SpotJob;
use crate::types::{MarketStatus, OnChainSpotStatus};

pub const TX_KIND: &str = "oracle_close_market_early";

pub async fn submit_close_early(state: Arc<AppState>, job: &SpotJob) -> anyhow::Result<()> {
    let market_id = job.market_id.context("close_early missing market_id")?;
    let known_at_ms = job
        .payload
        .get("known_at_ms")
        .and_then(|v| v.as_u64())
        .context("close_early missing known_at_ms")?;
    let resolve_payload = job
        .payload
        .get("resolve")
        .cloned()
        .context("close_early missing resolve payload")?;

    let market = state
        .store
        .get_market(market_id)
        .await?
        .context("market not found")?;
    if !matches!(
        MarketStatus::parse(&market.status),
        Some(MarketStatus::Waiting | MarketStatus::Resolving)
    ) {
        return Ok(());
    }

    if chain_configured(&state.args) {
        let market_object_id = market
            .spot_market_object_id
            .as_deref()
            .context("market missing spot_market_object_id for early close")?;
        let client = ChainClient::connect(&state.args).await?;
        if market_ops::market_status(&client, market_object_id).await?
            != OnChainSpotStatus::Open as u8
        {
            // Already settled on chain; the clean-up job brings our copy up to date.
            return Ok(());
        }
        // The cutoff can only move earlier. If it is already there, go straight to resolving.
        if known_at_ms < market_ops::resolution_at_ms(&client, market_object_id).await? {
            let nonce = format!("close-early-{market_id}-{known_at_ms}");
            let tx_id = state
                .store
                .insert_transaction(Some(market_id), TX_KIND, &nonce)
                .await?;
            let result = close(&client, &state.args, market_object_id, known_at_ms).await;
            let (status, digest, error) = match &result {
                Ok(digest) => ("confirmed", Some(digest.as_str()), None),
                Err(err) => ("failed", None, Some(err.to_string())),
            };
            state
                .store
                .update_transaction_status(tx_id, status, digest, error.as_deref())
                .await?;
            state
                .metrics
                .chain_tx_total
                .with_label_values(&[TX_KIND, status])
                .inc();
            let digest = result?;
            info!(market_id = %market_id, digest, known_at_ms, "market closed early");
            report_delay(&state, &client, known_at_ms).await;
        }
    } else {
        tracing::warn!(market_id = %market_id, "chain not configured — skipping early close tx");
    }

    state
        .store
        .enqueue_job(
            "SubmitChainTx",
            Some(market_id),
            job.resolver_definition_id,
            200,
            chrono::Utc::now(),
            resolve_payload,
        )
        .await?;
    Ok(())
}

/// An exit paid out before the close can't be undone, so warn well before the hold is used up.
async fn report_delay(state: &AppState, client: &ChainClient, known_at_ms: u64) {
    let delay_ms = (chrono::Utc::now().timestamp_millis() as u64).saturating_sub(known_at_ms);
    state
        .metrics
        .early_close_delay_seconds
        .set((delay_ms / 1_000) as i64);
    let Some(config_id) = state.args.spot_config_object_id.as_deref() else {
        return;
    };
    if let Ok(hold_ms) = crate::jobs::keeper::payout_delay_ms(client, config_id).await {
        if delay_ms > hold_ms / 2 {
            tracing::warn!(delay_ms, hold_ms, "early close used over half of the exit hold");
        }
    }
}

async fn close(
    client: &ChainClient,
    args: &OracleArgs,
    market_object_id: &str,
    known_at_ms: u64,
) -> anyhow::Result<String> {
    let admin_cap = args
        .admin_cap_object_id
        .as_deref()
        .context("missing admin cap id")?;
    let spot_config = args
        .spot_config_object_id
        .as_deref()
        .context("missing spot config id")?;
    client
        .submit(
            SPOT_MODULE,
            TX_KIND,
            vec![
                Arg::owned(admin_cap)?,
                Arg::shared(spot_config)?,
                Arg::shared_mut(market_object_id)?,
                Arg::pure(&known_at_ms)?,
                Arg::clock()?,
            ],
        )
        .await
}
