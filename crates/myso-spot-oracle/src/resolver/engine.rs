// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

//! Deterministic resolution engine. Loads stored `ResolverDefinition` only — no NLU.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use tracing::info;

use crate::api::AppState;
use crate::claim::lifecycle::{default_context_for, LifecycleEvent};
use crate::evidence::EvidenceBundle;
use crate::resolver::{early, price};
use crate::resolver::{ResolutionDraft, ResolverDefinition, ResolverKind, ResolverSpec};
use crate::sources::candles::HttpCandleSource;
use crate::sources::SourceEvidence;
use crate::store::jobs::SpotJob;
use crate::store::markets::MarketRow;
use crate::types::ComparisonOp;
use crate::types::{MarketStatus, OnChainSpotStatus};

/// When the market opened and its deadline.
pub(crate) type Window = (DateTime<Utc>, DateTime<Utc>);

pub async fn resolve_market(state: Arc<AppState>, job: &SpotJob) -> anyhow::Result<()> {
    let market_id = job
        .market_id
        .ok_or_else(|| anyhow::anyhow!("ResolveMarket missing market_id"))?;
    let def_id = job
        .resolver_definition_id
        .ok_or_else(|| anyhow::anyhow!("ResolveMarket missing resolver_definition_id"))?;
    let def = state
        .store
        .get_resolver_definition(def_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("resolver definition not found"))?;

    let market = state
        .store
        .get_market(market_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("market not found"))?;

    let status = MarketStatus::parse(&market.status);
    match status {
        Some(
            MarketStatus::Resolved
            | MarketStatus::Refunded
            | MarketStatus::Rejected
            | MarketStatus::DaoRequired
            | MarketStatus::Failed,
        ) => {
            return Ok(());
        }
        Some(MarketStatus::Waiting | MarketStatus::Resolving) => {}
        // Not on chain yet: early polling starts right after review, before the create tx lands.
        Some(MarketStatus::PendingCreate) if Utc::now() < def.maturity_schedule.deadline => {
            return state
                .store
                .reschedule_poll(job.id, Utc::now() + early::POLL_INTERVAL, &job.payload)
                .await;
        }
        _ => return Ok(()),
    }

    let now = Utc::now();
    if let Some(payload) = early::EarlyPollState::from_job(job).close_payload {
        // The early close was queued but the market never resolved. Closing is safe to repeat.
        return early::enqueue_close(&state, job, payload).await;
    }
    if now < def.maturity_schedule.deadline && early::can_settle_early(&def) {
        return early::poll_early(state.clone(), job, &def, &market).await;
    }
    // Prices settle from history, which is only complete shortly after the deadline.
    let settle_from = def.maturity_schedule.deadline + price::SETTLE_DELAY;
    if now < settle_from && (early::is_touch(&def) || price::has_history(&def)) {
        return state
            .store
            .reschedule_poll(job.id, settle_from, &job.payload)
            .await;
    }
    if now < def.maturity_schedule.maturity_at {
        state
            .store
            .requeue_job(job.id, def.maturity_schedule.maturity_at, "before maturity")
            .await?;
        return Ok(());
    }

    let refund_at = def.maturity_schedule.deadline
        + chrono::Duration::milliseconds(market.max_resolution_window_ms);
    if now > refund_at {
        enqueue_refund(state.clone(), market_id, def_id).await?;
        return Ok(());
    }

    let mut ctx = default_context_for(&LifecycleEvent::ResolveAttemptStarted);
    ctx.job_id = Some(job.id);
    state
        .store
        .apply_market_transition(market_id, &LifecycleEvent::ResolveAttemptStarted, &ctx)
        .await?;

    let (draft, evidence_list, known_at) = match evaluate_final(&state, &def, &market).await {
        Ok(result) => result,
        Err(err) => {
            state.metrics.source_fetch_errors.inc();
            tracing::warn!(market_id = %market_id, error = %err, "resolve check failed; will retry");
            return state
                .store
                .reschedule_poll(job.id, now + chrono::Duration::minutes(5), &job.payload)
                .await;
        }
    };
    if let Some(known_at) = known_at {
        // Final before the deadline, but found late: close as of that moment so later bets are void.
        if early::is_final_yes(&def, &draft, state.args.confidence_threshold_bps) {
            return early::queue_close(
                &state,
                job,
                &def,
                &market,
                &draft,
                &evidence_list,
                known_at,
            )
            .await;
        }
    }

    let bundle = EvidenceBundle::build(market_id, job.id, &evidence_list);
    state.store.insert_evidence_bundle(&bundle).await?;

    state
        .store
        .upsert_resolver_state(
            market_id,
            draft.outcome_label.as_deref(),
            Some(draft.confidence_bps as i32),
        )
        .await?;

    if draft.outcome_label.is_none() {
        let mut next_run = now + chrono::Duration::minutes(15);
        if now < def.maturity_schedule.deadline {
            next_run = next_run.min(def.maturity_schedule.deadline);
        }
        state
            .store
            .reschedule_poll(job.id, next_run, &job.payload)
            .await?;
        return Ok(());
    }

    if draft.evidence_urls.is_empty() {
        anyhow::bail!("resolution draft missing evidence urls");
    }

    if now < def.maturity_schedule.deadline {
        state
            .store
            .requeue_job(
                job.id,
                def.maturity_schedule.deadline,
                "before resolution_at",
            )
            .await?;
        return Ok(());
    }

    state
        .store
        .enqueue_job(
            "SubmitChainTx",
            Some(market_id),
            Some(def_id),
            200,
            Utc::now(),
            serde_json::json!({
                "tx_kind": "oracle_resolve",
                "outcome_label": draft.outcome_label,
                "confidence_bps": draft.confidence_bps,
                "reasoning": draft.reasoning,
                "evidence_urls": draft.evidence_urls,
                "bundle_hash": bundle.bundle_hash,
            }),
        )
        .await?;
    info!(
        market_id = %market_id,
        outcome = ?draft.outcome_label,
        confidence_bps = draft.confidence_bps,
        "resolution draft ready for chain submit"
    );
    Ok(())
}

async fn enqueue_refund(
    state: Arc<AppState>,
    market_id: uuid::Uuid,
    def_id: uuid::Uuid,
) -> anyhow::Result<()> {
    state
        .store
        .enqueue_job(
            "SubmitChainTx",
            Some(market_id),
            Some(def_id),
            150,
            Utc::now(),
            serde_json::json!({"tx_kind": "refund_unresolved"}),
        )
        .await?;
    Ok(())
}

/// Result over the whole life of the market, and when it became final if that was before the
/// deadline.
async fn evaluate_final(
    state: &AppState,
    def: &ResolverDefinition,
    market: &MarketRow,
) -> anyhow::Result<(ResolutionDraft, Vec<SourceEvidence>, Option<DateTime<Utc>>)> {
    let window = (market.created_at, def.maturity_schedule.deadline);
    let prices = HttpCandleSource::new();
    if early::is_touch(def) {
        let (from, to) = price::market_window(window.0, window.1);
        let found = price::check_touch(&prices, def, from, to, true).await?;
        return Ok((found.draft, found.evidence, found.known_at));
    }
    if price::has_history(def) {
        let found = price::check_close(&prices, def).await?;
        return Ok((found.draft, found.evidence, None));
    }
    let (draft, evidence) = fetch_and_evaluate(&state.sources, def, Some(window)).await?;
    let known_at = early::release_known_at(def, &evidence, window);
    Ok((draft, evidence, known_at))
}

pub(crate) fn evaluate_definition(
    def: &ResolverDefinition,
    evidence: &[SourceEvidence],
    window: Option<Window>,
) -> anyhow::Result<ResolutionDraft> {
    match def.resolver_kind {
        ResolverKind::PriceThreshold => evaluate_price_threshold(def, evidence),
        ResolverKind::ReleasePublished => evaluate_release(def, evidence, window),
        ResolverKind::EventOccurrence => evaluate_event(def, evidence),
        ResolverKind::CustomHttp => evaluate_custom_http(def, evidence),
    }
}

/// Fetch all supporting adapters for `def` and evaluate them into a draft — the shared core of
/// both market resolution and past-claim verification (verification resolves "now").
pub(crate) async fn fetch_and_evaluate(
    sources: &crate::sources::ResolverRegistry,
    def: &ResolverDefinition,
    window: Option<Window>,
) -> anyhow::Result<(ResolutionDraft, Vec<SourceEvidence>)> {
    let adapters = sources.supports(def);
    if adapters.is_empty() {
        anyhow::bail!("no adapter supports resolver definition");
    }
    let mut evidence_list: Vec<SourceEvidence> = Vec::new();
    for adapter in &adapters {
        match adapter.resolve(def).await {
            Ok(ev) => evidence_list.push(ev),
            Err(err) => {
                tracing::warn!(adapter = adapter.id(), error = %err, "adapter resolve failed")
            }
        }
    }
    if evidence_list.is_empty() {
        anyhow::bail!("all adapters failed to resolve");
    }
    let draft = evaluate_definition(def, &evidence_list, window)?;
    Ok((draft, evidence_list))
}

fn evaluate_price_threshold(
    def: &ResolverDefinition,
    evidence: &[SourceEvidence],
) -> anyhow::Result<ResolutionDraft> {
    let ResolverSpec::PriceThreshold {
        asset,
        quote,
        comparator,
        threshold,
        json_path,
        ..
    } = &def.spec
    else {
        anyhow::bail!("expected PriceThreshold spec");
    };

    let path = if json_path.is_empty() {
        format!("{asset}.{quote}")
    } else {
        json_path.clone()
    };

    let threshold_f: f64 = threshold.parse()?;
    let yes_label = def
        .betting_options
        .first()
        .cloned()
        .unwrap_or_else(|| "Yes".to_string());
    let no_label = def
        .betting_options
        .get(1)
        .cloned()
        .unwrap_or_else(|| "No".to_string());

    let mut urls = Vec::new();
    let mut outcomes: Vec<String> = Vec::new();
    let mut prices: Vec<f64> = Vec::new();
    for ev in evidence {
        urls.push(ev.source_url.clone());
        let price = json_path_value(&ev.payload, &path)
            .or_else(|| json_path_value(&ev.payload, &format!("{asset}.{quote}")))
            .or_else(|| {
                ev.payload
                    .get("data")
                    .and_then(|d| d.get("amount"))
                    .and_then(|a| a.as_str())
                    .and_then(|v| v.parse::<f64>().ok())
            });
        let Some(price) = price else {
            continue;
        };
        prices.push(price);
        let condition = match comparator {
            ComparisonOp::Gt => price > threshold_f,
            ComparisonOp::Gte => price >= threshold_f,
            ComparisonOp::Lt => price < threshold_f,
            ComparisonOp::Lte => price <= threshold_f,
            ComparisonOp::Eq => (price - threshold_f).abs() < f64::EPSILON,
            ComparisonOp::Neq => (price - threshold_f).abs() >= f64::EPSILON,
        };
        outcomes.push(if condition {
            yes_label.clone()
        } else {
            no_label.clone()
        });
    }

    if outcomes.is_empty() {
        anyhow::bail!("could not parse price from evidence");
    }

    let (outcome, confidence_bps, reasoning) = quorum_outcome(
        &outcomes,
        &format!(
            "price {:?} vs threshold {threshold_f} ({comparator:?}) for {asset}/{quote}",
            prices
        ),
    );

    Ok(ResolutionDraft {
        outcome_label: Some(outcome),
        confidence_bps,
        reasoning,
        evidence_urls: urls,
    })
}

/// Majority quorum: unanimous → high confidence; conflict → low confidence (DAO_REQUIRED).
fn quorum_outcome(outcomes: &[String], base_reasoning: &str) -> (String, u16, String) {
    let mut counts: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    for o in outcomes {
        *counts.entry(o.as_str()).or_default() += 1;
    }
    let (winner, count) = counts
        .into_iter()
        .max_by_key(|(_, c)| *c)
        .map(|(k, c)| (k.to_string(), c))
        .unwrap_or_else(|| (outcomes[0].clone(), 1));
    if count == outcomes.len() {
        (
            winner,
            9500,
            format!("{base_reasoning}; quorum={count}/{}", outcomes.len()),
        )
    } else {
        (
            winner,
            0,
            format!(
                "{base_reasoning}; CONFLICT quorum={count}/{} — escalate DAO_REQUIRED",
                outcomes.len()
            ),
        )
    }
}

/// Earliest release matching `def`. With a window, only releases published inside it count.
pub(crate) fn matching_release(
    def: &ResolverDefinition,
    evidence: &[SourceEvidence],
    window: Option<Window>,
) -> Option<(String, Option<DateTime<Utc>>)> {
    let ResolverSpec::ReleasePublished { tag_predicate, .. } = &def.spec else {
        return None;
    };
    evidence
        .iter()
        .filter_map(|e| e.payload.get("releases")?.as_array())
        .flatten()
        .filter_map(|r| {
            let tag = r.get("tag_name")?.as_str()?;
            let at = r
                .get("published_at")
                .and_then(|v| v.as_str())
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                .map(|at| at.with_timezone(&Utc));
            let in_window = match (window, at) {
                (None, _) => true,
                (Some((from, to)), Some(at)) => at > from && at <= to,
                (Some(_), None) => false,
            };
            let matches = !tag.is_empty() && tag.contains(tag_predicate.as_str());
            (matches && in_window).then(|| (tag.to_string(), at))
        })
        .min_by_key(|(_, at)| *at)
}

fn evaluate_release(
    def: &ResolverDefinition,
    evidence: &[SourceEvidence],
    window: Option<Window>,
) -> anyhow::Result<ResolutionDraft> {
    let ResolverSpec::ReleasePublished { tag_predicate, .. } = &def.spec else {
        anyhow::bail!("expected ReleasePublished spec");
    };
    let urls: Vec<String> = evidence.iter().map(|e| e.source_url.clone()).collect();
    let release = matching_release(def, evidence, window);
    let matched = release.is_some();
    let tag = release.map(|(tag, _)| tag).unwrap_or_default();
    let yes = def
        .betting_options
        .first()
        .cloned()
        .unwrap_or_else(|| "Yes".to_string());
    let no = def
        .betting_options
        .get(1)
        .cloned()
        .unwrap_or_else(|| "No".to_string());
    Ok(ResolutionDraft {
        outcome_label: Some(if matched { yes } else { no }),
        confidence_bps: if matched { 9000 } else { 8000 },
        reasoning: format!("release tag '{tag}' vs predicate '{tag_predicate}'"),
        evidence_urls: urls,
    })
}

fn evaluate_event(
    def: &ResolverDefinition,
    evidence: &[SourceEvidence],
) -> anyhow::Result<ResolutionDraft> {
    let ResolverSpec::EventOccurrence {
        match_predicate, ..
    } = &def.spec
    else {
        anyhow::bail!("expected EventOccurrence spec");
    };
    let urls: Vec<String> = evidence.iter().map(|e| e.source_url.clone()).collect();
    let matched = evidence.iter().any(|ev| {
        // Direct RSS fetch returns an array of event objects.
        if let Some(arr) = ev.payload.as_array() {
            return arr.iter().any(|item| {
                let title = item.get("title").and_then(|v| v.as_str()).unwrap_or("");
                let summary = item.get("summary").and_then(|v| v.as_str()).unwrap_or("");
                format!("{title} {summary}")
                    .to_lowercase()
                    .contains(&match_predicate.to_lowercase())
            });
        }
        let title = ev
            .payload
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let summary = ev
            .payload
            .get("summary")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let blob = format!("{title} {summary}").to_lowercase();
        blob.contains(&match_predicate.to_lowercase())
    });
    if !matched {
        return Ok(ResolutionDraft {
            outcome_label: None,
            confidence_bps: 0,
            reasoning: format!("event not yet matched for predicate '{match_predicate}'"),
            evidence_urls: urls,
        });
    }
    let yes = def
        .betting_options
        .first()
        .cloned()
        .unwrap_or_else(|| "Yes".to_string());
    let _no = def
        .betting_options
        .get(1)
        .cloned()
        .unwrap_or_else(|| "No".to_string());
    Ok(ResolutionDraft {
        outcome_label: Some(yes),
        confidence_bps: 8500,
        reasoning: format!("event matched predicate '{match_predicate}'"),
        evidence_urls: urls,
    })
}

fn evaluate_custom_http(
    def: &ResolverDefinition,
    evidence: &[SourceEvidence],
) -> anyhow::Result<ResolutionDraft> {
    let ResolverSpec::CustomHttp {
        json_path,
        comparator,
        expected,
        ..
    } = &def.spec
    else {
        anyhow::bail!("expected CustomHttp spec");
    };
    let urls: Vec<String> = evidence.iter().map(|e| e.source_url.clone()).collect();
    let actual = evidence
        .first()
        .and_then(|e| json_path_value_str(&e.payload, json_path));
    let Some(actual) = actual else {
        return Ok(ResolutionDraft {
            outcome_label: None,
            confidence_bps: 0,
            reasoning: "custom http value not yet available".to_string(),
            evidence_urls: urls,
        });
    };
    let condition = match comparator {
        ComparisonOp::Eq => actual == *expected,
        ComparisonOp::Neq => actual != *expected,
        ComparisonOp::Gt => actual
            .parse::<f64>()
            .ok()
            .zip(expected.parse::<f64>().ok())
            .map(|(a, e)| a > e)
            .unwrap_or(false),
        ComparisonOp::Gte => actual
            .parse::<f64>()
            .ok()
            .zip(expected.parse::<f64>().ok())
            .map(|(a, e)| a >= e)
            .unwrap_or(false),
        ComparisonOp::Lt => actual
            .parse::<f64>()
            .ok()
            .zip(expected.parse::<f64>().ok())
            .map(|(a, e)| a < e)
            .unwrap_or(false),
        ComparisonOp::Lte => actual
            .parse::<f64>()
            .ok()
            .zip(expected.parse::<f64>().ok())
            .map(|(a, e)| a <= e)
            .unwrap_or(false),
    };
    let yes = def
        .betting_options
        .first()
        .cloned()
        .unwrap_or_else(|| "Yes".to_string());
    let no = def
        .betting_options
        .get(1)
        .cloned()
        .unwrap_or_else(|| "No".to_string());
    Ok(ResolutionDraft {
        outcome_label: Some(if condition { yes } else { no }),
        confidence_bps: 8800,
        reasoning: format!("custom http {actual} vs expected {expected} ({comparator:?})"),
        evidence_urls: urls,
    })
}

fn json_path_value(payload: &serde_json::Value, path: &str) -> Option<f64> {
    let mut current = payload;
    for part in path.split('.') {
        current = current.get(part)?;
    }
    current
        .as_f64()
        .or_else(|| current.as_str().and_then(|s| s.parse().ok()))
}

fn json_path_value_str(payload: &serde_json::Value, path: &str) -> Option<String> {
    let mut current = payload;
    for part in path.split('.') {
        current = current.get(part)?;
    }
    current
        .as_str()
        .map(|s| s.to_string())
        .or_else(|| current.as_f64().map(|f| f.to_string()))
}

pub fn is_high_confidence(confidence_bps: u64, threshold_bps: u64) -> bool {
    confidence_bps >= threshold_bps
}

pub fn on_chain_status_for_resolve(high_confidence: bool) -> i16 {
    if high_confidence {
        OnChainSpotStatus::Resolved as i16
    } else {
        OnChainSpotStatus::DaoRequired as i16
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use uuid::Uuid;

    use crate::resolver::{MaturitySchedule, ResolverDefinition, ResolverKind, ResolverSpec};

    #[test]
    fn price_threshold_yes_when_above_threshold() {
        let def = ResolverDefinition {
            id: Uuid::new_v4(),
            resolver_kind: ResolverKind::PriceThreshold,
            spec: ResolverSpec::PriceThreshold {
                asset: "bitcoin".to_string(),
                quote: "usd".to_string(),
                comparator: ComparisonOp::Gt,
                threshold: "1".to_string(),
                source_id: "coingecko".to_string(),
                json_path: "bitcoin.usd".to_string(),
                touch: false,
            },
            source_ids: vec!["coingecko".to_string()],
            betting_options: vec!["Yes".to_string(), "No".to_string()],
            maturity_schedule: MaturitySchedule {
                maturity_at: Utc::now(),
                deadline: Utc::now(),
            },
        };
        let evidence = vec![SourceEvidence {
            adapter_id: "coingecko".to_string(),
            source_url: "https://api.coingecko.com".to_string(),
            content_hash: "abc".to_string(),
            raw_response: None,
            fetched_at: Utc::now(),
            payload: serde_json::json!({ "bitcoin": { "usd": 50000.0 } }),
        }];
        let draft = evaluate_definition(&def, &evidence, None).unwrap();
        assert_eq!(draft.outcome_label.as_deref(), Some("Yes"));
        assert!(draft.confidence_bps >= 9000);
    }

    #[test]
    fn price_threshold_conflict_low_confidence() {
        let def = ResolverDefinition {
            id: Uuid::new_v4(),
            resolver_kind: ResolverKind::PriceThreshold,
            spec: ResolverSpec::PriceThreshold {
                asset: "bitcoin".to_string(),
                quote: "usd".to_string(),
                comparator: ComparisonOp::Gt,
                threshold: "40000".to_string(),
                source_id: "coingecko".to_string(),
                json_path: "bitcoin.usd".to_string(),
                touch: false,
            },
            source_ids: vec!["coingecko".to_string(), "coinbase".to_string()],
            betting_options: vec!["Yes".to_string(), "No".to_string()],
            maturity_schedule: MaturitySchedule {
                maturity_at: Utc::now(),
                deadline: Utc::now(),
            },
        };
        let evidence = vec![
            SourceEvidence {
                adapter_id: "coingecko".to_string(),
                source_url: "https://api.coingecko.com".to_string(),
                content_hash: "a".to_string(),
                raw_response: None,
                fetched_at: Utc::now(),
                payload: serde_json::json!({ "bitcoin": { "usd": 50000.0 } }),
            },
            SourceEvidence {
                adapter_id: "coinbase".to_string(),
                source_url: "https://api.coinbase.com".to_string(),
                content_hash: "b".to_string(),
                raw_response: None,
                fetched_at: Utc::now(),
                payload: serde_json::json!({ "bitcoin": { "usd": 10000.0 } }),
            },
        ];
        let draft = evaluate_definition(&def, &evidence, None).unwrap();
        assert!(draft.outcome_label.is_some());
        assert_eq!(draft.confidence_bps, 0);
        assert!(draft.reasoning.contains("CONFLICT"));
        assert!(!is_high_confidence(draft.confidence_bps as u64, 7000));
    }

    #[test]
    fn confidence_threshold_mapping() {
        assert!(is_high_confidence(9500, 7000));
        assert!(!is_high_confidence(6500, 7000));
        assert_eq!(on_chain_status_for_resolve(true), 3);
        assert_eq!(on_chain_status_for_resolve(false), 2);
    }
}
