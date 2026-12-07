// Copyright (c) Mysten Labs, Inc.
// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

use crate::mock_account::Account;
use crate::tx_generator::TxGenerator;
use myso_test_transaction_builder::TestTransactionBuilder;
use myso_types::base_types::ObjectID;
use myso_types::transaction::{CallArg, DEFAULT_VALIDATOR_GAS_PRICE, Transaction};

pub struct RootObjectCreateTxGenerator {
    move_package: ObjectID,
    child_per_root: u64,
}

impl RootObjectCreateTxGenerator {
    pub fn new(move_package: ObjectID, child_per_root: u64) -> Self {
        Self {
            move_package,
            child_per_root,
        }
    }
}

impl TxGenerator for RootObjectCreateTxGenerator {
    fn generate_tx(&self, account: Account) -> Transaction {
        let data = TestTransactionBuilder::new(
            account.sender,
            account.gas_objects[0],
            DEFAULT_VALIDATOR_GAS_PRICE,
        )
        .move_call(
            self.move_package,
            "benchmark",
            "generate_dynamic_fields",
            vec![CallArg::Pure(bcs::to_bytes(&self.child_per_root).unwrap())],
        )
        .build();
        account.sign(data)
    }

    fn name(&self) -> &'static str {
        "Root Object Creation Transaction Generator"
    }
}
