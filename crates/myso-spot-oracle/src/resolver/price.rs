// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

//! Settles price markets from candle history instead of the price at the moment of the check.
//!
//! Coinbase decides and Bitstamp has to agree. When they don't, the draft gets zero confidence,
//! which sends the market to the DAO.

use chrono::{DateTime, Duration, DurationRound, Utc};

use crate::resolver::{ResolutionDraft, ResolverDefinition, ResolverSpec};
use crate::review::rules::RejectReason;
use crate::sources::candles::{
    candle_url, ticker_for, Candle, CandleSize, CandleSource, HttpCandleSource, Venue,
};
use crate::sources::http_fetch::FetchedBody;
use crate::sources::SourceEvidence;
use crate::types::ComparisonOp;

/// How long after a minute ends its candle is treated as complete.
pub(crate) const SETTLE_DELAY: Duration = Duration::minutes(2);
/// Allowed difference between the two exchanges.
const VENUE_TOLERANCE: f64 = 0.0025;
/// Longer periods are scanned with hourly candles first.
const MINUTE_SCAN_LIMIT: Duration = Duration::hours(4);
/// Data ending earlier than this before the end of the period counts as an outage.
const MAX_DATA_GAP: Duration = Duration::minutes(30);
const MAX_DISPUTED_TOUCHES: usize = 10;
const HIGH_CONFIDENCE_BPS: u16 = 9500;

#[derive(Debug)]
pub(crate) struct PriceFinding {
    pub draft: ResolutionDraft,
    pub evidence: Vec<SourceEvidence>,
    /// Start of the minute in which the target was touched, when both exchanges agree.
    pub known_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone)]
struct PriceRule {
    ticker: &'static str,
    op: ComparisonOp,
    threshold: f64,
}

impl PriceRule {
    fn from_def(def: &ResolverDefinition) -> Option<Self> {
        let ResolverSpec::PriceThreshold {
            asset,
            quote,
            comparator,
            threshold,
            ..
        } = &def.spec
        else {
            return None;
        };
        let threshold: f64 = threshold.parse().ok()?;
        if !threshold.is_finite() || threshold <= 0.0 || *comparator == ComparisonOp::Neq {
            return None;
        }
        Some(Self {
            ticker: ticker_for(asset, quote)?,
            op: *comparator,
            threshold,
        })
    }

    /// Whether the price touched the target during `candle`. A positive `margin` accepts a near
    /// miss; a negative one requires going clearly past the target.
    fn touched(&self, candle: &Candle, margin: f64) -> bool {
        let up = self.threshold * (1.0 - margin);
        let down = self.threshold * (1.0 + margin);
        match self.op {
            ComparisonOp::Gt if margin == 0.0 => candle.high > up,
            ComparisonOp::Lt if margin == 0.0 => candle.low < down,
            ComparisonOp::Gt | ComparisonOp::Gte => candle.high >= up,
            ComparisonOp::Lt | ComparisonOp::Lte => candle.low <= down,
            ComparisonOp::Eq => candle.low <= down && candle.high >= up,
            ComparisonOp::Neq => false,
        }
    }

    fn met_by(&self, price: f64) -> bool {
        match self.op {
            ComparisonOp::Gt => price > self.threshold,
            ComparisonOp::Gte => price >= self.threshold,
            ComparisonOp::Lt => price < self.threshold,
            ComparisonOp::Lte => price <= self.threshold,
            ComparisonOp::Eq => (price - self.threshold).abs() < f64::EPSILON,
            ComparisonOp::Neq => false,
        }
    }
}

/// Whether `def` is a price market we have candle history for.
pub(crate) fn has_history(def: &ResolverDefinition) -> bool {
    PriceRule::from_def(def).is_some()
}

/// Why a "hits $X" market must not open, if there is a reason. Other markets always pass.
pub(crate) async fn reject_touch_market(
    def: &ResolverDefinition,
) -> anyhow::Result<Option<RejectReason>> {
    if !crate::resolver::early::is_touch(def) {
        return Ok(None);
    }
    let Some(rule) = PriceRule::from_def(def) else {
        return Ok(Some(RejectReason::NoPriceHistory));
    };
    let to = floor(Utc::now(), Duration::minutes(1));
    let recent = HttpCandleSource::new()
        .candles(
            Venue::Coinbase,
            rule.ticker,
            CandleSize::Minute,
            to - Duration::minutes(10),
            to,
        )
        .await?;
    let last = recent
        .last()
        .ok_or_else(|| anyhow::anyhow!("no recent {} price", rule.ticker))?;
    Ok(rule
        .met_by(last.close)
        .then_some(RejectReason::TargetAlreadyMet))
}

/// Full minutes between the market opening and its deadline.
pub(crate) fn market_window(
    created_at: DateTime<Utc>,
    deadline: DateTime<Utc>,
) -> (DateTime<Utc>, DateTime<Utc>) {
    let from = floor(created_at, Duration::minutes(1)) + Duration::minutes(1);
    (from, floor(deadline, Duration::minutes(1)))
}

fn floor(at: DateTime<Utc>, step: Duration) -> DateTime<Utc> {
    at.duration_trunc(step).unwrap_or(at)
}

/// Look for a touch in `[from, to)`. `final_check` also reports a touch only Bitstamp saw.
pub(crate) async fn check_touch(
    source: &dyn CandleSource,
    def: &ResolverDefinition,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    final_check: bool,
) -> anyhow::Result<PriceFinding> {
    let rule = PriceRule::from_def(def)
        .ok_or_else(|| anyhow::anyhow!("no candle history for this price market"))?;
    anyhow::ensure!(from < to, "price period is empty");

    let mut disputed: Option<(DateTime<Utc>, Vec<SourceEvidence>)> = None;
    let mut cursor = from;
    for _ in 0..MAX_DISPUTED_TOUCHES {
        if cursor >= to {
            break;
        }
        let Some(touch) = first_touch(source, Venue::Coinbase, &rule, 0.0, cursor, to).await?
        else {
            break;
        };
        // Exchanges can print the same move a few minutes apart.
        let near_from = touch.start - Duration::minutes(5);
        let near_to = touch.start + Duration::minutes(6);
        let nearby = source
            .candles(Venue::Bitstamp, rule.ticker, CandleSize::Minute, near_from, near_to)
            .await?;
        anyhow::ensure!(!nearby.is_empty(), "bitstamp has no candles around the touch");
        let evidence = vec![
            evidence_for(
                Venue::Coinbase,
                &rule,
                touch.start,
                touch.start + Duration::minutes(1),
                &[touch],
            ),
            evidence_for(Venue::Bitstamp, &rule, near_from, near_to, &nearby),
        ];
        if nearby.iter().any(|c| rule.touched(c, VENUE_TOLERANCE)) {
            return Ok(PriceFinding {
                draft: draft(
                    def,
                    true,
                    HIGH_CONFIDENCE_BPS,
                    format!(
                        "{}/USD touched {} at {} on Coinbase, confirmed by Bitstamp",
                        rule.ticker, rule.threshold, touch.start
                    ),
                    &evidence,
                ),
                evidence,
                known_at: Some(touch.start),
            });
        }
        disputed.get_or_insert((touch.start, evidence));
        cursor = touch.start + Duration::minutes(1);
    }

    if disputed.is_none() && final_check {
        let only_bitstamp =
            first_touch(source, Venue::Bitstamp, &rule, -VENUE_TOLERANCE, from, to).await?;
        if let Some(touch) = only_bitstamp {
            let end = touch.start + Duration::minutes(1);
            let evidence = vec![evidence_for(Venue::Bitstamp, &rule, touch.start, end, &[touch])];
            disputed = Some((touch.start, evidence));
        }
    }

    if let Some((at, evidence)) = disputed {
        return Ok(PriceFinding {
            draft: draft(
                def,
                true,
                0,
                format!(
                    "Coinbase and Bitstamp disagree on whether {}/USD touched {} at {at}",
                    rule.ticker, rule.threshold
                ),
                &evidence,
            ),
            evidence,
            known_at: None,
        });
    }

    let evidence = vec![evidence_for(Venue::Coinbase, &rule, from, to, &[])];
    Ok(PriceFinding {
        draft: draft(
            def,
            false,
            HIGH_CONFIDENCE_BPS,
            format!(
                "{}/USD did not touch {} between {from} and {to}",
                rule.ticker, rule.threshold
            ),
            &evidence,
        ),
        evidence,
        known_at: None,
    })
}

/// Settle "the price at the deadline" from the last full minute before it.
pub(crate) async fn check_close(
    source: &dyn CandleSource,
    def: &ResolverDefinition,
) -> anyhow::Result<PriceFinding> {
    let rule = PriceRule::from_def(def)
        .ok_or_else(|| anyhow::anyhow!("no candle history for this price market"))?;
    let to = floor(def.maturity_schedule.deadline, Duration::minutes(1));
    let from = to - Duration::minutes(10);

    let mut evidence = Vec::new();
    let mut closes = Vec::new();
    for venue in [Venue::Coinbase, Venue::Bitstamp] {
        let candles = source
            .candles(venue, rule.ticker, CandleSize::Minute, from, to)
            .await?;
        let last = *candles
            .last()
            .ok_or_else(|| anyhow::anyhow!("{venue:?} has no price at the deadline"))?;
        evidence.push(evidence_for(venue, &rule, from, to, &[last]));
        closes.push(last.close);
    }
    let (coinbase, bitstamp) = (closes[0], closes[1]);
    let met = rule.met_by(coinbase);
    let agree = met == rule.met_by(bitstamp);
    Ok(PriceFinding {
        draft: draft(
            def,
            met,
            if agree { HIGH_CONFIDENCE_BPS } else { 0 },
            format!(
                "{}/USD at {to}: Coinbase {coinbase}, Bitstamp {bitstamp}, target {:?} {}",
                rule.ticker, rule.op, rule.threshold
            ),
            &evidence,
        ),
        evidence,
        known_at: None,
    })
}

/// First minute in `[from, to)` that touches the target.
async fn first_touch(
    source: &dyn CandleSource,
    venue: Venue,
    rule: &PriceRule,
    margin: f64,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> anyhow::Result<Option<Candle>> {
    let mut last_end = None;
    for (size, start, end) in scan_plan(from, to) {
        let candles = source.candles(venue, rule.ticker, size, start, end).await?;
        if let Some(hit) = candles.iter().find(|c| rule.touched(c, margin)) {
            if size == CandleSize::Minute {
                return Ok(Some(*hit));
            }
            let minutes = source
                .candles(
                    venue,
                    rule.ticker,
                    CandleSize::Minute,
                    hit.start,
                    hit.start + Duration::hours(1),
                )
                .await?;
            let minute = minutes.into_iter().find(|c| rule.touched(c, margin));
            return minute.map(Some).ok_or_else(|| {
                anyhow::anyhow!("{venue:?} hourly and minute candles disagree at {}", hit.start)
            });
        }
        if let Some(last) = candles.last() {
            last_end = Some(last.start + Duration::seconds(size.secs()));
        }
    }
    // An outage must not look like "never touched".
    match last_end {
        Some(end) if end + MAX_DATA_GAP >= to => Ok(None),
        _ => anyhow::bail!("{venue:?} candles are missing before {to}"),
    }
}

/// Minutes for short periods; otherwise whole hours, with minutes at both ends.
fn scan_plan(
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Vec<(CandleSize, DateTime<Utc>, DateTime<Utc>)> {
    if to - from <= MINUTE_SCAN_LIMIT {
        return vec![(CandleSize::Minute, from, to)];
    }
    let hour = Duration::hours(1);
    let mut first = floor(from, hour);
    if first < from {
        first += hour;
    }
    let last = floor(to, hour);
    [
        (CandleSize::Minute, from, first),
        (CandleSize::Hour, first, last),
        (CandleSize::Minute, last, to),
    ]
    .into_iter()
    .filter(|(_, start, end)| start < end)
    .collect()
}

fn draft(
    def: &ResolverDefinition,
    yes: bool,
    confidence_bps: u16,
    reasoning: String,
    evidence: &[SourceEvidence],
) -> ResolutionDraft {
    let (index, fallback) = if yes { (0, "Yes") } else { (1, "No") };
    ResolutionDraft {
        outcome_label: Some(
            def.betting_options
                .get(index)
                .cloned()
                .unwrap_or_else(|| fallback.to_string()),
        ),
        confidence_bps,
        reasoning,
        evidence_urls: evidence.iter().map(|e| e.source_url.clone()).collect(),
    }
}

fn evidence_for(
    venue: Venue,
    rule: &PriceRule,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    candles: &[Candle],
) -> SourceEvidence {
    let size = if to - from <= MINUTE_SCAN_LIMIT {
        CandleSize::Minute
    } else {
        CandleSize::Hour
    };
    let url = candle_url(venue, rule.ticker, size, from, to);
    let payload = serde_json::json!({
        "ticker": rule.ticker,
        "threshold": rule.threshold,
        "from": from.to_rfc3339(),
        "to": to.to_rfc3339(),
        "candles": candles.iter().map(|c| serde_json::json!({
            "start": c.start.to_rfc3339(),
            "low": c.low,
            "high": c.high,
            "close": c.close,
        })).collect::<Vec<_>>(),
    });
    let content_hash = FetchedBody::new(url.clone(), payload.to_string()).content_hash;
    SourceEvidence {
        adapter_id: match venue {
            Venue::Coinbase => "coinbase_candles",
            Venue::Bitstamp => "bitstamp_candles",
        }
        .to_string(),
        source_url: url,
        content_hash,
        raw_response: None,
        fetched_at: Utc::now(),
        payload,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use chrono::TimeZone;

    use crate::resolver::{MaturitySchedule, ResolverKind};

    /// Flat price at 100 with spikes at chosen minutes.
    struct FakeSource {
        coinbase: Vec<(DateTime<Utc>, f64)>,
        bitstamp: Vec<(DateTime<Utc>, f64)>,
        data_ends: Option<DateTime<Utc>>,
    }

    #[async_trait]
    impl CandleSource for FakeSource {
        async fn candles(
            &self,
            venue: Venue,
            _ticker: &str,
            size: CandleSize,
            from: DateTime<Utc>,
            to: DateTime<Utc>,
        ) -> anyhow::Result<Vec<Candle>> {
            let spikes = match venue {
                Venue::Coinbase => &self.coinbase,
                Venue::Bitstamp => &self.bitstamp,
            };
            let step = Duration::seconds(size.secs());
            let mut out = Vec::new();
            let mut start = from;
            while start < to && self.data_ends.is_none_or(|end| start < end) {
                let high = spikes
                    .iter()
                    .filter(|(at, _)| *at >= start && *at < start + step)
                    .map(|(_, price)| *price)
                    .fold(100.0, f64::max);
                out.push(Candle {
                    start,
                    low: 100.0,
                    high,
                    close: 100.0,
                });
                start += step;
            }
            Ok(out)
        }
    }

    fn at(day: u32, hour: u32, minute: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, day, hour, minute, 0).unwrap()
    }

    fn fake(coinbase: &[(DateTime<Utc>, f64)], bitstamp: &[(DateTime<Utc>, f64)]) -> FakeSource {
        FakeSource {
            coinbase: coinbase.to_vec(),
            bitstamp: bitstamp.to_vec(),
            data_ends: None,
        }
    }

    fn def(threshold: &str) -> ResolverDefinition {
        ResolverDefinition {
            id: uuid::Uuid::new_v4(),
            resolver_kind: ResolverKind::PriceThreshold,
            spec: ResolverSpec::PriceThreshold {
                asset: "bitcoin".to_string(),
                quote: "usd".to_string(),
                comparator: ComparisonOp::Gte,
                threshold: threshold.to_string(),
                source_id: "coinbase".to_string(),
                json_path: "bitcoin.usd".to_string(),
                touch: true,
            },
            source_ids: vec![],
            betting_options: vec!["Yes".to_string(), "No".to_string()],
            maturity_schedule: MaturitySchedule {
                maturity_at: at(3, 0, 0),
                deadline: at(3, 0, 0),
            },
        }
    }

    #[tokio::test]
    async fn one_minute_spike_is_found_in_a_long_period() {
        let spike = at(2, 7, 23);
        let source = fake(&[(spike, 111.0)], &[(spike, 110.5)]);
        let found = check_touch(&source, &def("110"), at(1, 0, 10), at(3, 0, 0), true)
            .await
            .unwrap();
        assert_eq!(found.known_at, Some(spike));
        assert_eq!(found.draft.outcome_label.as_deref(), Some("Yes"));
        assert_eq!(found.draft.confidence_bps, HIGH_CONFIDENCE_BPS);
    }

    #[tokio::test]
    async fn unconfirmed_spike_goes_to_the_dao() {
        let source = fake(&[(at(2, 7, 23), 111.0)], &[]);
        let found = check_touch(&source, &def("110"), at(1, 0, 0), at(3, 0, 0), true)
            .await
            .unwrap();
        assert_eq!(found.known_at, None);
        assert_eq!(found.draft.confidence_bps, 0);
    }

    #[tokio::test]
    async fn later_confirmed_touch_beats_an_earlier_disputed_one() {
        let real = at(2, 9, 0);
        let source = fake(&[(at(1, 5, 0), 111.0), (real, 112.0)], &[(real, 112.0)]);
        let found = check_touch(&source, &def("110"), at(1, 0, 0), at(3, 0, 0), true)
            .await
            .unwrap();
        assert_eq!(found.known_at, Some(real));
    }

    #[tokio::test]
    async fn bitstamp_only_touch_is_disputed_at_the_final_check() {
        let source = fake(&[], &[(at(2, 7, 23), 115.0)]);
        let (from, to) = (at(1, 0, 0), at(3, 0, 0));
        let last = check_touch(&source, &def("110"), from, to, true).await.unwrap();
        assert_eq!(last.draft.confidence_bps, 0);
        let early = check_touch(&source, &def("110"), from, to, false).await.unwrap();
        assert_eq!(early.draft.outcome_label.as_deref(), Some("No"));
    }

    #[tokio::test]
    async fn no_touch_settles_no_but_an_outage_is_an_error() {
        let (from, to) = (at(1, 0, 0), at(3, 0, 0));
        let mut source = fake(&[], &[]);
        let found = check_touch(&source, &def("110"), from, to, true).await.unwrap();
        assert_eq!(found.draft.outcome_label.as_deref(), Some("No"));
        assert_eq!(found.draft.confidence_bps, HIGH_CONFIDENCE_BPS);

        source.data_ends = Some(at(2, 12, 0));
        assert!(check_touch(&source, &def("110"), from, to, true).await.is_err());
    }

    #[tokio::test]
    async fn close_uses_the_price_at_the_deadline() {
        // The spike does not count: only the closing price does.
        let source = fake(&[(at(2, 23, 59), 120.0)], &[]);
        let found = check_close(&source, &def("110")).await.unwrap();
        assert_eq!(found.draft.outcome_label.as_deref(), Some("No"));
        assert_eq!(found.draft.confidence_bps, HIGH_CONFIDENCE_BPS);
    }

    #[test]
    fn window_only_covers_full_minutes_of_the_market() {
        let created = at(1, 0, 0) + Duration::seconds(30);
        let (from, to) = market_window(created, at(3, 0, 0) + Duration::seconds(10));
        assert_eq!((from, to), (at(1, 0, 1), at(3, 0, 0)));
    }
}
