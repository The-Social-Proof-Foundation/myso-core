// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

//! Early settlement: finds results that become final before the market's deadline.
//!
//! Only claims whose "Yes" can never be undone qualify: a price that must be *touched*, or a
//! published release. "Above $100k on Friday" can still flip, so it always waits for the deadline.

use std::sync::Arc;

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use crate::api::AppState;
use crate::claim::lifecycle::{default_context_for, LifecycleEvent};
use crate::evidence::EvidenceBundle;
use crate::resolver::engine::{fetch_and_evaluate, is_high_confidence, matching_release, Window};
use crate::resolver::price;
use crate::resolver::{ResolutionDraft, ResolverDefinition, ResolverSpec};
use crate::sources::candles::HttpCandleSource;
use crate::sources::SourceEvidence;
use crate::store::jobs::SpotJob;
use crate::store::markets::MarketRow;

pub(crate) const POLL_INTERVAL: Duration = Duration::minutes(5);
/// Each poll looks at the last few minutes again, in case the second exchange printed a move late.
const RESCAN_OVERLAP: Duration = Duration::minutes(10);
/// How long to wait for a queued close before sending it again.
const CLOSE_RETRY: Duration = Duration::minutes(10);

/// Carried in the `ResolveMarket` job payload between polls.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct EarlyPollState {
    /// Prices before this time have been scanned without a confirmed touch.
    #[serde(default)]
    pub checked_until: Option<DateTime<Utc>>,
    /// Close request already queued; sent again at the deadline if the market is still unresolved.
    #[serde(default)]
    pub close_payload: Option<serde_json::Value>,
}

impl EarlyPollState {
    pub fn from_job(job: &SpotJob) -> Self {
        serde_json::from_value(job.payload.clone()).unwrap_or_default()
    }
}

pub(crate) fn can_settle_early(def: &ResolverDefinition) -> bool {
    matches!(
        &def.spec,
        ResolverSpec::PriceThreshold { touch: true, .. } | ResolverSpec::ReleasePublished { .. }
    )
}

pub(crate) fn is_touch(def: &ResolverDefinition) -> bool {
    matches!(&def.spec, ResolverSpec::PriceThreshold { touch: true, .. })
}

/// Publish time of the release that settles `def`, if there is one inside `window`.
pub(crate) fn release_known_at(
    def: &ResolverDefinition,
    evidence: &[SourceEvidence],
    window: Window,
) -> Option<DateTime<Utc>> {
    matching_release(def, evidence, Some(window)).and_then(|(_, at)| at)
}

/// Whether `draft` is a "Yes" we are sure enough about to close the market.
pub(crate) fn is_final_yes(
    def: &ResolverDefinition,
    draft: &ResolutionDraft,
    confidence_threshold_bps: u64,
) -> bool {
    draft.outcome_label.is_some()
        && draft.outcome_label.as_ref() == def.betting_options.first()
        && !draft.evidence_urls.is_empty()
        && is_high_confidence(draft.confidence_bps as u64, confidence_threshold_bps)
}

/// One poll before the deadline: close the market if its result is final, else check again later.
pub(crate) async fn poll_early(
    state: Arc<AppState>,
    job: &SpotJob,
    def: &ResolverDefinition,
    market: &MarketRow,
) -> anyhow::Result<()> {
    let deadline = def.maturity_schedule.deadline;
    let now = Utc::now();
    let next_poll = (now + POLL_INTERVAL).min(deadline);
    let mut poll = EarlyPollState::from_job(job);

    let result = if is_touch(def) {
        let (opened, _) = price::market_window(market.created_at, deadline);
        let from = poll.checked_until.unwrap_or(opened);
        let (_, to) = price::market_window(market.created_at, now - price::SETTLE_DELAY);
        if from >= to {
            return reschedule(&state, job, next_poll, &poll).await;
        }
        let found = price::check_touch(&HttpCandleSource::new(), def, from, to, false).await;
        if found.is_ok() {
            poll.checked_until = Some((to - RESCAN_OVERLAP).max(from));
        }
        found.map(|f| (f.draft, f.evidence, f.known_at))
    } else {
        let window = (market.created_at, deadline);
        fetch_and_evaluate(&state.sources, def, Some(window))
            .await
            .map(|(draft, evidence)| {
                let known_at = release_known_at(def, &evidence, window);
                (draft, evidence, known_at)
            })
    };
    let (draft, evidence, known_at) = match result {
        Ok(result) => result,
        Err(err) => {
            state.metrics.source_fetch_errors.inc();
            warn!(market_id = %market.id, error = %err, "early check failed");
            return reschedule(&state, job, next_poll, &poll).await;
        }
    };

    match known_at {
        Some(known_at) if is_final_yes(def, &draft, state.args.confidence_threshold_bps) => {
            queue_close(&state, job, def, market, &draft, &evidence, known_at).await
        }
        _ => reschedule(&state, job, next_poll, &poll).await,
    }
}

/// Close the market as of `known_at`, which voids every later bet, then resolve it.
pub(crate) async fn queue_close(
    state: &AppState,
    job: &SpotJob,
    def: &ResolverDefinition,
    market: &MarketRow,
    draft: &ResolutionDraft,
    evidence: &[SourceEvidence],
    known_at: DateTime<Utc>,
) -> anyhow::Result<()> {
    let bundle = EvidenceBundle::build(market.id, job.id, evidence);
    state.store.insert_evidence_bundle(&bundle).await?;
    state
        .store
        .upsert_resolver_state(
            market.id,
            draft.outcome_label.as_deref(),
            Some(draft.confidence_bps as i32),
        )
        .await?;
    let mut ctx = default_context_for(&LifecycleEvent::ResolveAttemptStarted);
    ctx.job_id = Some(job.id);
    state
        .store
        .apply_market_transition(market.id, &LifecycleEvent::ResolveAttemptStarted, &ctx)
        .await?;

    let payload = serde_json::json!({
        "tx_kind": crate::blockchain::close_early::TX_KIND,
        "known_at_ms": known_at.timestamp_millis(),
        "resolve": {
            "tx_kind": "oracle_resolve",
            "closed_early": true,
            "outcome_label": draft.outcome_label,
            "confidence_bps": draft.confidence_bps,
            "reasoning": draft.reasoning,
            "evidence_urls": draft.evidence_urls,
            "bundle_hash": bundle.bundle_hash,
        },
    });
    enqueue_close(state, job, payload.clone()).await?;
    info!(market_id = %market.id, %known_at, "result is final; closing market");

    let poll = EarlyPollState {
        close_payload: Some(payload),
        ..EarlyPollState::from_job(job)
    };
    let retry_at = def.maturity_schedule.deadline.max(Utc::now() + CLOSE_RETRY);
    reschedule(state, job, retry_at, &poll).await
}

/// Highest priority: every second the market stays open, more bets have to be voided.
pub(crate) async fn enqueue_close(
    state: &AppState,
    job: &SpotJob,
    payload: serde_json::Value,
) -> anyhow::Result<()> {
    state
        .store
        .enqueue_job(
            "SubmitChainTx",
            job.market_id,
            job.resolver_definition_id,
            1000,
            Utc::now(),
            payload,
        )
        .await?;
    Ok(())
}

async fn reschedule(
    state: &AppState,
    job: &SpotJob,
    run_after: DateTime<Utc>,
    poll: &EarlyPollState,
) -> anyhow::Result<()> {
    state
        .store
        .reschedule_poll(job.id, run_after, &serde_json::to_value(poll)?)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolver::{MaturitySchedule, ResolverKind};
    use crate::types::ComparisonOp;

    fn def(kind: ResolverKind, spec: ResolverSpec) -> ResolverDefinition {
        ResolverDefinition {
            id: uuid::Uuid::new_v4(),
            resolver_kind: kind,
            spec,
            source_ids: vec![],
            betting_options: vec!["Yes".to_string(), "No".to_string()],
            maturity_schedule: MaturitySchedule {
                maturity_at: Utc::now(),
                deadline: Utc::now() + Duration::days(3),
            },
        }
    }

    fn price(touch: bool) -> ResolverDefinition {
        def(
            ResolverKind::PriceThreshold,
            ResolverSpec::PriceThreshold {
                asset: "bitcoin".to_string(),
                quote: "usd".to_string(),
                comparator: ComparisonOp::Gte,
                threshold: "100000".to_string(),
                source_id: "coingecko".to_string(),
                json_path: "bitcoin.usd".to_string(),
                touch,
            },
        )
    }

    fn release() -> ResolverDefinition {
        def(
            ResolverKind::ReleasePublished,
            ResolverSpec::ReleasePublished {
                owner: "o".to_string(),
                repo: "r".to_string(),
                tag_predicate: "v2".to_string(),
                source_id: "github_releases".to_string(),
            },
        )
    }

    fn draft(label: &str, confidence_bps: u16) -> ResolutionDraft {
        ResolutionDraft {
            outcome_label: Some(label.to_string()),
            confidence_bps,
            reasoning: "test".to_string(),
            evidence_urls: vec!["https://example.com".to_string()],
        }
    }

    fn published(releases: &[(&str, DateTime<Utc>)]) -> Vec<SourceEvidence> {
        let releases: Vec<_> = releases
            .iter()
            .map(|(tag, at)| serde_json::json!({ "tag_name": tag, "published_at": at.to_rfc3339() }))
            .collect();
        vec![SourceEvidence {
            adapter_id: "github_releases".to_string(),
            source_url: "https://example.com".to_string(),
            content_hash: "x".to_string(),
            raw_response: None,
            fetched_at: Utc::now(),
            payload: serde_json::json!({ "releases": releases }),
        }]
    }

    #[test]
    fn only_final_results_can_settle_early() {
        assert!(can_settle_early(&price(true)));
        assert!(can_settle_early(&release()));
        assert!(!can_settle_early(&price(false)));
    }

    #[test]
    fn no_or_low_confidence_does_not_close() {
        let def = price(true);
        assert!(is_final_yes(&def, &draft("Yes", 9500), 7000));
        assert!(!is_final_yes(&def, &draft("No", 9500), 7000));
        assert!(!is_final_yes(&def, &draft("Yes", 0), 7000));
    }

    #[test]
    fn release_uses_the_first_match_published_while_the_market_was_open() {
        let opened = Utc::now() - Duration::days(1);
        let window = (opened, opened + Duration::days(3));
        let first = opened + Duration::hours(3);
        let evidence = published(&[
            ("v3.0", first + Duration::hours(5)),
            ("v2.1", first + Duration::hours(2)),
            ("v2.0", first),
            ("v2.0-old", opened - Duration::hours(3)),
        ]);
        assert_eq!(release_known_at(&release(), &evidence, window), Some(first));

        let old = published(&[("v2.0", opened - Duration::hours(3))]);
        assert_eq!(release_known_at(&release(), &old, window), None);
    }
}
