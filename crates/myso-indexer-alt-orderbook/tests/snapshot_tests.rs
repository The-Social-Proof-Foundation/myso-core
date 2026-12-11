use bigdecimal::BigDecimal;
use chrono::NaiveDateTime;
use orderbook_indexer::handlers::asset_supplied_handler::AssetSuppliedHandler;
use orderbook_indexer::handlers::asset_withdrawn_handler::AssetWithdrawnHandler;
use orderbook_indexer::handlers::balances_handler::BalancesHandler;
use orderbook_indexer::handlers::flash_loan_handler::FlashLoanHandler;
use orderbook_indexer::handlers::interest_params_updated_handler::InterestParamsUpdatedHandler;
use orderbook_indexer::handlers::liquidation_handler::LiquidationHandler;
use orderbook_indexer::handlers::loan_borrowed_handler::LoanBorrowedHandler;
use orderbook_indexer::handlers::loan_repaid_handler::LoanRepaidHandler;
use orderbook_indexer::handlers::maintainer_cap_updated_handler::MaintainerCapUpdatedHandler;
use orderbook_indexer::handlers::maintainer_fees_withdrawn_handler::MaintainerFeesWithdrawnHandler;
use orderbook_indexer::handlers::margin_manager_created_handler::MarginManagerCreatedHandler;
use orderbook_indexer::handlers::margin_pool_config_updated_handler::MarginPoolConfigUpdatedHandler;
use orderbook_indexer::handlers::margin_pool_created_handler::MarginPoolCreatedHandler;
use orderbook_indexer::handlers::order_fill_handler::OrderFillHandler;
use orderbook_indexer::handlers::order_update_handler::OrderUpdateHandler;
use orderbook_indexer::handlers::orderbook_pool_config_updated_handler::OrderbookPoolConfigUpdatedHandler;
use orderbook_indexer::handlers::orderbook_pool_registered_handler::OrderbookPoolRegisteredHandler;
use orderbook_indexer::handlers::orderbook_pool_updated_handler::OrderbookPoolUpdatedHandler;
use orderbook_indexer::handlers::orderbook_pool_updated_registry_handler::OrderbookPoolUpdatedRegistryHandler;
use orderbook_indexer::handlers::pause_cap_updated_handler::PauseCapUpdatedHandler;
use orderbook_indexer::handlers::pool_created_handler::PoolCreatedHandler;
use orderbook_indexer::handlers::pool_price_handler::PoolPriceHandler;
use orderbook_indexer::handlers::protocol_fees_increased_handler::ProtocolFeesIncreasedHandler;
use orderbook_indexer::handlers::protocol_fees_withdrawn_handler::ProtocolFeesWithdrawnHandler;
use orderbook_indexer::handlers::supplier_cap_minted_handler::SupplierCapMintedHandler;
use orderbook_indexer::handlers::supply_referral_minted_handler::SupplyReferralMintedHandler;

// Collateral Events
use orderbook_indexer::handlers::deposit_collateral_handler::DepositCollateralHandler;
use orderbook_indexer::handlers::withdraw_collateral_handler::WithdrawCollateralHandler;

// TPSL (Take Profit / Stop Loss) Events
use orderbook_indexer::handlers::conditional_order_added_handler::ConditionalOrderAddedHandler;
use orderbook_indexer::handlers::conditional_order_cancelled_handler::ConditionalOrderCancelledHandler;
use orderbook_indexer::handlers::conditional_order_executed_handler::ConditionalOrderExecutedHandler;
use orderbook_indexer::handlers::conditional_order_insufficient_funds_handler::ConditionalOrderInsufficientFundsHandler;

use fastcrypto::hash::{HashFunction, Sha256};
use insta::assert_json_snapshot;
use move_core_types::identifier::Identifier;
use myso_indexer_alt_framework::pipeline::concurrent::Handler;
use myso_indexer_alt_framework::pipeline::Processor;
use myso_indexer_alt_framework::store::Store;
use myso_indexer_alt_orderbook_schema::MIGRATIONS;
use myso_pg_db::temp::TempDb;
use myso_pg_db::Connection;
use myso_pg_db::Db;
use myso_pg_db::DbArgs;
use myso_storage::blob::Blob;
use myso_types::full_checkpoint_content::Checkpoint;
use myso_types::full_checkpoint_content::CheckpointData;
use myso_types::{ORDERBOOK_ADDRESS, ORDERBOOK_PACKAGE_ID};
use orderbook_indexer::OrderbookEnv;
use serde_json::Value;
use sqlx::{Column, PgPool, Row, ValueRef};
use std::env;
use std::fs;
use std::path::Path;
use std::sync::Arc;

#[tokio::test]
async fn balances_test() -> Result<(), anyhow::Error> {
    let handler = BalancesHandler::new(OrderbookEnv::Mainnet);
    data_test("balances", handler, ["balances"]).await?;
    Ok(())
}

#[tokio::test]
async fn flash_loan_test() -> Result<(), anyhow::Error> {
    let handler = FlashLoanHandler::new(OrderbookEnv::Mainnet);
    data_test("flash_loans", handler, ["flashloans"]).await?;
    Ok(())
}

#[tokio::test]
async fn order_fill_test() -> Result<(), anyhow::Error> {
    let handler = OrderFillHandler::new(OrderbookEnv::Mainnet);
    data_test("order_fill", handler, ["order_fills"]).await?;
    Ok(())
}
#[tokio::test]
async fn order_update_test() -> Result<(), anyhow::Error> {
    let handler = OrderUpdateHandler::new(OrderbookEnv::Mainnet);
    data_test("order_update", handler, ["order_updates"]).await?;
    Ok(())
}

#[tokio::test]
async fn pool_price_test() -> Result<(), anyhow::Error> {
    let handler = PoolPriceHandler::new(OrderbookEnv::Mainnet);
    data_test("pool_price", handler, ["pool_prices"]).await?;
    Ok(())
}

#[tokio::test]
async fn pool_created_test() -> Result<(), anyhow::Error> {
    let handler = PoolCreatedHandler::new(OrderbookEnv::Mainnet);
    data_test("pool_created", handler, ["pool_created"]).await?;
    Ok(())
}

#[tokio::test]
async fn balances_indirect_interaction_test() -> Result<(), anyhow::Error> {
    // Test that balance events from transactions that interact with Orderbook
    // indirectly (through other protocols) are still captured
    let handler = BalancesHandler::new(OrderbookEnv::Mainnet);
    data_test("balances_indirect", handler, ["balances"]).await?;
    Ok(())
}

// Margin Manager Events Tests
#[tokio::test]
async fn margin_manager_created_test() -> Result<(), anyhow::Error> {
    let handler = MarginManagerCreatedHandler::new(OrderbookEnv::Testnet);
    data_test(
        "margin_manager_created",
        handler,
        ["margin_manager_created"],
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn loan_borrowed_test() -> Result<(), anyhow::Error> {
    let handler = LoanBorrowedHandler::new(OrderbookEnv::Testnet);
    data_test("loan_borrowed", handler, ["loan_borrowed"]).await?;
    Ok(())
}

#[tokio::test]
#[ignore] // TODO: Add checkpoint test data
async fn loan_repaid_test() -> Result<(), anyhow::Error> {
    let handler = LoanRepaidHandler::new(OrderbookEnv::Testnet);
    data_test("loan_repaid", handler, ["loan_repaid"]).await?;
    Ok(())
}

#[tokio::test]
async fn liquidation_test() -> Result<(), anyhow::Error> {
    let handler = LiquidationHandler::new(OrderbookEnv::Testnet);
    data_test("liquidation", handler, ["liquidation"]).await?;
    Ok(())
}

// Margin Pool Operations Events Tests
#[tokio::test]
async fn asset_supplied_test() -> Result<(), anyhow::Error> {
    let handler = AssetSuppliedHandler::new(OrderbookEnv::Testnet);
    data_test("asset_supplied", handler, ["asset_supplied"]).await?;
    Ok(())
}

#[tokio::test]
async fn asset_withdrawn_test() -> Result<(), anyhow::Error> {
    let handler = AssetWithdrawnHandler::new(OrderbookEnv::Testnet);
    data_test("asset_withdrawn", handler, ["asset_withdrawn"]).await?;
    Ok(())
}

// Margin Pool Admin Events Tests
#[tokio::test]
async fn margin_pool_created_test() -> Result<(), anyhow::Error> {
    let handler = MarginPoolCreatedHandler::new(OrderbookEnv::Testnet);
    data_test("margin_pool_created", handler, ["margin_pool_created"]).await?;
    Ok(())
}

#[tokio::test]
async fn orderbook_pool_updated_test() -> Result<(), anyhow::Error> {
    let handler = OrderbookPoolUpdatedHandler::new(OrderbookEnv::Testnet);
    data_test(
        "orderbook_pool_updated",
        handler,
        ["orderbook_pool_updated"],
    )
    .await?;
    Ok(())
}

#[tokio::test]
#[ignore] // TODO: Add checkpoint test data
async fn interest_params_updated_test() -> Result<(), anyhow::Error> {
    let handler = InterestParamsUpdatedHandler::new(OrderbookEnv::Testnet);
    data_test(
        "interest_params_updated",
        handler,
        ["interest_params_updated"],
    )
    .await?;
    Ok(())
}

#[tokio::test]
#[ignore] // TODO: Add checkpoint test data
async fn margin_pool_config_updated_test() -> Result<(), anyhow::Error> {
    let handler = MarginPoolConfigUpdatedHandler::new(OrderbookEnv::Testnet);
    data_test(
        "margin_pool_config_updated",
        handler,
        ["margin_pool_config_updated"],
    )
    .await?;
    Ok(())
}

// Margin Registry Events Tests
#[tokio::test]
async fn maintainer_cap_updated_test() -> Result<(), anyhow::Error> {
    let handler = MaintainerCapUpdatedHandler::new(OrderbookEnv::Testnet);
    data_test(
        "maintainer_cap_updated",
        handler,
        ["maintainer_cap_updated"],
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn orderbook_pool_registered_test() -> Result<(), anyhow::Error> {
    let handler = OrderbookPoolRegisteredHandler::new(OrderbookEnv::Testnet);
    data_test(
        "orderbook_pool_registered",
        handler,
        ["orderbook_pool_registered"],
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn orderbook_pool_updated_registry_test() -> Result<(), anyhow::Error> {
    let handler = OrderbookPoolUpdatedRegistryHandler::new(OrderbookEnv::Testnet);
    data_test(
        "orderbook_pool_updated_registry",
        handler,
        ["orderbook_pool_updated_registry"],
    )
    .await?;
    Ok(())
}

#[tokio::test]
#[ignore] // TODO: Add checkpoint test data
async fn orderbook_pool_config_updated_test() -> Result<(), anyhow::Error> {
    let handler = OrderbookPoolConfigUpdatedHandler::new(OrderbookEnv::Testnet);
    data_test(
        "orderbook_pool_config_updated",
        handler,
        ["orderbook_pool_config_updated"],
    )
    .await?;
    Ok(())
}

#[tokio::test]
#[ignore] // TODO: Add checkpoint test data - Event does not exist on testnet yet (checked all package versions)
async fn maintainer_fees_withdrawn_test() -> Result<(), anyhow::Error> {
    let handler = MaintainerFeesWithdrawnHandler::new(OrderbookEnv::Testnet);
    data_test(
        "maintainer_fees_withdrawn",
        handler,
        ["maintainer_fees_withdrawn"],
    )
    .await?;
    Ok(())
}

#[tokio::test]
#[ignore] // TODO: Add checkpoint test data - Event does not exist on testnet yet (checked all package versions)
async fn protocol_fees_withdrawn_test() -> Result<(), anyhow::Error> {
    let handler = ProtocolFeesWithdrawnHandler::new(OrderbookEnv::Testnet);
    data_test(
        "protocol_fees_withdrawn",
        handler,
        ["protocol_fees_withdrawn"],
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn supplier_cap_minted_test() -> Result<(), anyhow::Error> {
    let handler = SupplierCapMintedHandler::new(OrderbookEnv::Testnet);
    data_test("supplier_cap_minted", handler, ["supplier_cap_minted"]).await?;
    Ok(())
}

#[tokio::test]
async fn supply_referral_minted_test() -> Result<(), anyhow::Error> {
    let handler = SupplyReferralMintedHandler::new(OrderbookEnv::Testnet);
    data_test(
        "supply_referral_minted",
        handler,
        ["supply_referral_minted"],
    )
    .await?;
    Ok(())
}

#[tokio::test]
#[ignore] // TODO: Add checkpoint test data - Event does not exist on testnet yet (checked all package versions)
async fn pause_cap_updated_test() -> Result<(), anyhow::Error> {
    let handler = PauseCapUpdatedHandler::new(OrderbookEnv::Testnet);
    data_test("pause_cap_updated", handler, ["pause_cap_updated"]).await?;
    Ok(())
}

#[tokio::test]
async fn protocol_fees_increased_test() -> Result<(), anyhow::Error> {
    let handler = ProtocolFeesIncreasedHandler::new(OrderbookEnv::Testnet);
    data_test(
        "protocol_fees_increased",
        handler,
        ["protocol_fees_increased"],
    )
    .await?;
    Ok(())
}

// === Collateral Events Tests ===
// Checkpoint 234918188 - TX: GSNpevf2UcTeq3ACPMGRsvLFRRGB9w2H4KB9BR1cEYcQ
#[tokio::test]
async fn deposit_collateral_test() -> Result<(), anyhow::Error> {
    let handler = DepositCollateralHandler::new(OrderbookEnv::Mainnet);
    data_test("deposit_collateral", handler, ["collateral_events"]).await?;
    Ok(())
}

// Checkpoint 234920766 - TX: 73DkKzySTo824MBEQREnhNwXbbSpX8YEEb7qbfxxaHGG
#[tokio::test]
async fn withdraw_collateral_test() -> Result<(), anyhow::Error> {
    let handler = WithdrawCollateralHandler::new(OrderbookEnv::Mainnet);
    data_test("withdraw_collateral", handler, ["collateral_events"]).await?;
    Ok(())
}

// === TPSL (Take Profit / Stop Loss) Events Tests ===
// Checkpoint 234928955 - TX: HRj2fF9ifRA8kXipJy2g6y6UKgMFNeKvvZqfrKY2L825
#[tokio::test]
async fn conditional_order_added_test() -> Result<(), anyhow::Error> {
    let handler = ConditionalOrderAddedHandler::new(OrderbookEnv::Mainnet);
    data_test(
        "conditional_order_added",
        handler,
        ["conditional_order_events"],
    )
    .await?;
    Ok(())
}

// Checkpoint 234928968 - TX: 5QcwuLcE7jmunStKgUSCrHPpAw1WC8B9XQLPph3jrKGn
#[tokio::test]
async fn conditional_order_cancelled_test() -> Result<(), anyhow::Error> {
    let handler = ConditionalOrderCancelledHandler::new(OrderbookEnv::Mainnet);
    data_test(
        "conditional_order_cancelled",
        handler,
        ["conditional_order_events"],
    )
    .await?;
    Ok(())
}

#[tokio::test]
#[ignore] // No mainnet transactions yet - ConditionalOrderExecuted requires price trigger
async fn conditional_order_executed_test() -> Result<(), anyhow::Error> {
    let handler = ConditionalOrderExecutedHandler::new(OrderbookEnv::Mainnet);
    data_test(
        "conditional_order_executed",
        handler,
        ["conditional_order_executed"],
    )
    .await?;
    Ok(())
}

#[tokio::test]
#[ignore] // No mainnet transactions yet - ConditionalOrderInsufficientFunds requires trigger with low balance
async fn conditional_order_insufficient_funds_test() -> Result<(), anyhow::Error> {
    let handler = ConditionalOrderInsufficientFundsHandler::new(OrderbookEnv::Mainnet);
    data_test(
        "conditional_order_insufficient_funds",
        handler,
        ["conditional_order_insufficient_funds"],
    )
    .await?;
    Ok(())
}

async fn data_test<H, I>(
    test_name: &str,
    handler: H,
    tables_to_check: I,
) -> Result<(), anyhow::Error>
where
    I: IntoIterator<Item = &'static str>,
    H: Processor,
    H: Handler<Batch = Vec<<H as Processor>::Value>>,
    for<'a> H::Store: Store<Connection<'a> = Connection<'a>>,
{
    // Set up database URL based on environment
    // IMPORTANT: Keep temp_db in scope for the entire test, otherwise it gets cleaned up
    let (temp_db_opt, url) =
        if env::var("USE_REAL_DB").unwrap_or_else(|_| "false".to_string()) == "true" {
            // Use REAL PostgreSQL database - DATABASE_URL must be provided
            let database_url = env::var("DATABASE_URL")
                .expect("DATABASE_URL environment variable must be set when USE_REAL_DB=true");
            (None, database_url)
        } else {
            // Use MOCK database (existing behavior)
            let temp_db = TempDb::new()?;
            let url = temp_db.database().url().to_string();
            (Some(temp_db), url)
        };

    let db = Arc::new(Db::for_write(url.parse()?, DbArgs::default()).await?);

    // Only run migrations if using mock database (real DB already has migrations)
    if temp_db_opt.is_some() {
        db.run_migrations(Some(&MIGRATIONS)).await?;
    }

    let mut conn = db.connect().await?;

    // Test setup based on provided test_name
    let test_path = Path::new("tests/checkpoints").join(test_name);
    let checkpoints = get_checkpoints_in_folder(&test_path)?;

    // Run pipeline for each checkpoint
    for checkpoint in checkpoints {
        run_pipeline(&handler, &checkpoint, &mut conn).await?;
    }

    // Check results by comparing database tables with snapshots
    for table in tables_to_check {
        let rows = read_table(table, &url).await?;

        // Only create snapshots if using mock database
        if temp_db_opt.is_some() {
            assert_json_snapshot!(format!("{test_name}__{table}"), rows);
        }
    }

    Ok(())
}

async fn run_pipeline<'c, H, P: AsRef<Path>>(
    handler: &H,
    path: P,
    conn: &mut Connection<'c>,
) -> Result<(), anyhow::Error>
where
    H: Processor,
    H: Handler<Batch = Vec<<H as Processor>::Value>>,
    H::Store: Store<Connection<'c> = Connection<'c>>,
{
    let bytes = fs::read(path)?;
    let data = Blob::from_bytes::<CheckpointData>(&bytes)?;
    let mut cp: Checkpoint = data.into();
    readdress_upstream_events(&mut cp);
    let result = handler.process(&Arc::new(cp)).await?;
    handler.commit(&result, conn).await?;
    Ok(())
}

/// The fixtures are upstream DeepBook checkpoints. Adapt their events to the MySocial
/// orderbook before the handlers see them:
/// - DeepBook's packages become the system package at `ORDERBOOK_ADDRESS`, which every
///   network uses.
/// - Upstream module and event names (`deep_price`, `Deepbook*`) take their MySocial names.
/// - Events whose layout grew since the port are re-encoded with the new fields set to what
///   an upstream event implies.
/// - The upstream chain's native coin becomes `0x2::myso::MYSO`.
fn readdress_upstream_events(checkpoint: &mut Checkpoint) {
    let orderbook_modules: Vec<&str> = orderbook_indexer::get_core_modules()
        .iter()
        .chain(orderbook_indexer::get_margin_modules())
        .copied()
        .chain(["deep_price"])
        .collect();
    for tx in &mut checkpoint.transactions {
        let Some(events) = &mut tx.events else {
            continue;
        };
        for event in &mut events.data {
            let module = event.type_.module.as_str();
            if !orderbook_modules.contains(&module) {
                continue;
            }
            if module == "deep_price" {
                event.type_.module = Identifier::new("myso_price").unwrap();
            }
            if let Some(rest) = event.type_.name.as_str().strip_prefix("Deepbook") {
                event.type_.name = Identifier::new(format!("Orderbook{rest}")).unwrap();
            }
            event.type_.address = ORDERBOOK_ADDRESS;
            event.package_id = ORDERBOOK_PACKAGE_ID;
            upgrade_layout(
                event.type_.module.as_str(),
                event.type_.name.as_str(),
                &mut event.contents,
            );
            rename_native_coin(&mut event.contents);
        }
    }
}

const NATIVE_COIN_PREFIX: &str =
    "0000000000000000000000000000000000000000000000000000000000000002::";
/// Module and struct of the upstream chain's native coin, as recorded in the fixtures.
const UPSTREAM_NATIVE_COIN: &str = "sui::SUI";
const MYSO_NATIVE_COIN: &str = "myso::MYSO";

/// Replace every BCS string naming the upstream native coin with `0x2::myso::MYSO`. Both
/// names are under 128 bytes, so each length prefix is a single ULEB128 byte.
fn rename_native_coin(contents: &mut Vec<u8>) {
    let encode = |coin: &str| {
        let name = format!("{NATIVE_COIN_PREFIX}{coin}");
        let mut bytes = vec![name.len() as u8];
        bytes.extend_from_slice(name.as_bytes());
        bytes
    };
    let (from, to) = (encode(UPSTREAM_NATIVE_COIN), encode(MYSO_NATIVE_COIN));
    let mut at = 0;
    while let Some(offset) = contents[at..].windows(from.len()).position(|w| w == from) {
        let start = at + offset;
        contents.splice(start..start + from.len(), to.iter().copied());
        at = start + to.len();
    }
}

const FEE_ASSET_MYSO: u8 = 0;
const FEE_ASSET_BASE: u8 = 1;
const FEE_ASSET_QUOTE: u8 = 2;

/// Asset a fee is charged in: native MYSO, or the asset the payer receives.
fn fee_asset(is_myso: bool, receives_base: bool) -> u8 {
    if is_myso {
        FEE_ASSET_MYSO
    } else if receives_base {
        FEE_ASSET_BASE
    } else {
        FEE_ASSET_QUOTE
    }
}

fn upgrade_layout(module: &str, name: &str, contents: &mut Vec<u8>) {
    match (module, name) {
        // pool_id, maker/taker order ids, maker/taker client ids, price, taker_is_bid,
        // taker_fee, taker_fee_is_myso | maker_fee, maker_fee_is_myso | ...
        ("order_info", "OrderFilled") => {
            const TAKER_IS_BID: usize = 32 + 16 + 16 + 8 + 8 + 8;
            const AFTER_TAKER_FEE: usize = TAKER_IS_BID + 1 + 8 + 1;
            const AFTER_MAKER_FEE: usize = AFTER_TAKER_FEE + 8 + 1;
            let taker_is_bid = contents[TAKER_IS_BID] == 1;
            let taker_fee_is_myso = contents[AFTER_TAKER_FEE - 1] == 1;
            let maker_fee_is_myso = contents[AFTER_MAKER_FEE - 1] == 1;
            // Inserted back to front so earlier offsets stay valid.
            contents.insert(AFTER_MAKER_FEE, fee_asset(maker_fee_is_myso, !taker_is_bid));
            let mut taker_fields = vec![fee_asset(taker_fee_is_myso, taker_is_bid)];
            // Upstream rebates were paid per epoch, never per fill.
            taker_fields.extend_from_slice(&0u64.to_le_bytes());
            contents.splice(AFTER_TAKER_FEE..AFTER_TAKER_FEE, taker_fields);
        }
        // Upstream orders always paid fees in the native token.
        ("order_info", "OrderPlaced") => contents.push(1),
        // pool_id, taker_fee, maker_fee | tick_size, ...
        ("pool", "PoolCreated") => {
            const AFTER_MAKER_FEE: usize = 32 + 8 + 8;
            contents.splice(
                AFTER_MAKER_FEE..AFTER_MAKER_FEE,
                700_000_000u64.to_le_bytes(),
            );
        }
        _ => {}
    }
}

/// Read the entire table from database as json value.
/// note: bytea values will be hashed to reduce output size.
async fn read_table(table_name: &str, db_url: &str) -> Result<Vec<Value>, anyhow::Error> {
    let pool = PgPool::connect(db_url).await?;
    let rows = sqlx::query(&format!("SELECT * FROM {table_name}"))
        .fetch_all(&pool)
        .await?;

    // To json
    Ok(rows
        .iter()
        .map(|row| {
            let mut obj = serde_json::Map::new();

            for column in row.columns() {
                let column_name = column.name();

                // timestamp is the insert time in orderbook DB, hardcoding it to a fix value.
                if column_name == "timestamp" {
                    obj.insert(
                        column_name.to_string(),
                        Value::String("1970-01-01 00:00:00.000000".to_string()),
                    );
                    continue;
                }

                let value = if let Ok(v) = row.try_get::<String, _>(column_name) {
                    Value::String(v)
                } else if let Ok(v) = row.try_get::<i16, _>(column_name) {
                    Value::String(v.to_string())
                } else if let Ok(v) = row.try_get::<i32, _>(column_name) {
                    Value::String(v.to_string())
                } else if let Ok(v) = row.try_get::<i64, _>(column_name) {
                    Value::String(v.to_string())
                } else if let Ok(v) = row.try_get::<BigDecimal, _>(column_name) {
                    Value::String(v.to_string())
                } else if let Ok(v) = row.try_get::<bool, _>(column_name) {
                    Value::Bool(v)
                } else if let Ok(v) = row.try_get::<Value, _>(column_name) {
                    v
                } else if let Ok(v) = row.try_get::<Vec<u8>, _>(column_name) {
                    // hash bytea contents
                    let mut hash_function = Sha256::default();
                    hash_function.update(v);
                    let digest2 = hash_function.finalize();
                    Value::String(digest2.to_string())
                } else if let Ok(v) = row.try_get::<NaiveDateTime, _>(column_name) {
                    Value::String(v.to_string())
                } else if let Ok(true) = row.try_get_raw(column_name).map(|v| v.is_null()) {
                    Value::Null
                } else {
                    panic!(
                        "Cannot parse DB value to json, type: {:?}, column: {column_name}",
                        row.try_get_raw(column_name)
                            .map(|v| v.type_info().to_string())
                    )
                };
                obj.insert(column_name.to_string(), value);
            }

            Value::Object(obj)
        })
        .collect())
}

fn get_checkpoints_in_folder(folder: &Path) -> Result<Vec<String>, anyhow::Error> {
    let mut files = Vec::new();

    // Read the directory
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let path = entry.path();

        // Check if it's a file and ends with ".chk"
        if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some("chk") {
            files.push(path.display().to_string());
        }
    }

    // Sort files to ensure deterministic processing order across different systems
    files.sort();

    Ok(files)
}
