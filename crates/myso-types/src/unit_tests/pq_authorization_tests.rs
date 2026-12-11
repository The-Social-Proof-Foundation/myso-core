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
use crate::signature_verification::{
    VerifiedDigestCache, verify_sender_signed_data_message_signatures,
};
use crate::transaction::{
    GasData, SenderSignedData, TransactionData, TransactionKind, TxValidityCheckContext,
};
use crate::utils::{get_zklogin_user_address, make_zklogin_tx};
use crate::zk_login_util::DEFAULT_JWK_BYTES;
use fastcrypto::traits::{KeyPair as _, ToFromBytes};
use fastcrypto_pq::mldsa65::MLDSA65KeyPair;
use fastcrypto_zkp::bn254::zk_login::{OIDCProvider, parse_jwks};
use fastcrypto_zkp::bn254::zk_login_api::ZkLoginEnv;
use myso_protocol_config::{Chain, ProtocolConfig, ProtocolVersion};
use nonempty::NonEmpty;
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
    Signature::new_secure(
        &IntentMessage::new(Intent::myso_transaction(), data.clone()),
        kp,
    )
    .into()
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
    let pk =
        MultiSigPublicKey::new(vec![classical.public(), mldsa.public()], vec![1, 1], 1).unwrap();
    let sender = MySoAddress::from(&pk);
    let data = tx_data(sender);
    let classical_sig = sign(&data, &classical);
    let mldsa_sig = sign(&data, &mldsa);

    let by_mldsa =
        GenericSignature::MultiSig(MultiSig::combine(vec![mldsa_sig.clone()], pk.clone()).unwrap());
    let by_classical = GenericSignature::MultiSig(
        MultiSig::combine(vec![classical_sig.clone()], pk.clone()).unwrap(),
    );
    let by_both =
        GenericSignature::MultiSig(MultiSig::combine(vec![classical_sig, mldsa_sig], pk).unwrap());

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

fn validity_with(
    data: &TransactionData,
    sigs: Vec<GenericSignature>,
    config: &ProtocolConfig,
) -> bool {
    SenderSignedData::new(data.clone(), sigs)
        .validity_check(&TxValidityCheckContext::from_cfg_for_testing(config))
        .is_ok()
}

#[test]
fn classical_multisig_meeting_threshold() {
    // 1-of-2 {Ed25519, Ed25519}: authorizes while the flag is off, refused once it is on.
    let (ed1, ed2) = (ed_kp(), ed_kp());
    let pk = MultiSigPublicKey::new(vec![ed1.public(), ed2.public()], vec![1, 1], 1).unwrap();
    let sender = MySoAddress::from(&pk);
    let data = tx_data(sender);
    let sig = GenericSignature::MultiSig(MultiSig::combine(vec![sign(&data, &ed1)], pk).unwrap());

    assert!(validity(&data, sig.clone(), &config(false)));
    assert!(verifies(&data, &sig, sender, false));
    assert!(!validity(&data, sig.clone(), &config(true)));
    assert!(!verifies(&data, &sig, sender, true));
}

#[test]
fn extra_classical_signature_beyond_required_signers() {
    // An ML-DSA-65 sender with a stray Ed25519 signature appended. With the flag off it is
    // already refused, by the signer/signature count check at verification. With the flag on,
    // the post-quantum rule refuses it first, in `validity_check`.
    let pq = mldsa_kp();
    let sender = MySoAddress::from(&pq.public());
    let data = tx_data(sender);
    let sigs = vec![sign(&data, &pq), sign(&data, &ed_kp())];

    assert!(validity_with(&data, sigs.clone(), &config(false)));
    let err = verify_sender_signed_data_message_signatures(
        &SenderSignedData::new(data.clone(), sigs.clone()),
        0,
        &VerifyParams::default(),
        Arc::new(VerifiedDigestCache::new_empty()),
        vec![(sender, NonEmpty::singleton(sender))],
    )
    .unwrap_err();
    assert!(
        matches!(
            err.into_inner(),
            MySoErrorKind::SignerSignatureNumberMismatch { .. }
        ),
        "an extra signature is refused even with the flag off"
    );

    let err = SenderSignedData::new(data.clone(), sigs)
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
fn malformed_mldsa_bytes_are_refused() {
    let pq = mldsa_kp();
    let sender = MySoAddress::from(&pq.public());
    let data = tx_data(sender);
    let bytes = sign(&data, &pq).as_ref().to_vec();

    // Truncated, or extended by one byte: not a signature at all.
    assert!(GenericSignature::from_bytes(&bytes[..bytes.len() - 1]).is_err());
    let mut extended = bytes.clone();
    extended.push(0);
    assert!(GenericSignature::from_bytes(&extended).is_err());
    // The ML-DSA-65 flag on an Ed25519-sized envelope.
    let mut short = sign(&data, &ed_kp()).as_ref().to_vec();
    short[0] = crate::crypto::SignatureScheme::MLDSA65.flag();
    assert!(GenericSignature::from_bytes(&short).is_err());

    // Right length, garbage signature or public key bytes: parses, never verifies.
    for index in [1, 1 + 3309] {
        let mut garbage = bytes.clone();
        garbage[index + 100] ^= 0xff;
        let Ok(sig) = GenericSignature::from_bytes(&garbage) else {
            continue;
        };
        for require_pq in [false, true] {
            assert!(!verifies(&data, &sig, sender, require_pq));
        }
    }

    // A valid signature from another ML-DSA-65 key doesn't authorize this sender.
    let other = sign(&data, &mldsa_kp());
    for require_pq in [false, true] {
        assert!(!verifies(&data, &other, sender, require_pq));
    }
}

#[test]
fn zklogin_is_refused_before_its_proof_is_checked() {
    // The zkLogin fixtures were proved under the upstream key, so their Groth16 proof fails
    // here. With the flag off a zkLogin signature reaches that proof check; with it on, the
    // post-quantum rule refuses it before any proof is verified.
    let (user_address, tx, authenticator) = make_zklogin_tx(get_zklogin_user_address(), false);
    assert!(authenticator.check_pq_authorization().is_err());
    let params = |require_pq: bool| {
        VerifyParams::new(
            parse_jwks(DEFAULT_JWK_BYTES, &OIDCProvider::Twitch, true)
                .unwrap()
                .into_iter()
                .collect(),
            vec![],
            ZkLoginEnv::Test,
            true,
            true,
            true,
            Some(30),
            true,
            true,
        )
        .with_require_pq_authorization(require_pq)
    };
    let verify = |require_pq: bool| {
        authenticator
            .verify_authenticator(
                tx.data().intent_message(),
                user_address,
                0,
                &params(require_pq),
                Arc::new(VerifiedDigestCache::new_empty()),
            )
            .unwrap_err()
            .to_string()
    };

    let off = verify(false);
    assert!(!off.contains("on this network"), "{off}");
    let on = verify(true);
    assert!(
        on.contains("zkLogin cannot authorize transactions on its own on this network"),
        "{on}"
    );
    let data = tx.data().transaction_data().clone();
    assert!(!validity_with(&data, vec![authenticator], &config(true)));
}

#[test]
fn flag_off_changes_nothing_for_classical_signatures() {
    // v113, before any of the ML-DSA-65 work, and v114 with the flag off must agree on every
    // classical signature kind.
    let v113 = ProtocolConfig::get_for_version(ProtocolVersion::new(113), Chain::Unknown);
    let v114 = config(false);

    let (ed1, ed2) = (ed_kp(), ed_kp());
    let multisig_pk =
        MultiSigPublicKey::new(vec![ed1.public(), ed2.public()], vec![1, 1], 1).unwrap();
    let legacy_pk =
        MultiSigPublicKeyLegacy::new(vec![ed1.public(), ed2.public()], vec![1, 1], 1).unwrap();
    let multisig_sender = MySoAddress::from(&multisig_pk);
    let multisig_data = tx_data(multisig_sender);

    let mut cases: Vec<(TransactionData, GenericSignature)> = [
        ed_kp(),
        MySoKeyPair::Secp256k1(get_key_pair().1),
        MySoKeyPair::Secp256r1(get_key_pair().1),
    ]
    .into_iter()
    .map(|kp| {
        let data = tx_data(MySoAddress::from(&kp.public()));
        let sig = sign(&data, &kp);
        (data, sig)
    })
    .collect();
    cases.push((
        multisig_data.clone(),
        GenericSignature::MultiSig(
            MultiSig::combine(vec![sign(&multisig_data, &ed1)], multisig_pk).unwrap(),
        ),
    ));
    cases.push((
        multisig_data.clone(),
        GenericSignature::MultiSigLegacy(
            MultiSigLegacy::combine(vec![sign(&multisig_data, &ed2)], legacy_pk).unwrap(),
        ),
    ));

    for (data, sig) in cases {
        let before = validity(&data, sig.clone(), &v113);
        assert!(before, "{sig:?} is valid at v113");
        assert_eq!(validity(&data, sig.clone(), &v114), before, "{sig:?}");
    }
}
