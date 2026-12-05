// Copyright (c) Mysten Labs, Inc.
// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

//! BridgeActionExecutor receives BridgeActions (from BridgeOrchestrator),
//! collects bridge authority signatures and submit signatures on chain.

use crate::retry_with_max_elapsed_time;
use crate::types::IsBridgePaused;
use crate::utils::EthProvider;
use alloy::network::EthereumWallet;
use alloy::primitives::{Address as EthAddress, Bytes};
use alloy::providers::ProviderBuilder;
use alloy::signers::local::PrivateKeySigner;
use arc_swap::ArcSwap;
use fastcrypto::traits::ToFromBytes;
use myso_json_rpc_types::MySoExecutionStatus;
use myso_types::TypeTag;
use myso_types::transaction::ObjectArg;
use myso_types::{
    base_types::{MySoAddress, ObjectID, ObjectRef},
    crypto::{MySoKeyPair, Signature},
    digests::TransactionDigest,
    event::EventID,
    gas_coin::GasCoin,
    object::Owner,
    transaction::Transaction,
};
use mysten_metrics::spawn_logged_monitored_task;
use shared_crypto::intent::{Intent, IntentMessage};

use crate::abi::{EthMySoBridge, NativeBridgeAssets, eth_myso_bridge};
use crate::encoding::BridgeMessageEncoding;
use crate::events::{
    TokenTransferAlreadyApproved, TokenTransferAlreadyClaimed, TokenTransferApproved,
    TokenTransferClaimed,
};
use crate::metrics::BridgeMetrics;
use crate::{
    client::bridge_authority_aggregator::BridgeAuthorityAggregator,
    encoding::TOKEN_TRANSFER_MESSAGE_VERSION_V2,
    error::BridgeError,
    myso_client::{ExecuteTransactionResult, MySoClient, MySoClientInner},
    myso_transaction_builder::build_myso_transaction,
    storage::BridgeOrchestratorTables,
    types::{BridgeAction, BridgeActionStatus, BridgeActionType, VerifiedCertifiedBridgeAction},
};
use std::collections::HashMap;
use std::str::FromStr;
use std::sync::Arc;
use tokio::sync::Semaphore;
use tokio::time::{Duration, Instant};
use tracing::{Instrument, error, info, instrument, warn};

pub const CHANNEL_SIZE: usize = 1000;
pub const SIGNING_CONCURRENCY: usize = 10;

// delay schedule: at most 16 times including the initial attempt
// 0.1s, 0.2s, 0.4s, 0.8s, 1.6s, 3.2s, 6.4s, 12.8s, 25.6s, 51.2s, 102.4s, 204.8s, 409.6s, 819.2s, 1638.4s
pub const MAX_SIGNING_ATTEMPTS: u64 = 16;
pub const MAX_EXECUTION_ATTEMPTS: u64 = 16;

async fn delay(attempt_times: u64) {
    let delay_ms = 100 * 2_u64.pow(attempt_times as u32);
    tokio::time::sleep(tokio::time::Duration::from_millis(delay_ms)).await;
}

#[derive(Debug)]
pub struct BridgeActionExecutionWrapper(pub BridgeAction, pub u64);

#[derive(Debug)]
pub struct CertifiedBridgeActionExecutionWrapper(pub VerifiedCertifiedBridgeAction, pub u64);

pub trait BridgeActionExecutorTrait {
    fn run(
        self,
    ) -> (
        Vec<tokio::task::JoinHandle<()>>,
        mysten_metrics::metered_channel::Sender<BridgeActionExecutionWrapper>,
    );
}

/// How often the reconciler reads MySo bridge records. MySo reads are our own node, so this
/// can be frequent; EVM is only read per transfer, after `ETH_RELEASE_GRACE`.
const ETH_RELEASE_RECONCILE_INTERVAL: Duration = Duration::from_secs(5);
/// Time an approved transfer gets to reach EVM before the reconciler checks EVM for it, and the
/// wait between EVM checks of a transfer that is still unprocessed.
const ETH_RELEASE_GRACE: Duration = Duration::from_secs(60);
/// Records read per pass, so a long backlog doesn't stall a single pass.
const ETH_RELEASE_RECONCILE_BATCH: u64 = 200;

struct EthVaultRelease {
    signer: PrivateKeySigner,
    provider: EthProvider,
    bridge_address: EthAddress,
}

pub struct BridgeActionExecutor<C> {
    myso_client: Arc<MySoClient<C>>,
    bridge_auth_agg: Arc<ArcSwap<BridgeAuthorityAggregator>>,
    key: MySoKeyPair,
    myso_address: MySoAddress,
    gas_object_id: ObjectID,
    store: Arc<BridgeOrchestratorTables>,
    bridge_object_arg: ObjectArg,
    myso_token_type_tags: Arc<ArcSwap<HashMap<u8, TypeTag>>>,
    bridge_pause_rx: tokio::sync::watch::Receiver<IsBridgePaused>,
    metrics: Arc<BridgeMetrics>,
    eth_vault_release: Option<Arc<EthVaultRelease>>,
}

impl<C> BridgeActionExecutorTrait for BridgeActionExecutor<C>
where
    C: MySoClientInner + 'static,
{
    fn run(
        self,
    ) -> (
        Vec<tokio::task::JoinHandle<()>>,
        mysten_metrics::metered_channel::Sender<BridgeActionExecutionWrapper>,
    ) {
        let (tasks, sender, _) = self.run_inner();
        (tasks, sender)
    }
}

impl<C> BridgeActionExecutor<C>
where
    C: MySoClientInner + 'static,
{
    pub async fn new(
        myso_client: Arc<MySoClient<C>>,
        bridge_auth_agg: Arc<ArcSwap<BridgeAuthorityAggregator>>,
        store: Arc<BridgeOrchestratorTables>,
        key: MySoKeyPair,
        myso_address: MySoAddress,
        gas_object_id: ObjectID,
        myso_token_type_tags: Arc<ArcSwap<HashMap<u8, TypeTag>>>,
        bridge_pause_rx: tokio::sync::watch::Receiver<IsBridgePaused>,
        metrics: Arc<BridgeMetrics>,
        relayer_eth_signer: Option<PrivateKeySigner>,
        eth_provider: Option<EthProvider>,
        eth_bridge_address: Option<EthAddress>,
    ) -> Self {
        let bridge_object_arg = myso_client
            .get_mutable_bridge_object_arg_must_succeed()
            .await;
        let eth_vault_release = match (relayer_eth_signer, eth_provider, eth_bridge_address) {
            (Some(signer), Some(provider), Some(bridge_address)) => {
                Some(Arc::new(EthVaultRelease {
                    signer,
                    provider,
                    bridge_address,
                }))
            }
            _ => {
                warn!(
                    "Relayer ETH signer, provider, or proxy missing; MySo-to-EVM vault release will be skipped"
                );
                None
            }
        };
        Self {
            myso_client,
            bridge_auth_agg,
            store,
            key,
            gas_object_id,
            myso_address,
            bridge_object_arg,
            myso_token_type_tags,
            bridge_pause_rx,
            metrics,
            eth_vault_release,
        }
    }

    fn run_inner(
        self,
    ) -> (
        Vec<tokio::task::JoinHandle<()>>,
        mysten_metrics::metered_channel::Sender<BridgeActionExecutionWrapper>,
        mysten_metrics::metered_channel::Sender<CertifiedBridgeActionExecutionWrapper>,
    ) {
        let key = self.key;

        let (sender, receiver) = mysten_metrics::metered_channel::channel(
            CHANNEL_SIZE,
            &mysten_metrics::get_metrics()
                .unwrap()
                .channel_inflight
                .with_label_values(&["executor_signing_queue"]),
        );

        let (execution_tx, execution_rx) = mysten_metrics::metered_channel::channel(
            CHANNEL_SIZE,
            &mysten_metrics::get_metrics()
                .unwrap()
                .channel_inflight
                .with_label_values(&["executor_execution_queue"]),
        );
        let execution_tx_clone = execution_tx.clone();
        let sender_clone = sender.clone();
        let store_clone = self.store.clone();
        let client_clone = self.myso_client.clone();
        let mut tasks = vec![];
        let metrics = self.metrics.clone();
        tasks.push(spawn_logged_monitored_task!(
            Self::run_signature_aggregation_loop(
                client_clone,
                self.bridge_auth_agg,
                store_clone,
                sender_clone,
                receiver,
                execution_tx_clone,
                metrics,
            )
        ));

        let metrics = self.metrics.clone();
        let execution_tx_clone = execution_tx.clone();
        // The spawn macro moves what it captures, so the reconciler's handles are cloned first.
        let reconciler = self.eth_vault_release.clone().map(|release| {
            (
                self.myso_client.clone(),
                release,
                self.store.clone(),
                self.bridge_pause_rx.clone(),
            )
        });
        tasks.push(spawn_logged_monitored_task!(
            Self::run_onchain_execution_loop(
                self.myso_client.clone(),
                key,
                self.myso_address,
                self.gas_object_id,
                self.store.clone(),
                execution_tx_clone,
                execution_rx,
                self.bridge_object_arg,
                self.myso_token_type_tags,
                self.bridge_pause_rx,
                metrics,
                self.eth_vault_release,
            )
        ));
        if let Some((myso_client, release, store, bridge_pause_rx)) = reconciler {
            tasks.push(spawn_logged_monitored_task!(run_eth_release_reconciler(
                myso_client,
                release,
                store,
                bridge_pause_rx,
            )));
        }
        (tasks, sender, execution_tx)
    }

    async fn run_signature_aggregation_loop(
        myso_client: Arc<MySoClient<C>>,
        auth_agg: Arc<ArcSwap<BridgeAuthorityAggregator>>,
        store: Arc<BridgeOrchestratorTables>,
        signing_queue_sender: mysten_metrics::metered_channel::Sender<BridgeActionExecutionWrapper>,
        mut signing_queue_receiver: mysten_metrics::metered_channel::Receiver<
            BridgeActionExecutionWrapper,
        >,
        execution_queue_sender: mysten_metrics::metered_channel::Sender<
            CertifiedBridgeActionExecutionWrapper,
        >,
        metrics: Arc<BridgeMetrics>,
    ) {
        info!("Starting run_signature_aggregation_loop");
        let semaphore = Arc::new(Semaphore::new(SIGNING_CONCURRENCY));
        while let Some(action) = signing_queue_receiver.recv().await {
            Self::handle_signing_task(
                &semaphore,
                &auth_agg,
                &signing_queue_sender,
                &execution_queue_sender,
                &myso_client,
                &store,
                action,
                &metrics,
            )
            .await;
        }
    }

    async fn should_proceed_signing(myso_client: &Arc<MySoClient<C>>) -> bool {
        let Ok(Ok(is_paused)) =
            retry_with_max_elapsed_time!(myso_client.is_bridge_paused(), Duration::from_secs(600))
        else {
            error!("Failed to get bridge status after retry");
            return false;
        };
        !is_paused
    }

    #[instrument(level = "error", skip_all, fields(action_key=?action.0.key(), attempt_times=?action.1))]
    async fn handle_signing_task(
        semaphore: &Arc<Semaphore>,
        auth_agg: &Arc<ArcSwap<BridgeAuthorityAggregator>>,
        signing_queue_sender: &mysten_metrics::metered_channel::Sender<
            BridgeActionExecutionWrapper,
        >,
        execution_queue_sender: &mysten_metrics::metered_channel::Sender<
            CertifiedBridgeActionExecutionWrapper,
        >,
        myso_client: &Arc<MySoClient<C>>,
        store: &Arc<BridgeOrchestratorTables>,
        action: BridgeActionExecutionWrapper,
        metrics: &Arc<BridgeMetrics>,
    ) {
        metrics.action_executor_signing_queue_received_actions.inc();
        let action_key = action.0.key();
        info!("Received action for signing: {:?}", action.0);

        // TODO: this is a temporary fix to avoid signing when the bridge is paused.
        // but the way is implemented is not ideal:
        // 1. it should check the direction
        // 2. should use a better mechanism to check the bridge status instead of polling for each action
        let should_proceed = Self::should_proceed_signing(myso_client).await;
        if !should_proceed {
            metrics.action_executor_signing_queue_skipped_actions.inc();
            warn!("skipping signing task: {:?}", action_key);
            return;
        }

        let auth_agg_clone = auth_agg.clone();
        let signing_queue_sender_clone = signing_queue_sender.clone();
        let execution_queue_sender_clone = execution_queue_sender.clone();
        let myso_client_clone = myso_client.clone();
        let store_clone = store.clone();
        let metrics_clone = metrics.clone();
        let semaphore_clone = semaphore.clone();
        spawn_logged_monitored_task!(
            Self::request_signatures(
                semaphore_clone,
                myso_client_clone,
                auth_agg_clone,
                action,
                store_clone,
                signing_queue_sender_clone,
                execution_queue_sender_clone,
                metrics_clone,
            )
            .instrument(tracing::debug_span!("request_signatures", action_key=?action_key)),
            "request_signatures"
        );
    }

    // Checks if the action is already processed on chain.
    // If yes, skip this action and remove it from the pending log.
    // Returns true if the action is already processed.
    async fn handle_already_processed_token_transfer_action_maybe(
        myso_client: &Arc<MySoClient<C>>,
        action: &BridgeAction,
        store: &Arc<BridgeOrchestratorTables>,
        metrics: &Arc<BridgeMetrics>,
    ) -> bool {
        let status = myso_client
            .get_token_transfer_action_onchain_status_until_success(
                action.chain_id() as u8,
                action.seq_number(),
            )
            .await;
        match status {
            BridgeActionStatus::Approved | BridgeActionStatus::Claimed => {
                if matches!(
                    action,
                    BridgeAction::EthToMySoBridgeAction(_)
                        | BridgeAction::EthToMySoTokenTransferV2(_)
                ) {
                    Self::report_eth_to_myso_nonce_collision(myso_client, action, metrics).await;
                }
                info!(
                    "Action already approved or claimed, removing action from pending logs: {:?}",
                    action
                );
                metrics.action_executor_already_processed_actions.inc();
                store
                    .remove_pending_actions(&[action.digest()])
                    .unwrap_or_else(|e| {
                        panic!("Write to DB should not fail: {:?}", e);
                    });
                true
            }
            // Although theoretically a legit MySoToEthBridgeAction should not have
            // status `NotFound`
            BridgeActionStatus::Pending | BridgeActionStatus::NotFound => false,
        }
    }

    /// MySo keys inbound transfers by (source chain, nonce) across EVM bridge deployments. A
    /// redeployed EVM bridge that restarts its numbering emits deposits under numbers MySo already
    /// used for a different transfer; those burns can never be claimed, so surface them loudly.
    async fn report_eth_to_myso_nonce_collision(
        myso_client: &Arc<MySoClient<C>>,
        action: &BridgeAction,
        metrics: &Arc<BridgeMetrics>,
    ) {
        let Ok(payload) = action.as_payload_bytes() else {
            return;
        };
        match myso_client
            .get_bridge_record(action.chain_id() as u8, action.seq_number())
            .await
        {
            Ok(Some(record)) if record.message.payload != payload => {
                metrics.err_eth_to_myso_nonce_collision.inc();
                error!(
                    ?action,
                    "Manual intervention is required. EVM deposit reuses a transfer number MySo \
                     already claimed for a different transfer, so it can never be claimed. The \
                     EVM bridge must continue earlier deployments' numbering (firstDepositNonce)."
                );
            }
            Ok(_) => {}
            Err(err) => warn!(
                ?err,
                "Failed to read MySo bridge record for collision check"
            ),
        }
    }

    // TODO: introduce a way to properly stagger the handling
    // for various validators.
    async fn request_signatures(
        semaphore: Arc<Semaphore>,
        myso_client: Arc<MySoClient<C>>,
        auth_agg: Arc<ArcSwap<BridgeAuthorityAggregator>>,
        action: BridgeActionExecutionWrapper,
        store: Arc<BridgeOrchestratorTables>,
        signing_queue_sender: mysten_metrics::metered_channel::Sender<BridgeActionExecutionWrapper>,
        execution_queue_sender: mysten_metrics::metered_channel::Sender<
            CertifiedBridgeActionExecutionWrapper,
        >,
        metrics: Arc<BridgeMetrics>,
    ) {
        let _permit = semaphore
            .acquire()
            .await
            .expect("semaphore should not be closed");
        info!("requesting signatures");
        let BridgeActionExecutionWrapper(action, attempt_times) = action;

        // Only token transfer action should reach here
        match &action {
            BridgeAction::MySoToEthBridgeAction(_)
            | BridgeAction::MySoToEthTokenTransfer(_)
            | BridgeAction::MySoToEthTokenTransferV2(_)
            | BridgeAction::EthToMySoBridgeAction(_)
            | BridgeAction::EthToMySoTokenTransferV2(_) => (),
            _ => unreachable!("Non token transfer action should not reach here"),
        };

        // If the action is already processed, skip it.
        if Self::handle_already_processed_token_transfer_action_maybe(
            &myso_client,
            &action,
            &store,
            &metrics,
        )
        .await
        {
            return;
        }
        match auth_agg
            .load()
            .request_committee_signatures(action.clone())
            .await
        {
            Ok(certificate) => {
                info!("Sending certificate to execution");
                execution_queue_sender
                    .send(CertifiedBridgeActionExecutionWrapper(certificate, 0))
                    .await
                    .unwrap_or_else(|e| {
                        panic!("Sending to execution queue should not fail: {:?}", e);
                    });
            }
            Err(e) => {
                warn!("Failed to collect sigs for bridge action: {:?}", e);
                metrics.err_signature_aggregation.inc();

                // TODO: spawn a task for this
                if attempt_times >= MAX_SIGNING_ATTEMPTS {
                    metrics.err_signature_aggregation_too_many_failures.inc();
                    error!(
                        "Manual intervention is required. Failed to collect sigs for bridge action after {MAX_SIGNING_ATTEMPTS} attempts: {:?}",
                        e
                    );
                    return;
                }
                delay(attempt_times).await;
                signing_queue_sender
                    .send(BridgeActionExecutionWrapper(action, attempt_times + 1))
                    .await
                    .unwrap_or_else(|e| {
                        panic!("Sending to signing queue should not fail: {:?}", e);
                    });
            }
        }
    }

    // Before calling this function, `key` and `myso_address` need to be
    // verified to match.
    async fn run_onchain_execution_loop(
        myso_client: Arc<MySoClient<C>>,
        myso_key: MySoKeyPair,
        myso_address: MySoAddress,
        gas_object_id: ObjectID,
        store: Arc<BridgeOrchestratorTables>,
        execution_queue_sender: mysten_metrics::metered_channel::Sender<
            CertifiedBridgeActionExecutionWrapper,
        >,
        mut execution_queue_receiver: mysten_metrics::metered_channel::Receiver<
            CertifiedBridgeActionExecutionWrapper,
        >,
        bridge_object_arg: ObjectArg,
        myso_token_type_tags: Arc<ArcSwap<HashMap<u8, TypeTag>>>,
        bridge_pause_rx: tokio::sync::watch::Receiver<IsBridgePaused>,
        metrics: Arc<BridgeMetrics>,
        eth_vault_release: Option<Arc<EthVaultRelease>>,
    ) {
        info!("Starting run_onchain_execution_loop");
        while let Some(certificate_wrapper) = execution_queue_receiver.recv().await {
            // When bridge is paused, skip execution.
            // Skipped actions will be picked up upon node restarting
            // if bridge is unpaused.
            if *bridge_pause_rx.borrow() {
                warn!("Bridge is paused, skipping execution");
                metrics
                    .action_executor_execution_queue_skipped_actions_due_to_pausing
                    .inc();
                continue;
            }
            Self::handle_execution_task(
                certificate_wrapper,
                &myso_client,
                &myso_key,
                &myso_address,
                gas_object_id,
                &store,
                &execution_queue_sender,
                &bridge_object_arg,
                &myso_token_type_tags,
                &metrics,
                eth_vault_release.as_ref(),
            )
            .await;
        }
        panic!("Execution queue closed unexpectedly");
    }

    #[instrument(level = "error", skip_all, fields(action_key=?certificate_wrapper.0.data().key(), attempt_times=?certificate_wrapper.1))]
    async fn handle_execution_task(
        certificate_wrapper: CertifiedBridgeActionExecutionWrapper,
        myso_client: &Arc<MySoClient<C>>,
        myso_key: &MySoKeyPair,
        myso_address: &MySoAddress,
        gas_object_id: ObjectID,
        store: &Arc<BridgeOrchestratorTables>,
        execution_queue_sender: &mysten_metrics::metered_channel::Sender<
            CertifiedBridgeActionExecutionWrapper,
        >,
        bridge_object_arg: &ObjectArg,
        myso_token_type_tags: &ArcSwap<HashMap<u8, TypeTag>>,
        metrics: &Arc<BridgeMetrics>,
        eth_vault_release: Option<&Arc<EthVaultRelease>>,
    ) {
        metrics
            .action_executor_execution_queue_received_actions
            .inc();
        let CertifiedBridgeActionExecutionWrapper(certificate, attempt_times) = certificate_wrapper;
        let action = certificate.data();
        let action_key = action.key();

        info!("Received certified action for execution: {:?}", action);

        // TODO check gas coin balance here. If gas balance too low, do not proceed.
        let (gas_coin, gas_object_ref) =
            Self::get_gas_data_assert_ownership(*myso_address, gas_object_id, myso_client).await;
        metrics.gas_coin_balance.set(gas_coin.value() as i64);

        let ceriticate_clone = certificate.clone();

        // Check once: if the action is already processed, skip it.
        if Self::handle_already_processed_token_transfer_action_maybe(
            myso_client,
            action,
            store,
            metrics,
        )
        .await
        {
            info!("Action already processed, skipping");
            return;
        }

        info!("Building MySo transaction");
        let rgp = myso_client.get_reference_gas_price_until_success().await;
        let tx_data = match build_myso_transaction(
            *myso_address,
            &gas_object_ref,
            ceriticate_clone.clone(),
            *bridge_object_arg,
            myso_token_type_tags.load().as_ref(),
            rgp,
        ) {
            Ok(tx_data) => tx_data,
            Err(BridgeError::UnknownTokenId(token_id)) => {
                // Token not found in local cache - it might be newly registered.
                // Refresh token map from chain and retry.
                info!(
                    "Unknown token_id {}, refreshing token map from chain and retrying",
                    token_id
                );
                match myso_client.get_token_id_map().await {
                    Ok(new_token_map) => {
                        myso_token_type_tags.store(Arc::new(new_token_map));
                        // Retry building transaction with refreshed token map
                        match build_myso_transaction(
                            *myso_address,
                            &gas_object_ref,
                            ceriticate_clone,
                            *bridge_object_arg,
                            myso_token_type_tags.load().as_ref(),
                            rgp,
                        ) {
                            Ok(tx_data) => tx_data,
                            Err(err) => {
                                metrics.err_build_myso_transaction.inc();
                                error!(
                                    "Manual intervention is required. Failed to build transaction after token map refresh for action {:?}: {:?}",
                                    action, err
                                );
                                return;
                            }
                        }
                    }
                    Err(e) => {
                        metrics.err_build_myso_transaction.inc();
                        error!(
                            "Manual intervention is required. Failed to refresh token map: {:?}",
                            e
                        );
                        return;
                    }
                }
            }
            Err(err) => {
                metrics.err_build_myso_transaction.inc();
                error!(
                    "Manual intervention is required. Failed to build transaction for action {:?}: {:?}",
                    action, err
                );
                // This should not happen, but in case it does, we do not want to
                // panic, instead we log here for manual intervention.
                return;
            }
        };
        let sig = Signature::new_secure(
            &IntentMessage::new(Intent::myso_transaction(), &tx_data),
            myso_key,
        );
        let signed_tx = Transaction::from_data(tx_data, vec![sig]);
        let tx_digest = *signed_tx.digest();

        // Check twice: If the action is already processed, skip it.
        if Self::handle_already_processed_token_transfer_action_maybe(
            myso_client,
            action,
            store,
            metrics,
        )
        .await
        {
            info!("Action already processed, skipping");
            return;
        }

        info!(?tx_digest, ?gas_object_ref, "Sending transaction to MySo");
        match myso_client
            .execute_transaction_block_with_effects(signed_tx)
            .await
        {
            Ok(resp) => {
                let committee_sigs: Vec<Vec<u8>> = certificate
                    .auth_sig()
                    .signatures
                    .values()
                    .map(|sig| sig.as_bytes().to_vec())
                    .collect();
                Self::handle_execution_effects(
                    tx_digest,
                    resp,
                    store,
                    action,
                    metrics,
                    myso_client,
                    eth_vault_release,
                    &committee_sigs,
                )
                .await
            }

            // If the transaction did not go through, retry up to a certain times.
            Err(err) => {
                error!(
                    ?action_key,
                    ?tx_digest,
                    "MySo transaction failed at signing: {err:?}"
                );
                metrics.err_myso_transaction_submission.inc();
                let metrics_clone = metrics.clone();
                // Do this in a separate task so we won't deadlock here
                let sender_clone = execution_queue_sender.clone();
                spawn_logged_monitored_task!(async move {
                    // If it fails for too many times, log and ask for manual intervention.
                    if attempt_times >= MAX_EXECUTION_ATTEMPTS {
                        metrics_clone
                            .err_myso_transaction_submission_too_many_failures
                            .inc();
                        error!("Manual intervention is required. Failed to collect execute transaction for bridge action after {MAX_EXECUTION_ATTEMPTS} attempts: {:?}", err);
                        return;
                    }
                    delay(attempt_times).await;
                    sender_clone
                        .send(CertifiedBridgeActionExecutionWrapper(
                            certificate,
                            attempt_times + 1,
                        ))
                        .await
                        .unwrap_or_else(|e| {
                            panic!("Sending to execution queue should not fail: {:?}", e);
                        });
                    info!("Re-enqueued certificate for execution");
                }.instrument(tracing::debug_span!("reenqueue_execution_task", action_key=?action_key)));
            }
        }
    }

    // TODO: do we need a mechanism to periodically read pending actions from DB?
    async fn handle_execution_effects(
        tx_digest: TransactionDigest,
        response: ExecuteTransactionResult,
        store: &Arc<BridgeOrchestratorTables>,
        action: &BridgeAction,
        metrics: &Arc<BridgeMetrics>,
        myso_client: &Arc<MySoClient<C>>,
        eth_vault_release: Option<&Arc<EthVaultRelease>>,
        committee_sigs: &[Vec<u8>],
    ) {
        match &response.status {
            MySoExecutionStatus::Success => {
                let relevant_events = response
                    .events
                    .iter()
                    .filter(|e| {
                        e.type_ == *TokenTransferAlreadyClaimed.get().unwrap()
                            || e.type_ == *TokenTransferClaimed.get().unwrap()
                            || e.type_ == *TokenTransferApproved.get().unwrap()
                            || e.type_ == *TokenTransferAlreadyApproved.get().unwrap()
                    })
                    .collect::<Vec<_>>();
                assert!(
                    !relevant_events.is_empty(),
                    "Expected TokenTransferAlreadyClaimed, TokenTransferClaimed, TokenTransferApproved \
                    or TokenTransferAlreadyApproved event but got: {:?}",
                    response.events
                );
                info!(?tx_digest, "MySo transaction executed successfully");
                // track successful approval and claim events
                relevant_events.iter().for_each(|e| {
                    if e.type_ == *TokenTransferClaimed.get().unwrap() {
                        match action {
                            BridgeAction::EthToMySoBridgeAction(_)
                            | BridgeAction::EthToMySoTokenTransferV2(_) => {
                                metrics.eth_myso_token_transfer_claimed.inc();
                            }
                            BridgeAction::MySoToEthBridgeAction(_)
                            | BridgeAction::MySoToEthTokenTransfer(_)
                            | BridgeAction::MySoToEthTokenTransferV2(_) => {
                                metrics.myso_eth_token_transfer_claimed.inc();
                            }
                            _ => error!("Unexpected action type for claimed event: {:?}", action),
                        }
                    } else if e.type_ == *TokenTransferApproved.get().unwrap() {
                        match action {
                            BridgeAction::EthToMySoBridgeAction(_)
                            | BridgeAction::EthToMySoTokenTransferV2(_) => {
                                metrics.eth_myso_token_transfer_approved.inc();
                            }
                            BridgeAction::MySoToEthBridgeAction(_)
                            | BridgeAction::MySoToEthTokenTransfer(_)
                            | BridgeAction::MySoToEthTokenTransferV2(_) => {
                                metrics.myso_eth_token_transfer_approved.inc();
                            }
                            _ => error!("Unexpected action type for approved event: {:?}", action),
                        }
                    }
                });
                let claimed = relevant_events.iter().any(|e| {
                    e.type_ == *TokenTransferClaimed.get().unwrap()
                        || e.type_ == *TokenTransferAlreadyClaimed.get().unwrap()
                });
                if claimed {
                    if let Some((wallet, token_id, amount)) = eth_to_myso_in_parts(action) {
                        match store.complete_in_bridge_order(
                            &wallet,
                            Some(token_id),
                            tx_digest.to_string(),
                            Some(amount.to_string()),
                        ) {
                            Ok(Some(order)) => {
                                info!(
                                    order_id = %order.order_id,
                                    ?tx_digest,
                                    "Completed in bridge order after MySo claim"
                                );
                            }
                            Ok(None) => {
                                warn!(
                                    ?tx_digest,
                                    "No in-flight in order to complete after MySo claim"
                                );
                            }
                            Err(err) => {
                                warn!(?err, ?tx_digest, "Failed to complete in bridge order");
                            }
                        }
                    }
                }
                let approved = relevant_events.iter().any(|e| {
                    e.type_ == *TokenTransferApproved.get().unwrap()
                        || e.type_ == *TokenTransferAlreadyApproved.get().unwrap()
                });
                if approved {
                    if let Some((wallet, dest, token_id)) = myso_to_eth_out_parts(action) {
                        let evm_tx_hash = match eth_vault_release {
                            Some(release) => {
                                match release_myso_to_eth_vault(
                                    myso_client,
                                    release,
                                    action,
                                    committee_sigs,
                                )
                                .await
                                {
                                    Ok(hash) => {
                                        info!(
                                            ?tx_digest,
                                            evm_tx_hash = %hash,
                                            "Released vault tokens on EVM"
                                        );
                                        Some(hash)
                                    }
                                    Err(err) => {
                                        warn!(
                                            ?err,
                                            ?tx_digest,
                                            "MySo approve landed but EVM vault release failed"
                                        );
                                        None
                                    }
                                }
                            }
                            None => {
                                warn!(
                                    ?tx_digest,
                                    "Relayer ETH signer or provider missing; skipping EVM vault release"
                                );
                                None
                            }
                        };
                        if let Some(evm_tx_hash) = evm_tx_hash {
                            match store.complete_out_bridge_order(
                                &wallet,
                                &dest,
                                Some(token_id),
                                tx_digest.to_string(),
                                Some(evm_tx_hash.clone()),
                            ) {
                                Ok(Some(order)) => {
                                    info!(
                                        order_id = %order.order_id,
                                        ?tx_digest,
                                        evm_tx_hash = %evm_tx_hash,
                                        "Completed out bridge order"
                                    );
                                }
                                Ok(None) => {
                                    warn!(
                                        ?tx_digest,
                                        evm_tx_hash = %evm_tx_hash,
                                        "No in-flight out order to complete"
                                    );
                                }
                                Err(err) => {
                                    warn!(
                                        ?err,
                                        ?tx_digest,
                                        evm_tx_hash = %evm_tx_hash,
                                        "Failed to complete out bridge order"
                                    );
                                }
                            }
                        }
                    }
                }
                store
                    .remove_pending_actions(&[action.digest()])
                    .unwrap_or_else(|e| {
                        panic!("Write to DB should not fail: {:?}", e);
                    })
            }
            MySoExecutionStatus::Failure { error } => {
                // In practice the transaction could fail because of running out of gas, but really
                // should not be due to other reasons.
                // This means manual intervention is needed. So we do not push them back to
                // the execution queue because retries are mostly likely going to fail anyway.
                // After human examination, the node should be restarted and fetch them from WAL.

                metrics.err_myso_transaction_execution.inc();
                error!(
                    ?tx_digest,
                    "Manual intervention is needed. MySo transaction executed and failed with error: {error:?}"
                );
            }
        }
    }

    /// Panics if the gas object is not owned by the address.
    async fn get_gas_data_assert_ownership(
        myso_address: MySoAddress,
        gas_object_id: ObjectID,
        myso_client: &MySoClient<C>,
    ) -> (GasCoin, ObjectRef) {
        let (gas_coin, gas_obj_ref, owner) = myso_client
            .get_gas_data_panic_if_not_gas(gas_object_id)
            .await;

        // TODO: when we add multiple gas support in the future we could discard
        // transferred gas object instead.
        assert_eq!(
            owner,
            Owner::AddressOwner(myso_address),
            "Gas object {:?} is no longer owned by address {}",
            gas_object_id,
            myso_address
        );
        (gas_coin, gas_obj_ref)
    }
}

async fn committee_sigs_for_eth_release<C: MySoClientInner>(
    myso_client: &MySoClient<C>,
    action: &BridgeAction,
    cert_sigs: &[Vec<u8>],
) -> Result<Vec<Vec<u8>>, String> {
    if !cert_sigs.is_empty() {
        return Ok(cert_sigs.to_vec());
    }
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    loop {
        match myso_client
            .get_bridge_record(action.chain_id() as u8, action.seq_number())
            .await
        {
            Ok(Some(record)) => {
                if let Some(sigs) = record.verified_signatures {
                    if !sigs.is_empty() {
                        return Ok(sigs);
                    }
                }
            }
            Ok(None) => {}
            Err(err) => {
                warn!(?err, "Failed to read on-chain committee signatures");
            }
        }
        if tokio::time::Instant::now() >= deadline {
            return Err("on-chain committee signatures unavailable".to_string());
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

async fn release_myso_to_eth_vault<C: MySoClientInner>(
    myso_client: &MySoClient<C>,
    release: &EthVaultRelease,
    action: &BridgeAction,
    cert_sigs: &[Vec<u8>],
) -> Result<String, String> {
    let is_v2 = matches!(action, BridgeAction::MySoToEthTokenTransferV2(_));
    let message: eth_myso_bridge::BridgeUtils::Message = match action {
        BridgeAction::MySoToEthTokenTransfer(transfer) => transfer
            .clone()
            .try_into()
            .map_err(|e| format!("Failed to encode V1 EVM message: {e:?}"))?,
        BridgeAction::MySoToEthTokenTransferV2(transfer) => transfer
            .clone()
            .try_into()
            .map_err(|e| format!("Failed to encode V2 EVM message: {e:?}"))?,
        BridgeAction::MySoToEthBridgeAction(bridge_action) => bridge_action
            .clone()
            .try_into()
            .map_err(|e| format!("Failed to encode legacy EVM message: {e:?}"))?,
        _ => {
            return Err("action is not a MySo-to-ETH token transfer".to_string());
        }
    };

    let sigs = committee_sigs_for_eth_release(myso_client, action, cert_sigs).await?;
    send_eth_release(release, message, is_v2, sigs).await
}

async fn send_eth_release(
    release: &EthVaultRelease,
    message: eth_myso_bridge::BridgeUtils::Message,
    is_v2: bool,
    sigs: Vec<Vec<u8>>,
) -> Result<String, String> {
    let signatures: Vec<Bytes> = sigs.into_iter().map(Bytes::from).collect();

    let wallet = EthereumWallet::from(release.signer.clone());
    let signer_provider = ProviderBuilder::new()
        .wallet(wallet)
        .connect_provider(release.provider.clone());
    let contract = EthMySoBridge::new(release.bridge_address, signer_provider);

    let pending = if is_v2 {
        contract
            .transferBridgedTokensWithSignaturesV2(signatures, message)
            .send()
            .await
            .map_err(|e| format!("Failed to send transferBridgedTokensWithSignaturesV2: {e:?}"))?
    } else {
        contract
            .transferBridgedTokensWithSignatures(signatures, message)
            .send()
            .await
            .map_err(|e| format!("Failed to send transferBridgedTokensWithSignatures: {e:?}"))?
    };

    let receipt = pending
        .get_receipt()
        .await
        .map_err(|e| format!("Failed to get ETH vault-release receipt: {e:?}"))?;
    if !receipt.status() {
        return Err(format!(
            "ETH vault release reverted: tx={:?}",
            receipt.transaction_hash
        ));
    }
    Ok(format!("{:#x}", receipt.transaction_hash))
}

/// The executor releases on EVM only right after its own MySo approval. A release that fails
/// then (relayer gas, RPC error, restart, a wrong proxy) or an approval landed by another node
/// would otherwise never reach EVM, so this sweeps approved MySo-to-EVM records and releases
/// any the EVM bridge has not processed.
async fn run_eth_release_reconciler<C: MySoClientInner>(
    myso_client: Arc<MySoClient<C>>,
    release: Arc<EthVaultRelease>,
    store: Arc<BridgeOrchestratorTables>,
    bridge_pause_rx: tokio::sync::watch::Receiver<IsBridgePaused>,
) {
    let source_chain = loop {
        match myso_client.get_bridge_summary().await {
            Ok(summary) => break summary.chain_id,
            Err(err) => {
                warn!(
                    ?err,
                    "EVM release reconciler: failed to read bridge summary"
                );
                tokio::time::sleep(ETH_RELEASE_RECONCILE_INTERVAL).await;
            }
        }
    };
    // Transfers below the bridge's claim floor predate this deployment and are rejected on chain;
    // bridges deployed before the floor existed don't expose it, so they start from 0.
    let first_claim_nonce =
        NativeBridgeAssets::new(release.bridge_address, release.provider.clone())
            .firstClaimNonce()
            .call()
            .await
            .unwrap_or(0);
    info!(
        source_chain,
        first_claim_nonce, "Starting EVM release reconciler"
    );
    let mut state = EthReleaseReconcileState {
        cursor: first_claim_nonce,
        ..Default::default()
    };
    let mut interval = tokio::time::interval(ETH_RELEASE_RECONCILE_INTERVAL);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        interval.tick().await;
        if *bridge_pause_rx.borrow() {
            continue;
        }
        if let Err(err) =
            reconcile_eth_releases_once(&myso_client, &release, source_chain, &mut state).await
        {
            warn!(%err, "EVM release reconciler pass failed");
        }
        complete_released_out_orders(&myso_client, &store, &mut state).await;
    }
}

#[derive(Default)]
struct EthReleaseReconcileState {
    /// Lowest sequence number not yet known to be processed on EVM.
    cursor: u64,
    /// Approved transfers not yet confirmed on EVM, with the earliest time to check EVM again.
    /// EVM reads are paid per request, so a transfer is only checked once it has had
    /// `ETH_RELEASE_GRACE` to be released by the executor that approved it.
    awaiting_evm: HashMap<u64, Instant>,
    /// EVM release tx hashes for transfers this reconciler released itself.
    released: HashMap<u64, String>,
    /// Bridge seq num of each open out order's MySo deposit (`None`: no bridge deposit in it).
    order_seqs: HashMap<String, Option<u64>>,
}

async fn reconcile_eth_releases_once<C: MySoClientInner>(
    myso_client: &MySoClient<C>,
    release: &EthVaultRelease,
    source_chain: u8,
    state: &mut EthReleaseReconcileState,
) -> Result<(), String> {
    let next_seq = myso_client
        .get_token_transfer_next_seq_number(source_chain)
        .await
        .map_err(|e| format!("Failed to read next MySo bridge seq num: {e:?}"))?;
    if state.cursor >= next_seq {
        return Ok(());
    }
    let end = (state.cursor + ETH_RELEASE_RECONCILE_BATCH).min(next_seq) - 1;
    let records = myso_client
        .get_bridge_records_in_range(source_chain, state.cursor, end)
        .await
        .map_err(|e| format!("Failed to read MySo bridge records: {e:?}"))?;
    let bridge = EthMySoBridge::new(release.bridge_address, release.provider.clone());
    let now = Instant::now();

    let mut lowest_unresolved = None;
    for (seq_num, record) in records {
        if record.message.message_type != BridgeActionType::TokenTransfer as u8 {
            continue;
        }
        let Some(sigs) = record.verified_signatures.filter(|sigs| !sigs.is_empty()) else {
            // Not approved on MySo yet; keep the cursor here until it is.
            lowest_unresolved.get_or_insert(seq_num);
            continue;
        };
        let check_at = *state
            .awaiting_evm
            .entry(seq_num)
            .or_insert(now + ETH_RELEASE_GRACE);
        if now < check_at {
            lowest_unresolved.get_or_insert(seq_num);
            continue;
        }
        let processed = match bridge.isTransferProcessed(seq_num).call().await {
            Ok(processed) => processed,
            Err(err) => {
                warn!(
                    seq_num,
                    ?err,
                    "Reconciler failed to read EVM processed state"
                );
                state.awaiting_evm.insert(seq_num, now + ETH_RELEASE_GRACE);
                lowest_unresolved.get_or_insert(seq_num);
                continue;
            }
        };
        if processed {
            state.awaiting_evm.remove(&seq_num);
            continue;
        }
        let message = eth_myso_bridge::BridgeUtils::Message {
            messageType: record.message.message_type,
            version: record.message.message_version,
            nonce: seq_num,
            chainID: record.message.source_chain,
            payload: record.message.payload.into(),
        };
        let is_v2 = record.message.message_version == TOKEN_TRANSFER_MESSAGE_VERSION_V2;
        match send_eth_release(release, message, is_v2, sigs).await {
            Ok(evm_tx_hash) => {
                info!(seq_num, %evm_tx_hash, "Reconciler released approved MySo transfer on EVM");
                state.awaiting_evm.remove(&seq_num);
                state.released.insert(seq_num, evm_tx_hash);
            }
            Err(err) => {
                warn!(seq_num, %err, "Reconciler EVM release failed; retrying after grace period");
                state.awaiting_evm.insert(seq_num, now + ETH_RELEASE_GRACE);
                lowest_unresolved.get_or_insert(seq_num);
            }
        }
    }
    state.cursor = lowest_unresolved.unwrap_or(end + 1);
    let cursor = state.cursor;
    state.awaiting_evm.retain(|seq_num, _| *seq_num >= cursor);
    Ok(())
}

/// Marks open out orders completed once their transfer is past the reconciler cursor, i.e.
/// processed on EVM. Covers releases the executor did not make itself (the reconciler, another
/// node, a manual claim), which would otherwise leave the order "bridging" forever.
async fn complete_released_out_orders<C: MySoClientInner>(
    myso_client: &MySoClient<C>,
    store: &BridgeOrchestratorTables,
    state: &mut EthReleaseReconcileState,
) {
    for order in store.list_open_out_bridge_orders() {
        let Some(deposit_digest) = order.deposit_tx_digest.as_deref() else {
            continue;
        };
        let seq_num = match state.order_seqs.get(&order.order_id) {
            Some(seq_num) => *seq_num,
            None => match deposit_seq_num(myso_client, deposit_digest).await {
                Ok(seq_num) => {
                    state.order_seqs.insert(order.order_id.clone(), seq_num);
                    seq_num
                }
                Err(err) => {
                    warn!(order_id = %order.order_id, %err, "Failed to resolve out order seq num");
                    continue;
                }
            },
        };
        let Some(seq_num) = seq_num else {
            continue;
        };
        if seq_num >= state.cursor {
            continue;
        }
        let evm_tx_hash = state.released.get(&seq_num).cloned();
        match store.mark_bridge_order_completed(&order.order_id, evm_tx_hash) {
            Ok(()) => {
                info!(order_id = %order.order_id, seq_num, "Completed out order released on EVM");
                state.order_seqs.remove(&order.order_id);
            }
            Err(err) => warn!(order_id = %order.order_id, ?err, "Failed to complete out order"),
        }
    }
}

/// Deposit txs carry few events; stop looking for the bridge event after this many.
const MAX_DEPOSIT_TX_EVENTS: u64 = 16;

async fn deposit_seq_num<C: MySoClientInner>(
    myso_client: &MySoClient<C>,
    deposit_digest: &str,
) -> Result<Option<u64>, String> {
    let tx_digest = TransactionDigest::from_str(deposit_digest)
        .map_err(|e| format!("Invalid deposit tx digest {deposit_digest}: {e:?}"))?;
    for event_seq in 0..MAX_DEPOSIT_TX_EVENTS {
        match myso_client
            .get_sequence_number_from_event_id(EventID {
                tx_digest,
                event_seq,
            })
            .await
        {
            Ok(Some(seq_num)) => return Ok(Some(seq_num)),
            Ok(None) => continue,
            Err(BridgeError::NoBridgeEventsInTxPosition) => return Ok(None),
            Err(err) => return Err(format!("Failed to read deposit tx events: {err:?}")),
        }
    }
    Ok(None)
}

fn myso_to_eth_out_parts(action: &BridgeAction) -> Option<(String, String, u8)> {
    match action {
        BridgeAction::MySoToEthTokenTransfer(transfer) => Some((
            transfer.myso_address.to_string(),
            format!("0x{:x}", transfer.eth_address),
            transfer.token_id,
        )),
        BridgeAction::MySoToEthTokenTransferV2(transfer) => Some((
            transfer.myso_address.to_string(),
            format!("0x{:x}", transfer.eth_address),
            transfer.token_id,
        )),
        BridgeAction::MySoToEthBridgeAction(action) => Some((
            action.myso_bridge_event.myso_address.to_string(),
            format!("0x{:x}", action.myso_bridge_event.eth_address),
            action.myso_bridge_event.token_id,
        )),
        _ => None,
    }
}

fn eth_to_myso_in_parts(action: &BridgeAction) -> Option<(String, u8, u64)> {
    match action {
        BridgeAction::EthToMySoBridgeAction(action) => Some((
            action.eth_bridge_event.myso_address.to_string(),
            action.eth_bridge_event.token_id,
            action.eth_bridge_event.myso_adjusted_amount,
        )),
        BridgeAction::EthToMySoTokenTransferV2(action) => Some((
            action.eth_bridge_event.myso_address.to_string(),
            action.eth_bridge_event.token_id,
            action.eth_bridge_event.myso_adjusted_amount,
        )),
        _ => None,
    }
}

pub async fn submit_to_executor(
    tx: &mysten_metrics::metered_channel::Sender<BridgeActionExecutionWrapper>,
    action: BridgeAction,
) -> Result<(), BridgeError> {
    tx.send(BridgeActionExecutionWrapper(action, 0))
        .await
        .map_err(|e| BridgeError::Generic(e.to_string()))
}

#[cfg(test)]
mod tests {
    use crate::events::init_all_struct_tags;
    use crate::myso_transaction_builder::build_myso_transaction;
    use crate::test_utils::DUMMY_MUTALBE_BRIDGE_OBJECT_ARG;
    use crate::types::BRIDGE_PAUSED;
    use fastcrypto::traits::KeyPair;
    use myso_json_rpc_types::MySoEvent;
    use myso_types::TypeTag;
    use myso_types::crypto::get_key_pair;
    use myso_types::gas_coin::GasCoin;
    use myso_types::{base_types::random_object_ref, transaction::TransactionData};
    use prometheus::Registry;
    use std::collections::{BTreeMap, HashMap};
    use std::str::FromStr;

    use crate::{
        crypto::{
            BridgeAuthorityKeyPair, BridgeAuthorityPublicKeyBytes,
            BridgeAuthorityRecoverableSignature,
        },
        myso_mock_client::MySoMockClient,
        server::mock_handler::BridgeRequestMockHandler,
        test_utils::{
            get_test_authorities_and_run_mock_bridge_server, get_test_eth_to_myso_bridge_action,
            get_test_myso_to_eth_bridge_action, sign_action_with_key,
        },
        types::{BridgeCommittee, BridgeCommitteeValiditySignInfo, CertifiedBridgeAction},
    };

    use super::*;

    #[tokio::test]
    async fn test_onchain_execution_loop() {
        let (
            signing_tx,
            _execution_tx,
            myso_client_mock,
            mut tx_subscription,
            store,
            secrets,
            dummy_myso_key,
            mock0,
            mock1,
            mock2,
            mock3,
            _handles,
            gas_object_ref,
            myso_address,
            myso_token_type_tags,
            _bridge_pause_tx,
        ) = setup().await;
        let (action_certificate, _, _) = get_bridge_authority_approved_action(
            vec![&mock0, &mock1, &mock2, &mock3],
            vec![&secrets[0], &secrets[1], &secrets[2], &secrets[3]],
            None,
            true,
        );
        let action = action_certificate.data().clone();
        let id_token_map = (*myso_token_type_tags.load().clone()).clone();
        let tx_data = build_myso_transaction(
            myso_address,
            &gas_object_ref,
            action_certificate,
            DUMMY_MUTALBE_BRIDGE_OBJECT_ARG,
            &id_token_map,
            1000,
        )
        .unwrap();

        let tx_digest = get_tx_digest(tx_data, &dummy_myso_key);

        let gas_coin = GasCoin::new_for_testing(1_000_000_000_000); // dummy gas coin
        myso_client_mock.add_gas_object_info(
            gas_coin.clone(),
            gas_object_ref,
            Owner::AddressOwner(myso_address),
        );

        // Mock the transaction to be successfully executed
        let mut event = MySoEvent::random_for_testing();
        event.type_ = TokenTransferClaimed.get().unwrap().clone();
        let events = vec![event];
        mock_transaction_response(
            &myso_client_mock,
            tx_digest,
            MySoExecutionStatus::Success,
            Some(events),
            true,
        );

        store
            .insert_pending_actions(std::slice::from_ref(&action))
            .unwrap();
        assert_eq!(
            store.get_all_pending_actions()[&action.digest()],
            action.clone()
        );

        // Kick it
        submit_to_executor(&signing_tx, action.clone())
            .await
            .unwrap();

        // Expect to see the transaction to be requested and successfully executed hence removed from WAL
        tx_subscription.recv().await.unwrap();
        assert!(store.get_all_pending_actions().is_empty());

        /////////////////////////////////////////////////////////////////////////////////////////////////
        ////////////////////////////////////// Test execution failure ///////////////////////////////////
        /////////////////////////////////////////////////////////////////////////////////////////////////

        let (action_certificate, _, _) = get_bridge_authority_approved_action(
            vec![&mock0, &mock1, &mock2, &mock3],
            vec![&secrets[0], &secrets[1], &secrets[2], &secrets[3]],
            None,
            true,
        );

        let action = action_certificate.data().clone();

        let tx_data = build_myso_transaction(
            myso_address,
            &gas_object_ref,
            action_certificate,
            DUMMY_MUTALBE_BRIDGE_OBJECT_ARG,
            &id_token_map,
            1000,
        )
        .unwrap();
        let tx_digest = get_tx_digest(tx_data, &dummy_myso_key);

        // Mock the transaction to fail
        mock_transaction_response(
            &myso_client_mock,
            tx_digest,
            MySoExecutionStatus::Failure {
                error: "failure is mother of success".to_string(),
            },
            None,
            true,
        );

        store
            .insert_pending_actions(std::slice::from_ref(&action))
            .unwrap();
        assert_eq!(
            store.get_all_pending_actions()[&action.digest()],
            action.clone()
        );

        // Kick it
        submit_to_executor(&signing_tx, action.clone())
            .await
            .unwrap();

        // Expect to see the transaction to be requested and but failed
        tx_subscription.recv().await.unwrap();
        // The action is not removed from WAL because the transaction failed
        assert_eq!(
            store.get_all_pending_actions()[&action.digest()],
            action.clone()
        );

        /////////////////////////////////////////////////////////////////////////////////////////////////
        //////////////////////////// Test transaction failed at signing stage ///////////////////////////
        /////////////////////////////////////////////////////////////////////////////////////////////////

        let (action_certificate, _, _) = get_bridge_authority_approved_action(
            vec![&mock0, &mock1, &mock2, &mock3],
            vec![&secrets[0], &secrets[1], &secrets[2], &secrets[3]],
            None,
            true,
        );

        let action = action_certificate.data().clone();

        let tx_data = build_myso_transaction(
            myso_address,
            &gas_object_ref,
            action_certificate,
            DUMMY_MUTALBE_BRIDGE_OBJECT_ARG,
            &id_token_map,
            1000,
        )
        .unwrap();
        let tx_digest = get_tx_digest(tx_data, &dummy_myso_key);
        mock_transaction_error(
            &myso_client_mock,
            tx_digest,
            BridgeError::Generic("some random error".to_string()),
            true,
        );

        store
            .insert_pending_actions(std::slice::from_ref(&action))
            .unwrap();
        assert_eq!(
            store.get_all_pending_actions()[&action.digest()],
            action.clone()
        );

        // Kick it
        submit_to_executor(&signing_tx, action.clone())
            .await
            .unwrap();

        // Failure will trigger retry, we wait for 2 requests before checking WAL log
        let tx_digest = tx_subscription.recv().await.unwrap();
        assert_eq!(tx_subscription.recv().await.unwrap(), tx_digest);

        // The retry is still going on, action still in WAL
        assert!(
            store
                .get_all_pending_actions()
                .contains_key(&action.digest())
        );

        // Now let it succeed
        let mut event = MySoEvent::random_for_testing();
        event.type_ = TokenTransferClaimed.get().unwrap().clone();
        let events = vec![event];
        mock_transaction_response(
            &myso_client_mock,
            tx_digest,
            MySoExecutionStatus::Success,
            Some(events),
            true,
        );

        // Give it 1 second to retry and succeed
        tokio::time::sleep(tokio::time::Duration::from_secs(1)).await;
        // The action is successful and should be removed from WAL now
        assert!(
            !store
                .get_all_pending_actions()
                .contains_key(&action.digest())
        );
    }

    #[tokio::test]
    async fn test_signature_aggregation_loop() {
        let (
            signing_tx,
            _execution_tx,
            myso_client_mock,
            mut tx_subscription,
            store,
            secrets,
            dummy_myso_key,
            mock0,
            mock1,
            mock2,
            mock3,
            _handles,
            gas_object_ref,
            myso_address,
            myso_token_type_tags,
            _bridge_pause_tx,
        ) = setup().await;
        let id_token_map = (*myso_token_type_tags.load().clone()).clone();
        let (action_certificate, myso_tx_digest, myso_tx_event_index) =
            get_bridge_authority_approved_action(
                vec![&mock0, &mock1, &mock2, &mock3],
                vec![&secrets[0], &secrets[1], &secrets[2], &secrets[3]],
                None,
                true,
            );
        let action = action_certificate.data().clone();
        mock_bridge_authority_signing_errors(
            vec![&mock0, &mock1, &mock2],
            myso_tx_digest,
            myso_tx_event_index,
        );
        let mut sigs = mock_bridge_authority_sigs(
            vec![&mock3],
            &action,
            vec![&secrets[3]],
            myso_tx_digest,
            myso_tx_event_index,
        );

        let gas_coin = GasCoin::new_for_testing(1_000_000_000_000); // dummy gas coin
        myso_client_mock.add_gas_object_info(
            gas_coin,
            gas_object_ref,
            Owner::AddressOwner(myso_address),
        );
        store
            .insert_pending_actions(std::slice::from_ref(&action))
            .unwrap();
        assert_eq!(
            store.get_all_pending_actions()[&action.digest()],
            action.clone()
        );

        // Kick it
        submit_to_executor(&signing_tx, action.clone())
            .await
            .unwrap();

        // Wait until the transaction is retried at least once (instead of deing dropped)
        loop {
            let requested_times =
                mock0.get_myso_token_events_requested(myso_tx_digest, myso_tx_event_index);
            if requested_times >= 2 {
                break;
            }
            tokio::time::sleep(tokio::time::Duration::from_millis(50)).await;
        }
        // Nothing is sent to execute yet
        assert_eq!(
            tx_subscription.try_recv().unwrap_err(),
            tokio::sync::broadcast::error::TryRecvError::Empty
        );
        // Still in WAL
        assert_eq!(
            store.get_all_pending_actions()[&action.digest()],
            action.clone()
        );

        // Let authorities sign the action too. Now we are above the threshold
        let sig_from_2 = mock_bridge_authority_sigs(
            vec![&mock2],
            &action,
            vec![&secrets[2]],
            myso_tx_digest,
            myso_tx_event_index,
        );
        sigs.extend(sig_from_2);
        let certified_action = CertifiedBridgeAction::new_from_data_and_sig(
            action.clone(),
            BridgeCommitteeValiditySignInfo { signatures: sigs },
        );
        let action_certificate = VerifiedCertifiedBridgeAction::new_from_verified(certified_action);
        let tx_data = build_myso_transaction(
            myso_address,
            &gas_object_ref,
            action_certificate,
            DUMMY_MUTALBE_BRIDGE_OBJECT_ARG,
            &id_token_map,
            1000,
        )
        .unwrap();
        let tx_digest = get_tx_digest(tx_data, &dummy_myso_key);

        let mut event = MySoEvent::random_for_testing();
        event.type_ = TokenTransferClaimed.get().unwrap().clone();
        let events = vec![event];
        mock_transaction_response(
            &myso_client_mock,
            tx_digest,
            MySoExecutionStatus::Success,
            Some(events),
            true,
        );

        // Expect to see the transaction to be requested and succeed
        assert_eq!(tx_subscription.recv().await.unwrap(), tx_digest);
        // The action is removed from WAL
        assert!(
            !store
                .get_all_pending_actions()
                .contains_key(&action.digest())
        );
    }

    #[tokio::test]
    async fn test_skip_request_signature_if_already_processed_on_chain() {
        let (
            signing_tx,
            _execution_tx,
            myso_client_mock,
            mut tx_subscription,
            store,
            _secrets,
            _dummy_myso_key,
            mock0,
            mock1,
            mock2,
            mock3,
            _handles,
            _gas_object_ref,
            _myso_address,
            _myso_token_type_tags,
            _bridge_pause_tx,
        ) = setup().await;

        let myso_tx_digest = TransactionDigest::random();
        let myso_tx_event_index = 0;
        let action = get_test_myso_to_eth_bridge_action(
            Some(myso_tx_digest),
            Some(myso_tx_event_index),
            None,
            None,
            None,
            None,
            None,
        );
        mock_bridge_authority_signing_errors(
            vec![&mock0, &mock1, &mock2, &mock3],
            myso_tx_digest,
            myso_tx_event_index,
        );
        store
            .insert_pending_actions(std::slice::from_ref(&action))
            .unwrap();
        assert_eq!(
            store.get_all_pending_actions()[&action.digest()],
            action.clone()
        );

        // Kick it
        submit_to_executor(&signing_tx, action.clone())
            .await
            .unwrap();
        let action_digest = action.digest();

        // Wait for 1 second. It should still in the process of retrying requesting sigs becaues we mock errors above.
        tokio::time::sleep(tokio::time::Duration::from_secs(1)).await;
        tx_subscription.try_recv().unwrap_err();
        // And the action is still in WAL
        assert!(store.get_all_pending_actions().contains_key(&action_digest));

        myso_client_mock.set_action_onchain_status(&action, BridgeActionStatus::Approved);

        // The next retry will see the action is already processed on chain and remove it from WAL
        let now = std::time::Instant::now();
        while store.get_all_pending_actions().contains_key(&action_digest) {
            if now.elapsed().as_secs() > 10 {
                panic!("Timeout waiting for action to be removed from WAL");
            }
            tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
        }
        tx_subscription.try_recv().unwrap_err();
    }

    #[tokio::test]
    async fn test_skip_tx_submission_if_already_processed_on_chain() {
        let (
            _signing_tx,
            execution_tx,
            myso_client_mock,
            mut tx_subscription,
            store,
            secrets,
            dummy_myso_key,
            mock0,
            mock1,
            mock2,
            mock3,
            _handles,
            gas_object_ref,
            myso_address,
            myso_token_type_tags,
            _bridge_pause_tx,
        ) = setup().await;
        let id_token_map = (*myso_token_type_tags.load().clone()).clone();
        let (action_certificate, _, _) = get_bridge_authority_approved_action(
            vec![&mock0, &mock1, &mock2, &mock3],
            vec![&secrets[0], &secrets[1], &secrets[2], &secrets[3]],
            None,
            true,
        );

        let action = action_certificate.data().clone();
        let arg = DUMMY_MUTALBE_BRIDGE_OBJECT_ARG;
        let tx_data = build_myso_transaction(
            myso_address,
            &gas_object_ref,
            action_certificate.clone(),
            arg,
            &id_token_map,
            1000,
        )
        .unwrap();
        let tx_digest = get_tx_digest(tx_data, &dummy_myso_key);
        mock_transaction_error(
            &myso_client_mock,
            tx_digest,
            BridgeError::Generic("some random error".to_string()),
            true,
        );

        let gas_coin = GasCoin::new_for_testing(1_000_000_000_000); // dummy gas coin
        myso_client_mock.add_gas_object_info(
            gas_coin.clone(),
            gas_object_ref,
            Owner::AddressOwner(myso_address),
        );

        myso_client_mock.set_action_onchain_status(&action, BridgeActionStatus::Pending);

        store
            .insert_pending_actions(std::slice::from_ref(&action))
            .unwrap();
        assert_eq!(
            store.get_all_pending_actions()[&action.digest()],
            action.clone()
        );

        // Kick it (send to the execution queue, skipping the signing queue)
        execution_tx
            .send(CertifiedBridgeActionExecutionWrapper(action_certificate, 0))
            .await
            .unwrap();

        // Some requests come in and will fail.
        tx_subscription.recv().await.unwrap();

        // Set the action to be already approved on chain
        myso_client_mock.set_action_onchain_status(&action, BridgeActionStatus::Approved);

        // The next retry will see the action is already processed on chain and remove it from WAL
        let now = std::time::Instant::now();
        let action_digest = action.digest();
        while store.get_all_pending_actions().contains_key(&action_digest) {
            if now.elapsed().as_secs() > 10 {
                panic!("Timeout waiting for action to be removed from WAL");
            }
            tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
        }
    }

    #[tokio::test]
    async fn test_skip_tx_submission_if_bridge_is_paused() {
        let (
            _signing_tx,
            execution_tx,
            myso_client_mock,
            mut tx_subscription,
            store,
            secrets,
            dummy_myso_key,
            mock0,
            mock1,
            mock2,
            mock3,
            _handles,
            gas_object_ref,
            myso_address,
            myso_token_type_tags,
            bridge_pause_tx,
        ) = setup().await;
        let id_token_map: HashMap<u8, TypeTag> = (*myso_token_type_tags.load().clone()).clone();
        let (action_certificate, _, _) = get_bridge_authority_approved_action(
            vec![&mock0, &mock1, &mock2, &mock3],
            vec![&secrets[0], &secrets[1], &secrets[2], &secrets[3]],
            None,
            true,
        );

        let action = action_certificate.data().clone();
        let arg = DUMMY_MUTALBE_BRIDGE_OBJECT_ARG;
        let tx_data = build_myso_transaction(
            myso_address,
            &gas_object_ref,
            action_certificate.clone(),
            arg,
            &id_token_map,
            1000,
        )
        .unwrap();
        let tx_digest = get_tx_digest(tx_data, &dummy_myso_key);
        mock_transaction_error(
            &myso_client_mock,
            tx_digest,
            BridgeError::Generic("some random error".to_string()),
            true,
        );

        let gas_coin = GasCoin::new_for_testing(1_000_000_000_000); // dummy gas coin
        myso_client_mock.add_gas_object_info(
            gas_coin.clone(),
            gas_object_ref,
            Owner::AddressOwner(myso_address),
        );
        let action_digest = action.digest();
        myso_client_mock.set_action_onchain_status(&action, BridgeActionStatus::Pending);

        // assert bridge is unpaused now
        assert!(!*bridge_pause_tx.borrow());

        store
            .insert_pending_actions(std::slice::from_ref(&action))
            .unwrap();
        assert_eq!(
            store.get_all_pending_actions()[&action.digest()],
            action.clone()
        );

        // Kick it (send to the execution queue, skipping the signing queue)
        execution_tx
            .send(CertifiedBridgeActionExecutionWrapper(
                action_certificate.clone(),
                0,
            ))
            .await
            .unwrap();

        // Some requests come in
        tx_subscription.recv().await.unwrap();

        // Pause the bridge
        bridge_pause_tx.send(BRIDGE_PAUSED).unwrap();

        // Kick it again
        execution_tx
            .send(CertifiedBridgeActionExecutionWrapper(action_certificate, 0))
            .await
            .unwrap();

        tokio::time::sleep(tokio::time::Duration::from_millis(1000)).await;
        // Nothing is sent to execute
        assert_eq!(
            tx_subscription.try_recv().unwrap_err(),
            tokio::sync::broadcast::error::TryRecvError::Empty
        );
        // Still in WAL
        assert_eq!(
            store.get_all_pending_actions()[&action_digest],
            action.clone()
        );
    }

    #[tokio::test]
    async fn test_action_executor_handle_new_token() {
        let new_token_id = 255u8; // token id that does not exist
        let new_type_tag = TypeTag::from_str("0xbeef::beef::BEEF").unwrap();
        let (
            _signing_tx,
            execution_tx,
            myso_client_mock,
            mut tx_subscription,
            _store,
            secrets,
            dummy_myso_key,
            mock0,
            mock1,
            mock2,
            mock3,
            _handles,
            gas_object_ref,
            myso_address,
            myso_token_type_tags,
            _bridge_pause_tx,
        ) = setup().await;
        let mut id_token_map: HashMap<u8, TypeTag> = (*myso_token_type_tags.load().clone()).clone();
        let (action_certificate, _, _) = get_bridge_authority_approved_action(
            vec![&mock0, &mock1, &mock2, &mock3],
            vec![&secrets[0], &secrets[1], &secrets[2], &secrets[3]],
            Some(new_token_id),
            false, // we need an eth -> myso action that entails the new token type tag in transaction building
        );

        let action = action_certificate.data().clone();
        let arg = DUMMY_MUTALBE_BRIDGE_OBJECT_ARG;
        let tx_data = build_myso_transaction(
            myso_address,
            &gas_object_ref,
            action_certificate.clone(),
            arg,
            &maplit::hashmap! {
                new_token_id => new_type_tag.clone()
            },
            1000,
        )
        .unwrap();
        let tx_digest = get_tx_digest(tx_data, &dummy_myso_key);
        mock_transaction_error(
            &myso_client_mock,
            tx_digest,
            BridgeError::Generic("some random error".to_string()),
            true,
        );

        let gas_coin = GasCoin::new_for_testing(1_000_000_000_000); // dummy gas coin
        myso_client_mock.add_gas_object_info(
            gas_coin.clone(),
            gas_object_ref,
            Owner::AddressOwner(myso_address),
        );
        myso_client_mock.set_action_onchain_status(&action, BridgeActionStatus::Pending);

        // Kick it (send to the execution queue, skipping the signing queue)
        execution_tx
            .send(CertifiedBridgeActionExecutionWrapper(
                action_certificate.clone(),
                0,
            ))
            .await
            .unwrap();

        tokio::time::sleep(tokio::time::Duration::from_millis(1000)).await;
        // Nothing is sent to execute, because the token id does not exist yet
        assert_eq!(
            tx_subscription.try_recv().unwrap_err(),
            tokio::sync::broadcast::error::TryRecvError::Empty
        );

        // Now insert the new token id
        id_token_map.insert(new_token_id, new_type_tag);
        myso_token_type_tags.store(Arc::new(id_token_map));

        // Kick it again
        execution_tx
            .send(CertifiedBridgeActionExecutionWrapper(
                action_certificate.clone(),
                0,
            ))
            .await
            .unwrap();

        tokio::time::sleep(tokio::time::Duration::from_millis(1000)).await;
        // The action is sent to execution
        assert_eq!(tx_subscription.recv().await.unwrap(), tx_digest);
    }

    fn mock_bridge_authority_sigs(
        mocks: Vec<&BridgeRequestMockHandler>,
        action: &BridgeAction,
        secrets: Vec<&BridgeAuthorityKeyPair>,
        myso_tx_digest: TransactionDigest,
        myso_tx_event_index: u16,
    ) -> BTreeMap<BridgeAuthorityPublicKeyBytes, BridgeAuthorityRecoverableSignature> {
        assert_eq!(mocks.len(), secrets.len());
        let mut signed_actions = BTreeMap::new();
        for (mock, secret) in mocks.iter().zip(secrets.iter()) {
            let signed_action = sign_action_with_key(action, secret);
            mock.add_myso_event_response(
                myso_tx_digest,
                myso_tx_event_index,
                Ok(signed_action.clone()),
                None,
            );
            signed_actions.insert(secret.public().into(), signed_action.into_sig().signature);
        }
        signed_actions
    }

    fn mock_bridge_authority_signing_errors(
        mocks: Vec<&BridgeRequestMockHandler>,
        myso_tx_digest: TransactionDigest,
        myso_tx_event_index: u16,
    ) {
        for mock in mocks {
            mock.add_myso_event_response(
                myso_tx_digest,
                myso_tx_event_index,
                Err(BridgeError::RestAPIError("small issue".into())),
                None,
            );
        }
    }

    /// Create a BridgeAction and mock authorities to return signatures
    fn get_bridge_authority_approved_action(
        mocks: Vec<&BridgeRequestMockHandler>,
        secrets: Vec<&BridgeAuthorityKeyPair>,
        token_id: Option<u8>,
        myso_to_eth: bool,
    ) -> (VerifiedCertifiedBridgeAction, TransactionDigest, u16) {
        let myso_tx_digest = TransactionDigest::random();
        let myso_tx_event_index = 1;
        let action = if myso_to_eth {
            get_test_myso_to_eth_bridge_action(
                Some(myso_tx_digest),
                Some(myso_tx_event_index),
                None,
                None,
                None,
                None,
                token_id,
            )
        } else {
            get_test_eth_to_myso_bridge_action(None, None, None, token_id)
        };

        let sigs = mock_bridge_authority_sigs(
            mocks,
            &action,
            secrets,
            myso_tx_digest,
            myso_tx_event_index,
        );
        let certified_action = CertifiedBridgeAction::new_from_data_and_sig(
            action,
            BridgeCommitteeValiditySignInfo { signatures: sigs },
        );
        (
            VerifiedCertifiedBridgeAction::new_from_verified(certified_action),
            myso_tx_digest,
            myso_tx_event_index,
        )
    }

    fn get_tx_digest(tx_data: TransactionData, dummy_myso_key: &MySoKeyPair) -> TransactionDigest {
        let sig = Signature::new_secure(
            &IntentMessage::new(Intent::myso_transaction(), &tx_data),
            dummy_myso_key,
        );
        let signed_tx = Transaction::from_data(tx_data, vec![sig]);
        *signed_tx.digest()
    }

    /// Why is `wildcard` needed? This is because authority signatures
    /// are part of transaction data. Depending on whose signatures
    /// are included in what order, this may change the tx digest.
    fn mock_transaction_response(
        myso_client_mock: &MySoMockClient,
        tx_digest: TransactionDigest,
        status: MySoExecutionStatus,
        events: Option<Vec<MySoEvent>>,
        wildcard: bool,
    ) {
        let response = ExecuteTransactionResult {
            status,
            events: events.unwrap_or_default(),
        };
        if wildcard {
            myso_client_mock.set_wildcard_transaction_response(Ok(response));
        } else {
            myso_client_mock.add_transaction_response(tx_digest, Ok(response));
        }
    }

    fn mock_transaction_error(
        myso_client_mock: &MySoMockClient,
        tx_digest: TransactionDigest,
        error: BridgeError,
        wildcard: bool,
    ) {
        if wildcard {
            myso_client_mock.set_wildcard_transaction_response(Err(error));
        } else {
            myso_client_mock.add_transaction_response(tx_digest, Err(error));
        }
    }

    #[allow(clippy::type_complexity)]
    async fn setup() -> (
        mysten_metrics::metered_channel::Sender<BridgeActionExecutionWrapper>,
        mysten_metrics::metered_channel::Sender<CertifiedBridgeActionExecutionWrapper>,
        MySoMockClient,
        tokio::sync::broadcast::Receiver<TransactionDigest>,
        Arc<BridgeOrchestratorTables>,
        Vec<BridgeAuthorityKeyPair>,
        MySoKeyPair,
        BridgeRequestMockHandler,
        BridgeRequestMockHandler,
        BridgeRequestMockHandler,
        BridgeRequestMockHandler,
        Vec<tokio::task::JoinHandle<()>>,
        ObjectRef,
        MySoAddress,
        Arc<ArcSwap<HashMap<u8, TypeTag>>>,
        tokio::sync::watch::Sender<IsBridgePaused>,
    ) {
        telemetry_subscribers::init_for_testing();
        let registry = Registry::new();
        mysten_metrics::init_metrics(&registry);
        init_all_struct_tags();

        let (myso_address, kp): (_, fastcrypto::secp256k1::Secp256k1KeyPair) = get_key_pair();
        let myso_key = MySoKeyPair::from(kp);
        let gas_object_ref = random_object_ref();
        let temp_dir = tempfile::tempdir().unwrap();
        let store = BridgeOrchestratorTables::new(temp_dir.path());
        let myso_client_mock = MySoMockClient::default();
        let tx_subscription = myso_client_mock.subscribe_to_requested_transactions();
        let myso_client = Arc::new(MySoClient::new_for_testing(myso_client_mock.clone()));

        // The dummy key is used to sign transaction so we can get TransactionDigest easily.
        // User signature is not part of the transaction so it does not matter which key it is.
        let (_, dummy_kp): (_, fastcrypto::secp256k1::Secp256k1KeyPair) = get_key_pair();
        let dummy_myso_key = MySoKeyPair::from(dummy_kp);

        let mock0 = BridgeRequestMockHandler::new();
        let mock1 = BridgeRequestMockHandler::new();
        let mock2 = BridgeRequestMockHandler::new();
        let mock3 = BridgeRequestMockHandler::new();

        let (mut handles, authorities, secrets) = get_test_authorities_and_run_mock_bridge_server(
            vec![2500, 2500, 2500, 2500],
            vec![mock0.clone(), mock1.clone(), mock2.clone(), mock3.clone()],
        );

        let committee = BridgeCommittee::new(authorities).unwrap();

        let agg = Arc::new(ArcSwap::new(Arc::new(
            BridgeAuthorityAggregator::new_for_testing(Arc::new(committee)),
        )));
        let metrics = Arc::new(BridgeMetrics::new(&registry));
        let myso_token_type_tags = myso_client.get_token_id_map().await.unwrap();
        let myso_token_type_tags = Arc::new(ArcSwap::new(Arc::new(myso_token_type_tags)));
        let (bridge_pause_tx, bridge_pause_rx) = tokio::sync::watch::channel(false);
        let executor = BridgeActionExecutor::new(
            myso_client.clone(),
            agg.clone(),
            store.clone(),
            myso_key,
            myso_address,
            gas_object_ref.0,
            myso_token_type_tags.clone(),
            bridge_pause_rx,
            metrics,
            None,
            None,
            None,
        )
        .await;

        let (executor_handle, signing_tx, execution_tx) = executor.run_inner();
        handles.extend(executor_handle);

        (
            signing_tx,
            execution_tx,
            myso_client_mock,
            tx_subscription,
            store,
            secrets,
            dummy_myso_key,
            mock0,
            mock1,
            mock2,
            mock3,
            handles,
            gas_object_ref,
            myso_address,
            myso_token_type_tags,
            bridge_pause_tx,
        )
    }

    #[test]
    fn test_eth_to_myso_in_parts_extracts_recipient() {
        let action =
            get_test_eth_to_myso_bridge_action(Some(7), Some(2_250_000_000), None, Some(0));
        let (wallet, token_id, amount) = eth_to_myso_in_parts(&action).unwrap();
        assert_eq!(token_id, 0);
        assert_eq!(amount, 2_250_000_000);
        assert!(wallet.starts_with("0x"));
        assert!(myso_to_eth_out_parts(&action).is_none());
    }
}
