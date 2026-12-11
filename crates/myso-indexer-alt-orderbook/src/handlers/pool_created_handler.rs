use crate::handlers::{is_orderbook_tx, warn_local_orderbook_tx_missing_events};
use crate::models::myso_framework::myso::Myso;
use crate::models::orderbook::pool::PoolCreated as PoolCreatedEvent;
use crate::traits::MoveStruct;
use crate::OrderbookEnv;
use async_trait::async_trait;
use diesel_async::RunQueryDsl;
use myso_indexer_alt_framework::pipeline::Processor;
use myso_indexer_alt_framework::postgres::handler::Handler;
use myso_indexer_alt_framework::postgres::Connection;
use myso_indexer_alt_framework::types::full_checkpoint_content::Checkpoint;
use myso_indexer_alt_orderbook_schema::models::PoolCreated;
use myso_indexer_alt_orderbook_schema::schema::pool_created;
use myso_types::transaction::TransactionDataAPI;
use std::sync::Arc;
use tracing::debug;

pub struct PoolCreatedHandler {
    env: OrderbookEnv,
}

impl PoolCreatedHandler {
    pub fn new(env: OrderbookEnv) -> Self {
        Self { env }
    }
}

#[async_trait]
impl Processor for PoolCreatedHandler {
    const NAME: &'static str = "pool_created";
    type Value = PoolCreated;

    async fn process(&self, checkpoint: &Arc<Checkpoint>) -> anyhow::Result<Vec<Self::Value>> {
        let mut results = vec![];

        for tx in &checkpoint.transactions {
            warn_local_orderbook_tx_missing_events(self.env, tx, &checkpoint.object_set);
            if !is_orderbook_tx(tx, &checkpoint.object_set, self.env) {
                continue;
            }
            let Some(events) = &tx.events else {
                continue;
            };

            let checkpoint_timestamp_ms = checkpoint.summary.timestamp_ms as i64;
            let checkpoint_seq = checkpoint.summary.sequence_number as i64;
            let digest = tx.transaction.digest();

            for (index, ev) in events.data.iter().enumerate() {
                if !PoolCreatedEvent::<Myso, Myso>::matches_event_type(&ev.type_, self.env) {
                    continue;
                }

                let event: PoolCreatedEvent<Myso, Myso> = bcs::from_bytes(&ev.contents)?;
                let data = PoolCreated {
                    digest: digest.to_string(),
                    event_digest: format!("{digest}{index}"),
                    sender: tx.transaction.sender().to_string(),
                    checkpoint: checkpoint_seq,
                    checkpoint_timestamp_ms,
                    package: ev.package_id.to_string(),
                    pool_id: event.pool_id.to_string(),
                    taker_fee: event.taker_fee as i64,
                    maker_fee: event.maker_fee as i64,
                    maker_rebate_share: event.maker_rebate_share as i64,
                    tick_size: event.tick_size as i64,
                    lot_size: event.lot_size as i64,
                    min_size: event.min_size as i64,
                    whitelisted_pool: event.whitelisted_pool,
                    treasury_address: event.treasury_address.to_canonical_string(true),
                };
                debug!("Observed Orderbook PoolCreated {:?}", data);
                results.push(data);
            }
        }
        Ok(results)
    }
}

#[async_trait]
impl Handler for PoolCreatedHandler {
    async fn commit<'a>(
        values: &[Self::Value],
        conn: &mut Connection<'a>,
    ) -> anyhow::Result<usize> {
        Ok(diesel::insert_into(pool_created::table)
            .values(values)
            .on_conflict_do_nothing()
            .execute(conn)
            .await?)
    }
}
