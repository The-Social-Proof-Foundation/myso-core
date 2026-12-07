// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

//! `require_pq_authorization`: with the flag on only ML-DSA-65 signatures authorize, standalone
//! or as the only member signatures of an upgraded multisig. Both enforcement layers are
//! covered: `validity_check` (crypto-free, before any cache) and `verify_authenticator`.

use crate::base_types::{MySoAddress, random_object_ref};
use crate::crypto::{MySoKeyPair, Signature, get_key_pair};
use crate::error::{MySoErrorKind, UserInputError};
use crate::multisig::{MultiSig, MultiSigPublicKey};
use crate::multisig_legacy::{MultiSigLegacy, MultiSigPublicKeyLegacy};
use crate::programmable_transaction_builder::ProgrammableTransactionBuilder;
use crate::signature::{GenericSignature, VerifyParams};
use crate::signature_verification::VerifiedDigestCache;
use crate::transaction::{
    GasData, SenderSignedData, TransactionData, TransactionKind, TxValidityCheckContext,
};
use fastcrypto::traits::KeyPair as _;
use fastcrypto_pq::mldsa65::MLDSA65KeyPair;
use myso_protocol_config::ProtocolConfig;
use shared_crypto::intent::{Intent, IntentMessage};
use std::sync::Arc;

fn mldsa_kp() -> MySoKeyPair {
    MySoKeyPair::MLDSA65(MLDSA65KeyPair::generate(&mut rand::thread_rng()))
}

fn ed_kp() -> MySoKeyPair {
    MySoKeyPair::Ed25519(get_key_pair().1)
}

fn tx_data(sender: MySoAddress) -> TransactionData {
    TransactionData::new_with_gas_data(
        TransactionKind::ProgrammableTransaction(ProgrammableTransactionBuilder::new().finish()),
        sender,
        GasData {
            payment: vec![random_object_ref()],
            owner: sender,
            price: 1000,
            budget: 1_000_000,
        },
    )
}

fn sign(data: &TransactionData, kp: &MySoKeyPair) -> GenericSignature {
    Signature::new_secure(&IntentMessage::new(Intent::myso_transaction(), data.clone()), kp).into()
}

fn config(require_pq: bool) -> ProtocolConfig {
    let mut config = ProtocolConfig::get_for_max_version_UNSAFE();
    config.set_mldsa65_auth_for_testing(true);
    config.set_require_pq_authorization_for_testing(require_pq);
    config
}

fn validity(data: &TransactionData, sig: GenericSignature, config: &ProtocolConfig) -> bool {
    SenderSignedData::new(data.clone(), vec![sig])
        .validity_check(&TxValidityCheckContext::from_cfg_for_testing(config))
        .is_ok()
}

fn verifies(
    data: &TransactionData,
    sig: &GenericSignature,
    author: MySoAddress,
    require_pq: bool,
) -> bool {
    let params = VerifyParams::default().with_require_pq_authorization(require_pq);
    sig.verify_authenticator(
        &IntentMessage::new(Intent::myso_transaction(), data.clone()),
        author,
        0,
        &params,
        Arc::new(VerifiedDigestCache::new_empty()),
    )
    .is_ok()
}

#[test]
fn standalone_schemes() {
    for (kp, pq) in [
        (ed_kp(), false),
        (MySoKeyPair::Secp256k1(get_key_pair().1), false),
        (MySoKeyPair::Secp256r1(get_key_pair().1), false),
        (mldsa_kp(), true),
    ] {
        let sender = MySoAddress::from(&kp.public());
        let data = tx_data(sender);
        let sig = sign(&data, &kp);
        assert_eq!(sig.check_pq_authorization().is_ok(), pq);
        // Off: every scheme passes both layers. On: only ML-DSA-65.
        assert!(validity(&data, sig.clone(), &config(false)));
        assert!(verifies(&data, &sig, sender, false));
        assert_eq!(validity(&data, sig.clone(), &config(true)), pq);
        assert_eq!(verifies(&data, &sig, sender, true), pq);
    }
}

#[test]
fn social_account_committee() {
    // The social-account shape: 1-of-2 {classical member, ML-DSA-65 member}, weights 1 and 1.
    let classical = ed_kp();
    let mldsa = mldsa_kp();
    let pk = MultiSigPublicKey::new(vec![classical.public(), mldsa.public()], vec![1, 1], 1)
        .unwrap();
    let sender = MySoAddress::from(&pk);
    let data = tx_data(sender);
    let classical_sig = sign(&data, &classical);
    let mldsa_sig = sign(&data, &mldsa);

    let by_mldsa =
        GenericSignature::MultiSig(MultiSig::combine(vec![mldsa_sig.clone()], pk.clone()).unwrap());
    let by_classical = GenericSignature::MultiSig(
        MultiSig::combine(vec![classical_sig.clone()], pk.clone()).unwrap(),
    );
    let by_both = GenericSignature::MultiSig(
        MultiSig::combine(vec![classical_sig, mldsa_sig], pk).unwrap(),
    );

    // Off: all three authorize the same address.
    for sig in [&by_mldsa, &by_classical, &by_both] {
        assert!(validity(&data, sig.clone(), &config(false)));
        assert!(verifies(&data, sig, sender, false));
    }
    // On: the ML-DSA member alone still authorizes the unchanged address.
    assert!(validity(&data, by_mldsa.clone(), &config(true)));
    assert!(verifies(&data, &by_mldsa, sender, true));
    // On: the classical member alone, or any classical signature present, is refused.
    for sig in [&by_classical, &by_both] {
        assert!(!validity(&data, sig.clone(), &config(true)));
        assert!(!verifies(&data, sig, sender, true));
    }
}

#[test]
fn pq_weight_below_threshold_is_refused() {
    // 2-of-3 {ML-DSA w1, Ed25519 w1, Ed25519 w1}: one PQ signature alone can't reach 2, and
    // adding a classical signature to reach it is refused while the flag is on.
    let mldsa = mldsa_kp();
    let ed1 = ed_kp();
    let ed2 = ed_kp();
    let pk = MultiSigPublicKey::new(
        vec![mldsa.public(), ed1.public(), ed2.public()],
        vec![1, 1, 1],
        2,
    )
    .unwrap();
    let sender = MySoAddress::from(&pk);
    let data = tx_data(sender);
    let mldsa_sig = sign(&data, &mldsa);

    let mixed = GenericSignature::MultiSig(
        MultiSig::combine(vec![mldsa_sig.clone(), sign(&data, &ed1)], pk.clone()).unwrap(),
    );
    assert!(verifies(&data, &mixed, sender, false));
    assert!(!validity(&data, mixed.clone(), &config(true)));
    assert!(!verifies(&data, &mixed, sender, true));

    let pq_only = GenericSignature::MultiSig(MultiSig::combine(vec![mldsa_sig], pk).unwrap());
    assert!(!verifies(&data, &pq_only, sender, false));
    assert!(!verifies(&data, &pq_only, sender, true));
}

#[test]
fn legacy_multisig_is_refused() {
    let ed1 = ed_kp();
    let ed2 = ed_kp();
    let legacy_pk =
        MultiSigPublicKeyLegacy::new(vec![ed1.public(), ed2.public()], vec![1, 1], 1).unwrap();
    let sender = MySoAddress::from(
        &MultiSigPublicKey::new(vec![ed1.public(), ed2.public()], vec![1, 1], 1).unwrap(),
    );
    let data = tx_data(sender);
    let legacy = GenericSignature::MultiSigLegacy(
        MultiSigLegacy::combine(vec![sign(&data, &ed1)], legacy_pk).unwrap(),
    );
    assert!(validity(&data, legacy.clone(), &config(false)));
    assert!(!validity(&data, legacy.clone(), &config(true)));
    assert!(legacy.check_pq_authorization().is_err());
}

#[test]
fn refusal_is_unsupported_user_input() {
    let kp = ed_kp();
    let sender = MySoAddress::from(&kp.public());
    let data = tx_data(sender);
    let err = SenderSignedData::new(data.clone(), vec![sign(&data, &kp)])
        .validity_check(&TxValidityCheckContext::from_cfg_for_testing(&config(true)))
        .unwrap_err();
    assert!(matches!(
        err.into_inner(),
        MySoErrorKind::UserInputError {
            error: UserInputError::Unsupported(_)
        }
    ));
}

#[test]
fn protocol_config_v114() {
    let config = ProtocolConfig::get_for_max_version_UNSAFE();
    assert!(config.mldsa65_auth());
    assert!(config.reject_mldsa65_in_legacy_multisig());
    // Off at launch; only a later protocol version turns it on.
    assert!(!config.require_pq_authorization());
    // Feature flags are not attributes, so `MYSO_PROTOCOL_CONFIG_OVERRIDE_*` can't reach it.
    assert!(!config.attr_map().contains_key("require_pq_authorization"));
}
