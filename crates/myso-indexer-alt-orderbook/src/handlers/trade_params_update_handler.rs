use crate::models::orderbook::governance::TradeParamsUpdateEvent;
use myso_indexer_alt_orderbook_schema::models::TradeParamsUpdate;

define_handler! {
    name: TradeParamsUpdateHandler,
    processor_name: "trade_params_update",
    event_type: TradeParamsUpdateEvent,
    db_model: TradeParamsUpdate,
    table: trade_params_update,
    map_event: |event, meta| TradeParamsUpdate {
        event_digest: meta.event_digest(),
        digest: meta.digest(),
        sender: meta.sender(),
        checkpoint: meta.checkpoint(),
        checkpoint_timestamp_ms: meta.checkpoint_timestamp_ms(),
        package: meta.package(),
        pool_id: event.pool_id.to_string(),
        taker_fee: event.taker_fee as i64,
        maker_fee: event.maker_fee as i64,
        maker_rebate_share: event.maker_rebate_share as i64,
    }
}
