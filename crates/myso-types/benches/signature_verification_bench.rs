// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

//! Cost of authorizing one transaction, by signature scheme: verifying its user signature (what
//! every validator and fullnode pays per transaction), signing it, and its size on the wire.

use std::str::FromStr;
use std::sync::Arc;

use criterion::*;
use fastcrypto::traits::KeyPair as _;
use fastcrypto_pq::mldsa65::MLDSA65KeyPair;
use fastcrypto_zkp::zk_login_utils::Bn254FrElement;
use myso_types::base_types::{FullObjectRef, MySoAddress, random_object_ref};
use myso_types::crypto::{
    MySoKeyPair, PublicKey, Signature, ZkLoginPublicIdentifier, get_account_key_pair,
};
use myso_types::multisig::{MultiSig, MultiSigPublicKey};
use myso_types::signature::{GenericSignature, VerifyParams};
use myso_types::signature_verification::{
    VerifiedDigestCache, verify_sender_signed_data_message_signatures,
};
use myso_types::transaction::{Transaction, TransactionData};
use shared_crypto::intent::{Intent, IntentMessage};

enum Scheme {
    Ed25519,
    MlDsa65,
    SocialMlDsa65,
}

impl Scheme {
    fn name(&self) -> &'static str {
        match self {
            Self::Ed25519 => "ed25519",
            Self::MlDsa65 => "mldsa65",
            Self::SocialMlDsa65 => "social_mldsa65",
        }
    }
}

struct Account {
    address: MySoAddress,
    key: MySoKeyPair,
    multisig_pk: Option<MultiSigPublicKey>,
}

impl Account {
    fn new(scheme: &Scheme) -> Self {
        let mldsa = || MySoKeyPair::MLDSA65(MLDSA65KeyPair::generate(&mut rand::thread_rng()));
        match scheme {
            Scheme::Ed25519 => {
                let key = MySoKeyPair::Ed25519(get_account_key_pair().1);
                Self {
                    address: (&key.public()).into(),
                    key,
                    multisig_pk: None,
                }
            }
            Scheme::MlDsa65 => {
                let key = mldsa();
                Self {
                    address: (&key.public()).into(),
                    key,
                    multisig_pk: None,
                }
            }
            Scheme::SocialMlDsa65 => {
                let key = mldsa();
                let seed = Bn254FrElement::from_str("1234567890").unwrap();
                let zklogin =
                    ZkLoginPublicIdentifier::new("https://accounts.google.com", &seed).unwrap();
                let pk = MultiSigPublicKey::new(
                    vec![PublicKey::ZkLogin(zklogin), key.public()],
                    vec![1, 1],
                    1,
                )
                .unwrap();
                Self {
                    address: (&pk).into(),
                    key,
                    multisig_pk: Some(pk),
                }
            }
        }
    }

    fn sign(&self, data: TransactionData) -> Transaction {
        let intent_msg = IntentMessage::new(Intent::myso_transaction(), data);
        let sig: GenericSignature = Signature::new_secure(&intent_msg, &self.key).into();
        let sig = match &self.multisig_pk {
            None => sig,
            Some(pk) => {
                GenericSignature::MultiSig(MultiSig::combine(vec![sig], pk.clone()).unwrap())
            }
        };
        Transaction::from_generic_sig_data(intent_msg.value, vec![sig])
    }

    fn transfer(&self) -> TransactionData {
        TransactionData::new_transfer(
            MySoAddress::random_for_testing_only(),
            FullObjectRef::from_fastpath_ref(random_object_ref()),
            self.address,
            random_object_ref(),
            10_000_000,
            1_000,
        )
    }
}

fn signature_bench(c: &mut Criterion) {
    let schemes = [Scheme::Ed25519, Scheme::MlDsa65, Scheme::SocialMlDsa65];

    for scheme in &schemes {
        let account = Account::new(scheme);
        let tx = account.sign(account.transfer());
        let sig_bytes = tx.data().tx_signatures()[0].as_ref().len();
        let tx_bytes = bcs::to_bytes(tx.data()).unwrap().len();
        println!(
            "{}: signature {} bytes, signed transfer {} bytes",
            scheme.name(),
            sig_bytes,
            tx_bytes
        );
    }

    let mut verify = c.benchmark_group("verify_transaction");
    for scheme in &schemes {
        let account = Account::new(scheme);
        let tx = account.sign(account.transfer());
        for (label, params) in [
            ("flag_off", VerifyParams::default()),
            (
                "flag_on",
                VerifyParams {
                    require_pq_authorization: true,
                    ..Default::default()
                },
            ),
        ] {
            if matches!(scheme, Scheme::Ed25519) && label == "flag_on" {
                continue; // Refused before any cryptography.
            }
            verify.bench_function(format!("{}/{}", scheme.name(), label), |b| {
                b.iter(|| {
                    verify_sender_signed_data_message_signatures(
                        tx.data(),
                        0,
                        &params,
                        Arc::new(VerifiedDigestCache::new_empty()),
                        vec![],
                    )
                    .unwrap()
                })
            });
        }
    }
    verify.finish();

    let mut sign = c.benchmark_group("sign_transaction");
    for scheme in &schemes {
        let account = Account::new(scheme);
        let data = account.transfer();
        sign.bench_function(scheme.name(), |b| b.iter(|| account.sign(data.clone())));
    }
    sign.finish();
}

criterion_group!(benches, signature_bench);
criterion_main!(benches);
