use crate::handlers::is_orderbook_tx;
use crate::models::orderbook::order::{OrderCanceled, OrderModified};
use crate::models::orderbook::order_info::{OrderExpired, OrderPlaced};
use crate::traits::MoveStruct;
use crate::OrderbookEnv;
use async_trait::async_trait;
use diesel_async::RunQueryDsl;
use myso_indexer_alt_framework::pipeline::Processor;
use myso_indexer_alt_framework::postgres::handler::Handler;
use myso_indexer_alt_framework::postgres::Connection;
use myso_indexer_alt_framework::types::full_checkpoint_content::Checkpoint;
use myso_indexer_alt_orderbook_schema::models::{OrderUpdate, OrderUpdateStatus};
use myso_indexer_alt_orderbook_schema::schema::order_updates;
use myso_types::transaction::TransactionDataAPI;
use std::sync::Arc;
use tracing::debug;

type TransactionMetadata = (String, u64, u64, String, String);

pub struct OrderUpdateHandler {
    env: OrderbookEnv,
}

impl OrderUpdateHandler {
    pub fn new(env: OrderbookEnv) -> Self {
        Self { env }
    }
}

#[async_trait]
impl Processor for OrderUpdateHandler {
    const NAME: &'static str = "order_update";
    type Value = OrderUpdate;

    async fn process(&self, checkpoint: &Arc<Checkpoint>) -> anyhow::Result<Vec<Self::Value>> {
        let mut results = vec![];

        for tx in &checkpoint.transactions {
            if !is_orderbook_tx(tx, &checkpoint.object_set, self.env) {
                continue;
            }
            let Some(events) = &tx.events else {
                continue;
            };

            let metadata = (
                tx.transaction.sender().to_string(),
                checkpoint.summary.sequence_number,
                checkpoint.summary.timestamp_ms,
                tx.transaction.digest().to_string(),
                String::new(),
            );

            for (index, ev) in events.data.iter().enumerate() {
                let mut metadata = metadata.clone();
                metadata.4 = ev.package_id.to_string();
                if OrderPlaced::matches_event_type(&ev.type_, self.env) {
                    let event = bcs::from_bytes(&ev.contents)?;
                    results.push(process_order_placed(event, metadata.clone(), index));
                    debug!("Observed Orderbook Order Placed {:?}", tx);
                } else if OrderModified::matches_event_type(&ev.type_, self.env) {
                    let event = bcs::from_bytes(&ev.contents)?;
                    results.push(process_order_modified(event, metadata.clone(), index));
                    debug!("Observed Orderbook Order Modified {:?}", tx);
                } else if OrderCanceled::matches_event_type(&ev.type_, self.env) {
                    let event = bcs::from_bytes(&ev.contents)?;
                    results.push(process_order_canceled(event, metadata.clone(), index));
                    debug!("Observed Orderbook Order Canceled {:?}", tx);
                } else if OrderExpired::matches_event_type(&ev.type_, self.env) {
                    let event = bcs::from_bytes(&ev.contents)?;
                    results.push(process_order_expired(event, metadata.clone(), index));
                    debug!("Observed Orderbook Order Expired {:?}", tx);
                }
            }
        }
        Ok(results)
    }
}

#[async_trait]
impl Handler for OrderUpdateHandler {
    async fn commit<'a>(
        values: &[Self::Value],
        conn: &mut Connection<'a>,
    ) -> anyhow::Result<usize> {
        Ok(diesel::insert_into(order_updates::table)
            .values(values)
            .on_conflict_do_nothing()
            .execute(conn)
            .await?)
    }
}

fn process_order_placed(
    order_placed: OrderPlaced,
    (sender, checkpoint, checkpoint_timestamp_ms, digest, package): TransactionMetadata,
    event_index: usize,
) -> OrderUpdate {
    let event_digest = format!("{digest}{event_index}");
    OrderUpdate {
        event_digest,
        digest,
        sender,
        checkpoint: checkpoint as i64,
        checkpoint_timestamp_ms: checkpoint_timestamp_ms as i64,
        package,
        status: OrderUpdateStatus::Placed,
        pool_id: order_placed.pool_id.to_string(),
        order_id: order_placed.order_id.to_string(),
        client_order_id: order_placed.client_order_id as i64,
        price: order_placed.price as i64,
        is_bid: order_placed.is_bid,
        onchain_timestamp: order_placed.timestamp as i64,
        original_quantity: order_placed.placed_quantity as i64,
        quantity: order_placed.placed_quantity as i64,
        filled_quantity: 0,
        trader: order_placed.trader.to_canonical_string(true),
        balance_manager_id: order_placed.balance_manager_id.to_string(),
        fee_is_myso: Some(order_placed.fee_is_myso),
    }
}

fn process_order_modified(
    order_modified: OrderModified,
    (sender, checkpoint, checkpoint_timestamp_ms, digest, package): TransactionMetadata,
    event_index: usize,
) -> OrderUpdate {
    let event_digest = format!("{digest}{event_index}");
    OrderUpdate {
        digest,
        event_digest,
        sender,
        checkpoint: checkpoint as i64,
        checkpoint_timestamp_ms: checkpoint_timestamp_ms as i64,
        package,
        status: OrderUpdateStatus::Modified,
        pool_id: order_modified.pool_id.to_string(),
        order_id: order_modified.order_id.to_string(),
        client_order_id: order_modified.client_order_id as i64,
        price: order_modified.price as i64,
        is_bid: order_modified.is_bid,
        onchain_timestamp: order_modified.timestamp as i64,
        original_quantity: order_modified.previous_quantity as i64,
        quantity: order_modified.new_quantity as i64,
        filled_quantity: order_modified.filled_quantity as i64,
        trader: order_modified.trader.to_canonical_string(true),
        balance_manager_id: order_modified.balance_manager_id.to_string(),
        fee_is_myso: None,
    }
}

fn process_order_canceled(
    order_canceled: OrderCanceled,
    (sender, checkpoint, checkpoint_timestamp_ms, digest, package): TransactionMetadata,
    event_index: usize,
) -> OrderUpdate {
    let event_digest = format!("{digest}{event_index}");
    OrderUpdate {
        digest,
        event_digest,
        sender,
        checkpoint: checkpoint as i64,
        checkpoint_timestamp_ms: checkpoint_timestamp_ms as i64,
        package,
        status: OrderUpdateStatus::Canceled,
        pool_id: order_canceled.pool_id.to_string(),
        order_id: order_canceled.order_id.to_string(),
        client_order_id: order_canceled.client_order_id as i64,
        price: order_canceled.price as i64,
        is_bid: order_canceled.is_bid,
        onchain_timestamp: order_canceled.timestamp as i64,
        original_quantity: order_canceled.original_quantity as i64,
        quantity: order_canceled.base_asset_quantity_canceled as i64,
        filled_quantity: (order_canceled.original_quantity
            - order_canceled.base_asset_quantity_canceled) as i64,
        trader: order_canceled.trader.to_canonical_string(true),
        balance_manager_id: order_canceled.balance_manager_id.to_string(),
        fee_is_myso: None,
    }
}

fn process_order_expired(
    order_expired: OrderExpired,
    (sender, checkpoint, checkpoint_timestamp_ms, digest, package): TransactionMetadata,
    event_index: usize,
) -> OrderUpdate {
    let event_digest = format!("{digest}{event_index}");
    OrderUpdate {
        digest,
        event_digest,
        sender,
        checkpoint: checkpoint as i64,
        checkpoint_timestamp_ms: checkpoint_timestamp_ms as i64,
        package,
        status: OrderUpdateStatus::Expired,
        pool_id: order_expired.pool_id.to_string(),
        order_id: order_expired.order_id.to_string(),
        client_order_id: order_expired.client_order_id as i64,
        price: order_expired.price as i64,
        is_bid: order_expired.is_bid,
        onchain_timestamp: order_expired.timestamp as i64,
        original_quantity: order_expired.original_quantity as i64,
        quantity: order_expired.base_asset_quantity_canceled as i64,
        filled_quantity: (order_expired.original_quantity
            - order_expired.base_asset_quantity_canceled) as i64,
        trader: order_expired.trader.to_canonical_string(true),
        balance_manager_id: order_expired.balance_manager_id.to_string(),
        fee_is_myso: None,
    }
}
