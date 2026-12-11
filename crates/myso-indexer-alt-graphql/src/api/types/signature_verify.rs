// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

use std::sync::Arc;

use anyhow::Context as _;
use async_graphql::Context;
use async_graphql::Enum;
use async_graphql::SimpleObject;
use fastcrypto_zkp::bn254::zk_login::JWK;
use fastcrypto_zkp::bn254::zk_login::JwkId;
use imbl::hashmap::Entry;
use imbl::hashmap::HashMap;
use myso_types::MYSO_AUTHENTICATOR_STATE_ADDRESS;
use myso_types::TypeTag;
use myso_types::authenticator_state::ActiveJwk;
use myso_types::authenticator_state::AuthenticatorStateInner;
use myso_types::crypto::PublicKey;
use myso_types::crypto::ToFromBytes;
use myso_types::dynamic_field::DynamicFieldType;
use myso_types::signature::GenericSignature;
use myso_types::signature::VerifyParams;
use myso_types::signature_verification::VerifiedDigestCache;
use myso_types::transaction::TransactionData;
use serde::Serialize;
use shared_crypto::intent::Intent;
use shared_crypto::intent::IntentMessage;
use shared_crypto::intent::PersonalMessage;
use tracing::warn;

use crate::api::scalars::base64::Base64;
use crate::api::scalars::myso_address::MySoAddress;
use crate::api::scalars::type_filter::TypeInput;
use crate::api::types::dynamic_field::DynamicField;
use crate::api::types::epoch::Epoch;
use crate::config::ZkLoginConfig;
use crate::error::RpcError;
use crate::error::bad_user_input;
use crate::error::upcast;
use crate::scope::Scope;

/// Specifies how the bytes passed for signature verification are parsed.
#[derive(Enum, Copy, Clone, Eq, PartialEq)]
pub(crate) enum SignatureIntentScope {
    /// The bytes are a serialized `TransactionData`.
    TransactionData,
    /// The bytes are a personal message.
    PersonalMessage,
}

/// The result of signature verification.
#[derive(SimpleObject, Clone, Debug)]
pub(crate) struct SignatureVerifyResult {
    /// Whether the signature is valid for `author`. If true, `error` is empty.
    pub success: Option<bool>,
    /// Why the signature could not be verified, assuming the inputs are well-formed and there are
    /// no internal errors.
    pub error: Option<String>,
}

#[derive(thiserror::Error, Debug)]
pub(crate) enum Error {
    #[error("Cannot parse signature")]
    BadSignature,

    #[error("Not a zkLogin signature")]
    NotZkLogin,

    #[error("Unsupported signature type: {0}")]
    Unsupported(&'static str),

    #[error("Failed to deserialize TransactionData from bytes")]
    NotTransactionData,
}

/// Which signature kinds a caller accepts.
#[derive(Copy, Clone, Eq, PartialEq)]
pub(crate) enum Accept {
    ZkLoginOnly,
    /// zkLogin, plain key signatures (including ML-DSA-65), and multisig whose members are plain
    /// keys, ML-DSA-65 or zkLogin.
    Any,
}

/// Verify `signature` over `bytes` is from `author`.
///
/// `bytes` are either a serialized `TransactionData` or a personal message, depending on
/// `intent_scope`.
pub(crate) async fn verify_signature(
    ctx: &Context<'_>,
    scope: Scope,
    Base64(bytes): Base64,
    Base64(signature): Base64,
    intent_scope: SignatureIntentScope,
    author: MySoAddress,
    accept: Accept,
) -> Result<SignatureVerifyResult, RpcError<Error>> {
    let config: &ZkLoginConfig = ctx.data()?;

    let sig = GenericSignature::from_bytes(&signature)
        .map_err(|_| bad_user_input(Error::BadSignature))?;

    let needs_zklogin = match (&sig, accept) {
        (GenericSignature::ZkLoginAuthenticator(_), _) => true,
        (_, Accept::ZkLoginOnly) => return Err(bad_user_input(Error::NotZkLogin)),
        (GenericSignature::Signature(_), Accept::Any) => false,
        (GenericSignature::MultiSig(m), Accept::Any) => {
            if m.has_passkey_sigs() {
                return Err(bad_user_input(Error::Unsupported(
                    "multisig passkey member",
                )));
            }
            m.get_pk()
                .pubkeys()
                .iter()
                .any(|(pk, _)| matches!(pk, PublicKey::ZkLogin(_)))
        }
        (GenericSignature::MultiSigLegacy(_), Accept::Any) => {
            return Err(bad_user_input(Error::Unsupported("legacy multisig")));
        }
        (GenericSignature::PasskeyAuthenticator(_), Accept::Any) => {
            return Err(bad_user_input(Error::Unsupported("passkey")));
        }
    };

    // JWKs and the current epoch only matter for zkLogin; plain keys verify without them.
    let (jwks, epoch_id) = if needs_zklogin {
        let epoch = Epoch::fetch(ctx, scope.clone(), None)
            .await
            .map_err(upcast)?
            .context("Failed to fetch current Epoch")?;
        (fetch_jwks(ctx, scope).await?, epoch.epoch_id)
    } else {
        (HashMap::new(), 0)
    };

    // Matches the flags every MySocial network enables (zkLogin in multisig since protocol 45).
    let params = VerifyParams::new(
        jwks,
        vec![],
        config.env,
        true,
        true,
        true,
        config.max_epoch_upper_bound_delta,
        true,
        true,
    )
    // Every MySocial network accepts ML-DSA-65 accounts from protocol version 114.
    .with_mldsa65_in_multisig(true);

    Ok(match intent_scope {
        SignatureIntentScope::TransactionData => verify(
            sig,
            &IntentMessage::new(
                Intent::myso_transaction(),
                bcs::from_bytes::<TransactionData>(&bytes)
                    .map_err(|_| bad_user_input(Error::NotTransactionData))?,
            ),
            author,
            epoch_id,
            &params,
        ),

        SignatureIntentScope::PersonalMessage => verify(
            sig,
            &IntentMessage::new(
                Intent::personal_message(),
                PersonalMessage { message: bytes },
            ),
            author,
            epoch_id,
            &params,
        ),
    })
}

async fn fetch_jwks(
    ctx: &Context<'_>,
    scope: Scope,
) -> Result<HashMap<JwkId, JWK>, RpcError<Error>> {
    let jwk_object = DynamicField::by_serialized_name(
        ctx,
        scope,
        MYSO_AUTHENTICATOR_STATE_ADDRESS.into(),
        DynamicFieldType::DynamicField,
        TypeInput(TypeTag::U64),
        Base64(bcs::to_bytes(&1u64).unwrap()),
    )
    .await
    .map_err(upcast)?
    .context("JWK dynamic field not found")?;

    let authenticator_field = jwk_object
        .native(ctx)
        .await
        .map_err(upcast)?
        .as_ref()
        .context("Couldn't fetch JWK dynamic field contents")?;

    let authenticator_jwks: AuthenticatorStateInner =
        bcs::from_bytes(&authenticator_field.value_bytes)
            .context("Failed to deserialize JWK dynamic field contents")?;

    let mut jwks = HashMap::new();
    for ActiveJwk { jwk_id, jwk, .. } in authenticator_jwks.active_jwks {
        match jwks.entry(jwk_id.clone()) {
            Entry::Occupied(_) => {
                warn!("JWK with kid {jwk_id:?} already exists, skipping");
            }
            Entry::Vacant(entry) => {
                entry.insert(jwk.clone());
            }
        }
    }

    Ok(jwks)
}

fn verify<T: Serialize>(
    sig: GenericSignature,
    message: &IntentMessage<T>,
    author: MySoAddress,
    epoch_id: u64,
    params: &VerifyParams,
) -> SignatureVerifyResult {
    match sig.verify_authenticator(
        message,
        author.into(),
        epoch_id,
        params,
        Arc::new(VerifiedDigestCache::new_empty()),
    ) {
        Ok(()) => SignatureVerifyResult {
            success: Some(true),
            error: None,
        },

        Err(e) => SignatureVerifyResult {
            success: Some(false),
            error: Some(e.to_string()),
        },
    }
}
