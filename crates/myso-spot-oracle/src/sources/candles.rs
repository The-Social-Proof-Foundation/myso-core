// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

//! Historical price candles. A spot price only says where the price is now; candles also show the
//! highs and lows between two checks, so a brief spike is never missed.

use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, TimeZone, Utc};

use crate::sources::http_fetch::HttpFetchClient;

/// Coinbase returns at most 300 candles per request; Bitstamp allows more.
const MAX_CANDLES_PER_REQUEST: i64 = 300;
/// Pause between requests, to stay under the public rate limits.
const REQUEST_PACING: Duration = Duration::from_millis(120);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Candle {
    pub start: DateTime<Utc>,
    pub low: f64,
    pub high: f64,
    pub close: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Venue {
    Coinbase,
    Bitstamp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CandleSize {
    Minute,
    Hour,
}

impl CandleSize {
    pub fn secs(self) -> i64 {
        match self {
            Self::Minute => 60,
            Self::Hour => 3_600,
        }
    }
}

/// Exchange ticker for an asset we have checked candle history for on both venues.
pub fn ticker_for(asset: &str, quote: &str) -> Option<&'static str> {
    if !quote.eq_ignore_ascii_case("usd") {
        return None;
    }
    match asset.trim().to_ascii_lowercase().as_str() {
        "bitcoin" | "btc" => Some("BTC"),
        "ethereum" | "eth" | "ether" => Some("ETH"),
        _ => None,
    }
}

#[async_trait]
pub trait CandleSource: Send + Sync {
    /// Candles starting in `[from, to)`, oldest first. Exchanges leave out periods with no trades.
    async fn candles(
        &self,
        venue: Venue,
        ticker: &str,
        size: CandleSize,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
    ) -> anyhow::Result<Vec<Candle>>;
}

/// Request URL for candles starting in `[from, to)`. Also stored as evidence.
pub fn candle_url(
    venue: Venue,
    ticker: &str,
    size: CandleSize,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> String {
    let step = size.secs();
    match venue {
        Venue::Coinbase => {
            // `end` is inclusive on Coinbase.
            let last = to - chrono::Duration::seconds(1);
            format!(
                "https://api.exchange.coinbase.com/products/{ticker}-USD/candles?granularity={step}&start={}&end={}",
                from.format("%Y-%m-%dT%H:%M:%SZ"),
                last.format("%Y-%m-%dT%H:%M:%SZ"),
            )
        }
        Venue::Bitstamp => {
            let limit = ((to - from).num_seconds() + step - 1) / step;
            format!(
                "https://www.bitstamp.net/api/v2/ohlc/{}usd/?step={step}&limit={}&start={}",
                ticker.to_ascii_lowercase(),
                limit.clamp(1, 1_000),
                from.timestamp(),
            )
        }
    }
}

#[derive(Clone, Default)]
pub struct HttpCandleSource {
    client: HttpFetchClient,
}

impl HttpCandleSource {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl CandleSource for HttpCandleSource {
    async fn candles(
        &self,
        venue: Venue,
        ticker: &str,
        size: CandleSize,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
    ) -> anyhow::Result<Vec<Candle>> {
        let chunk = chrono::Duration::seconds(size.secs() * MAX_CANDLES_PER_REQUEST);
        let mut out = Vec::new();
        let mut start = from;
        while start < to {
            let end = (start + chunk).min(to);
            let url = candle_url(venue, ticker, size, start, end);
            let body = self.client.get_json(&url).await?;
            let mut page = match venue {
                Venue::Coinbase => parse_coinbase(&body)?,
                Venue::Bitstamp => parse_bitstamp(&body)?,
            };
            page.retain(|c| c.start >= start && c.start < end);
            out.append(&mut page);
            start = end;
            if start < to {
                tokio::time::sleep(REQUEST_PACING).await;
            }
        }
        out.sort_by_key(|c| c.start);
        Ok(out)
    }
}

fn candle(start_secs: i64, low: f64, high: f64, close: f64) -> anyhow::Result<Candle> {
    let valid = [low, high, close].iter().all(|p| p.is_finite() && *p > 0.0) && low <= high;
    anyhow::ensure!(valid, "candle has invalid prices");
    let start = Utc
        .timestamp_opt(start_secs, 0)
        .single()
        .ok_or_else(|| anyhow::anyhow!("candle has an invalid time"))?;
    Ok(Candle {
        start,
        low,
        high,
        close,
    })
}

/// Rows are `[time, low, high, open, close, volume]`, newest first.
fn parse_coinbase(body: &serde_json::Value) -> anyhow::Result<Vec<Candle>> {
    let rows = body
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("coinbase candles: expected an array"))?;
    rows.iter()
        .map(|row| {
            let num = |i: usize| {
                row.get(i)
                    .and_then(|v| v.as_f64())
                    .ok_or_else(|| anyhow::anyhow!("coinbase candles: malformed row"))
            };
            candle(num(0)? as i64, num(1)?, num(2)?, num(4)?)
        })
        .collect()
}

/// Rows are objects under `data.ohlc` whose values are strings.
fn parse_bitstamp(body: &serde_json::Value) -> anyhow::Result<Vec<Candle>> {
    let rows = body
        .pointer("/data/ohlc")
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow::anyhow!("bitstamp candles: missing data.ohlc"))?;
    rows.iter()
        .map(|row| {
            let num = |key: &str| {
                row.get(key)
                    .and_then(|v| v.as_str())
                    .and_then(|s| s.parse::<f64>().ok())
                    .ok_or_else(|| anyhow::anyhow!("bitstamp candles: malformed {key}"))
            };
            candle(num("timestamp")? as i64, num("low")?, num("high")?, num("close")?)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tickers_cover_names_and_symbols() {
        assert_eq!(ticker_for("bitcoin", "usd"), Some("BTC"));
        assert_eq!(ticker_for("ETH", "USD"), Some("ETH"));
        assert_eq!(ticker_for("bitcoin", "eur"), None);
        assert_eq!(ticker_for("unknowncoin", "usd"), None);
    }

    #[test]
    fn parses_coinbase_rows() {
        let body = serde_json::json!([[1_700_000_040, 99.0, 105.0, 100.0, 101.0, 3.5]]);
        let candles = parse_coinbase(&body).unwrap();
        assert_eq!(candles[0].start.timestamp(), 1_700_000_040);
        assert_eq!((candles[0].low, candles[0].high), (99.0, 105.0));
        assert_eq!(candles[0].close, 101.0);
    }

    #[test]
    fn parses_bitstamp_rows() {
        let body = serde_json::json!({"data": {"ohlc": [{
            "timestamp": "1700000040", "open": "100", "high": "105", "low": "99", "close": "101"
        }]}});
        let candles = parse_bitstamp(&body).unwrap();
        assert_eq!(candles[0].high, 105.0);
        assert_eq!(candles[0].close, 101.0);
    }

    #[test]
    fn rejects_malformed_data() {
        assert!(parse_coinbase(&serde_json::json!({"message": "NotFound"})).is_err());
        assert!(parse_coinbase(&serde_json::json!([[1, 5.0, 4.0, 4.0, 4.0, 1.0]])).is_err());
        assert!(parse_bitstamp(&serde_json::json!({"data": {}})).is_err());
    }
}
