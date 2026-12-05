use crate::models::orderbook::pool::UnrebatedFeesAccrued;
use myso_indexer_alt_orderbook_schema::models::UnrebatedFeesAccrued as UnrebatedFeesAccruedModel;

define_handler! {
    name: UnrebatedFeesAccruedHandler,
    processor_name: "unrebated_fees_accrued",
    event_type: UnrebatedFeesAccrued,
    db_model: UnrebatedFeesAccruedModel,
    table: unrebated_fees_accrued,
    map_event: |event, meta| UnrebatedFeesAccruedModel {
        event_digest: meta.event_digest(),
        digest: meta.digest(),
        sender: meta.sender(),
        checkpoint: meta.checkpoint(),
        checkpoint_timestamp_ms: meta.checkpoint_timestamp_ms(),
        package: meta.package(),
        pool_id: event.pool_id.to_string(),
        recipient: event.recipient.to_canonical_string(true),
        base_type: event.base_type.name.clone(),
        quote_type: event.quote_type.name.clone(),
        base_amount: event.base_amount.into(),
        quote_amount: event.quote_amount.into(),
        myso_amount: event.myso_amount.into(),
    },
    on_insert: crate::fee_metrics::record_treasury
}
