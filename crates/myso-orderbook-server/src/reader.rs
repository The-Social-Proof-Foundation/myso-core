use crate::error::OrderbookError;
use crate::metrics::RpcMetrics;
use diesel::deserialize::FromSqlRow;
use diesel::dsl::sql;
use diesel::expression::QueryMetadata;
use diesel::pg::Pg;
use diesel::query_builder::{Query, QueryFragment, QueryId};
use diesel::query_dsl::CompatibleType;
use diesel::sql_types::{Array, BigInt, Double, Integer, Nullable, Text};
use diesel::{
    BoolExpressionMethods, ExpressionMethods, QueryDsl, QueryableByName, SelectableHelper,
    TextExpressionMethods,
};
use orderbook_schema::models::{
    AssetSupplied, AssetWithdrawn, CollateralEvent, InterestParamsUpdated, Liquidation,
    LoanBorrowed, LoanRepaid, MaintainerCapUpdated, MaintainerFeesWithdrawn, MarginManagerCreated,
    MarginManagerState, MarginPoolConfigUpdated, MarginPoolCreated, OrderFillSummary, OrderStatus,
    OrderbookPoolConfigUpdated, OrderbookPoolRegistered, OrderbookPoolUpdated,
    OrderbookPoolUpdatedRegistry, PauseCapUpdated, PoolCreated, Pools, ProtocolFeesIncreasedEvent,
    ProtocolFeesWithdrawn, SupplierCapMinted, SupplyReferralMinted, TradeParamsUpdate,
    UnrebatedFeesAccrued,
};
use orderbook_schema::schema;

/// Converts an empty string to "%" for SQL LIKE pattern matching.
/// This allows using required parameters instead of Option<String>,
/// avoiding the need for boxed queries with dynamic filters.
fn to_pattern(s: &str) -> String {
    if s.is_empty() {
        "%".to_string()
    } else {
        s.to_string()
    }
}

use diesel_async::methods::LoadQuery;
use diesel_async::{AsyncPgConnection, RunQueryDsl};
use myso_indexer_alt_metrics::db::DbConnectionStatsCollector;
use myso_pg_db::Db;
use prometheus::Registry;
use std::sync::Arc;

#[derive(QueryableByName, Debug)]
struct OhclvRow {
    #[diesel(sql_type = BigInt)]
    timestamp_ms: i64,
    #[diesel(sql_type = Double)]
    open: f64,
    #[diesel(sql_type = Double)]
    high: f64,
    #[diesel(sql_type = Double)]
    low: f64,
    #[diesel(sql_type = Double)]
    close: f64,
    #[diesel(sql_type = Double)]
    base_volume: f64,
}

#[derive(Clone)]
pub struct Reader {
    db: Db,
    metrics: Arc<RpcMetrics>,
}

impl Reader {
    pub(crate) async fn new_with_shared_db(
        db: Db,
        metrics: Arc<RpcMetrics>,
        registry: &Registry,
    ) -> Result<Self, anyhow::Error> {
        registry.register(Box::new(DbConnectionStatsCollector::new(
            Some("orderbook_api_db"),
            db.clone(),
        )))?;

        let _ = db.connect().await?;

        Ok(Self { db, metrics })
    }

    pub(crate) async fn results<Q, U>(&self, query: Q) -> Result<Vec<U>, anyhow::Error>
    where
        U: Send,
        Q: RunQueryDsl<AsyncPgConnection> + 'static,
        Q: LoadQuery<'static, AsyncPgConnection, U> + QueryFragment<Pg> + Send,
    {
        let mut conn = self.db.connect().await?;
        let _guard = self.metrics.db_latency.start_timer();
        let res = query.get_results(&mut conn).await;

        if res.is_ok() {
            self.metrics.db_requests_succeeded.inc();
        } else {
            self.metrics.db_requests_failed.inc();
        }

        Ok(res?)
    }

    pub async fn first<'q, Q, ST, U>(&self, query: Q) -> Result<U, anyhow::Error>
    where
        Q: diesel::query_dsl::limit_dsl::LimitDsl,
        Q::Output: Query + QueryFragment<Pg> + QueryId + Send + 'q,
        <Q::Output as Query>::SqlType: CompatibleType<U, Pg, SqlType = ST>,
        U: Send + FromSqlRow<ST, Pg> + 'static,
        Pg: QueryMetadata<<Q::Output as Query>::SqlType>,
        ST: 'static,
    {
        let mut conn = self.db.connect().await?;
        let _guard = self.metrics.db_latency.start_timer();

        let res = query.first(&mut conn).await;
        if res.is_ok() {
            self.metrics.db_requests_succeeded.inc();
        } else {
            self.metrics.db_requests_failed.inc();
        }

        Ok(res?)
    }

    pub async fn get_pools(&self) -> Result<Vec<Pools>, OrderbookError> {
        Ok(self
            .results(schema::pools::table.select(Pools::as_select()))
            .await?)
    }

    pub async fn get_historical_volume(
        &self,
        start_time: i64,
        end_time: i64,
        pool_ids: &Vec<String>,
        volume_in_base: bool,
    ) -> Result<Vec<(String, i64)>, OrderbookError> {
        let column_to_query = if volume_in_base {
            sql::<diesel::sql_types::BigInt>("base_quantity")
        } else {
            sql::<diesel::sql_types::BigInt>("quote_quantity")
        };

        let query = schema::order_fills::table
            .filter(schema::order_fills::checkpoint_timestamp_ms.between(start_time, end_time))
            .filter(schema::order_fills::pool_id.eq_any(pool_ids.clone()))
            .select((schema::order_fills::pool_id, column_to_query));

        Ok(self.results(query).await?)
    }

    pub async fn get_order_fill_summary(
        &self,
        start_time: i64,
        end_time: i64,
        pool_ids: &Vec<String>,
        balance_manager_id: &str,
        volume_in_base: bool,
    ) -> Result<Vec<OrderFillSummary>, OrderbookError> {
        let column_to_query = if volume_in_base {
            sql::<diesel::sql_types::BigInt>("base_quantity")
        } else {
            sql::<diesel::sql_types::BigInt>("quote_quantity")
        };
        let balance_manager_id = balance_manager_id.to_string();
        let query = schema::order_fills::table
            .select((
                schema::order_fills::pool_id,
                schema::order_fills::maker_balance_manager_id,
                schema::order_fills::taker_balance_manager_id,
                column_to_query,
            ))
            .filter(schema::order_fills::pool_id.eq_any(pool_ids.clone()))
            .filter(schema::order_fills::checkpoint_timestamp_ms.between(start_time, end_time))
            .filter(
                schema::order_fills::maker_balance_manager_id
                    .eq(balance_manager_id.clone())
                    .or(schema::order_fills::taker_balance_manager_id.eq(balance_manager_id)),
            );
        Ok(self.results(query).await?)
    }

    pub async fn get_price(
        &self,
        start_time: i64,
        end_time: i64,
        pool_id: &str,
    ) -> Result<i64, OrderbookError> {
        let query = schema::order_fills::table
            .filter(schema::order_fills::checkpoint_timestamp_ms.between(start_time, end_time))
            .filter(schema::order_fills::pool_id.eq(pool_id))
            .order_by(schema::order_fills::checkpoint_timestamp_ms.desc())
            .select(schema::order_fills::price);
        Ok(self.first(query).await?)
    }

    pub async fn get_pool_decimals(
        &self,
        pool_name: &str,
    ) -> Result<(String, i16, i16), OrderbookError> {
        let query = schema::pools::table
            .filter(schema::pools::pool_name.eq(pool_name))
            .select((
                schema::pools::pool_id,
                schema::pools::base_asset_decimals,
                schema::pools::quote_asset_decimals,
            ));
        self.first(query)
            .await
            .map_err(|_| OrderbookError::not_found(format!("Pool '{}'", pool_name)))
    }

    pub async fn get_orders(
        &self,
        pool_name: String,
        pool_id: String,
        start_time: i64,
        end_time: i64,
        limit: i64,
        maker_balance_manager: Option<String>,
        taker_balance_manager: Option<String>,
        balance_manager: Option<String>,
    ) -> Result<
        Vec<(
            String,
            String,
            String,
            String,
            i64,
            i64,
            i64,
            i64,
            i64,
            i64,
            bool,
            String,
            String,
            bool,
            bool,
            i16,
            i16,
            i64,
            i64,
        )>,
        OrderbookError,
    > {
        let mut connection = self.db.connect().await?;
        // Build the query dynamically
        let mut query = schema::order_fills::table
            .filter(schema::order_fills::pool_id.eq(pool_id))
            .filter(schema::order_fills::checkpoint_timestamp_ms.between(start_time, end_time))
            .into_boxed();

        // Apply optional filters if parameters are provided
        if let Some(maker_id) = maker_balance_manager {
            query = query.filter(schema::order_fills::maker_balance_manager_id.eq(maker_id));
        }
        if let Some(taker_id) = taker_balance_manager {
            query = query.filter(schema::order_fills::taker_balance_manager_id.eq(taker_id));
        }
        if let Some(bm_id) = balance_manager {
            query = query.filter(
                schema::order_fills::maker_balance_manager_id
                    .eq(bm_id.clone())
                    .or(schema::order_fills::taker_balance_manager_id.eq(bm_id)),
            );
        }

        let _guard = self.metrics.db_latency.start_timer();

        // Fetch latest trades (sorted by timestamp in descending order) within the time range, applying the limit
        let res = query
            .order_by(schema::order_fills::checkpoint_timestamp_ms.desc()) // Ensures latest trades come first
            .limit(limit) // Apply limit to get the most recent trades
            .select((
                schema::order_fills::event_digest,
                schema::order_fills::digest,
                schema::order_fills::maker_order_id,
                schema::order_fills::taker_order_id,
                schema::order_fills::maker_client_order_id,
                schema::order_fills::taker_client_order_id,
                schema::order_fills::price,
                schema::order_fills::base_quantity,
                schema::order_fills::quote_quantity,
                schema::order_fills::checkpoint_timestamp_ms,
                schema::order_fills::taker_is_bid,
                schema::order_fills::maker_balance_manager_id,
                schema::order_fills::taker_balance_manager_id,
                schema::order_fills::taker_fee_is_myso,
                schema::order_fills::maker_fee_is_myso,
                schema::order_fills::taker_fee_asset,
                schema::order_fills::maker_fee_asset,
                schema::order_fills::taker_fee,
                schema::order_fills::maker_fee,
            ))
            .load::<(
                String,
                String,
                String,
                String,
                i64,
                i64,
                i64,
                i64,
                i64,
                i64,
                bool,
                String,
                String,
                bool,
                bool,
                i16,
                i16,
                i64,
                i64,
            )>(&mut connection)
            .await
            .map_err(|_| {
                OrderbookError::not_found(format!(
                    "Trades for pool '{}' in the specified time range",
                    pool_name
                ))
            });

        if res.is_ok() {
            self.metrics.db_requests_succeeded.inc();
        } else {
            self.metrics.db_requests_failed.inc();
        }
        res
    }

    pub async fn get_order_updates(
        &self,
        pool_id: String,
        start_time: i64,
        end_time: i64,
        limit: i64,
        balance_manager_filter: Option<String>,
        status_filter: Option<String>,
    ) -> Result<Vec<(String, i64, i64, i64, i64, i64, bool, String, String)>, OrderbookError> {
        let mut connection = self.db.connect().await?;
        let mut query = schema::order_updates::table
            .filter(schema::order_updates::checkpoint_timestamp_ms.between(start_time, end_time))
            .filter(schema::order_updates::pool_id.eq(pool_id))
            .order_by(schema::order_updates::checkpoint_timestamp_ms.desc())
            .select((
                schema::order_updates::order_id,
                schema::order_updates::price,
                schema::order_updates::original_quantity,
                schema::order_updates::quantity,
                schema::order_updates::filled_quantity,
                schema::order_updates::checkpoint_timestamp_ms,
                schema::order_updates::is_bid,
                schema::order_updates::balance_manager_id,
                schema::order_updates::status,
            ))
            .limit(limit)
            .into_boxed();

        if let Some(manager_id) = balance_manager_filter {
            query = query.filter(schema::order_updates::balance_manager_id.eq(manager_id));
        }

        if let Some(status) = status_filter {
            query = query.filter(schema::order_updates::status.eq(status));
        }

        let _guard = self.metrics.db_latency.start_timer();

        let res = query
            .load::<(String, i64, i64, i64, i64, i64, bool, String, String)>(&mut connection)
            .await
            .map_err(|_| OrderbookError::database("Error fetching trade details"));

        if res.is_ok() {
            self.metrics.db_requests_succeeded.inc();
        } else {
            self.metrics.db_requests_failed.inc();
        }
        res
    }

    pub async fn get_orders_status(
        &self,
        pool_id: String,
        limit: i64,
        balance_manager_filter: Option<String>,
        status_filter: Option<Vec<String>>,
    ) -> Result<Vec<OrderStatus>, OrderbookError> {
        let mut connection = self.db.connect().await?;
        let _guard = self.metrics.db_latency.start_timer();

        let res = diesel::sql_query(
            r#"
            WITH latest_events AS (
                SELECT DISTINCT ON (order_id)
                    order_id,
                    balance_manager_id,
                    is_bid,
                    status as event_status,
                    price,
                    original_quantity,
                    filled_quantity,
                    quantity as remaining_quantity,
                    checkpoint_timestamp_ms as last_updated_at
                FROM order_updates
                WHERE pool_id = $1
                AND ($2 IS NULL OR balance_manager_id = $2)
                ORDER BY order_id, checkpoint_timestamp_ms DESC
            ),
            placed_events AS (
                SELECT DISTINCT ON (order_id)
                    order_id,
                    checkpoint_timestamp_ms as placed_at
                FROM order_updates
                WHERE pool_id = $1
                    AND status = 'Placed'
                ORDER BY order_id, checkpoint_timestamp_ms ASC
            ),
            order_status AS (
                SELECT
                    le.order_id,
                    le.balance_manager_id,
                    le.is_bid,
                    CASE
                        WHEN le.event_status = 'Canceled' THEN 'canceled'
                        WHEN le.event_status = 'Expired' THEN 'expired'
                        WHEN le.filled_quantity >= le.original_quantity THEN 'filled'
                        WHEN le.filled_quantity > 0 THEN 'partially_filled'
                        ELSE 'placed'
                    END as current_status,
                    le.price,
                    COALESCE(pe.placed_at, le.last_updated_at) as placed_at,
                    le.last_updated_at,
                    le.original_quantity,
                    le.filled_quantity,
                    le.remaining_quantity
                FROM latest_events le
                LEFT JOIN placed_events pe ON le.order_id = pe.order_id
            )
            SELECT
                order_id::text,
                balance_manager_id::text,
                is_bid,
                current_status::text,
                price,
                placed_at,
                last_updated_at,
                original_quantity,
                filled_quantity,
                remaining_quantity
            FROM order_status
            WHERE ($3 IS NULL OR current_status = ANY($3))
            ORDER BY last_updated_at DESC
            LIMIT $4
            "#,
        )
        .bind::<Text, _>(&pool_id)
        .bind::<Nullable<Text>, _>(&balance_manager_filter)
        .bind::<Nullable<Array<Text>>, _>(&status_filter)
        .bind::<BigInt, _>(limit)
        .load::<OrderStatus>(&mut connection)
        .await
        .map_err(|e| OrderbookError::database(format!("Error fetching order status: {}", e)));

        if res.is_ok() {
            self.metrics.db_requests_succeeded.inc();
        } else {
            self.metrics.db_requests_failed.inc();
        }
        res
    }

    pub async fn get_ohclv(
        &self,
        pool_id: String,
        interval: String,
        start_time: Option<i64>,
        end_time: Option<i64>,
        limit: Option<i32>,
    ) -> Result<Vec<(i64, f64, f64, f64, f64, f64)>, OrderbookError> {
        let mut connection = self.db.connect().await?;
        let limit_val = limit.unwrap_or(1000);
        let _guard = self.metrics.db_latency.start_timer();

        // Convert milliseconds to seconds for to_timestamp()
        let start_secs = start_time.map(|ts| ts / 1000);
        let end_secs = end_time.map(|ts| ts / 1000);

        let res = diesel::sql_query(
            "SELECT EXTRACT(EPOCH FROM bucket_time)::bigint * 1000 as timestamp_ms, \
             open::float8, high::float8, low::float8, close::float8, base_volume::float8 \
             FROM get_ohclv($1, $2, \
                CASE WHEN $3 IS NULL THEN NULL ELSE to_timestamp($3)::timestamp END, \
                CASE WHEN $4 IS NULL THEN NULL ELSE to_timestamp($4)::timestamp END, \
                $5)",
        )
        .bind::<Text, _>(&interval)
        .bind::<Text, _>(&pool_id)
        .bind::<Nullable<BigInt>, _>(&start_secs)
        .bind::<Nullable<BigInt>, _>(&end_secs)
        .bind::<Integer, _>(limit_val)
        .load::<OhclvRow>(&mut connection)
        .await
        .map_err(|e| OrderbookError::database(format!("Error fetching OHCLV data: {}", e)))
        .map(|rows| {
            rows.into_iter()
                .map(|row| {
                    (
                        row.timestamp_ms,
                        row.open,
                        row.high,
                        row.low,
                        row.close,
                        row.base_volume,
                    )
                })
                .collect()
        });

        if res.is_ok() {
            self.metrics.db_requests_succeeded.inc();
        } else {
            self.metrics.db_requests_failed.inc();
        }
        res
    }

    // === Orderbook Margin Events ===
    pub async fn get_margin_manager_created(
        &self,
        start_time: i64,
        end_time: i64,
        limit: i64,
        margin_manager_id_filter: String,
    ) -> Result<Vec<MarginManagerCreated>, OrderbookError> {
        let query = schema::margin_manager_created::table
            .select(MarginManagerCreated::as_select())
            .filter(
                schema::margin_manager_created::checkpoint_timestamp_ms
                    .between(start_time, end_time),
            )
            .filter(
                schema::margin_manager_created::margin_manager_id
                    .like(to_pattern(&margin_manager_id_filter)),
            )
            .order_by(schema::margin_manager_created::checkpoint_timestamp_ms.desc())
            .limit(limit);

        Ok(self.results(query).await?)
    }

    pub async fn get_loan_borrowed(
        &self,
        start_time: i64,
        end_time: i64,
        limit: i64,
        margin_manager_id_filter: String,
        margin_pool_id_filter: String,
    ) -> Result<Vec<LoanBorrowed>, OrderbookError> {
        let query = schema::loan_borrowed::table
            .select(LoanBorrowed::as_select())
            .filter(schema::loan_borrowed::checkpoint_timestamp_ms.between(start_time, end_time))
            .filter(
                schema::loan_borrowed::margin_manager_id
                    .like(to_pattern(&margin_manager_id_filter)),
            )
            .filter(schema::loan_borrowed::margin_pool_id.like(to_pattern(&margin_pool_id_filter)))
            .order_by(schema::loan_borrowed::checkpoint_timestamp_ms.desc())
            .limit(limit);

        Ok(self.results(query).await?)
    }

    pub async fn get_loan_repaid(
        &self,
        start_time: i64,
        end_time: i64,
        limit: i64,
        margin_manager_id_filter: String,
        margin_pool_id_filter: String,
    ) -> Result<Vec<LoanRepaid>, OrderbookError> {
        let query = schema::loan_repaid::table
            .select(LoanRepaid::as_select())
            .filter(schema::loan_repaid::checkpoint_timestamp_ms.between(start_time, end_time))
            .filter(
                schema::loan_repaid::margin_manager_id.like(to_pattern(&margin_manager_id_filter)),
            )
            .filter(schema::loan_repaid::margin_pool_id.like(to_pattern(&margin_pool_id_filter)))
            .order_by(schema::loan_repaid::checkpoint_timestamp_ms.desc())
            .limit(limit);

        Ok(self.results(query).await?)
    }

    pub async fn get_liquidation(
        &self,
        start_time: i64,
        end_time: i64,
        limit: i64,
        margin_manager_id_filter: String,
        margin_pool_id_filter: String,
    ) -> Result<Vec<Liquidation>, OrderbookError> {
        let query = schema::liquidation::table
            .select(Liquidation::as_select())
            .filter(schema::liquidation::checkpoint_timestamp_ms.between(start_time, end_time))
            .filter(
                schema::liquidation::margin_manager_id.like(to_pattern(&margin_manager_id_filter)),
            )
            .filter(schema::liquidation::margin_pool_id.like(to_pattern(&margin_pool_id_filter)))
            .order_by(schema::liquidation::checkpoint_timestamp_ms.desc())
            .limit(limit);

        Ok(self.results(query).await?)
    }

    pub async fn get_asset_supplied(
        &self,
        start_time: i64,
        end_time: i64,
        limit: i64,
        margin_pool_id_filter: String,
        supplier_filter: String,
    ) -> Result<Vec<AssetSupplied>, OrderbookError> {
        let query = schema::asset_supplied::table
            .select(AssetSupplied::as_select())
            .filter(schema::asset_supplied::checkpoint_timestamp_ms.between(start_time, end_time))
            .filter(schema::asset_supplied::margin_pool_id.like(to_pattern(&margin_pool_id_filter)))
            .filter(schema::asset_supplied::supplier.like(to_pattern(&supplier_filter)))
            .order_by(schema::asset_supplied::checkpoint_timestamp_ms.desc())
            .limit(limit);

        Ok(self.results(query).await?)
    }

    pub async fn get_asset_withdrawn(
        &self,
        start_time: i64,
        end_time: i64,
        limit: i64,
        margin_pool_id_filter: String,
        supplier_filter: String,
    ) -> Result<Vec<AssetWithdrawn>, OrderbookError> {
        let query = schema::asset_withdrawn::table
            .select(AssetWithdrawn::as_select())
            .filter(schema::asset_withdrawn::checkpoint_timestamp_ms.between(start_time, end_time))
            .filter(
                schema::asset_withdrawn::margin_pool_id.like(to_pattern(&margin_pool_id_filter)),
            )
            .filter(schema::asset_withdrawn::supplier.like(to_pattern(&supplier_filter)))
            .order_by(schema::asset_withdrawn::checkpoint_timestamp_ms.desc())
            .limit(limit);

        Ok(self.results(query).await?)
    }

    pub async fn get_margin_pool_created(
        &self,
        margin_pool_id_filter: String,
    ) -> Result<Vec<MarginPoolCreated>, OrderbookError> {
        let query = schema::margin_pool_created::table
            .select(MarginPoolCreated::as_select())
            .filter(
                schema::margin_pool_created::margin_pool_id
                    .like(to_pattern(&margin_pool_id_filter)),
            )
            .order_by(schema::margin_pool_created::checkpoint_timestamp_ms.desc());

        Ok(self.results(query).await?)
    }

    /// On-chain spot pool creation events (indexer `pool_created` table). Distinct from
    /// [`Self::get_pools`] which reads the configured `pools` catalog.
    pub async fn get_pool_created(
        &self,
        pool_id_filter: String,
    ) -> Result<Vec<PoolCreated>, OrderbookError> {
        let query = schema::pool_created::table
            .select(PoolCreated::as_select())
            .filter(schema::pool_created::pool_id.like(to_pattern(&pool_id_filter)))
            .order_by(schema::pool_created::checkpoint_timestamp_ms.desc());

        Ok(self.results(query).await?)
    }

    pub async fn get_orderbook_pool_updated(
        &self,
        start_time: i64,
        end_time: i64,
        limit: i64,
        margin_pool_id_filter: String,
        orderbook_pool_id_filter: String,
    ) -> Result<Vec<OrderbookPoolUpdated>, OrderbookError> {
        let query = schema::orderbook_pool_updated::table
            .select(OrderbookPoolUpdated::as_select())
            .filter(
                schema::orderbook_pool_updated::checkpoint_timestamp_ms
                    .between(start_time, end_time),
            )
            .filter(
                schema::orderbook_pool_updated::margin_pool_id
                    .like(to_pattern(&margin_pool_id_filter)),
            )
            .filter(
                schema::orderbook_pool_updated::orderbook_pool_id
                    .like(to_pattern(&orderbook_pool_id_filter)),
            )
            .order_by(schema::orderbook_pool_updated::checkpoint_timestamp_ms.desc())
            .limit(limit);

        Ok(self.results(query).await?)
    }

    pub async fn get_interest_params_updated(
        &self,
        start_time: i64,
        end_time: i64,
        limit: i64,
        margin_pool_id_filter: String,
    ) -> Result<Vec<InterestParamsUpdated>, OrderbookError> {
        let query = schema::interest_params_updated::table
            .select(InterestParamsUpdated::as_select())
            .filter(
                schema::interest_params_updated::checkpoint_timestamp_ms
                    .between(start_time, end_time),
            )
            .filter(
                schema::interest_params_updated::margin_pool_id
                    .like(to_pattern(&margin_pool_id_filter)),
            )
            .order_by(schema::interest_params_updated::checkpoint_timestamp_ms.desc())
            .limit(limit);

        Ok(self.results(query).await?)
    }

    pub async fn get_margin_pool_config_updated(
        &self,
        start_time: i64,
        end_time: i64,
        limit: i64,
        margin_pool_id_filter: String,
    ) -> Result<Vec<MarginPoolConfigUpdated>, OrderbookError> {
        let query = schema::margin_pool_config_updated::table
            .select(MarginPoolConfigUpdated::as_select())
            .filter(
                schema::margin_pool_config_updated::checkpoint_timestamp_ms
                    .between(start_time, end_time),
            )
            .filter(
                schema::margin_pool_config_updated::margin_pool_id
                    .like(to_pattern(&margin_pool_id_filter)),
            )
            .order_by(schema::margin_pool_config_updated::checkpoint_timestamp_ms.desc())
            .limit(limit);

        Ok(self.results(query).await?)
    }

    pub async fn get_maintainer_cap_updated(
        &self,
        start_time: i64,
        end_time: i64,
        limit: i64,
        maintainer_cap_id_filter: String,
    ) -> Result<Vec<MaintainerCapUpdated>, OrderbookError> {
        let query = schema::maintainer_cap_updated::table
            .select(MaintainerCapUpdated::as_select())
            .filter(
                schema::maintainer_cap_updated::checkpoint_timestamp_ms
                    .between(start_time, end_time),
            )
            .filter(
                schema::maintainer_cap_updated::maintainer_cap_id
                    .like(to_pattern(&maintainer_cap_id_filter)),
            )
            .order_by(schema::maintainer_cap_updated::checkpoint_timestamp_ms.desc())
            .limit(limit);

        Ok(self.results(query).await?)
    }

    pub async fn get_maintainer_fees_withdrawn(
        &self,
        start_time: i64,
        end_time: i64,
        limit: i64,
        margin_pool_id_filter: String,
    ) -> Result<Vec<MaintainerFeesWithdrawn>, OrderbookError> {
        let query = schema::maintainer_fees_withdrawn::table
            .select(MaintainerFeesWithdrawn::as_select())
            .filter(
                schema::maintainer_fees_withdrawn::checkpoint_timestamp_ms
                    .between(start_time, end_time),
            )
            .filter(
                schema::maintainer_fees_withdrawn::margin_pool_id
                    .like(to_pattern(&margin_pool_id_filter)),
            )
            .order_by(schema::maintainer_fees_withdrawn::checkpoint_timestamp_ms.desc())
            .limit(limit);

        Ok(self.results(query).await?)
    }

    pub async fn get_protocol_fees_withdrawn(
        &self,
        start_time: i64,
        end_time: i64,
        limit: i64,
        margin_pool_id_filter: String,
    ) -> Result<Vec<ProtocolFeesWithdrawn>, OrderbookError> {
        let query = schema::protocol_fees_withdrawn::table
            .select(ProtocolFeesWithdrawn::as_select())
            .filter(
                schema::protocol_fees_withdrawn::checkpoint_timestamp_ms
                    .between(start_time, end_time),
            )
            .filter(
                schema::protocol_fees_withdrawn::margin_pool_id
                    .like(to_pattern(&margin_pool_id_filter)),
            )
            .order_by(schema::protocol_fees_withdrawn::checkpoint_timestamp_ms.desc())
            .limit(limit);

        Ok(self.results(query).await?)
    }

    pub async fn get_supplier_cap_minted(
        &self,
        start_time: i64,
        end_time: i64,
        limit: i64,
        supplier_cap_id_filter: String,
    ) -> Result<Vec<SupplierCapMinted>, OrderbookError> {
        let query = schema::supplier_cap_minted::table
            .select(SupplierCapMinted::as_select())
            .filter(
                schema::supplier_cap_minted::checkpoint_timestamp_ms.between(start_time, end_time),
            )
            .filter(
                schema::supplier_cap_minted::supplier_cap_id
                    .like(to_pattern(&supplier_cap_id_filter)),
            )
            .order_by(schema::supplier_cap_minted::checkpoint_timestamp_ms.desc())
            .limit(limit);

        Ok(self.results(query).await?)
    }

    pub async fn get_supply_referral_minted(
        &self,
        start_time: i64,
        end_time: i64,
        limit: i64,
        margin_pool_id_filter: String,
        owner_filter: String,
    ) -> Result<Vec<SupplyReferralMinted>, OrderbookError> {
        let query = schema::supply_referral_minted::table
            .select(SupplyReferralMinted::as_select())
            .filter(
                schema::supply_referral_minted::checkpoint_timestamp_ms
                    .between(start_time, end_time),
            )
            .filter(
                schema::supply_referral_minted::margin_pool_id
                    .like(to_pattern(&margin_pool_id_filter)),
            )
            .filter(schema::supply_referral_minted::owner.like(to_pattern(&owner_filter)))
            .order_by(schema::supply_referral_minted::checkpoint_timestamp_ms.desc())
            .limit(limit);

        Ok(self.results(query).await?)
    }

    pub async fn get_pause_cap_updated(
        &self,
        start_time: i64,
        end_time: i64,
        limit: i64,
        pause_cap_id_filter: String,
    ) -> Result<Vec<PauseCapUpdated>, OrderbookError> {
        let query = schema::pause_cap_updated::table
            .select(PauseCapUpdated::as_select())
            .filter(
                schema::pause_cap_updated::checkpoint_timestamp_ms.between(start_time, end_time),
            )
            .filter(schema::pause_cap_updated::pause_cap_id.like(to_pattern(&pause_cap_id_filter)))
            .order_by(schema::pause_cap_updated::checkpoint_timestamp_ms.desc())
            .limit(limit);

        Ok(self.results(query).await?)
    }

    pub async fn get_protocol_fees_increased(
        &self,
        start_time: i64,
        end_time: i64,
        limit: i64,
        margin_pool_id_filter: String,
    ) -> Result<Vec<ProtocolFeesIncreasedEvent>, OrderbookError> {
        let query = schema::protocol_fees_increased::table
            .select(ProtocolFeesIncreasedEvent::as_select())
            .filter(
                schema::protocol_fees_increased::checkpoint_timestamp_ms
                    .between(start_time, end_time),
            )
            .filter(
                schema::protocol_fees_increased::margin_pool_id
                    .like(to_pattern(&margin_pool_id_filter)),
            )
            .order_by(schema::protocol_fees_increased::checkpoint_timestamp_ms.desc())
            .limit(limit);

        Ok(self.results(query).await?)
    }

    pub async fn get_orderbook_pool_registered(
        &self,
        start_time: i64,
        end_time: i64,
        limit: i64,
        pool_id_filter: String,
    ) -> Result<Vec<OrderbookPoolRegistered>, OrderbookError> {
        let query = schema::orderbook_pool_registered::table
            .select(OrderbookPoolRegistered::as_select())
            .filter(
                schema::orderbook_pool_registered::checkpoint_timestamp_ms
                    .between(start_time, end_time),
            )
            .filter(schema::orderbook_pool_registered::pool_id.like(to_pattern(&pool_id_filter)))
            .order_by(schema::orderbook_pool_registered::checkpoint_timestamp_ms.desc())
            .limit(limit);

        Ok(self.results(query).await?)
    }

    pub async fn get_orderbook_pool_updated_registry(
        &self,
        start_time: i64,
        end_time: i64,
        limit: i64,
        pool_id_filter: String,
    ) -> Result<Vec<OrderbookPoolUpdatedRegistry>, OrderbookError> {
        let query = schema::orderbook_pool_updated_registry::table
            .select(OrderbookPoolUpdatedRegistry::as_select())
            .filter(
                schema::orderbook_pool_updated_registry::checkpoint_timestamp_ms
                    .between(start_time, end_time),
            )
            .filter(
                schema::orderbook_pool_updated_registry::pool_id.like(to_pattern(&pool_id_filter)),
            )
            .order_by(schema::orderbook_pool_updated_registry::checkpoint_timestamp_ms.desc())
            .limit(limit);

        Ok(self.results(query).await?)
    }

    pub async fn get_orderbook_pool_config_updated(
        &self,
        start_time: i64,
        end_time: i64,
        limit: i64,
        pool_id_filter: String,
    ) -> Result<Vec<OrderbookPoolConfigUpdated>, OrderbookError> {
        let query = schema::orderbook_pool_config_updated::table
            .select(OrderbookPoolConfigUpdated::as_select())
            .filter(
                schema::orderbook_pool_config_updated::checkpoint_timestamp_ms
                    .between(start_time, end_time),
            )
            .filter(
                schema::orderbook_pool_config_updated::pool_id.like(to_pattern(&pool_id_filter)),
            )
            .order_by(schema::orderbook_pool_config_updated::checkpoint_timestamp_ms.desc())
            .limit(limit);

        Ok(self.results(query).await?)
    }

    pub async fn get_margin_managers_info(
        &self,
    ) -> Result<
        Vec<(
            String,         // margin_manager_id
            Option<String>, // orderbook_pool_id
            Option<String>, // base_asset_id
            Option<String>, // base_asset_symbol
            Option<String>, // quote_asset_id
            Option<String>, // quote_asset_symbol
            Option<String>, // base_margin_pool_id
            Option<String>, // quote_margin_pool_id
        )>,
        OrderbookError,
    > {
        let mut connection = self.db.connect().await?;

        let query = diesel::sql_query(
            r#"
            WITH managers_with_pools AS (
                SELECT DISTINCT
                    mmc.margin_manager_id,
                    mmc.orderbook_pool_id,
                    p.base_asset_id,
                    p.base_asset_symbol,
                    p.quote_asset_id,
                    p.quote_asset_symbol,
                    base_mp.margin_pool_id as base_margin_pool_id,
                    quote_mp.margin_pool_id as quote_margin_pool_id
                FROM margin_manager_created mmc
                LEFT JOIN pools p ON mmc.orderbook_pool_id = p.pool_id
                LEFT JOIN margin_pool_created base_mp
                    ON ('0x' || base_mp.asset_type = p.base_asset_id OR base_mp.asset_type = p.base_asset_id)
                LEFT JOIN margin_pool_created quote_mp
                    ON ('0x' || quote_mp.asset_type = p.quote_asset_id OR quote_mp.asset_type = p.quote_asset_id)
            )
            SELECT DISTINCT
                margin_manager_id::text,
                orderbook_pool_id::text,
                base_asset_id::text,
                base_asset_symbol::text,
                quote_asset_id::text,
                quote_asset_symbol::text,
                base_margin_pool_id::text,
                quote_margin_pool_id::text
            FROM managers_with_pools
            ORDER BY margin_manager_id
            "#,
        );

        let _guard = self.metrics.db_latency.start_timer();

        #[derive(QueryableByName)]
        struct ManagerInfo {
            #[diesel(sql_type = diesel::sql_types::Text)]
            margin_manager_id: String,
            #[diesel(sql_type = diesel::sql_types::Nullable<diesel::sql_types::Text>)]
            orderbook_pool_id: Option<String>,
            #[diesel(sql_type = diesel::sql_types::Nullable<diesel::sql_types::Text>)]
            base_asset_id: Option<String>,
            #[diesel(sql_type = diesel::sql_types::Nullable<diesel::sql_types::Text>)]
            base_asset_symbol: Option<String>,
            #[diesel(sql_type = diesel::sql_types::Nullable<diesel::sql_types::Text>)]
            quote_asset_id: Option<String>,
            #[diesel(sql_type = diesel::sql_types::Nullable<diesel::sql_types::Text>)]
            quote_asset_symbol: Option<String>,
            #[diesel(sql_type = diesel::sql_types::Nullable<diesel::sql_types::Text>)]
            base_margin_pool_id: Option<String>,
            #[diesel(sql_type = diesel::sql_types::Nullable<diesel::sql_types::Text>)]
            quote_margin_pool_id: Option<String>,
        }

        let res = query
            .load::<ManagerInfo>(&mut connection)
            .await
            .map(|items| {
                items
                    .into_iter()
                    .map(|item| {
                        (
                            item.margin_manager_id,
                            item.orderbook_pool_id,
                            item.base_asset_id,
                            item.base_asset_symbol,
                            item.quote_asset_id,
                            item.quote_asset_symbol,
                            item.base_margin_pool_id,
                            item.quote_margin_pool_id,
                        )
                    })
                    .collect()
            })
            .map_err(|_| OrderbookError::database("Error fetching margin managers info"));

        if res.is_ok() {
            self.metrics.db_requests_succeeded.inc();
        } else {
            self.metrics.db_requests_failed.inc();
        }
        res
    }

    pub async fn get_margin_manager_states(
        &self,
        max_risk_ratio: Option<f64>,
        orderbook_pool_id_filter: Option<String>,
        base_asset_symbol_filter: Option<String>,
        quote_asset_symbol_filter: Option<String>,
    ) -> Result<Vec<MarginManagerState>, OrderbookError> {
        use bigdecimal::BigDecimal;
        use diesel::PgSortExpressionMethods;
        use orderbook_schema::schema::margin_manager_state::dsl::*;
        use std::str::FromStr;

        let mut connection = self.db.connect().await?;
        let _guard = self.metrics.db_latency.start_timer();

        let mut query = margin_manager_state
            .select(MarginManagerState::as_select())
            .into_boxed();

        if let Some(max_ratio) = max_risk_ratio {
            let max_ratio_decimal = BigDecimal::from_str(&max_ratio.to_string()).unwrap();
            query = query.filter(risk_ratio.is_null().or(risk_ratio.le(max_ratio_decimal)));
        }
        if let Some(pool_id) = orderbook_pool_id_filter {
            query = query.filter(orderbook_pool_id.eq(pool_id));
        }
        if let Some(base_symbol) = base_asset_symbol_filter {
            query = query.filter(base_asset_symbol.eq(base_symbol));
        }
        if let Some(quote_symbol) = quote_asset_symbol_filter {
            query = query.filter(quote_asset_symbol.eq(quote_symbol));
        }
        query = query.order(risk_ratio.asc().nulls_last());

        let res = query.load::<MarginManagerState>(&mut connection).await;

        if res.is_ok() {
            self.metrics.db_requests_succeeded.inc();
        } else {
            self.metrics.db_requests_failed.inc();
        }

        res.map_err(|_| OrderbookError::database("Error fetching margin manager states"))
    }

    pub async fn get_watermarks(&self) -> Result<Vec<(String, i64, i64, i64)>, OrderbookError> {
        let mut connection = self.db.connect().await?;
        let _guard = self.metrics.db_latency.start_timer();

        let res = schema::watermarks::table
            .select((
                schema::watermarks::pipeline,
                schema::watermarks::checkpoint_hi_inclusive,
                schema::watermarks::timestamp_ms_hi_inclusive,
                schema::watermarks::epoch_hi_inclusive,
            ))
            .load::<(String, i64, i64, i64)>(&mut connection)
            .await
            .map_err(|_| OrderbookError::database("Error fetching watermarks"));

        if res.is_ok() {
            self.metrics.db_requests_succeeded.inc();
        } else {
            self.metrics.db_requests_failed.inc();
        }
        res
    }

    pub async fn get_deposited_assets_by_balance_managers(
        &self,
        balance_manager_ids: &[String],
    ) -> Result<Vec<(String, String)>, OrderbookError> {
        let mut connection = self.db.connect().await?;
        let _guard = self.metrics.db_latency.start_timer();

        let res = schema::balances::table
            .select((
                schema::balances::balance_manager_id,
                schema::balances::asset,
            ))
            .filter(schema::balances::balance_manager_id.eq_any(balance_manager_ids))
            .filter(schema::balances::deposit.eq(true))
            .distinct()
            .load::<(String, String)>(&mut connection)
            .await
            .map_err(|_| OrderbookError::database("Error fetching deposited assets"));

        if res.is_ok() {
            self.metrics.db_requests_succeeded.inc();
        } else {
            self.metrics.db_requests_failed.inc();
        }
        res
    }

    /// Query net deposits using the materialized view for efficiency.
    /// Triggers a concurrent refresh of the view and queries for net deposits up to timestamp.
    pub async fn get_net_deposits_from_view(
        &self,
        asset_ids: &[String],
        timestamp_ms: i64,
    ) -> Result<std::collections::HashMap<String, i64>, OrderbookError> {
        let mut connection = self.db.connect().await?;
        let _guard = self.metrics.db_latency.start_timer();

        // Trigger concurrent refresh (non-blocking, won't fail if already refreshing)
        let _ = diesel::sql_query("REFRESH MATERIALIZED VIEW CONCURRENTLY net_deposits_hourly")
            .execute(&mut connection)
            .await;

        // Calculate the hour boundary for the timestamp
        let hour_bucket_ms = (timestamp_ms / 3600000) * 3600000;

        // Strip 0x prefix from asset_ids for database comparison
        let cleaned_assets: Vec<String> = asset_ids
            .iter()
            .map(|a| a.strip_prefix("0x").unwrap_or(a).to_string())
            .collect();

        #[derive(QueryableByName)]
        struct NetDepositRow {
            #[diesel(sql_type = diesel::sql_types::Text)]
            asset: String,
            #[diesel(sql_type = diesel::sql_types::BigInt)]
            net_amount: i64,
        }

        // Query: sum all hourly deltas up to the hour boundary, then add partial hour from balances
        let res = diesel::sql_query(
            r#"
            WITH hourly_totals AS (
                SELECT asset, SUM(net_amount_delta) AS net_amount
                FROM net_deposits_hourly
                WHERE hour_bucket_ms < $1
                  AND asset = ANY($2)
                GROUP BY asset
            ),
            partial_hour AS (
                SELECT asset, SUM(CASE WHEN deposit THEN amount ELSE -amount END) AS net_amount
                FROM balances
                WHERE checkpoint_timestamp_ms >= $1
                  AND checkpoint_timestamp_ms < $3
                  AND asset = ANY($2)
                GROUP BY asset
            )
            SELECT
                COALESCE(h.asset, p.asset) AS asset,
                (COALESCE(h.net_amount, 0) + COALESCE(p.net_amount, 0))::bigint AS net_amount
            FROM hourly_totals h
            FULL OUTER JOIN partial_hour p ON h.asset = p.asset
            "#,
        )
        .bind::<BigInt, _>(hour_bucket_ms)
        .bind::<Array<Text>, _>(&cleaned_assets)
        .bind::<BigInt, _>(timestamp_ms)
        .load::<NetDepositRow>(&mut connection)
        .await;

        if res.is_ok() {
            self.metrics.db_requests_succeeded.inc();
        } else {
            self.metrics.db_requests_failed.inc();
        }

        res.map(|rows| {
            rows.into_iter()
                .map(|row| {
                    let mut asset = row.asset;
                    if !asset.starts_with("0x") {
                        asset.insert_str(0, "0x");
                    }
                    (asset, row.net_amount)
                })
                .collect()
        })
        .map_err(|e| OrderbookError::database(format!("Error fetching net deposits: {}", e)))
    }

    /// Running net deposits per asset at the close of each UTC day from `first_day_ms` to
    /// `last_day_ms` (both day starts). Whole hours come from `net_deposits_hourly` and the
    /// current hour from `balances`, the same split `get_net_deposits_from_view` uses.
    pub async fn get_net_deposits_history(
        &self,
        asset_ids: &[String],
        first_day_ms: i64,
        last_day_ms: i64,
    ) -> Result<std::collections::HashMap<String, Vec<(i64, i64)>>, OrderbookError> {
        let mut connection = self.db.connect().await?;
        let _guard = self.metrics.db_latency.start_timer();

        let _ = diesel::sql_query("REFRESH MATERIALIZED VIEW CONCURRENTLY net_deposits_hourly")
            .execute(&mut connection)
            .await;

        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| OrderbookError::internal("System time error"))?
            .as_millis() as i64;
        let hour_bucket_ms = (now_ms / 3600000) * 3600000;

        let cleaned_assets: Vec<String> = asset_ids
            .iter()
            .map(|a| a.strip_prefix("0x").unwrap_or(a).to_string())
            .collect();

        #[derive(QueryableByName)]
        struct NetDepositDayRow {
            #[diesel(sql_type = diesel::sql_types::Text)]
            asset: String,
            #[diesel(sql_type = diesel::sql_types::BigInt)]
            day_ms: i64,
            #[diesel(sql_type = diesel::sql_types::BigInt)]
            net_amount: i64,
        }

        let res = diesel::sql_query(
            r#"
            WITH deltas AS (
                SELECT asset, hour_bucket_ms AS ts, net_amount_delta::numeric AS delta
                FROM net_deposits_hourly
                WHERE hour_bucket_ms < $1
                  AND asset = ANY($2)
                UNION ALL
                SELECT asset, checkpoint_timestamp_ms AS ts,
                       (CASE WHEN deposit THEN amount ELSE -amount END)::numeric AS delta
                FROM balances
                WHERE checkpoint_timestamp_ms >= $1
                  AND asset = ANY($2)
            ),
            daily AS (
                SELECT asset, (ts / 86400000) * 86400000 AS day_ms, SUM(delta) AS delta
                FROM deltas
                GROUP BY asset, (ts / 86400000) * 86400000
            ),
            days AS (
                SELECT generate_series($3::bigint, $4::bigint, 86400000::bigint) AS day_ms
            )
            SELECT a.asset, d.day_ms,
                   COALESCE((
                       SELECT SUM(x.delta) FROM daily x
                       WHERE x.asset = a.asset AND x.day_ms <= d.day_ms
                   ), 0)::bigint AS net_amount
            FROM (SELECT DISTINCT asset FROM daily) a
            CROSS JOIN days d
            ORDER BY a.asset, d.day_ms
            "#,
        )
        .bind::<BigInt, _>(hour_bucket_ms)
        .bind::<Array<Text>, _>(&cleaned_assets)
        .bind::<BigInt, _>(first_day_ms)
        .bind::<BigInt, _>(last_day_ms)
        .load::<NetDepositDayRow>(&mut connection)
        .await;

        if res.is_ok() {
            self.metrics.db_requests_succeeded.inc();
        } else {
            self.metrics.db_requests_failed.inc();
        }

        let rows = res.map_err(|e| {
            OrderbookError::database(format!("Error fetching net deposit history: {}", e))
        })?;
        let mut history: std::collections::HashMap<String, Vec<(i64, i64)>> =
            std::collections::HashMap::new();
        for row in rows {
            let mut asset = row.asset;
            if !asset.starts_with("0x") {
                asset.insert_str(0, "0x");
            }
            history
                .entry(asset)
                .or_default()
                .push((row.day_ms, row.net_amount));
        }
        Ok(history)
    }

    pub async fn get_collateral_events(
        &self,
        start_time: i64,
        end_time: i64,
        limit: i64,
        margin_manager_id_filter: String,
        event_type_filter: String,
        is_base_filter: Option<bool>,
    ) -> Result<Vec<CollateralEvent>, OrderbookError> {
        let mut connection = self.db.connect().await?;
        let _guard = self.metrics.db_latency.start_timer();

        let mut query = schema::collateral_events::table
            .select(CollateralEvent::as_select())
            .filter(
                schema::collateral_events::checkpoint_timestamp_ms.between(start_time, end_time),
            )
            .filter(
                schema::collateral_events::margin_manager_id
                    .like(to_pattern(&margin_manager_id_filter)),
            )
            .filter(schema::collateral_events::event_type.like(to_pattern(&event_type_filter)))
            .order_by(schema::collateral_events::checkpoint_timestamp_ms.desc())
            .limit(limit)
            .into_boxed();

        if let Some(is_base) = is_base_filter {
            query = query.filter(schema::collateral_events::withdraw_base_asset.eq(Some(is_base)));
        }

        let res = query.load::<CollateralEvent>(&mut connection).await;

        if res.is_ok() {
            self.metrics.db_requests_succeeded.inc();
        } else {
            self.metrics.db_requests_failed.inc();
        }

        res.map_err(|_| OrderbookError::database("Error fetching collateral events"))
    }

    pub async fn get_points(
        &self,
        addresses: Option<&[String]>,
    ) -> Result<Vec<(String, i64)>, OrderbookError> {
        let mut connection = self.db.connect().await?;
        let _guard = self.metrics.db_latency.start_timer();

        // Convert to owned Vec for binding, None if empty or not provided
        let addr_filter: Option<Vec<String>> =
            addresses.filter(|a| !a.is_empty()).map(|a| a.to_vec());

        #[derive(QueryableByName)]
        struct PointsRow {
            #[diesel(sql_type = diesel::sql_types::Text)]
            address: String,
            #[diesel(sql_type = diesel::sql_types::BigInt)]
            total_points: i64,
        }

        let res = diesel::sql_query(
            "SELECT address, COALESCE(SUM(amount), 0)::bigint as total_points \
             FROM points \
             WHERE ($1 IS NULL OR address = ANY($1)) \
             GROUP BY address",
        )
        .bind::<Nullable<Array<Text>>, _>(&addr_filter)
        .load::<PointsRow>(&mut connection)
        .await;

        if res.is_ok() {
            self.metrics.db_requests_succeeded.inc();
        } else {
            self.metrics.db_requests_failed.inc();
        }

        res.map(|rows| {
            rows.into_iter()
                .map(|r| (r.address, r.total_points))
                .collect()
        })
        .map_err(|e| OrderbookError::database(format!("Error fetching points: {}", e)))
    }

    // === Fees ===

    pub async fn get_trade_params_updates(
        &self,
        pool_id: &str,
        limit: i64,
    ) -> Result<Vec<TradeParamsUpdate>, OrderbookError> {
        let query = schema::trade_params_update::table
            .select(TradeParamsUpdate::as_select())
            .filter(schema::trade_params_update::pool_id.eq(pool_id.to_string()))
            .order_by(schema::trade_params_update::checkpoint.desc())
            .limit(limit);
        Ok(self.results(query).await?)
    }

    pub async fn get_ecosystem_fee_payments(
        &self,
        pool_id: &str,
        limit: i64,
    ) -> Result<Vec<UnrebatedFeesAccrued>, OrderbookError> {
        let query = schema::unrebated_fees_accrued::table
            .select(UnrebatedFeesAccrued::as_select())
            .filter(schema::unrebated_fees_accrued::pool_id.eq(pool_id.to_string()))
            .order_by(schema::unrebated_fees_accrued::checkpoint.desc())
            .limit(limit);
        Ok(self.results(query).await?)
    }

    /// Fees each pool started with: (pool_id, taker_fee, maker_fee, maker_rebate_share,
    /// whitelisted).
    pub async fn get_initial_pool_fees(
        &self,
    ) -> Result<Vec<(String, i64, i64, i64, bool)>, OrderbookError> {
        let query = schema::pool_created::table.select((
            schema::pool_created::pool_id,
            schema::pool_created::taker_fee,
            schema::pool_created::maker_fee,
            schema::pool_created::maker_rebate_share,
            schema::pool_created::whitelisted_pool,
        ));
        Ok(self.results(query).await?)
    }

    /// The most recent epoch fee update of every pool that has one:
    /// (pool_id, taker_fee, maker_fee, maker_rebate_share).
    pub async fn get_latest_pool_fee_updates(
        &self,
    ) -> Result<Vec<(String, i64, i64, i64)>, OrderbookError> {
        let query = schema::trade_params_update::table
            .select((
                schema::trade_params_update::pool_id,
                schema::trade_params_update::taker_fee,
                schema::trade_params_update::maker_fee,
                schema::trade_params_update::maker_rebate_share,
            ))
            .order_by((
                schema::trade_params_update::pool_id.asc(),
                schema::trade_params_update::checkpoint.desc(),
            ))
            .distinct_on(schema::trade_params_update::pool_id);
        Ok(self.results(query).await?)
    }

    /// A maker's rebates in one pool, totalled per fee asset
    /// (0 = MYSO, 1 = base, 2 = quote): (fee_asset, total as decimal text, fill count).
    pub async fn get_maker_rebate_totals(
        &self,
        pool_id: &str,
        balance_manager_id: &str,
    ) -> Result<Vec<(i16, Option<String>, i64)>, OrderbookError> {
        let query = schema::order_fills::table
            .filter(schema::order_fills::pool_id.eq(pool_id.to_string()))
            .filter(
                schema::order_fills::maker_balance_manager_id.eq(balance_manager_id.to_string()),
            )
            .filter(schema::order_fills::maker_rebate.gt(0))
            .group_by(schema::order_fills::taker_fee_asset)
            .select((
                schema::order_fills::taker_fee_asset,
                sql::<Nullable<Text>>("SUM(maker_rebate)::TEXT"),
                diesel::dsl::count_star(),
            ));
        Ok(self.results(query).await?)
    }
}

#[cfg(test)]
mod fee_payment_tests {
    use super::*;
    use myso_pg_db::{temp::TempDb, DbArgs};
    use orderbook_schema::models::OrderFill;

    #[tokio::test]
    async fn fee_history_filters_pool_and_limit_and_maker_rebates_total_per_asset(
    ) -> anyhow::Result<()> {
        let temporary_database = TempDb::new()?;
        let db = Db::for_write(
            temporary_database.database().url().clone(),
            DbArgs::default(),
        )
        .await?;
        db.run_migrations(Some(&orderbook_schema::MIGRATIONS))
            .await?;
        {
            let mut conn = db.connect().await?;
            let payment = |pool: &str, checkpoint, recipient: &str| UnrebatedFeesAccrued {
                event_digest: format!("payment-{checkpoint}"),
                digest: "tx".into(),
                sender: "payer".into(),
                checkpoint,
                checkpoint_timestamp_ms: 1000,
                package: "0xb0c".into(),
                pool_id: pool.into(),
                recipient: recipient.into(),
                base_type: "test::base::BASE".into(),
                quote_type: "test::quote::QUOTE".into(),
                base_amount: u64::MAX.into(),
                quote_amount: 22u64.into(),
                myso_amount: 33u64.into(),
            };
            diesel::insert_into(schema::unrebated_fees_accrued::table)
                .values(vec![
                    payment("pool-a", 10, "first-wallet"),
                    payment("pool-a", 11, "new-wallet"),
                    payment("pool-b", 12, "other-wallet"),
                ])
                .execute(&mut conn)
                .await?;
            let fill = |id: &str, pool: &str, maker: &str, asset: i16, rebate: i64| OrderFill {
                event_digest: format!("fill-{id}"),
                digest: "tx".into(),
                sender: "taker".into(),
                checkpoint: 11,
                checkpoint_timestamp_ms: 1000,
                package: "0xb0c".into(),
                pool_id: pool.into(),
                maker_order_id: "1".into(),
                taker_order_id: "2".into(),
                maker_client_order_id: 0,
                taker_client_order_id: 0,
                price: 1,
                taker_fee: rebate.saturating_mul(2),
                taker_fee_is_myso: asset == 0,
                taker_fee_asset: asset,
                maker_fee: 0,
                maker_fee_is_myso: false,
                maker_fee_asset: 2,
                maker_rebate: rebate,
                taker_is_bid: true,
                base_quantity: 1,
                quote_quantity: 1,
                maker_balance_manager_id: maker.into(),
                taker_balance_manager_id: "taker-bm".into(),
                onchain_timestamp: 1000,
            };
            diesel::insert_into(schema::order_fills::table)
                .values(vec![
                    fill("1", "pool-a", "maker-a", 1, i64::MAX),
                    fill("2", "pool-a", "maker-a", 1, 1),
                    fill("3", "pool-a", "maker-a", 0, 33),
                    fill("4", "pool-b", "maker-a", 2, 50),
                    fill("5", "pool-a", "maker-b", 2, 70),
                    fill("6", "pool-a", "maker-a", 2, 0),
                ])
                .execute(&mut conn)
                .await?;
        }
        let registry = Registry::new();
        let reader = Reader::new_with_shared_db(db, RpcMetrics::new(&registry), &registry).await?;
        let payments = reader.get_ecosystem_fee_payments("pool-a", 1).await?;
        assert_eq!(payments.len(), 1);
        assert_eq!(payments[0].recipient, "new-wallet");
        assert_eq!(payments[0].base_amount.to_string(), u64::MAX.to_string());
        let payments = reader.get_ecosystem_fee_payments("pool-a", 100).await?;
        assert_eq!(payments.len(), 2);
        assert_eq!(payments[1].recipient, "first-wallet");
        let mut totals = reader.get_maker_rebate_totals("pool-a", "maker-a").await?;
        totals.sort();
        // Sums past i64 do not overflow; other pools, other makers and zero rebates are excluded.
        let base_total = (i64::MAX as i128 + 1).to_string();
        assert_eq!(
            totals,
            vec![(0, Some("33".to_string()), 1), (1, Some(base_total), 2)]
        );
        Ok(())
    }
}
