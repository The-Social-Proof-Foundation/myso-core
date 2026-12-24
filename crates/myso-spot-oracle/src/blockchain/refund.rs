// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

use std::sync::Arc;

use anyhow::Context;
use tracing::info;

use crate::api::AppState;
use crate::blockchain::tx::{Arg, ChainClient, SPOT_MODULE};
use crate::blockchain::{chain_configured, market_ops};
use crate::claim::lifecycle::{default_context_for, LifecycleEvent};
use crate::config::OracleArgs;
use crate::store::jobs::SpotJob;
use crate::types::{MarketStatus, OnChainSpotStatus};

pub const TX_KIND: &str = "refund_unresolved";

pub async fn submit_refund_unresolved(state: Arc<AppState>, job: &SpotJob) -> anyhow::Result<()> {
    let market_id = job.market_id.context("refund missing market_id")?;
    let market = state
        .store
        .get_market(market_id)
        .await?
        .context("market not found")?;

    if matches!(
        MarketStatus::parse(&market.status),
        Some(MarketStatus::Resolved | MarketStatus::Refunded | MarketStatus::Rejected)
    ) {
        return Ok(());
    }

    if !chain_configured(&state.args) {
        tracing::warn!(market_id = %market_id, "chain not configured — marking refunded off-chain");
        let mut ctx = default_context_for(&LifecycleEvent::RefundTxConfirmed);
        ctx.job_id = Some(job.id);
        ctx.on_chain_status = Some(OnChainSpotStatus::Refundable as i16);
        state
            .store
            .apply_market_transition(market_id, &LifecycleEvent::RefundTxConfirmed, &ctx)
            .await?;
        return Ok(());
    }

    let spot_market_object_id = market
        .spot_market_object_id
        .as_deref()
        .context("market missing spot_market_object_id for refund")?;

    let nonce = format!("refund-{market_id}");
    let tx_id = state
        .store
        .insert_transaction(Some(market_id), TX_KIND, &nonce)
        .await?;

    match refund(&state.args, spot_market_object_id, &market.post_id).await {
        Ok(digest) => {
            state
                .store
                .update_transaction_status(tx_id, "confirmed", Some(&digest), None)
                .await?;
            state
                .metrics
                .chain_tx_total
                .with_label_values(&[TX_KIND, "confirmed"])
                .inc();
            let mut ctx = default_context_for(&LifecycleEvent::RefundTxConfirmed);
            ctx.job_id = Some(job.id);
            ctx.tx_digest = Some(digest.clone());
            ctx.on_chain_status = Some(OnChainSpotStatus::Refundable as i16);
            state
                .store
                .apply_market_transition(market_id, &LifecycleEvent::RefundTxConfirmed, &ctx)
                .await?;
            info!(market_id = %market_id, digest = %digest, "refund_unresolved confirmed");
            Ok(())
        }
        Err(err) => {
            state
                .store
                .update_transaction_status(tx_id, "failed", None, Some(&err.to_string()))
                .await?;
            state
                .metrics
                .chain_tx_total
                .with_label_values(&[TX_KIND, "failed"])
                .inc();
            Err(err)
        }
    }
}

async fn refund(args: &OracleArgs, market_object_id: &str, post_id: &str) -> anyhow::Result<String> {
    let admin_cap = args
        .admin_cap_object_id
        .as_deref()
        .context("missing admin cap id")?;
    let spot_config = args
        .spot_config_object_id
        .as_deref()
        .context("missing spot config id")?;
    let registry = args
        .spot_registry_object_id
        .as_deref()
        .context("SPOT_ORACLE_REGISTRY_OBJECT_ID required for refund_unresolved")?;
    let client = ChainClient::connect(args).await?;
    // Only open markets can still hold late entries; a market sent to the DAO is already clean.
    if market_ops::market_status(&client, market_object_id).await? == OnChainSpotStatus::Open as u8 {
        market_ops::clear_all_late_entries(&client, market_object_id).await?;
    }
    client
        .submit(
            SPOT_MODULE,
            TX_KIND,
            vec![
                Arg::owned(admin_cap)?,
                Arg::shared(spot_config)?,
                Arg::shared_mut(registry)?,
                Arg::shared_mut(market_object_id)?,
                Arg::shared(post_id)?,
                Arg::clock()?,
            ],
        )
        .await
}
