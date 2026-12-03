// Copyright (c) Mysten Labs, Inc.
// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

use async_graphql::Context;
use async_graphql::Enum;
use async_graphql::SimpleObject;

use crate::api::scalars::base64::Base64;
use crate::api::scalars::myso_address::MySoAddress;
use crate::api::types::signature_verify;
use crate::api::types::signature_verify::Accept;
use crate::api::types::signature_verify::SignatureIntentScope;
use crate::error::RpcError;
use crate::scope::Scope;

pub(crate) use crate::api::types::signature_verify::Error;

/// An enum that specifies the intent scope to be used to parse the bytes for signature verification.
#[derive(Enum, Copy, Clone, Eq, PartialEq)]
pub(crate) enum ZkLoginIntentScope {
    /// Indicates that the bytes are to be parsed as transaction data bytes.
    TransactionData,
    /// Indicates that the bytes are to be parsed as a personal message.
    PersonalMessage,
}

/// The result of the zkLogin signature verification.
#[derive(SimpleObject, Clone, Debug)]
pub(crate) struct ZkLoginVerifyResult {
    /// The boolean result of the verification. If true, errors should be empty.
    pub success: Option<bool>,
    /// The error field capture reasons why the signature could not be verified, assuming the inputs are valid and there are no internal errors.
    pub error: Option<String>,
}

/// Verified a zkLogin signature is from the given `author`.
///
/// `bytes` are either a serialized `TransactionData` or a personal message, depending on
/// `intent_scope`.
pub(crate) async fn verify_signature(
    ctx: &Context<'_>,
    scope: Scope,
    bytes: Base64,
    signature: Base64,
    intent_scope: ZkLoginIntentScope,
    author: MySoAddress,
) -> Result<ZkLoginVerifyResult, RpcError<Error>> {
    let intent_scope = match intent_scope {
        ZkLoginIntentScope::TransactionData => SignatureIntentScope::TransactionData,
        ZkLoginIntentScope::PersonalMessage => SignatureIntentScope::PersonalMessage,
    };

    let result = signature_verify::verify_signature(
        ctx,
        scope,
        bytes,
        signature,
        intent_scope,
        author,
        Accept::ZkLoginOnly,
    )
    .await?;

    Ok(ZkLoginVerifyResult {
        success: result.success,
        error: result.error,
    })
}
