// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

//! Reads and small steps shared by the close, resolve, refund and clean-up jobs.

use crate::blockchain::tx::{Arg, ChainClient, SPOT_MODULE};

/// Entries handled per transaction.
pub(crate) const BATCH: u64 = 50;
/// Stops a loop that isn't making progress. The job is retried and carries on from there.
const MAX_BATCHES: usize = 200;

pub(crate) async fn market_status(client: &ChainClient, market_id: &str) -> anyhow::Result<u8> {
    client
        .view_one(SPOT_MODULE, "get_status", vec![Arg::shared(market_id)?])
        .await
}

pub(crate) async fn resolution_at_ms(client: &ChainClient, market_id: &str) -> anyhow::Result<u64> {
    client
        .view_one(SPOT_MODULE, "resolution_at_ms", vec![Arg::shared(market_id)?])
        .await
}

pub(crate) async fn market_flag(
    client: &ChainClient,
    market_id: &str,
    view: &str,
) -> anyhow::Result<bool> {
    client
        .view_one(SPOT_MODULE, view, vec![Arg::shared(market_id)?])
        .await
}

pub(crate) async fn clear_late_batch(client: &ChainClient, market_id: &str) -> anyhow::Result<()> {
    client
        .submit(
            SPOT_MODULE,
            "clear_late_entries",
            vec![Arg::shared_mut(market_id)?, Arg::pure(&BATCH)?],
        )
        .await?;
    Ok(())
}

/// Resolving and refunding both abort while late bets or exits are left in an open market.
pub(crate) async fn clear_all_late_entries(
    client: &ChainClient,
    market_id: &str,
) -> anyhow::Result<()> {
    for _ in 0..MAX_BATCHES {
        if !market_flag(client, market_id, "has_late_entries").await? {
            return Ok(());
        }
        clear_late_batch(client, market_id).await?;
    }
    anyhow::bail!("late entries are still being cleared")
}
