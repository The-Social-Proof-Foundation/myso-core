// Copyright (c) Mysten Labs, Inc.
// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

//! Analytics indexer builder.

use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use anyhow::Result;
use anyhow::bail;
use object_store::ClientOptions;
use object_store::aws::AmazonS3Builder;
use object_store::azure::MicrosoftAzureBuilder;
use object_store::gcp::GoogleCloudStorageBuilder;
use object_store::local::LocalFileSystem;
use reqwest::header::HeaderMap;
use reqwest::header::HeaderName;
use reqwest::header::HeaderValue;
use tokio_util::sync::CancellationToken;
use tracing::info;
use tracing::warn;

use myso_indexer_alt_framework::Indexer;
use myso_indexer_alt_framework::service::Service;
use myso_rpc::Client as RpcClient;
use myso_rpc::client::HeadersInterceptor;
use myso_rpc::proto::myso::rpc::v2::GetServiceInfoRequest;

use crate::config::IndexerConfig;
use crate::config::OutputStoreConfig;
use crate::metrics::Metrics;
use crate::package_store::PackageCache;
use crate::progress_monitoring::spawn_snowflake_monitors;
use crate::store::AnalyticsStore;

/// The network's chain identifier from JSON-RPC `myso_getChainIdentifier`. A network reset changes it.
async fn fetch_chain_identifier(config: &IndexerConfig) -> Result<String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()?;
    let mut request = client.post(&config.rpc_api_url).json(&serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "myso_getChainIdentifier",
        "params": [],
    }));
    if let Some(user) = config.rpc_username.as_deref() {
        request = request.basic_auth(user, config.rpc_password.as_deref());
    }
    let body: serde_json::Value = request
        .send()
        .await
        .and_then(|response| response.error_for_status())
        .with_context(|| format!("Fetch chain identifier from {}", config.rpc_api_url))?
        .json()
        .await
        .context("Parse chain identifier response")?;
    body["result"]
        .as_str()
        .map(str::to_string)
        .with_context(|| format!("No chain identifier in RPC response: {body}"))
}

/// Checkpoints left between the fullnode's pruning edge and where indexing starts, so the first
/// ones are not pruned before they are fetched.
const PRUNING_MARGIN_CHECKPOINTS: u64 = 1_000;

/// The oldest checkpoint the fullnode still serves with its objects.
async fn fetch_lowest_available_checkpoint(config: &IndexerConfig) -> Result<u64> {
    let mut client = RpcClient::new(config.rpc_api_url.as_str())?;
    if let Some(user) = config.rpc_username.as_deref() {
        let mut headers = HeadersInterceptor::new();
        headers.basic_auth(user, config.rpc_password.as_deref());
        client = client.with_headers(headers);
    }
    let info = client
        .ledger_client()
        .get_service_info(GetServiceInfoRequest::default())
        .await
        .with_context(|| format!("Fetch service info from {}", config.rpc_api_url))?
        .into_inner();
    Ok(info
        .lowest_available_checkpoint_objects
        .max(info.lowest_available_checkpoint)
        .unwrap_or(0))
}

/// Moves the configured start past checkpoints the fullnode has pruned; it never serves them again.
fn first_available_checkpoint(configured: Option<u64>, lowest_available: u64) -> Option<u64> {
    if lowest_available <= configured.unwrap_or(0) {
        return configured;
    }
    Some(lowest_available + PRUNING_MARGIN_CHECKPOINTS)
}

/// Build and run an analytics indexer, returning a Service handle.
pub async fn build_analytics_indexer(
    config: IndexerConfig,
    metrics: Metrics,
    registry: prometheus::Registry,
) -> Result<Service> {
    config.validate()?;

    let store = match &config.output_store {
        crate::config::OutputStoreConfig::ClickHouse {
            host,
            port,
            user,
            password,
            database,
        } => {
            let db = database.as_deref().unwrap_or("default");
            info!(host, port, database = db, "Connecting to ClickHouse");
            let ch_store =
                crate::store::ClickHouseStore::new(host, *port, user, password.as_deref(), db)?;
            let db_prefix = format!("{}.", db);
            // ReplacingMergeTree keyed on each row's identity: a redeploy that overlaps the old
            // instance, or a retried insert, writes some checkpoints twice, and merges keep one copy.
            // Existing MergeTree tables are not converted by `IF NOT EXISTS`; migrate them by hand.
            ch_store
                .bridge
                .execute(&format!(
                    "CREATE TABLE IF NOT EXISTS {}transactions (\
                    checkpoint_sequence_number UInt64, transaction_digest String, sender String, \
                    timestamp_ms Int64, tx_kind LowCardinality(String), gas_computation_cost UInt64, \
                    gas_storage_cost UInt64, gas_storage_rebate UInt64, status UInt8, epoch UInt64, \
                    gas_price UInt64, gas_budget UInt64, gas_owner String, is_sponsored UInt8, \
                    created_objects UInt32, mutated_objects UInt32, execution_error Nullable(String), \
                    indexed_at DateTime64(3, 'UTC') DEFAULT now()) \
                    ENGINE = ReplacingMergeTree(indexed_at) ORDER BY (checkpoint_sequence_number, transaction_digest)",
                    db_prefix
                ))
                .await
                .map_err(|e| anyhow::anyhow!("Create ClickHouse table: {}", e))?;
            ch_store
                .bridge
                .execute(&format!(
                    "CREATE TABLE IF NOT EXISTS {}events (\
                    checkpoint_sequence_number UInt64, transaction_digest String, event_index UInt64, \
                    epoch UInt64, timestamp_ms Int64, sender String, package String, module String, \
                    event_type LowCardinality(String), event_json String, bcs_length UInt64, \
                    indexed_at DateTime64(3, 'UTC') DEFAULT now()) \
                    ENGINE = ReplacingMergeTree(indexed_at) ORDER BY (checkpoint_sequence_number, transaction_digest, event_index)",
                    db_prefix
                ))
                .await
                .map_err(|e| anyhow::anyhow!("Create ClickHouse events table: {}", e))?;
            ch_store
                .bridge
                .execute(&format!(
                    "CREATE TABLE IF NOT EXISTS {}move_calls (\
                    checkpoint_sequence_number UInt64, transaction_digest String, cmd_idx UInt64, \
                    epoch UInt64, timestamp_ms Int64, package String, module LowCardinality(String), \
                    function LowCardinality(String), indexed_at DateTime64(3, 'UTC') DEFAULT now()) \
                    ENGINE = ReplacingMergeTree(indexed_at) ORDER BY (checkpoint_sequence_number, transaction_digest, cmd_idx)",
                    db_prefix
                ))
                .await
                .map_err(|e| anyhow::anyhow!("Create ClickHouse move_calls table: {}", e))?;
            ch_store
                .bridge
                .execute(&format!(
                    "CREATE TABLE IF NOT EXISTS {}objects (\
                    object_id String, version UInt64, digest String, type_ Nullable(String), \
                    checkpoint_sequence_number UInt64, epoch UInt64, timestamp_ms Int64, \
                    owner_type Nullable(String), owner_address Nullable(String), object_status String, \
                    initial_shared_version Nullable(UInt64), previous_transaction String, \
                    has_public_transfer UInt8, is_consensus UInt8, storage_rebate Nullable(UInt64), \
                    bcs String, coin_type Nullable(String), coin_balance Nullable(UInt64), \
                    struct_tag Nullable(String), object_json Nullable(String), bcs_length UInt64, \
                    indexed_at DateTime64(3, 'UTC') DEFAULT now()) \
                    ENGINE = ReplacingMergeTree(indexed_at) ORDER BY (checkpoint_sequence_number, object_id, version)",
                    db_prefix
                ))
                .await
                .map_err(|e| anyhow::anyhow!("Create ClickHouse objects table: {}", e))?;
            ch_store
                .bridge
                .execute(&format!(
                    "CREATE TABLE IF NOT EXISTS {}balance_changes (\
                    checkpoint_sequence_number UInt64, transaction_digest String, epoch UInt64, \
                    timestamp_ms Int64, owner String, coin_type String, amount Int64, \
                    indexed_at DateTime64(3, 'UTC') DEFAULT now()) \
                    ENGINE = ReplacingMergeTree(indexed_at) ORDER BY (checkpoint_sequence_number, transaction_digest, owner, coin_type)",
                    db_prefix
                ))
                .await
                .map_err(|e| anyhow::anyhow!("Create ClickHouse balance_changes table: {}", e))?;
            // Before any pipeline reads its watermark, so a reset chain is indexed from genesis.
            let chain_identifier = fetch_chain_identifier(&config).await?;
            ch_store
                .clear_tables_on_chain_change(&db_prefix, &chain_identifier)
                .await?;
            AnalyticsStore::new_clickhouse(ch_store, config.clone(), metrics.clone())
        }
        _ => {
            let object_store = create_object_store(&config.output_store)?;
            AnalyticsStore::new(object_store.clone(), config.clone(), metrics.clone())
        }
    };

    // Streaming mode ingests from the fullnode, which prunes; the checkpoint store does not.
    let first_checkpoint = if config.streaming_url.is_some() {
        let lowest_available = fetch_lowest_available_checkpoint(&config).await?;
        let first_checkpoint =
            first_available_checkpoint(config.first_checkpoint, lowest_available);
        if first_checkpoint != config.first_checkpoint {
            warn!(
                configured = config.first_checkpoint,
                lowest_available,
                first_checkpoint,
                "The fullnode pruned the configured first checkpoint; starting later"
            );
        }
        first_checkpoint
    } else {
        config.first_checkpoint
    };

    // Find checkpoint range (snaps to file boundaries in migration mode)
    let (adjusted_first_checkpoint, adjusted_last_checkpoint) = store
        .find_checkpoint_range(first_checkpoint, config.last_checkpoint)
        .await?;

    let work_dir = if let Some(ref work_dir) = config.work_dir {
        tempfile::Builder::new()
            .prefix("myso-analytics-indexer-")
            .tempdir_in(work_dir)?
            .keep()
    } else {
        tempfile::Builder::new()
            .prefix("myso-analytics-indexer-")
            .tempdir()?
            .keep()
    };

    let package_cache_path = work_dir.join("package_cache");
    let package_cache = Arc::new(PackageCache::new(&package_cache_path, &config.rpc_api_url));

    let indexer_args = myso_indexer_alt_framework::IndexerArgs {
        first_checkpoint: adjusted_first_checkpoint,
        last_checkpoint: adjusted_last_checkpoint,
        pipeline: vec![],
        task: Default::default(),
    };

    // When streaming is configured, use gRPC GetCheckpoint for ingestion fallback (when outside
    // buffer). This avoids depending on checkpoint-blob-indexer/remote store.
    let ingestion_args = if config.streaming_url.is_some() {
        myso_indexer_alt_framework::ingestion::ingestion_client::IngestionClientArgs {
            rpc_api_url: Some(config.rpc_api_url.parse()?),
            rpc_username: config.rpc_username.clone(),
            rpc_password: config.rpc_password.clone(),
            ..Default::default()
        }
    } else {
        myso_indexer_alt_framework::ingestion::ingestion_client::IngestionClientArgs {
            remote_store_url: config
                .remote_store_url
                .as_ref()
                .map(|u| url::Url::parse(u))
                .transpose()?,
            local_ingestion_path: config.local_ingestion_path.clone(),
            rpc_api_url: Some(config.rpc_api_url.parse()?),
            rpc_username: config.rpc_username.clone(),
            rpc_password: config.rpc_password.clone(),
            ..Default::default()
        }
    };

    let client_args = myso_indexer_alt_framework::ingestion::ClientArgs {
        ingestion: ingestion_args,
        streaming: myso_indexer_alt_framework::ingestion::streaming_client::StreamingClientArgs {
            streaming_url: config
                .streaming_url
                .as_ref()
                .map(|url| url.parse())
                .transpose()?,
        },
    };

    let ingestion_config = config.ingestion.clone();

    let mut indexer = Indexer::new(
        store.clone(),
        indexer_args,
        client_args,
        ingestion_config,
        None,
        &registry,
    )
    .await?;

    for pipeline_config in config.pipeline_configs() {
        info!("Registering pipeline: {}", pipeline_config.pipeline);
        pipeline_config
            .pipeline
            .register(
                &mut indexer,
                pipeline_config,
                package_cache.clone(),
                metrics.clone(),
                config.sequential.clone(),
            )
            .await?;
    }

    // Spawn Snowflake monitors (if configured)
    let cancel = CancellationToken::new();
    let sf_handles = spawn_snowflake_monitors(&config, metrics, cancel.clone())?;

    // Run the indexer and register shutdown signals
    let service = indexer.run().await?;
    Ok(service
        .with_shutdown_signal(async move {
            store.shutdown().await;
        })
        .with_shutdown_signal(async move {
            cancel.cancel();
            for handle in sf_handles {
                let _ = handle.await;
            }
        }))
}

fn create_object_store(config: &OutputStoreConfig) -> Result<Arc<dyn object_store::ObjectStore>> {
    match config {
        OutputStoreConfig::ClickHouse { .. } => {
            bail!("Use build_analytics_indexer_clickhouse for ClickHouse output")
        }
        OutputStoreConfig::Gcs {
            bucket,
            service_account_path,
            custom_headers,
            request_timeout_secs,
        } => {
            let mut client_options =
                ClientOptions::default().with_timeout(Duration::from_secs(*request_timeout_secs));

            // Apply custom headers (e.g., for requester-pays buckets)
            if let Some(headers_map) = custom_headers {
                let mut headers = HeaderMap::new();
                for (key, value) in headers_map {
                    headers.insert(
                        HeaderName::try_from(key.as_str())?,
                        HeaderValue::from_str(value)?,
                    );
                }
                client_options = client_options.with_default_headers(headers);
            }

            GoogleCloudStorageBuilder::new()
                .with_client_options(client_options)
                .with_bucket_name(bucket)
                .with_service_account_path(service_account_path.to_string_lossy())
                .build()
                .map(|s| Arc::new(s) as Arc<dyn object_store::ObjectStore>)
                .context("Failed to create GCS store")
        }
        OutputStoreConfig::S3 {
            bucket,
            region,
            access_key_id,
            secret_access_key,
            endpoint,
            request_timeout_secs,
        } => {
            let client_options =
                ClientOptions::default().with_timeout(Duration::from_secs(*request_timeout_secs));
            let mut builder = AmazonS3Builder::new()
                .with_client_options(client_options)
                .with_bucket_name(bucket)
                .with_region(region);
            if let Some(key) = access_key_id {
                builder = builder.with_access_key_id(key);
            }
            if let Some(secret) = secret_access_key {
                builder = builder.with_secret_access_key(secret);
            }
            if let Some(ep) = endpoint {
                builder = builder.with_endpoint(ep);
            }
            builder
                .build()
                .map(|s| Arc::new(s) as Arc<dyn object_store::ObjectStore>)
                .context("Failed to create S3 store")
        }
        OutputStoreConfig::Azure {
            container,
            account,
            access_key,
            request_timeout_secs,
        } => {
            let client_options =
                ClientOptions::default().with_timeout(Duration::from_secs(*request_timeout_secs));
            MicrosoftAzureBuilder::new()
                .with_client_options(client_options)
                .with_container_name(container)
                .with_account(account)
                .with_access_key(access_key)
                .build()
                .map(|s| Arc::new(s) as Arc<dyn object_store::ObjectStore>)
                .context("Failed to create Azure store")
        }
        OutputStoreConfig::File { path } => LocalFileSystem::new_with_prefix(path)
            .map(|s| Arc::new(s) as Arc<dyn object_store::ObjectStore>)
            .context("Failed to create file store"),
        OutputStoreConfig::Custom(store) => Ok(store.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_moves_past_pruned_checkpoints() {
        let margin = PRUNING_MARGIN_CHECKPOINTS;
        assert_eq!(first_available_checkpoint(Some(0), 500), Some(500 + margin));
        assert_eq!(first_available_checkpoint(None, 500), Some(500 + margin));
    }

    #[test]
    fn start_is_kept_when_the_fullnode_still_has_it() {
        assert_eq!(first_available_checkpoint(Some(900), 500), Some(900));
        assert_eq!(first_available_checkpoint(Some(0), 0), Some(0));
        assert_eq!(first_available_checkpoint(None, 0), None);
    }
}
