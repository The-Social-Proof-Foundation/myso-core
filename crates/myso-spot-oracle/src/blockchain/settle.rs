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
use crate::resolver::engine::{is_high_confidence, on_chain_status_for_resolve};
use crate::store::jobs::SpotJob;
use crate::types::{MarketStatus, OnChainSpotStatus};

pub const TX_KIND: &str = "oracle_resolve";

struct Resolution {
    claim_object_id: String,
    market_object_id: String,
    post_id: String,
    outcome_option_id: u8,
    confidence_bps: u64,
    reasoning: String,
    evidence_urls: Vec<String>,
}

pub async fn submit_oracle_resolve(state: Arc<AppState>, job: &SpotJob) -> anyhow::Result<()> {
    let market_id = job.market_id.context("oracle_resolve missing market_id")?;
    let outcome_label = job
        .payload
        .get("outcome_label")
        .and_then(|v| v.as_str())
        .context("missing outcome_label")?;
    let confidence_bps = job
        .payload
        .get("confidence_bps")
        .and_then(|v| v.as_u64())
        .unwrap_or(9500);
    let reasoning = job
        .payload
        .get("reasoning")
        .and_then(|v| v.as_str())
        .unwrap_or("deterministic resolver outcome")
        .to_string();
    let evidence_urls: Vec<String> = job
        .payload
        .get("evidence_urls")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();

    // Set once `oracle_close_market_early` has moved the on-chain deadline back.
    let closed_early = job
        .payload
        .get("closed_early")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let market = state
        .store
        .get_market(market_id)
        .await?
        .context("market not found")?;
    // Retries and re-queued checks can arrive after the market has already settled.
    if !matches!(
        MarketStatus::parse(&market.status),
        Some(MarketStatus::Waiting | MarketStatus::Resolving)
    ) {
        return Ok(());
    }
    let options: Vec<String> = serde_json::from_value(market.betting_options.clone())?;
    let outcome_option_id = options
        .iter()
        .position(|o| o == outcome_label)
        .with_context(|| format!("outcome '{outcome_label}' is not one of the market's options"))?
        as u8;

    if evidence_urls.is_empty() {
        anyhow::bail!("oracle_resolve requires at least one evidence URL");
    }

    let high_confidence = is_high_confidence(confidence_bps, state.args.confidence_threshold_bps);

    if let Some(def_id) = market.resolver_definition_id {
        if let Some(def) = state.store.get_resolver_definition(def_id).await? {
            if !closed_early && chrono::Utc::now() < def.maturity_schedule.deadline {
                state
                    .store
                    .requeue_job(
                        job.id,
                        def.maturity_schedule.deadline,
                        "before resolution_at for chain submit",
                    )
                    .await?;
                return Ok(());
            }
        }
    }

    if !chain_configured(&state.args) {
        tracing::warn!(market_id = %market_id, "chain not configured — marking resolved off-chain");
        let event = LifecycleEvent::ResolveTxConfirmed { high_confidence };
        let mut ctx = default_context_for(&event);
        ctx.job_id = Some(job.id);
        ctx.on_chain_status = Some(on_chain_status_for_resolve(high_confidence));
        state
            .store
            .apply_market_transition(market_id, &event, &ctx)
            .await?;
        return Ok(());
    }

    let resolution = Resolution {
        claim_object_id: resolve_claim_object_id(&state, &market.post_id).await?,
        market_object_id: market
            .spot_market_object_id
            .clone()
            .context("market missing spot_market_object_id for on-chain resolve")?,
        post_id: market.post_id.clone(),
        outcome_option_id,
        confidence_bps,
        reasoning,
        evidence_urls,
    };

    let client = ChainClient::connect(&state.args).await?;
    if market_ops::market_status(&client, &resolution.market_object_id).await?
        != OnChainSpotStatus::Open as u8
    {
        // An earlier attempt landed; the clean-up job brings our copy up to date.
        return Ok(());
    }

    let nonce = format!("resolve-{market_id}-{outcome_option_id}");
    let tx_id = state
        .store
        .insert_transaction(Some(market_id), TX_KIND, &nonce)
        .await?;

    match resolve(&client, &state.args, &resolution).await {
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
            let event = LifecycleEvent::ResolveTxConfirmed { high_confidence };
            let mut ctx = default_context_for(&event);
            ctx.job_id = Some(job.id);
            ctx.tx_digest = Some(digest);
            ctx.on_chain_status = Some(on_chain_status_for_resolve(high_confidence));
            state
                .store
                .apply_market_transition(market_id, &event, &ctx)
                .await?;
            info!(
                market_id = %market_id,
                digest = ctx.tx_digest.as_deref().unwrap_or(""),
                outcome_option_id,
                high_confidence,
                "oracle_resolve submitted"
            );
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

async fn resolve_claim_object_id(state: &AppState, post_id: &str) -> anyhow::Result<String> {
    let row: Option<(Option<String>,)> = sqlx::query_as(
        r#"
        SELECT c.spot_claim_object_id
        FROM post_claim_links l
        JOIN spot_claims c ON c.id = l.claim_id
        WHERE l.post_id = $1
        "#,
    )
    .bind(post_id)
    .fetch_optional(state.store.pool())
    .await?;
    row.and_then(|r| r.0)
        .context("missing on-chain claim object id for post")
}

async fn resolve(
    client: &ChainClient,
    args: &OracleArgs,
    resolution: &Resolution,
) -> anyhow::Result<String> {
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
        .context("missing spot registry id")?;
    let platform = args
        .platform_object_id
        .as_deref()
        .context("SPOT_ORACLE_PLATFORM_OBJECT_ID required for oracle_resolve")?;
    let treasury = args
        .ecosystem_treasury_object_id
        .as_deref()
        .context("SPOT_ORACLE_ECOSYSTEM_TREASURY_OBJECT_ID required for oracle_resolve")?;

    market_ops::clear_all_late_entries(client, &resolution.market_object_id).await?;
    client
        .submit(
            SPOT_MODULE,
            TX_KIND,
            vec![
                Arg::owned(admin_cap)?,
                Arg::shared(spot_config)?,
                Arg::shared_mut(registry)?,
                Arg::shared(&resolution.claim_object_id)?,
                Arg::shared_mut(&resolution.market_object_id)?,
                Arg::shared(&resolution.post_id)?,
                Arg::shared_mut(platform)?,
                Arg::shared(treasury)?,
                Arg::pure(&resolution.outcome_option_id)?,
                Arg::pure(&resolution.confidence_bps)?,
                Arg::pure(&resolution.reasoning)?,
                Arg::pure(&resolution.evidence_urls)?,
                Arg::clock()?,
            ],
        )
        .await
}
