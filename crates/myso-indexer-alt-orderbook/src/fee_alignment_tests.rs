use crate::{
    handlers::{
        order_fill_handler::OrderFillHandler, pool_created_handler::PoolCreatedHandler,
        trade_params_update_handler::TradeParamsUpdateHandler,
        unrebated_fees_accrued_handler::UnrebatedFeesAccruedHandler,
    },
    models::{orderbook::order_info::OrderFilled, TypeName},
    OrderbookEnv,
};
use diesel::{QueryDsl, SelectableHelper};
use diesel_async::RunQueryDsl;
use move_core_types::{identifier::Identifier, language_storage::StructTag};
use myso_indexer_alt_framework::{pipeline::Processor, postgres::handler::Handler};
use myso_indexer_alt_orderbook_schema::{models, schema, MIGRATIONS};
use myso_pg_db::{temp::TempDb, Db, DbArgs};
use myso_storage::blob::Blob;
use myso_types::{
    base_types::{MySoAddress, ObjectID},
    effects::TransactionEvents,
    event::Event,
    full_checkpoint_content::{Checkpoint, CheckpointData},
    transaction::{Command, ProgrammableMoveCall, ProgrammableTransaction, TransactionData},
    MYSO_SOCIAL_PACKAGE_ID, ORDERBOOK_ADDRESS, ORDERBOOK_PACKAGE_ID,
};
use std::sync::Arc;

fn event(module: &str, name: &str, contents: Vec<u8>) -> Event {
    Event {
        package_id: ORDERBOOK_PACKAGE_ID,
        transaction_module: Identifier::new(module).unwrap(),
        sender: MySoAddress::ZERO,
        type_: StructTag {
            address: ORDERBOOK_ADDRESS,
            module: Identifier::new(module).unwrap(),
            name: Identifier::new(name).unwrap(),
            type_params: vec![],
        },
        contents,
    }
}

fn checkpoint(events: Vec<Event>) -> Arc<Checkpoint> {
    let raw = Blob::from_bytes::<CheckpointData>(include_bytes!(
        "../tests/checkpoints/order_update/100000017.chk"
    ))
    .unwrap();
    let mut checkpoint: Checkpoint = raw.into();
    checkpoint.transactions.truncate(1);
    checkpoint.object_set = Default::default();
    let tx = &mut checkpoint.transactions[0];
    let call = |package, module: &str, function: &str| {
        Command::MoveCall(Box::new(ProgrammableMoveCall {
            package,
            module: module.into(),
            function: function.into(),
            type_arguments: vec![],
            arguments: vec![],
        }))
    };
    tx.transaction = TransactionData::new_programmable(
        MySoAddress::ZERO,
        vec![],
        ProgrammableTransaction {
            inputs: vec![],
            commands: vec![
                call(MYSO_SOCIAL_PACKAGE_ID, "profile", "orderbook_fee_recipient"),
                call(ORDERBOOK_PACKAGE_ID, "pool", "place_market_order"),
            ],
        },
        1_000_000,
        1000,
    );
    tx.events = Some(TransactionEvents { data: events });
    Arc::new(checkpoint)
}

#[tokio::test]
async fn wallet_first_transaction_indexes_fill_rebates_treasury_share_and_each_pools_split(
) -> anyhow::Result<()> {
    let pool = ObjectID::from_single_byte(1);
    let second_pool = ObjectID::from_single_byte(2);
    let maker = ObjectID::from_single_byte(3);
    let first_wallet = MySoAddress::from(ObjectID::from_single_byte(4));
    let new_wallet = MySoAddress::from(ObjectID::from_single_byte(5));
    let base = TypeName {
        name: "test::base::BASE".into(),
    };
    let quote = TypeName {
        name: "test::quote::QUOTE".into(),
    };
    let fill = OrderFilled {
        pool_id: pool,
        maker_order_id: 1,
        taker_order_id: 2,
        maker_client_order_id: 3,
        taker_client_order_id: 4,
        price: 1_000_000_000,
        taker_is_bid: true,
        taker_fee: 1_250,
        taker_fee_is_myso: false,
        taker_fee_asset: 1,
        maker_rebate: 875,
        maker_fee: 0,
        maker_fee_is_myso: false,
        maker_fee_asset: 2,
        base_quantity: 1_000_000,
        quote_quantity: 1_000_000,
        maker_balance_manager_id: maker,
        taker_balance_manager_id: ObjectID::from_single_byte(6),
        timestamp: 10,
    };
    let cp = checkpoint(vec![
        event("order_info", "OrderFilled", bcs::to_bytes(&fill)?),
        event(
            "pool",
            "UnrebatedFeesAccrued",
            bcs::to_bytes(&(pool, first_wallet, &base, &quote, u64::MAX, 2u64, 3u64))?,
        ),
        event(
            "pool",
            "UnrebatedFeesAccrued",
            bcs::to_bytes(&(pool, new_wallet, &base, &quote, 4u64, 5u64, 6u64))?,
        ),
        event(
            "governance",
            "TradeParamsUpdateEvent",
            bcs::to_bytes(&(pool, 100_000u64, 0u64, 600_000_000u64))?,
        ),
        event(
            "governance",
            "TradeParamsUpdateEvent",
            bcs::to_bytes(&(second_pool, 100_000u64, 0u64, 800_000_000u64))?,
        ),
    ]);
    let fills_handler = OrderFillHandler::new(OrderbookEnv::Local);
    let fee_handler = UnrebatedFeesAccruedHandler::new(OrderbookEnv::Local);
    let params_handler = TradeParamsUpdateHandler::new(OrderbookEnv::Local);
    let fills = fills_handler.process(&cp).await?;
    let fees = fee_handler.process(&cp).await?;
    let params = params_handler.process(&cp).await?;
    assert_eq!(fills.len(), 1);
    assert_eq!(fills[0].maker_rebate, 875);
    assert_eq!(fills[0].taker_fee, 1_250);
    assert_eq!(fills[0].maker_balance_manager_id, maker.to_string());
    assert_eq!(fees.len(), 2);
    assert_eq!(fees[0].recipient, first_wallet.to_string());
    assert_eq!(fees[1].recipient, new_wallet.to_string());
    assert_eq!(params.len(), 2);
    assert_eq!(params[0].pool_id, pool.to_string());
    assert_eq!(params[1].pool_id, second_pool.to_string());
    assert_eq!(params[0].maker_rebate_share, 600_000_000);
    assert_eq!(params[1].maker_rebate_share, 800_000_000);
    for package in fills
        .iter()
        .map(|x| &x.package)
        .chain(fees.iter().map(|x| &x.package))
        .chain(params.iter().map(|x| &x.package))
    {
        assert_eq!(*package, ORDERBOOK_PACKAGE_ID.to_string());
    }

    let temporary_database = TempDb::new()?;
    let db = Db::for_write(
        temporary_database.database().url().clone(),
        DbArgs::default(),
    )
    .await?;
    db.run_migrations(Some(&MIGRATIONS)).await?;
    let mut conn = db.connect().await?;
    assert_eq!(OrderFillHandler::commit(&fills, &mut conn).await?, 1);
    assert_eq!(
        UnrebatedFeesAccruedHandler::commit(&fees, &mut conn).await?,
        2
    );
    assert_eq!(
        TradeParamsUpdateHandler::commit(&params, &mut conn).await?,
        2
    );
    assert_eq!(
        UnrebatedFeesAccruedHandler::commit(&fees, &mut conn).await?,
        0
    );
    let stored = schema::order_fills::table
        .select(models::OrderFill::as_select())
        .load::<models::OrderFill>(&mut conn)
        .await?;
    assert_eq!(stored[0].maker_rebate, 875);
    let stored = schema::unrebated_fees_accrued::table
        .select(models::UnrebatedFeesAccrued::as_select())
        .load::<models::UnrebatedFeesAccrued>(&mut conn)
        .await?;
    assert!(stored
        .iter()
        .any(|row| row.recipient == new_wallet.to_string()));
    assert!(stored
        .iter()
        .any(|row| row.base_amount.to_string() == u64::MAX.to_string()));
    Ok(())
}

#[tokio::test]
async fn pool_creation_records_initial_wallet_and_orderbook_emitter_after_social_lookup(
) -> anyhow::Result<()> {
    let pool = ObjectID::from_single_byte(1);
    let wallet = MySoAddress::from(ObjectID::from_single_byte(7));
    let mut created = event(
        "pool",
        "PoolCreated",
        bcs::to_bytes(&(
            pool,
            1_000_000u64,
            0u64,
            700_000_000u64,
            1000u64,
            1000u64,
            1000u64,
            false,
            wallet,
        ))?,
    );
    created.type_.type_params = vec![move_core_types::language_storage::TypeTag::U64; 2];
    let cp = checkpoint(vec![created]);
    let rows = PoolCreatedHandler::new(OrderbookEnv::Local)
        .process(&cp)
        .await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].treasury_address, wallet.to_string());
    assert_eq!(rows[0].maker_rebate_share, 700_000_000);
    assert_eq!(rows[0].package, ORDERBOOK_PACKAGE_ID.to_string());
    Ok(())
}
