// Copyright (c) Mysten Labs, Inc.
// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

use crate::account_key::{AccountKey, SignWith};
use crate::ValidatorProxy;
use crate::workloads::Gas;
use anyhow::Result;
use myso_keys::keystore::{AccountKeystore, FileBasedKeystore};
use myso_test_transaction_builder::TestTransactionBuilder;
use myso_types::base_types::{FullObjectRef, ObjectRef};
use myso_types::object::Owner;
use myso_types::transaction::{TEST_ONLY_GAS_UNIT_FOR_TRANSFER, Transaction, TransactionData};
use myso_types::base_types::MySoAddress;
use std::path::PathBuf;
use std::sync::Arc;

// This is the maximum gas we will transfer from primary coin into any gas coin
// for running the benchmark

pub type UpdatedAndNewlyMintedGasCoins = Vec<Gas>;

pub fn get_keypair_from_keystore(
    keystore_path: PathBuf,
    requested_address: &MySoAddress,
) -> Result<AccountKey> {
    let keystore = FileBasedKeystore::load_or_create(&keystore_path)?;
    match keystore.export(requested_address) {
        Ok(key) => Ok(AccountKey::Single(key.copy())),
        Err(err) => Err(anyhow::anyhow!("No key for {requested_address}: {err}")),
    }
}

pub fn make_pay_tx(
    input_coins: Vec<ObjectRef>,
    sender: MySoAddress,
    addresses: Vec<MySoAddress>,
    split_amounts: Vec<u64>,
    gas: ObjectRef,
    keypair: &AccountKey,
    gas_price: u64,
) -> Result<Transaction> {
    let pay = TransactionData::new_pay(
        sender,
        input_coins,
        addresses,
        split_amounts,
        gas,
        TEST_ONLY_GAS_UNIT_FOR_TRANSFER * gas_price,
        gas_price,
    )?;
    Ok(keypair.sign_transaction(pay))
}

pub async fn publish_basics_package(
    gas: ObjectRef,
    proxy: Arc<dyn ValidatorProxy + Sync + Send>,
    sender: MySoAddress,
    keypair: &AccountKey,
    gas_price: u64,
) -> ObjectRef {
    let mut current_gas = gas;
    let max_retries = 5;

    for retry in 1..=max_retries {
        let transaction = TestTransactionBuilder::new(sender, current_gas, gas_price)
            .publish_examples("basics")
            .await
            .sign_with(keypair);
        tracing::info!(
            "Publishing basics package with tx digest {:?} (attempt {})",
            transaction.digest(),
            retry
        );

        let (client_type, execution_result) = proxy.execute_transaction_block(transaction).await;
        tracing::debug!(
            "Executed publish_basics_package transaction via {:?}",
            client_type
        );

        match execution_result {
            Ok(effects) => {
                if let Some(package_ref) = effects
                    .created()
                    .iter()
                    .find(|(_, owner)| matches!(owner, Owner::Immutable))
                    .map(|(reference, _)| *reference)
                {
                    tracing::info!("Successfully published basics package: {:?}", package_ref);
                    return package_ref;
                } else {
                    tracing::error!("Transaction succeeded but no package was created");
                }
            }
            Err(e) => {
                tracing::error!(
                    "Attempt {}: Failed to execute publish_basics_package transaction: {:?}",
                    retry,
                    e
                );
            }
        }

        // Small delay before retrying.
        tokio::time::sleep(tokio::time::Duration::from_millis(50)).await;

        // Get fresh gas object version in case gas object was used.
        match proxy.get_object(current_gas.0).await {
            Ok(gas_obj) => {
                current_gas = gas_obj.compute_object_reference();
                tracing::info!(
                    "Retry {}: Using updated gas object version {:?}",
                    retry,
                    current_gas
                );
            }
            Err(e) => {
                tracing::error!("Retry {}: Failed to get updated gas object: {:?}", retry, e);
                // Continue with existing gas reference, hoping it works
            }
        }
    }

    panic!(
        "publish_basics_package failed to create package after {} attempts",
        max_retries
    );
}

pub fn make_transfer_myso_transaction(
    gas_object: ObjectRef,
    recipient: MySoAddress,
    amount: Option<u64>,
    sender: MySoAddress,
    keypair: &AccountKey,
    gas_price: u64,
) -> Transaction {
    keypair.sign_transaction(TransactionData::new_transfer_myso(
        recipient,
        sender,
        amount,
        gas_object,
        gas_price * TEST_ONLY_GAS_UNIT_FOR_TRANSFER,
        gas_price,
    ))
}

pub fn make_pay_myso_transaction(
    gas_object: ObjectRef,
    coins: Vec<ObjectRef>,
    recipients: Vec<MySoAddress>,
    amounts: Vec<u64>,
    sender: MySoAddress,
    keypair: &AccountKey,
    gas_price: u64,
    gas_budget: u64,
) -> Transaction {
    keypair.sign_transaction(
        TransactionData::new_pay_myso(
            sender, coins, recipients, amounts, gas_object, gas_budget, gas_price,
        )
        .unwrap(),
    )
}

pub fn make_transfer_object_transaction(
    object_ref: ObjectRef,
    gas_object: ObjectRef,
    sender: MySoAddress,
    keypair: &AccountKey,
    recipient: MySoAddress,
    gas_price: u64,
) -> Transaction {
    keypair.sign_transaction(TransactionData::new_transfer(
        recipient,
        FullObjectRef::from_fastpath_ref(object_ref),
        sender,
        gas_object,
        gas_price * TEST_ONLY_GAS_UNIT_FOR_TRANSFER * 10,
        gas_price,
    ))
}
