// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

use std::sync::Arc;

use crate::api::AppState;
use crate::blockchain::{close_early, create_market, finalize, refund, settle};
use crate::store::jobs::SpotJob;

pub async fn process_chain_job(state: Arc<AppState>, job: SpotJob) -> anyhow::Result<()> {
    let job_id = job.id;
    let tx_kind = job
        .payload
        .get("tx_kind")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown");
    let result = match tx_kind {
        "create_market" | "create_claim_market" => {
            create_market::submit_create_claim_market(state.clone(), &job).await
        }
        "link_post" => create_market::submit_link_post(state.clone(), &job).await,
        "finalize_post" => finalize::submit_finalize_post(state.clone(), &job).await,
        "oracle_resolve" => settle::submit_oracle_resolve(state.clone(), &job).await,
        close_early::TX_KIND => close_early::submit_close_early(state.clone(), &job).await,
        "refund_unresolved" => refund::submit_refund_unresolved(state.clone(), &job).await,
        other => Err(anyhow::anyhow!("unknown tx_kind: {other}")),
    };
    match result {
        Ok(()) => {
            state.store.complete_job(job_id, "completed", None).await?;
        }
        // Retry: until these land, people can bet on a known result or are left waiting for money.
        Err(err)
            if matches!(
                tx_kind,
                close_early::TX_KIND | settle::TX_KIND | refund::TX_KIND
            ) =>
        {
            let backoff = chrono::Duration::seconds(15 * 2_i64.pow(job.attempts.clamp(0, 5) as u32));
            state
                .store
                .requeue_job(job_id, chrono::Utc::now() + backoff, &err.to_string())
                .await?;
            return Err(err);
        }
        Err(err) => {
            state
                .store
                .complete_job(job_id, "failed", Some(&err.to_string()))
                .await?;
            return Err(err);
        }
    }
    Ok(())
}
