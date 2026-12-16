// Copyright (c) Mysten Labs, Inc.
// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

//! Deposit address registration API
//! Provides endpoints for generating custodial deposit addresses

use crate::deposit_addresses::{DepositAddressManager, HD_COUNTER_EVM, HD_COUNTER_MYSO};
use crate::deposit_callback::validate_deposit_callback_url;
use crate::deposit_sig_verification::{
    verify_eth_signature, verify_myso_signature, verify_timestamp_recent,
};
use crate::error::BridgeError;
use crate::storage::{
    BridgeOrchestratorTables, BridgeOrderDirection, BridgeOrderRecord, BridgeOrderStatus,
    DepositAddressKey, DepositRegistration, RegistrationType, new_order_id,
};
use alloy::primitives::Address as EthAddress;
use axum::{Json, extract::State, http::StatusCode};
use fastcrypto::encoding::Encoding;
use myso_types::base_types::MySoAddress;
use serde::{Deserialize, Serialize};
use std::str::FromStr;
use std::sync::Arc;
use tracing::{error, info};

/// Shared state for deposit API
pub struct DepositApiState {
    pub address_manager: Arc<DepositAddressManager>,
    pub storage: Arc<BridgeOrchestratorTables>,
    /// MySocial chain ID from bridge config
    pub myso_chain_id: u8,
    /// EVM chain ID from bridge config
    pub eth_chain_id: u8,
    /// Optional host allowlist for per-address completion callbacks
    pub callback_host_allowlist: Vec<String>,
}

/// Request to generate a deposit address (Option A)
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerateDepositRequest {
    pub auth_type: AuthType,
    pub source_address: Option<String>,
    pub signature: Option<String>,
    pub message: MessagePayload,
    #[serde(default)]
    pub callback_url: Option<String>,
    #[serde(default)]
    pub callback_api_key: Option<String>,
    #[serde(default)]
    pub destination_token_id: Option<u8>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuthType {
    MySocial,
    Ethereum,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessagePayload {
    pub action: String,
    pub destination_chain: String,
    pub destination_address: String,
    pub timestamp: u64,
}

/// Response with generated deposit address
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerateDepositResponse {
    pub deposit_chain: String,
    pub deposit_address: String,
    pub destination_chain: String,
    pub destination_address: String,
    pub instructions: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order_id: Option<String>,
}

/// Request to link addresses with both signatures (Option B)
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkAddressesRequest {
    pub myso_address: String,
    pub myso_signature: String,
    pub eth_address: String,
    pub eth_signature: String,
    pub timestamp: u64,
}

/// Response for linked addresses
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkAddressesResponse {
    pub myso_deposit_address: String,
    pub evm_deposit_address: String,
    pub linked_myso_address: String,
    pub linked_eth_address: String,
    pub status: String,
}

/// Error response structure for JSON error responses
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorResponse {
    pub error: String,
}

/// Handler for generating deposit address (Option A)
pub async fn generate_deposit_address(
    State(state): State<Arc<DepositApiState>>,
    Json(req): Json<GenerateDepositRequest>,
) -> Result<Json<GenerateDepositResponse>, (StatusCode, Json<ErrorResponse>)> {
    info!(?req.auth_type, "Received deposit address generation request");

    if req.signature.is_some()
        && !verify_timestamp_recent(req.message.timestamp).map_err(to_status_error_json)?
    {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse {
                error: "Timestamp too old or invalid".to_string(),
            }),
        ));
    }

    let message_str = format!(
        "Generate deposit for {}:{} at {}",
        req.message.destination_chain, req.message.destination_address, req.message.timestamp
    );

    match req.auth_type {
        AuthType::MySocial => generate_for_myso_user(state, req, message_str).await,
        AuthType::Ethereum => generate_for_eth_user(state, req, message_str).await,
    }
}

/// Generate deposit address for MySocial user (wants to bridge TO EVM)
async fn generate_for_myso_user(
    state: Arc<DepositApiState>,
    req: GenerateDepositRequest,
    message_str: String,
) -> Result<Json<GenerateDepositResponse>, (StatusCode, Json<ErrorResponse>)> {
    let source_address = req.source_address.as_ref().ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse {
                error: "source_address is required for MySocial auth type".to_string(),
            }),
        )
    })?;

    let myso_address = MySoAddress::from_str(source_address).map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse {
                error: format!("Invalid MySocial address: {:?}", e),
            }),
        )
    })?;

    if let Some(signature) = &req.signature {
        verify_myso_signature(&message_str, signature, &myso_address)
            .map_err(to_status_error_json)?;
    }

    let dest_eth_address = EthAddress::from_str(&req.message.destination_address).map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse {
                error: format!("Invalid destination address: {:?}", e),
            }),
        )
    })?;

    let dest_chain_id = parse_chain_id(
        &req.message.destination_chain,
        state.eth_chain_id,
        state.myso_chain_id,
    )?;

    let existing_registrations = state
        .storage
        .get_deposit_registrations(&DepositAddressKey::from_myso(myso_address))
        .map_err(to_status_error_json)?;

    if let Some(registrations) = existing_registrations
        // A registration made under a previous bridge key cannot be signed for, so it is skipped
        // and a fresh address is allocated below.
        //
        // An outbound deposit address always pays the destination stored when it was registered
        // (`RecipientInfo`), so it may only be reused for that same destination and token. A user
        // withdrawing somewhere new (another wallet, another bank's liquidation address) gets a
        // new address; reusing one keyed on the chain alone sent funds to the old destination.
        && let Some(existing_reg) = registrations.iter().rev().find(|reg| {
            reg.deposit_chain == state.myso_chain_id
                && reg.destination_chain == dest_chain_id
                && reg.destination_address.as_slice() == dest_eth_address.as_slice()
                && reg.destination_token_id == req.destination_token_id
                && MySoAddress::from_bytes(&reg.deposit_address)
                    .ok()
                    .and_then(|addr| {
                        state
                            .address_manager
                            .verify_myso_deposit_address(&addr, reg.hd_index)
                            .ok()
                    })
                    .unwrap_or(false)
        })
    {
        if existing_reg.deposit_address.len() != 32 {
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: format!(
                        "Invalid deposit address length: expected 32 bytes (MySocial address), got {} bytes",
                        existing_reg.deposit_address.len()
                    ),
                }),
            ));
        }

        let existing_deposit_addr = MySoAddress::from_bytes(&existing_reg.deposit_address)
            .map(|addr| format!("{}", addr))
            .map_err(|e| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ErrorResponse {
                        error: format!("Failed to parse MySocial deposit address: {:?}", e),
                    }),
                )
            })?;

        info!(
            ?myso_address,
            ?existing_deposit_addr,
            "Returning existing MySocial deposit address for MySocial user"
        );

        let (callback_url, callback_api_key) =
            parse_request_callback(&req, &state.callback_host_allowlist)?;
        if callback_url.is_some() {
            state
                .storage
                .update_deposit_callback(
                    &DepositAddressKey::from_myso(myso_address),
                    &existing_reg.deposit_address,
                    callback_url.clone(),
                    callback_api_key.clone(),
                )
                .map_err(to_status_error_json)?;
        }

        let order_id = persist_generate_order(
            &state,
            BridgeOrderDirection::Out,
            &format!("{}", myso_address),
            &existing_deposit_addr,
            &req.message.destination_chain,
            &req.message.destination_address,
            callback_url.clone(),
            callback_api_key.clone(),
        )?;
        return Ok(Json(GenerateDepositResponse {
            deposit_chain: chain_id_to_name(state.myso_chain_id),
            deposit_address: existing_deposit_addr.clone(),
            destination_chain: req.message.destination_chain.clone(),
            destination_address: req.message.destination_address.clone(),
            instructions: format!(
                "Send tokens to {} on MySocial chain, they will bridge to {} on {}",
                existing_deposit_addr, dest_eth_address, req.message.destination_chain
            ),
            order_id: Some(order_id),
        }));
    }

    let hd_index = state
        .address_manager
        .allocate_next_index(HD_COUNTER_MYSO)
        .map_err(to_status_error_json)?;

    let (deposit_myso_address, _) = state
        .address_manager
        .derive_myso_deposit_address(hd_index)
        .map_err(to_status_error_json)?;

    let (callback_url, callback_api_key) =
        parse_request_callback(&req, &state.callback_host_allowlist)?;

    let registration = DepositRegistration {
        deposit_chain: state.myso_chain_id,
        deposit_address: deposit_myso_address.to_vec(),
        destination_chain: dest_chain_id,
        destination_address: dest_eth_address.as_slice().to_vec(),
        hd_index,
        registration_type: RegistrationType::ApiMySoSig,
        created_at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64,
        last_used: None,
        deposit_callback_url: callback_url.clone(),
        deposit_callback_api_key: callback_api_key.clone(),
        destination_token_id: req.destination_token_id,
    };

    state
        .storage
        .store_deposit_registration(DepositAddressKey::from_myso(myso_address), registration)
        .map_err(to_status_error_json)?;

    info!(
        ?myso_address,
        ?deposit_myso_address,
        ?dest_eth_address,
        "Generated MySocial deposit address for MySocial user"
    );

    let deposit_address = format!("{}", deposit_myso_address);
    let order_id = persist_generate_order(
        &state,
        BridgeOrderDirection::Out,
        &format!("{}", myso_address),
        &deposit_address,
        &req.message.destination_chain,
        &req.message.destination_address,
        callback_url,
        callback_api_key,
    )?;
    Ok(Json(GenerateDepositResponse {
        deposit_chain: chain_id_to_name(state.myso_chain_id),
        deposit_address,
        destination_chain: req.message.destination_chain.clone(),
        destination_address: req.message.destination_address.clone(),
        instructions: format!(
            "Send tokens to {} on MySocial chain, they will bridge to {} on {}",
            deposit_myso_address, dest_eth_address, req.message.destination_chain
        ),
        order_id: Some(order_id),
    }))
}

/// Generate deposit address for EVM user (wants to bridge TO MySocial)
async fn generate_for_eth_user(
    state: Arc<DepositApiState>,
    req: GenerateDepositRequest,
    message_str: String,
) -> Result<Json<GenerateDepositResponse>, (StatusCode, Json<ErrorResponse>)> {
    let dest_myso_address =
        MySoAddress::from_str(&req.message.destination_address).map_err(|e| {
            (
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse {
                    error: format!("Invalid MySocial destination address: {:?}", e),
                }),
            )
        })?;

    if let (Some(source_address), Some(signature)) = (&req.source_address, &req.signature) {
        if let Ok(eth_addr) = EthAddress::from_str(source_address) {
            verify_eth_signature(&message_str, signature, &eth_addr)
                .map_err(to_status_error_json)?;
        } else if let Ok(myso_addr) = MySoAddress::from_str(source_address) {
            verify_myso_signature(&message_str, signature, &myso_addr)
                .map_err(to_status_error_json)?;
        } else {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(ErrorResponse {
                    error: "Invalid source address format".to_string(),
                }),
            ));
        }
    }

    let dest_chain_id = parse_chain_id(
        &req.message.destination_chain,
        state.eth_chain_id,
        state.myso_chain_id,
    )?;
    let source_chain_id = state.eth_chain_id;

    let existing_registrations = state
        .storage
        .get_deposit_registrations(&DepositAddressKey::from_myso(dest_myso_address))
        .map_err(to_status_error_json)?;

    if let Some(registrations) = existing_registrations
        // A registration made under a previous bridge key cannot be signed for, so it is skipped
        // and a fresh address is allocated below.
        && let Some(existing_reg) = registrations.iter().rev().find(|reg| {
            reg.deposit_chain == source_chain_id
                && reg.destination_chain == dest_chain_id
                && reg.deposit_address.len() == 20
                && state
                    .address_manager
                    .verify_deposit_address(
                        &EthAddress::from_slice(&reg.deposit_address),
                        reg.hd_index,
                    )
                    .unwrap_or(false)
        })
    {
        if existing_reg.deposit_address.len() != 20 {
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorResponse {
                    error: format!(
                        "Invalid deposit address length: expected 20 bytes (EVM address), got {} bytes",
                        existing_reg.deposit_address.len()
                    ),
                }),
            ));
        }

        let existing_deposit_addr = EthAddress::from_slice(&existing_reg.deposit_address);

        info!(
            ?dest_myso_address,
            ?existing_deposit_addr,
            "Returning existing EVM deposit address for MySocial user"
        );

        let (callback_url, callback_api_key) =
            parse_request_callback(&req, &state.callback_host_allowlist)?;
        if callback_url.is_some() {
            state
                .storage
                .update_deposit_callback(
                    &DepositAddressKey::from_myso(dest_myso_address),
                    &existing_reg.deposit_address,
                    callback_url.clone(),
                    callback_api_key.clone(),
                )
                .map_err(to_status_error_json)?;
        }

        let deposit_address = format!("{:?}", existing_deposit_addr);
        let order_id = persist_generate_order(
            &state,
            BridgeOrderDirection::In,
            &format!("{}", dest_myso_address),
            &deposit_address,
            &req.message.destination_chain,
            &req.message.destination_address,
            callback_url.clone(),
            callback_api_key.clone(),
        )?;
        return Ok(Json(GenerateDepositResponse {
            deposit_chain: chain_id_to_name(state.eth_chain_id),
            deposit_address,
            destination_chain: req.message.destination_chain.clone(),
            destination_address: req.message.destination_address.clone(),
            instructions: format!(
                "Send tokens to {:?} on {} chain, they will bridge to {} on MySocial",
                existing_deposit_addr,
                chain_id_to_name(state.eth_chain_id),
                dest_myso_address
            ),
            order_id: Some(order_id),
        }));
    }

    let hd_index = state
        .address_manager
        .allocate_next_index(HD_COUNTER_EVM)
        .map_err(to_status_error_json)?;

    let (deposit_evm_address, _) = state
        .address_manager
        .derive_evm_deposit_address(hd_index)
        .map_err(to_status_error_json)?;

    let (callback_url, callback_api_key) =
        parse_request_callback(&req, &state.callback_host_allowlist)?;

    let registration = DepositRegistration {
        deposit_chain: source_chain_id,
        deposit_address: deposit_evm_address.as_slice().to_vec(),
        destination_chain: dest_chain_id,
        destination_address: dest_myso_address.to_vec(),
        hd_index,
        registration_type: RegistrationType::ApiEthSig,
        created_at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64,
        last_used: None,
        deposit_callback_url: callback_url.clone(),
        deposit_callback_api_key: callback_api_key.clone(),
        destination_token_id: req.destination_token_id,
    };

    state
        .storage
        .store_deposit_registration(
            DepositAddressKey::from_myso(dest_myso_address),
            registration,
        )
        .map_err(to_status_error_json)?;

    info!(
        ?dest_myso_address,
        ?deposit_evm_address,
        "Generated EVM deposit address for MySocial user"
    );

    let deposit_address = format!("{:?}", deposit_evm_address);
    let order_id = persist_generate_order(
        &state,
        BridgeOrderDirection::In,
        &format!("{}", dest_myso_address),
        &deposit_address,
        &req.message.destination_chain,
        &req.message.destination_address,
        callback_url,
        callback_api_key,
    )?;
    Ok(Json(GenerateDepositResponse {
        deposit_chain: chain_id_to_name(state.eth_chain_id),
        deposit_address,
        destination_chain: req.message.destination_chain.clone(),
        destination_address: req.message.destination_address.clone(),
        instructions: format!(
            "Send tokens to {} on {} chain, they will bridge to {} on MySocial",
            deposit_evm_address,
            chain_id_to_name(state.eth_chain_id),
            dest_myso_address
        ),
        order_id: Some(order_id),
    }))
}

/// Handler for linking addresses (Option B)
pub async fn link_addresses(
    State(state): State<Arc<DepositApiState>>,
    Json(req): Json<LinkAddressesRequest>,
) -> Result<Json<LinkAddressesResponse>, (StatusCode, Json<ErrorResponse>)> {
    info!("Received address linking request");

    if !verify_timestamp_recent(req.timestamp).map_err(to_status_error_json)? {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse {
                error: "Timestamp too old or invalid".to_string(),
            }),
        ));
    }

    let myso_address = MySoAddress::from_str(&req.myso_address).map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse {
                error: format!("Invalid MySocial address: {:?}", e),
            }),
        )
    })?;

    let eth_address = EthAddress::from_str(&req.eth_address).map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse {
                error: format!("Invalid Ethereum address: {:?}", e),
            }),
        )
    })?;

    let myso_message = format!("Link to ETH {} at {}", req.eth_address, req.timestamp);
    verify_myso_signature(&myso_message, &req.myso_signature, &myso_address)
        .map_err(to_status_error_json)?;

    let eth_message = format!("Link to MYSO {} at {}", req.myso_address, req.timestamp);
    verify_eth_signature(&eth_message, &req.eth_signature, &eth_address)
        .map_err(to_status_error_json)?;

    let myso_hd_index = state
        .address_manager
        .allocate_next_index(HD_COUNTER_MYSO)
        .map_err(to_status_error_json)?;

    let evm_hd_index = state
        .address_manager
        .allocate_next_index(HD_COUNTER_EVM)
        .map_err(to_status_error_json)?;

    let (deposit_myso_address, _) = state
        .address_manager
        .derive_myso_deposit_address(myso_hd_index)
        .map_err(to_status_error_json)?;

    let (deposit_evm_address, _) = state
        .address_manager
        .derive_evm_deposit_address(evm_hd_index)
        .map_err(to_status_error_json)?;

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;

    let myso_registration = DepositRegistration {
        deposit_chain: state.myso_chain_id,
        deposit_address: deposit_myso_address.to_vec(),
        destination_chain: state.eth_chain_id,
        destination_address: eth_address.as_slice().to_vec(),
        hd_index: myso_hd_index,
        registration_type: RegistrationType::Linked,
        created_at: now,
        last_used: None,
        deposit_callback_url: None,
        deposit_callback_api_key: None,
        destination_token_id: None,
    };

    state
        .storage
        .store_deposit_registration(
            DepositAddressKey::from_myso(myso_address),
            myso_registration,
        )
        .map_err(to_status_error_json)?;

    let evm_registration = DepositRegistration {
        deposit_chain: state.eth_chain_id,
        deposit_address: deposit_evm_address.as_slice().to_vec(),
        destination_chain: state.myso_chain_id,
        destination_address: myso_address.to_vec(),
        hd_index: evm_hd_index,
        registration_type: RegistrationType::Linked,
        created_at: now,
        last_used: None,
        deposit_callback_url: None,
        deposit_callback_api_key: None,
        destination_token_id: None,
    };

    state
        .storage
        .store_deposit_registration(DepositAddressKey::from_evm(eth_address), evm_registration)
        .map_err(to_status_error_json)?;

    info!(
        ?myso_address,
        ?eth_address,
        ?deposit_myso_address,
        ?deposit_evm_address,
        "Linked addresses successfully"
    );

    Ok(Json(LinkAddressesResponse {
        myso_deposit_address: format!("{}", deposit_myso_address),
        evm_deposit_address: format!("{:?}", deposit_evm_address),
        linked_myso_address: req.myso_address,
        linked_eth_address: req.eth_address,
        status: "linked".to_string(),
    }))
}

/// Query deposit addresses for a given address
pub async fn query_deposit_addresses(
    State(state): State<Arc<DepositApiState>>,
    axum::extract::Path(address): axum::extract::Path<String>,
) -> Result<Json<QueryDepositResponse>, (StatusCode, Json<ErrorResponse>)> {
    info!(address, "Querying deposit addresses");

    if let Ok(myso_addr) = MySoAddress::from_str(&address) {
        let registrations = state
            .storage
            .get_deposit_registrations(&DepositAddressKey::from_myso(myso_addr))
            .map_err(to_status_error_json)?
            .unwrap_or_default();

        return query_response(&address, registrations);
    }

    if let Ok(eth_addr) = EthAddress::from_str(&address) {
        let registrations = state
            .storage
            .get_deposit_registrations(&DepositAddressKey::from_evm(eth_addr))
            .map_err(to_status_error_json)?
            .unwrap_or_default();

        return query_response(&address, registrations);
    }

    Err((
        StatusCode::BAD_REQUEST,
        Json(ErrorResponse {
            error: "Invalid address format".to_string(),
        }),
    ))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryDepositResponse {
    pub source_address: String,
    pub myso_wallet: String,
    pub deposit_address: String,
    pub deposit_chain: String,
    pub destination_address: String,
    pub destination_chain: String,
    pub created_at: u64,
    pub registrations: Vec<RegistrationInfo>,
}

fn query_response(
    source_address: &str,
    registrations: Vec<DepositRegistration>,
) -> Result<Json<QueryDepositResponse>, (StatusCode, Json<ErrorResponse>)> {
    if registrations.is_empty() {
        return Err((
            StatusCode::NOT_FOUND,
            Json(ErrorResponse {
                error: "No deposit address registered".to_string(),
            }),
        ));
    }
    let infos: Vec<RegistrationInfo> = registrations
        .into_iter()
        .map(|r| RegistrationInfo {
            deposit_chain: chain_id_to_name(r.deposit_chain),
            deposit_address: format_address(&r.deposit_address, r.deposit_chain),
            destination_chain: chain_id_to_name(r.destination_chain),
            destination_address: format_address(&r.destination_address, r.destination_chain),
            registration_type: format!("{:?}", r.registration_type),
            created_at: r.created_at,
        })
        .collect();
    let primary = infos
        .iter()
        .find(|r| r.deposit_address.starts_with("0x") && r.deposit_address.len() == 42)
        .or_else(|| infos.first())
        .cloned()
        .unwrap();
    Ok(Json(QueryDepositResponse {
        source_address: source_address.to_string(),
        myso_wallet: source_address.to_string(),
        deposit_address: primary.deposit_address,
        deposit_chain: primary.deposit_chain,
        destination_address: primary.destination_address,
        destination_chain: primary.destination_chain,
        created_at: primary.created_at,
        registrations: infos,
    }))
}

fn persist_generate_order(
    state: &DepositApiState,
    direction: BridgeOrderDirection,
    myso_wallet: &str,
    deposit_address: &str,
    destination_chain: &str,
    destination_address: &str,
    callback_url: Option<String>,
    callback_api_key: Option<String>,
) -> Result<String, (StatusCode, Json<ErrorResponse>)> {
    if let Some(key) = DepositAddressKey::from_formatted(deposit_address)
        && let Ok(Some(existing)) = state.storage.get_order_for_deposit(&key)
    {
        return Ok(existing.order_id);
    }

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let order = BridgeOrderRecord {
        order_id: new_order_id(),
        direction,
        status: BridgeOrderStatus::AwaitingDeposit,
        myso_wallet: myso_wallet.to_string(),
        deposit_address: deposit_address.to_string(),
        destination_chain: destination_chain.to_string(),
        destination_address: destination_address.to_string(),
        amount: None,
        deposit_tx_digest: None,
        bridge_tx_digest: None,
        evm_tx_hash: None,
        created_at: now,
        updated_at: now,
        callback_url,
        callback_api_key,
        token_id: None,
        evm_token_address: None,
        myso_token_type: None,
    };
    let order_id = order.order_id.clone();
    state
        .storage
        .upsert_bridge_order(order)
        .map_err(to_status_error_json)?;
    Ok(order_id)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistrationInfo {
    pub deposit_chain: String,
    pub deposit_address: String,
    pub destination_chain: String,
    pub destination_address: String,
    pub registration_type: String,
    pub created_at: u64,
}

fn parse_chain_id(
    chain_name: &str,
    eth_chain_id: u8,
    myso_chain_id: u8,
) -> Result<u8, (StatusCode, Json<ErrorResponse>)> {
    match chain_name.to_lowercase().as_str() {
        "mysocial" | "myso" => Ok(myso_chain_id),
        "base" | "base-sepolia" | "ethereum" | "eth" => Ok(eth_chain_id),
        _ => Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorResponse {
                error: format!("Unsupported chain: {}", chain_name),
            }),
        )),
    }
}

fn chain_id_to_name(chain_id: u8) -> String {
    match chain_id {
        1 => "ethereum".to_string(),
        2 => "mysocial".to_string(),
        12 => "base".to_string(),
        _ => format!("chain_{}", chain_id),
    }
}

fn format_address(address_bytes: &[u8], _chain_id: u8) -> String {
    if address_bytes.len() == 32
        && let Ok(addr) = MySoAddress::from_bytes(address_bytes)
    {
        return format!("{}", addr);
    }
    if address_bytes.len() == 20 {
        return format!("{:?}", EthAddress::from_slice(address_bytes));
    }
    format!("0x{}", fastcrypto::encoding::Hex::encode(address_bytes))
}

/// The validated callback URL and its API key, both absent when no callback was requested.
type CallbackTarget = (Option<String>, Option<String>);

fn parse_request_callback(
    req: &GenerateDepositRequest,
    allowlist: &[String],
) -> Result<CallbackTarget, (StatusCode, Json<ErrorResponse>)> {
    let raw = req
        .callback_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let Some(raw) = raw else {
        return Ok((None, None));
    };
    let url = validate_deposit_callback_url(raw, allowlist)
        .map_err(|error| (StatusCode::BAD_REQUEST, Json(ErrorResponse { error })))?;
    let api_key = req
        .callback_api_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());
    Ok((Some(url), api_key))
}

fn to_status_error_json(err: BridgeError) -> (StatusCode, Json<ErrorResponse>) {
    error!(?err, "API error");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ErrorResponse {
            error: format!("{:?}", err),
        }),
    )
}

#[cfg(test)]
mod deposit_service_tests {
    use super::*;
    use crate::server::order_api::{ListBridgeOrdersQuery, list_bridge_orders};
    use axum::extract::Query;
    use fastcrypto::secp256k1::Secp256k1KeyPair;
    use myso_types::crypto::get_key_pair;

    #[tokio::test]
    async fn deposit_generation_reuses_address_and_exposes_wallet_history() {
        let (_, key): (_, Secp256k1KeyPair) = get_key_pair();
        let dir = tempfile::tempdir().unwrap();
        let storage = BridgeOrchestratorTables::new(dir.path());
        let state = Arc::new(DepositApiState {
            address_manager: Arc::new(DepositAddressManager::new(
                &myso_types::crypto::MySoKeyPair::Secp256k1(key),
                storage.clone(),
            )),
            storage,
            myso_chain_id: 2,
            eth_chain_id: 12,
            callback_host_allowlist: vec![],
        });
        let wallet = format!("0x{}", "12".repeat(32));
        let request = || {
            serde_json::from_value(serde_json::json!({
                "authType": "ethereum",
                "message": {"action": "generate", "destinationChain": "mysocial",
                    "destinationAddress": wallet, "timestamp": 1}
            }))
            .unwrap()
        };
        let first = generate_deposit_address(State(state.clone()), Json(request()))
            .await
            .unwrap()
            .0;
        let again = generate_deposit_address(State(state.clone()), Json(request()))
            .await
            .unwrap()
            .0;
        assert_eq!(first.deposit_address, again.deposit_address);
        assert_eq!(first.destination_address, wallet);
        let history = list_bridge_orders(State(state), Query(ListBridgeOrdersQuery { wallet }))
            .await
            .unwrap()
            .0;
        assert!(!history.orders.is_empty());
        assert!(
            history
                .orders
                .iter()
                .any(|order| Some(&order.order_id) == first.order_id.as_ref())
        );
        assert!(
            history
                .orders
                .iter()
                .all(|order| order.deposit_address == first.deposit_address)
        );
    }

    #[tokio::test]
    async fn outbound_deposit_address_is_reused_only_for_the_same_destination() {
        let (_, key): (_, Secp256k1KeyPair) = get_key_pair();
        let dir = tempfile::tempdir().unwrap();
        let storage = BridgeOrchestratorTables::new(dir.path());
        let state = Arc::new(DepositApiState {
            address_manager: Arc::new(DepositAddressManager::new(
                &myso_types::crypto::MySoKeyPair::Secp256k1(key),
                storage.clone(),
            )),
            storage: storage.clone(),
            myso_chain_id: 2,
            eth_chain_id: 12,
            callback_host_allowlist: vec![],
        });
        let wallet = format!("0x{}", "56".repeat(32));
        let withdraw_to = |destination: &str| -> GenerateDepositRequest {
            serde_json::from_value(serde_json::json!({
                "authType": "mysocial",
                "sourceAddress": wallet,
                "message": {"action": "generate", "destinationChain": "base",
                    "destinationAddress": destination, "timestamp": 1}
            }))
            .unwrap()
        };
        let own_wallet = format!("0x{}", "aa".repeat(20));
        let bank_liquidation = format!("0x{}", "bb".repeat(20));

        let first = generate_deposit_address(State(state.clone()), Json(withdraw_to(&own_wallet)))
            .await
            .unwrap()
            .0;
        let again = generate_deposit_address(State(state.clone()), Json(withdraw_to(&own_wallet)))
            .await
            .unwrap()
            .0;
        let to_bank =
            generate_deposit_address(State(state.clone()), Json(withdraw_to(&bank_liquidation)))
                .await
                .unwrap()
                .0;

        // Same destination: same address. New destination: new address.
        assert_eq!(first.deposit_address, again.deposit_address);
        assert_ne!(first.deposit_address, to_bank.deposit_address);

        // Each address pays out to the destination it was created for.
        let paid_to = |deposit: &str| {
            let key = DepositAddressKey::from_myso(MySoAddress::from_str(deposit).unwrap());
            storage
                .get_recipient_for_deposit(&key)
                .unwrap()
                .unwrap()
                .destination_address
        };
        assert_eq!(
            paid_to(&first.deposit_address),
            EthAddress::from_str(&own_wallet).unwrap().as_slice().to_vec()
        );
        assert_eq!(
            paid_to(&to_bank.deposit_address),
            EthAddress::from_str(&bank_liquidation).unwrap().as_slice().to_vec()
        );
    }
}
