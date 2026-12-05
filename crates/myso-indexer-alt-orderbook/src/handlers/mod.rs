use crate::OrderbookEnv;
use myso_indexer_alt_framework::types::full_checkpoint_content::{
    Checkpoint, ExecutedTransaction, ObjectSet,
};
use myso_types::effects::TransactionEffectsAPI;
use myso_types::transaction::{Command, TransactionDataAPI};
use std::sync::Arc;

/// Warn once per matching transaction when `myso start` + `OrderbookEnv::Local` ingests a
/// checkpoint where an orderbook-related tx has no decoded events (handlers skip silently).
pub(crate) fn warn_local_orderbook_tx_missing_events(
    env: OrderbookEnv,
    tx: &ExecutedTransaction,
    object_set: &ObjectSet,
) {
    if env != OrderbookEnv::Local {
        return;
    }
    if !is_orderbook_tx(tx, object_set, env) || tx.events.is_some() {
        return;
    }
    tracing::warn!(
        target: "orderbook_indexer",
        digest = %tx.transaction.digest(),
        "orderbook-related transaction has no events in checkpoint; orderbook indexer handlers skip it"
    );
}

/// Captures common transaction metadata for event processing.
/// Used by the `define_handler!` macro to avoid repetitive field extraction.
pub struct EventMeta {
    digest: Arc<str>,
    sender: Arc<str>,
    checkpoint: i64,
    checkpoint_timestamp_ms: i64,
    package: Arc<str>,
    event_index: usize,
}

impl EventMeta {
    pub fn from_checkpoint_tx(checkpoint: &Checkpoint, tx: &ExecutedTransaction) -> Self {
        Self {
            digest: tx.effects.transaction_digest().to_string().into(),
            sender: tx.transaction.sender().to_string().into(),
            checkpoint: checkpoint.summary.sequence_number as i64,
            checkpoint_timestamp_ms: checkpoint.summary.timestamp_ms as i64,
            package: "".into(),
            event_index: 0,
        }
    }

    pub fn with_event(&self, index: usize, event: &myso_types::event::Event) -> Self {
        Self {
            digest: Arc::clone(&self.digest),
            sender: Arc::clone(&self.sender),
            checkpoint: self.checkpoint,
            checkpoint_timestamp_ms: self.checkpoint_timestamp_ms,
            package: event.package_id.to_string().into(),
            event_index: index,
        }
    }

    pub fn event_digest(&self) -> String {
        format!("{}{}", self.digest, self.event_index)
    }

    pub fn digest(&self) -> String {
        self.digest.to_string()
    }

    pub fn sender(&self) -> String {
        self.sender.to_string()
    }

    pub fn checkpoint(&self) -> i64 {
        self.checkpoint
    }

    pub fn checkpoint_timestamp_ms(&self) -> i64 {
        self.checkpoint_timestamp_ms
    }

    pub fn package(&self) -> String {
        self.package.to_string()
    }
}

/// Macro to generate a complete handler from minimal configuration.
///
/// This macro generates the handler struct, constructor, `Processor` impl,
/// and `Handler` impl from a declarative specification.
///
/// An optional `on_insert` function receives only the rows a commit actually inserted
/// (`ON CONFLICT DO NOTHING ... RETURNING event_digest`), so side effects such as metrics are
/// not repeated when a checkpoint is replayed.
///
/// # Example
/// ```ignore
/// define_handler! {
///     name: BalancesHandler,
///     processor_name: "balances",
///     event_type: BalanceEvent,
///     db_model: Balances,
///     table: balances,
///     map_event: |event, meta| Balances {
///         event_digest: meta.event_digest(),
///         digest: meta.digest(),
///         // ... field mappings
///     }
/// }
/// ```
#[macro_export]
macro_rules! define_handler {
    {
        name: $handler:ident,
        processor_name: $proc_name:literal,
        event_type: $event:ty,
        db_model: $model:ty,
        table: $table:ident,
        map_event: |$ev:ident, $meta:ident| $body:expr,
        on_insert: $on_insert:path
    } => {
        $crate::define_handler! {
            @processor $handler, $proc_name, $event, $model, |$ev, $meta| $body
        }

        #[async_trait::async_trait]
        impl myso_indexer_alt_framework::postgres::handler::Handler for $handler {
            async fn commit<'a>(
                values: &[Self::Value],
                conn: &mut myso_pg_db::Connection<'a>,
            ) -> anyhow::Result<usize> {
                use diesel_async::RunQueryDsl;
                use myso_indexer_alt_orderbook_schema::schema::$table;
                let inserted: Vec<String> = diesel::insert_into($table::table)
                    .values(values)
                    .on_conflict_do_nothing()
                    .returning($table::event_digest)
                    .get_results(conn)
                    .await?;
                if !inserted.is_empty() {
                    let inserted: std::collections::HashSet<&str> =
                        inserted.iter().map(String::as_str).collect();
                    let rows: Vec<&Self::Value> = values
                        .iter()
                        .filter(|v| inserted.contains(v.event_digest.as_str()))
                        .collect();
                    $on_insert(&rows);
                }
                Ok(inserted.len())
            }
        }
    };
    {
        name: $handler:ident,
        processor_name: $proc_name:literal,
        event_type: $event:ty,
        db_model: $model:ty,
        table: $table:ident,
        map_event: |$ev:ident, $meta:ident| $body:expr
    } => {
        $crate::define_handler! {
            @processor $handler, $proc_name, $event, $model, |$ev, $meta| $body
        }

        #[async_trait::async_trait]
        impl myso_indexer_alt_framework::postgres::handler::Handler for $handler {
            async fn commit<'a>(
                values: &[Self::Value],
                conn: &mut myso_pg_db::Connection<'a>,
            ) -> anyhow::Result<usize> {
                use diesel_async::RunQueryDsl;
                Ok(diesel::insert_into(myso_indexer_alt_orderbook_schema::schema::$table::table)
                    .values(values)
                    .on_conflict_do_nothing()
                    .execute(conn)
                    .await?)
            }
        }
    };
    {
        @processor $handler:ident, $proc_name:literal, $event:ty, $model:ty,
        |$ev:ident, $meta:ident| $body:expr
    } => {
        pub struct $handler {
            env: $crate::OrderbookEnv,
        }

        impl $handler {
            pub fn new(env: $crate::OrderbookEnv) -> Self {
                Self { env }
            }
        }

        #[async_trait::async_trait]
        impl myso_indexer_alt_framework::pipeline::Processor for $handler {
            const NAME: &'static str = $proc_name;
            type Value = $model;

            async fn process(
                &self,
                checkpoint: &std::sync::Arc<myso_indexer_alt_framework::types::full_checkpoint_content::Checkpoint>,
            ) -> anyhow::Result<Vec<Self::Value>> {
                use $crate::handlers::{is_orderbook_tx, EventMeta};
                use $crate::traits::MoveStruct;

                let mut results = vec![];
                for tx in &checkpoint.transactions {
                    if !is_orderbook_tx(tx, &checkpoint.object_set, self.env) {
                        continue;
                    }
                    let Some(events) = &tx.events else { continue };

                    let base_meta = EventMeta::from_checkpoint_tx(checkpoint, tx);

                    for (index, ev) in events.data.iter().enumerate() {
                        if <$event>::matches_event_type(&ev.type_, self.env) {
                            let $ev: $event = bcs::from_bytes(&ev.contents)?;
                            let $meta = base_meta.with_event(index, ev);
                            results.push($body);
                            tracing::debug!("Observed {} event", $proc_name);
                        }
                    }
                }
                Ok(results)
            }
        }
    };
}
pub mod asset_supplied_handler;
pub mod asset_withdrawn_handler;
pub mod balances_handler;
pub mod conditional_order_added_handler;
pub mod conditional_order_cancelled_handler;
pub mod conditional_order_executed_handler;
pub mod conditional_order_insufficient_funds_handler;
pub mod deposit_collateral_handler;
pub mod flash_loan_handler;
pub mod interest_params_updated_handler;
pub mod liquidation_handler;
pub mod loan_borrowed_handler;
pub mod loan_repaid_handler;
pub mod maintainer_cap_updated_handler;
pub mod maintainer_fees_withdrawn_handler;
pub mod margin_manager_created_handler;
pub mod margin_pool_config_updated_handler;
pub mod margin_pool_created_handler;
pub mod order_fill_handler;
pub mod order_update_handler;
pub mod orderbook_pool_config_updated_handler;
pub mod orderbook_pool_registered_handler;
pub mod orderbook_pool_updated_handler;
pub mod orderbook_pool_updated_registry_handler;
pub mod pause_cap_updated_handler;
pub mod pool_created_handler;
pub mod pool_price_handler;
pub mod protocol_fees_increased_handler;
pub mod protocol_fees_withdrawn_handler;
pub mod supplier_cap_minted_handler;
pub mod supply_referral_minted_handler;
pub mod taker_fee_penalty_applied_handler;
pub mod trade_params_update_handler;
pub mod unrebated_fees_accrued_handler;
pub mod withdraw_collateral_handler;

pub(crate) fn is_orderbook_tx(
    tx: &ExecutedTransaction,
    checkpoint_objects: &ObjectSet,
    env: OrderbookEnv,
) -> bool {
    let orderbook_addresses = env.package_addresses();
    let orderbook_packages = env.package_ids();

    // Check input objects against all known package versions
    let has_orderbook_input = tx.input_objects(checkpoint_objects).any(|obj| {
        obj.data
            .type_()
            .map(|t| orderbook_addresses.iter().any(|addr| t.address() == *addr))
            .unwrap_or_default()
    });

    if has_orderbook_input {
        return true;
    }

    // Check if transaction has orderbook events from any version
    if let Some(events) = &tx.events {
        let has_orderbook_event = events.data.iter().any(|event| {
            orderbook_addresses
                .iter()
                .any(|addr| event.type_.address == *addr)
        });
        if has_orderbook_event {
            return true;
        }
    }

    // Check if transaction calls a orderbook function from any version
    let txn_kind = tx.transaction.kind();
    let has_orderbook_call = txn_kind.iter_commands().any(|cmd| {
        if let Command::MoveCall(move_call) = cmd {
            orderbook_packages
                .iter()
                .any(|pkg| *pkg == move_call.package)
        } else {
            false
        }
    });

    has_orderbook_call
}
