// Copyright (c) Mysten Labs, Inc.
// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

use crate::command::SignatureScheme;
use fastcrypto::traits::KeyPair as _;
use fastcrypto_pq::mldsa65::MLDSA65KeyPair;
use fastcrypto_zkp::zk_login_utils::Bn254FrElement;
use futures::stream::FuturesUnordered;
use myso_types::base_types::{MySoAddress, ObjectRef};
use myso_types::crypto::{
    MySoKeyPair, PublicKey, Signature, ZkLoginPublicIdentifier, get_account_key_pair,
};
use myso_types::multisig::{MultiSig, MultiSigPublicKey};
use myso_types::object::Object;
use myso_types::signature::GenericSignature;
use myso_types::transaction::{Transaction, TransactionData};
use shared_crypto::intent::{Intent, IntentMessage};
use std::collections::BTreeMap;
use std::str::FromStr;
use std::sync::Arc;

/// How an account authorizes its transactions.
pub enum AccountSigner {
    /// A standalone key (Ed25519 or ML-DSA-65).
    Single(MySoKeyPair),
    /// A MySocial social account: the multisig {zkLogin w1, ML-DSA-65 w1}, threshold 1, signed
    /// by its ML-DSA-65 member, which is how every user signs once PQ-only authorization is on.
    SocialAccount {
        multisig_pk: MultiSigPublicKey,
        member: MySoKeyPair,
    },
}

impl AccountSigner {
    fn generate(scheme: SignatureScheme) -> (MySoAddress, Self) {
        match scheme {
            SignatureScheme::Ed25519 => {
                let key = MySoKeyPair::Ed25519(get_account_key_pair().1);
                ((&key.public()).into(), Self::Single(key))
            }
            SignatureScheme::Mldsa65 => {
                let key = mldsa65_keypair();
                ((&key.public()).into(), Self::Single(key))
            }
            SignatureScheme::SocialMldsa65 => {
                let member = mldsa65_keypair();
                // The zkLogin member only has to exist in the committee; it never signs here.
                let seed = Bn254FrElement::from_str(&rand::random::<u64>().to_string()).unwrap();
                let zklogin =
                    ZkLoginPublicIdentifier::new("https://accounts.google.com", &seed).unwrap();
                let multisig_pk = MultiSigPublicKey::new(
                    vec![PublicKey::ZkLogin(zklogin), member.public()],
                    vec![1, 1],
                    1,
                )
                .unwrap();
                (
                    (&multisig_pk).into(),
                    Self::SocialAccount {
                        multisig_pk,
                        member,
                    },
                )
            }
        }
    }

    pub fn sign(&self, data: TransactionData) -> Transaction {
        match self {
            Self::Single(key) => Transaction::from_data_and_signer(data, vec![key]),
            Self::SocialAccount {
                multisig_pk,
                member,
            } => {
                let intent_msg = IntentMessage::new(Intent::myso_transaction(), data);
                let sig: GenericSignature = Signature::new_secure(&intent_msg, member).into();
                let multisig = MultiSig::combine(vec![sig], multisig_pk.clone()).unwrap();
                Transaction::from_generic_sig_data(
                    intent_msg.value,
                    vec![GenericSignature::MultiSig(multisig)],
                )
            }
        }
    }
}

fn mldsa65_keypair() -> MySoKeyPair {
    MySoKeyPair::MLDSA65(MLDSA65KeyPair::generate(&mut rand::thread_rng()))
}

#[derive(Clone)]
pub struct Account {
    pub sender: MySoAddress,
    pub signer: Arc<AccountSigner>,
    pub gas_objects: Arc<Vec<ObjectRef>>,
}

impl Account {
    pub fn sign(&self, data: TransactionData) -> Transaction {
        self.signer.sign(data)
    }
}

/// Generate \num_accounts accounts and for each account generate \gas_object_num_per_account gas objects.
/// Return all accounts along with a flattened list of all gas objects as genesis objects.
pub async fn batch_create_account_and_gas(
    num_accounts: u64,
    gas_object_num_per_account: u64,
    scheme: SignatureScheme,
) -> (BTreeMap<MySoAddress, Account>, Vec<Object>) {
    let tasks: FuturesUnordered<_> = (0..num_accounts)
        .map(|_| {
            tokio::spawn(async move {
                let (sender, signer) = AccountSigner::generate(scheme);
                let objects = (0..gas_object_num_per_account)
                    .map(|_| Object::with_owner_for_testing(sender))
                    .collect::<Vec<_>>();
                (sender, signer, objects)
            })
        })
        .collect();
    let mut accounts = BTreeMap::new();
    let mut genesis_gas_objects = vec![];
    for task in tasks {
        let (sender, signer, gas_objects) = task.await.unwrap();
        let gas_object_refs: Vec<_> = gas_objects
            .iter()
            .map(|o| o.compute_object_reference())
            .collect();
        accounts.insert(
            sender,
            Account {
                sender,
                signer: Arc::new(signer),
                gas_objects: Arc::new(gas_object_refs),
            },
        );
        genesis_gas_objects.extend(gas_objects);
    }
    (accounts, genesis_gas_objects)
}
