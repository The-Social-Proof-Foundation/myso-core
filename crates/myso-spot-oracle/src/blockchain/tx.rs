// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

//! One place to call the social package: sends a transaction and checks that it succeeded, or reads
//! a view function without sending anything.

use anyhow::Context;
use myso_json_rpc_types::{MySoObjectDataOptions, MySoTransactionBlockResponseOptions};
use myso_sdk::{MySoClient, MySoClientBuilder};
use myso_types::base_types::{MySoAddress, ObjectID};
use myso_types::crypto::MySoKeyPair;
use myso_types::programmable_transaction_builder::ProgrammableTransactionBuilder;
use myso_types::transaction::{
    Command, ObjectArg, ProgrammableMoveCall, ProgrammableTransaction, SharedObjectMutability,
    Transaction, TransactionData, TransactionKind,
};
use myso_types::transaction_driver_types::ExecuteTransactionRequestType;
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::blockchain::create_market::ensure_tx_succeeded;
use crate::blockchain::{parse_object_id, shared_object_arg, CLOCK_OBJECT_ID};
use crate::config::{OracleArgs, SOCIAL_PACKAGE_ID};

/// Upper limit per transaction. Batches of bets cost more than the old fixed 0.05 budget.
const MAX_GAS_BUDGET: u64 = 500_000_000;

pub(crate) const SPOT_MODULE: &str = "social_proof_of_truth";
pub(crate) const INSURANCE_MODULE: &str = "insurance";

#[derive(Debug, Clone)]
pub(crate) enum Arg {
    Owned(ObjectID),
    Shared(ObjectID),
    SharedMut(ObjectID),
    Pure(Vec<u8>),
}

impl Arg {
    pub fn owned(id: &str) -> anyhow::Result<Self> {
        Ok(Self::Owned(parse_object_id(id)?))
    }

    pub fn shared(id: &str) -> anyhow::Result<Self> {
        Ok(Self::Shared(parse_object_id(id)?))
    }

    pub fn shared_mut(id: &str) -> anyhow::Result<Self> {
        Ok(Self::SharedMut(parse_object_id(id)?))
    }

    pub fn pure<T: Serialize>(value: &T) -> anyhow::Result<Self> {
        Ok(Self::Pure(bcs::to_bytes(value)?))
    }

    pub fn clock() -> anyhow::Result<Self> {
        Self::shared(CLOCK_OBJECT_ID)
    }
}

pub(crate) struct ChainClient {
    client: MySoClient,
    key_pair: MySoKeyPair,
    sender: MySoAddress,
}

impl ChainClient {
    pub async fn connect(args: &OracleArgs) -> anyhow::Result<Self> {
        let key_hex = args
            .private_key_hex
            .as_ref()
            .context("missing private key")?;
        let key_bytes = hex::decode(key_hex.trim())?;
        let key_pair = MySoKeyPair::from_bytes(&key_bytes)
            .map_err(|e| anyhow::anyhow!("invalid key: {:?}", e))?;
        let sender = MySoAddress::from(&key_pair.public());
        let client = MySoClientBuilder::default()
            .build(args.myso_rpc.clone())
            .await?;
        Ok(Self {
            client,
            key_pair,
            sender,
        })
    }

    /// Send one Move call and return its digest. Fails if the transaction was rejected on chain.
    pub async fn submit(
        &self,
        module: &str,
        function: &str,
        args: Vec<Arg>,
    ) -> anyhow::Result<String> {
        let pt = self.build(module, function, args).await?;
        let coins = self
            .client
            .coin_read_api()
            .get_coins(self.sender, None, None, None)
            .await?;
        let gas = coins
            .data
            .iter()
            .max_by_key(|c| c.balance)
            .context("sender has no gas coins")?;
        let price = self.client.read_api().get_reference_gas_price().await?;
        let data = TransactionData::new_programmable(
            self.sender,
            vec![gas.object_ref()],
            pt,
            gas.balance.min(MAX_GAS_BUDGET),
            price,
        );
        let signed = Transaction::from_data_and_signer(data, vec![&self.key_pair]);
        let response = self
            .client
            .quorum_driver_api()
            .execute_transaction_block(
                signed,
                MySoTransactionBlockResponseOptions::new().with_effects(),
                Some(ExecuteTransactionRequestType::WaitForLocalExecution),
            )
            .await?;
        ensure_tx_succeeded(&response, function)?;
        Ok(response.digest.to_string())
    }

    /// Run a view function and return the raw bytes of each value it returns.
    pub async fn view(
        &self,
        module: &str,
        function: &str,
        args: Vec<Arg>,
    ) -> anyhow::Result<Vec<Vec<u8>>> {
        let pt = self.build(module, function, args).await?;
        let response = self
            .client
            .read_api()
            .dev_inspect_transaction_block(
                self.sender,
                TransactionKind::ProgrammableTransaction(pt),
                None,
                None,
                None,
            )
            .await?;
        if let Some(err) = response.error {
            anyhow::bail!("{function} read failed: {err}");
        }
        let result = response
            .results
            .and_then(|mut r| r.pop())
            .with_context(|| format!("{function} returned nothing"))?;
        Ok(result.return_values.into_iter().map(|(b, _)| b).collect())
    }

    /// Read a view function that returns a single value.
    pub async fn view_one<T: DeserializeOwned>(
        &self,
        module: &str,
        function: &str,
        args: Vec<Arg>,
    ) -> anyhow::Result<T> {
        let values = self.view(module, function, args).await?;
        let first = values
            .first()
            .with_context(|| format!("{function} returned no value"))?;
        Ok(bcs::from_bytes(first)?)
    }

    async fn build(
        &self,
        module: &str,
        function: &str,
        args: Vec<Arg>,
    ) -> anyhow::Result<ProgrammableTransaction> {
        let mut ptb = ProgrammableTransactionBuilder::new();
        let mut arguments = Vec::with_capacity(args.len());
        for arg in args {
            let input = match arg {
                Arg::Pure(bytes) => ptb.pure_bytes(bytes, false),
                Arg::Shared(id) => ptb.obj(
                    shared_object_arg(&self.client, id, SharedObjectMutability::Immutable).await?,
                )?,
                Arg::SharedMut(id) => ptb.obj(
                    shared_object_arg(&self.client, id, SharedObjectMutability::Mutable).await?,
                )?,
                Arg::Owned(id) => {
                    let object = self
                        .client
                        .read_api()
                        .get_object_with_options(id, MySoObjectDataOptions::default())
                        .await?
                        .into_object()?;
                    ptb.obj(ObjectArg::ImmOrOwnedObject(object.object_ref()))?
                }
            };
            arguments.push(input);
        }
        ptb.command(Command::MoveCall(Box::new(ProgrammableMoveCall {
            package: ObjectID::from_hex_literal(SOCIAL_PACKAGE_ID)?,
            module: module.to_string(),
            function: function.to_string(),
            type_arguments: vec![],
            arguments,
        })));
        Ok(ptb.finish())
    }
}
