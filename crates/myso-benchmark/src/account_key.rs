// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

//! The key every benchmark account signs with, chosen once per run by `--signature-scheme`.

use std::str::FromStr;
use std::sync::atomic::{AtomicU8, Ordering};

use clap::ValueEnum;
use fastcrypto_zkp::zk_login_utils::Bn254FrElement;
use myso_test_transaction_builder::TestTransactionBuilder;
use myso_types::base_types::MySoAddress;
use myso_types::crypto::{
    MySoKeyPair, PublicKey, Signature, SignatureScheme, ZkLoginPublicIdentifier,
    get_account_key_pair,
};
use myso_types::multisig::{MultiSig, MultiSigPublicKey};
use myso_types::signature::GenericSignature;
use myso_types::transaction::{Transaction, TransactionData};
use shared_crypto::intent::{Intent, IntentMessage};

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum BenchSignatureScheme {
    #[default]
    Ed25519,
    Mldsa65,
    /// A MySocial social account {zkLogin, ML-DSA-65}, threshold 1, signed by its ML-DSA-65
    /// member: how every user signs once post-quantum-only authorization is on.
    SocialMldsa65,
}

static SCHEME: AtomicU8 = AtomicU8::new(BenchSignatureScheme::Ed25519 as u8);

/// Set the scheme new benchmark accounts use, before any workload is built.
pub fn set_signature_scheme(scheme: BenchSignatureScheme) {
    SCHEME.store(scheme as u8, Ordering::Relaxed);
}

fn signature_scheme() -> BenchSignatureScheme {
    match SCHEME.load(Ordering::Relaxed) {
        x if x == BenchSignatureScheme::Mldsa65 as u8 => BenchSignatureScheme::Mldsa65,
        x if x == BenchSignatureScheme::SocialMldsa65 as u8 => BenchSignatureScheme::SocialMldsa65,
        _ => BenchSignatureScheme::Ed25519,
    }
}

#[derive(Debug)]
pub enum AccountKey {
    /// A standalone key; also the primary gas account loaded from a keystore.
    Single(MySoKeyPair),
    SocialAccount {
        multisig_pk: MultiSigPublicKey,
        member: MySoKeyPair,
    },
}

impl AccountKey {
    /// A new account for the configured scheme.
    pub fn generate() -> (MySoAddress, Self) {
        let key = match signature_scheme() {
            BenchSignatureScheme::Ed25519 => {
                Self::Single(MySoKeyPair::Ed25519(get_account_key_pair().1))
            }
            BenchSignatureScheme::Mldsa65 => Self::Single(mldsa65_keypair()),
            BenchSignatureScheme::SocialMldsa65 => {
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
                Self::SocialAccount {
                    multisig_pk,
                    member,
                }
            }
        };
        (key.address(), key)
    }

    pub fn address(&self) -> MySoAddress {
        match self {
            Self::Single(key) => (&key.public()).into(),
            Self::SocialAccount { multisig_pk, .. } => multisig_pk.into(),
        }
    }

    pub fn sign_transaction(&self, data: TransactionData) -> Transaction {
        let intent_msg = IntentMessage::new(Intent::myso_transaction(), data);
        let signature = match self {
            Self::Single(key) => Signature::new_secure(&intent_msg, key).into(),
            Self::SocialAccount {
                multisig_pk,
                member,
            } => {
                let sig: GenericSignature = Signature::new_secure(&intent_msg, member).into();
                GenericSignature::MultiSig(
                    MultiSig::combine(vec![sig], multisig_pk.clone()).unwrap(),
                )
            }
        };
        Transaction::from_generic_sig_data(intent_msg.value, vec![signature])
    }
}

fn mldsa65_keypair() -> MySoKeyPair {
    let mut bytes = [0u8; 33];
    bytes[0] = SignatureScheme::MLDSA65.flag();
    rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut bytes[1..]);
    MySoKeyPair::from_bytes(&bytes).expect("a 32-byte seed is a valid ML-DSA-65 key")
}

/// `TestTransactionBuilder::build_and_sign` for an [`AccountKey`].
pub trait SignWith {
    fn sign_with(self, key: &AccountKey) -> Transaction;
}

impl SignWith for TestTransactionBuilder {
    fn sign_with(self, key: &AccountKey) -> Transaction {
        key.sign_transaction(self.build())
    }
}
