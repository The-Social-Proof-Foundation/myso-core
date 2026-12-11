// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

//! `require_pq_authorization`: once on, every required signer authorizes with ML-DSA-65 alone
//! (multisig: ML-DSA-65 member signatures only, and their weight must meet the threshold; no
//! legacy multisig, zkLogin, passkey or classical signatures). Each case runs with the flag on,
//! and where it matters, off, so the switch is the only difference.
//!
//! The test cluster's genesis accounts are classical, so every test funds and builds its
//! transactions with the flag off, then turns it on at an epoch change (as an activation upgrade
//! does) before submitting.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use fastcrypto::traits::KeyPair as _;
use fastcrypto_pq::mldsa65::MLDSA65KeyPair;
use myso_core::authority_client::AuthorityAPI;
use myso_macros::sim_test;
use myso_protocol_config::{OverrideGuard, ProtocolConfig};
use myso_test_transaction_builder::TestTransactionBuilder;
use myso_types::address_alias::get_address_alias_state_obj_initial_shared_version;
use myso_types::base_types::{MySoAddress, ObjectRef};
use myso_types::crypto::{MySoKeyPair, Signature, get_key_pair};
use myso_types::effects::TransactionEffectsAPI;
use myso_types::error::{MySoErrorKind, MySoResult, UserInputError};
use myso_types::messages_grpc::SubmitTxRequest;
use myso_types::multisig::{MultiSig, MultiSigPublicKey};
use myso_types::multisig_legacy::{MultiSigLegacy, MultiSigPublicKeyLegacy};
use myso_types::object::Owner;
use myso_types::programmable_transaction_builder::ProgrammableTransactionBuilder;
use myso_types::signature::GenericSignature;
use myso_types::transaction::{
    CallArg, GasData, ObjectArg, SharedObjectMutability, Transaction, TransactionData,
    TransactionKind,
};
use myso_types::{MYSO_ADDRESS_ALIAS_STATE_OBJECT_ID, MYSO_FRAMEWORK_PACKAGE_ID};
use shared_crypto::intent::{Intent, IntentMessage};
use test_cluster::{TestCluster, TestClusterBuilder};

const FUNDS: u64 = 20_000_000_000;

fn mldsa_keypair() -> MySoKeyPair {
    MySoKeyPair::MLDSA65(MLDSA65KeyPair::generate(&mut rand::thread_rng()))
}

fn ed25519_keypair() -> MySoKeyPair {
    MySoKeyPair::Ed25519(get_key_pair().1)
}

/// ML-DSA-65 on, and `require_pq_authorization` read from `pq` whenever an epoch starts, so a
/// test can turn it on at an epoch boundary (as an activation upgrade does).
fn pq_switch(pq: bool) -> (OverrideGuard, Arc<AtomicBool>) {
    let flag = Arc::new(AtomicBool::new(pq));
    let read = flag.clone();
    let guard = ProtocolConfig::apply_overrides_for_testing(move |_, mut config| {
        config.set_mldsa65_auth_for_testing(true);
        config.set_require_pq_authorization_for_testing(read.load(Ordering::SeqCst));
        config
    });
    (guard, flag)
}

/// Submits to one validator: `Ok` means its admission checks accepted the transaction.
async fn submit(tx: Transaction, test_cluster: &TestCluster) -> MySoResult {
    test_cluster
        .authority_aggregator()
        .authority_clients
        .values()
        .next()
        .unwrap()
        .authority_client()
        .submit_transaction(
            SubmitTxRequest::new_transaction(tx),
            Some(SocketAddr::new([127, 0, 0, 1].into(), 0)),
        )
        .await
        .map(|_| ())
}

fn is_pq_refusal(err: &MySoErrorKind) -> bool {
    matches!(
        err,
        MySoErrorKind::UserInputError {
            error: UserInputError::Unsupported(msg)
        } if msg.contains("on this network")
    )
}

/// The transaction is refused by the post-quantum rule on every path into the network: a
/// validator's gRPC submission (where an owned-object transfer takes the fast path) and the
/// fullnode RPC, which runs the orchestrator's signature check before reaching a validator.
async fn assert_pq_refused(tx: Transaction, test_cluster: &TestCluster) {
    let err = submit(tx.clone(), test_cluster).await.unwrap_err();
    assert!(
        is_pq_refusal(err.as_inner()),
        "validator: expected the post-quantum refusal, got {err:?}"
    );
    let err = test_cluster
        .wallet
        .execute_transaction_may_fail(tx)
        .await
        .unwrap_err();
    assert!(
        err.to_string().contains("on this network"),
        "fullnode: expected the post-quantum refusal, got {err}"
    );
}

/// Turn `require_pq_authorization` on from the next epoch, and move to it.
async fn activate(pq: &AtomicBool, test_cluster: &TestCluster) {
    pq.store(true, Ordering::SeqCst);
    test_cluster.trigger_reconfiguration().await;
}

async fn assert_executes(tx: Transaction, test_cluster: &TestCluster) {
    let (effects, _) = test_cluster
        .execute_transaction_return_raw_effects(tx)
        .await
        .unwrap();
    assert!(effects.status().is_ok(), "{:?}", effects.status());
}

async fn fund(test_cluster: &TestCluster, owner: MySoAddress) -> ObjectRef {
    let rgp = test_cluster.get_reference_gas_price().await;
    test_cluster
        .fund_address_and_return_gas(rgp, Some(FUNDS), owner)
        .await
}

/// A transfer of the gas coin from `sender` (paid by `sender`).
async fn transfer_from(test_cluster: &TestCluster, sender: MySoAddress) -> TransactionData {
    let rgp = test_cluster.get_reference_gas_price().await;
    let gas = fund(test_cluster, sender).await;
    TestTransactionBuilder::new(sender, gas, rgp)
        .transfer_myso(None, MySoAddress::ZERO)
        .build()
}

/// `tx_data` signed by `members` of the committee `keys` / `multisig_pk`.
fn multisig_signed(
    tx_data: TransactionData,
    keys: &[MySoKeyPair],
    multisig_pk: &MultiSigPublicKey,
    members: &[usize],
) -> Transaction {
    let intent_msg = IntentMessage::new(Intent::myso_transaction(), tx_data);
    let sigs = members
        .iter()
        .map(|i| Signature::new_secure(&intent_msg, &keys[*i]).into())
        .collect();
    let multisig = MultiSig::combine(sigs, multisig_pk.clone()).unwrap();
    Transaction::from_generic_sig_data(intent_msg.value, vec![GenericSignature::MultiSig(multisig)])
}

/// Enables address aliases for `owner`'s address and adds `alias` (`myso client add-pq-alias`
/// does the same two calls).
async fn add_alias(test_cluster: &TestCluster, owner: &MySoKeyPair, alias: MySoAddress) {
    let address = MySoAddress::from(&owner.public());
    let rgp = test_cluster.get_reference_gas_price().await;
    let state_version = test_cluster
        .swarm
        .validator_node_handles()
        .into_iter()
        .next()
        .unwrap()
        .with(|node| {
            get_address_alias_state_obj_initial_shared_version(
                node.state().get_object_store().as_ref(),
            )
            .unwrap()
            .expect("address alias state object exists")
        });

    let enable = TestTransactionBuilder::new(address, fund(test_cluster, address).await, rgp)
        .move_call(
            MYSO_FRAMEWORK_PACKAGE_ID,
            "address_alias",
            "enable",
            vec![CallArg::Object(ObjectArg::SharedObject {
                id: MYSO_ADDRESS_ALIAS_STATE_OBJECT_ID,
                initial_shared_version: state_version,
                mutability: SharedObjectMutability::Mutable,
            })],
        )
        .build();
    let (effects, _) = test_cluster
        .execute_transaction_return_raw_effects(signed(enable, owner))
        .await
        .unwrap();
    assert!(effects.status().is_ok(), "{:?}", effects.status());
    let aliases = effects
        .created()
        .into_iter()
        .find(|(_, owner)| matches!(owner, Owner::ConsensusAddressOwner { .. }))
        .expect("AddressAliases object created")
        .0;

    let add = TestTransactionBuilder::new(address, fund(test_cluster, address).await, rgp)
        .move_call(
            MYSO_FRAMEWORK_PACKAGE_ID,
            "address_alias",
            "add",
            vec![
                CallArg::Object(ObjectArg::SharedObject {
                    id: aliases.0,
                    initial_shared_version: aliases.1,
                    mutability: SharedObjectMutability::Mutable,
                }),
                CallArg::Pure(bcs::to_bytes(&alias).unwrap()),
            ],
        )
        .build();
    assert_executes(signed(add, owner), test_cluster).await;
}

fn signed(tx_data: TransactionData, kp: &MySoKeyPair) -> Transaction {
    let intent_msg = IntentMessage::new(Intent::myso_transaction(), tx_data);
    let sig = Signature::new_secure(&intent_msg, kp);
    Transaction::from_generic_sig_data(intent_msg.value, vec![GenericSignature::Signature(sig)])
}

/// A funded committee and a transfer from it, signed by any subset of its members.
struct Committee {
    keys: Vec<MySoKeyPair>,
    multisig_pk: MultiSigPublicKey,
    legacy_pk: MultiSigPublicKeyLegacy,
    intent_msg: IntentMessage<TransactionData>,
}

impl Committee {
    async fn funded(
        test_cluster: &TestCluster,
        keys: Vec<MySoKeyPair>,
        weights: Vec<u8>,
        threshold: u16,
    ) -> Self {
        let pks: Vec<_> = keys.iter().map(|kp| kp.public()).collect();
        let multisig_pk = MultiSigPublicKey::new(pks.clone(), weights.clone(), threshold).unwrap();
        let legacy_pk = MultiSigPublicKeyLegacy::new(pks, weights, threshold).unwrap();
        let tx_data = transfer_from(test_cluster, MySoAddress::from(&multisig_pk)).await;
        Self {
            keys,
            multisig_pk,
            legacy_pk,
            intent_msg: IntentMessage::new(Intent::myso_transaction(), tx_data),
        }
    }

    fn sigs(&self, members: &[usize]) -> Vec<GenericSignature> {
        members
            .iter()
            .map(|i| Signature::new_secure(&self.intent_msg, &self.keys[*i]).into())
            .collect()
    }

    fn signed_by(&self, members: &[usize]) -> Transaction {
        let multisig = MultiSig::combine(self.sigs(members), self.multisig_pk.clone()).unwrap();
        Transaction::from_generic_sig_data(
            self.intent_msg.value.clone(),
            vec![GenericSignature::MultiSig(multisig)],
        )
    }

    fn legacy_signed_by(&self, members: &[usize]) -> Transaction {
        let multisig = MultiSigLegacy::combine(self.sigs(members), self.legacy_pk.clone()).unwrap();
        Transaction::from_generic_sig_data(
            self.intent_msg.value.clone(),
            vec![GenericSignature::MultiSigLegacy(multisig)],
        )
    }
}

#[sim_test]
async fn test_standalone_signers() {
    // Off: classical and ML-DSA-65 keys both authorize.
    {
        let (_guard, _) = pq_switch(false);
        let test_cluster = TestClusterBuilder::new().build().await;
        for kp in classical_keypairs().into_iter().chain([mldsa_keypair()]) {
            let tx = transfer_from(&test_cluster, MySoAddress::from(&kp.public())).await;
            assert_executes(signed(tx, &kp), &test_cluster).await;
        }
    }
    // On: only ML-DSA-65.
    let (_guard, flag) = pq_switch(false);
    let test_cluster = TestClusterBuilder::new().build().await;
    let mut classical = Vec::new();
    for kp in classical_keypairs() {
        let tx = transfer_from(&test_cluster, MySoAddress::from(&kp.public())).await;
        classical.push(signed(tx, &kp));
    }
    let pq = mldsa_keypair();
    let pq_tx = transfer_from(&test_cluster, MySoAddress::from(&pq.public())).await;
    activate(&flag, &test_cluster).await;

    for tx in classical {
        assert_pq_refused(tx, &test_cluster).await;
    }
    assert_executes(signed(pq_tx, &pq), &test_cluster).await;
}

/// Ed25519, Secp256k1 and Secp256r1. Passkey and zkLogin are covered by the unit tests in
/// `myso-types`, which build real authenticators; the cluster has no passkey or prover fixture.
fn classical_keypairs() -> Vec<MySoKeyPair> {
    vec![
        ed25519_keypair(),
        MySoKeyPair::Secp256k1(get_key_pair().1),
        MySoKeyPair::Secp256r1(get_key_pair().1),
    ]
}

#[sim_test]
async fn test_classical_multisig_refused() {
    // 1-of-2 {Ed25519, Ed25519}: authorizes while the flag is off, refused once it is on.
    let (_guard, flag) = pq_switch(false);
    let test_cluster = TestClusterBuilder::new().build().await;
    let keys = || vec![ed25519_keypair(), ed25519_keypair()];
    let before = Committee::funded(&test_cluster, keys(), vec![1, 1], 1).await;
    assert_executes(before.signed_by(&[0]), &test_cluster).await;
    let after = Committee::funded(&test_cluster, keys(), vec![1, 1], 1).await;
    activate(&flag, &test_cluster).await;
    assert_pq_refused(after.signed_by(&[0]), &test_cluster).await;
}

/// A transaction from `sender` with a stray Ed25519 signature after the sender's own.
fn with_extra_classical_signature(tx_data: TransactionData, sender: &MySoKeyPair) -> Transaction {
    let intent_msg = IntentMessage::new(Intent::myso_transaction(), tx_data);
    let sigs = vec![
        Signature::new_secure(&intent_msg, sender).into(),
        Signature::new_secure(&intent_msg, &ed25519_keypair()).into(),
    ];
    Transaction::from_generic_sig_data(intent_msg.value, sigs)
}

#[sim_test]
async fn test_extra_classical_signature_refused() {
    // An extra signature is refused with the flag off too (signer/signature count mismatch); once
    // the flag is on, the post-quantum rule refuses it first.
    let (_guard, flag) = pq_switch(false);
    let test_cluster = TestClusterBuilder::new().build().await;
    let sender = mldsa_keypair();
    let address = MySoAddress::from(&sender.public());

    let before =
        with_extra_classical_signature(transfer_from(&test_cluster, address).await, &sender);
    let err = submit(before, &test_cluster).await.unwrap_err();
    assert!(
        matches!(
            err.as_inner(),
            MySoErrorKind::SignerSignatureNumberMismatch { .. }
        ),
        "{err:?}"
    );

    let after =
        with_extra_classical_signature(transfer_from(&test_cluster, address).await, &sender);
    activate(&flag, &test_cluster).await;
    assert_pq_refused(after, &test_cluster).await;
}

#[sim_test]
async fn test_alias_rules_after_activation() {
    let (_guard, flag) = pq_switch(false);
    let test_cluster = TestClusterBuilder::new().build().await;

    // An alias committee whose ML-DSA-65 weight (1) is below its threshold (2).
    let weak_owner = ed25519_keypair();
    let weak_address = MySoAddress::from(&weak_owner.public());
    let weak_keys = vec![mldsa_keypair(), ed25519_keypair()];
    let weak_pk = MultiSigPublicKey::new(
        weak_keys.iter().map(|kp| kp.public()).collect(),
        vec![1, 1],
        2,
    )
    .unwrap();
    add_alias(&test_cluster, &weak_owner, MySoAddress::from(&weak_pk)).await;

    // An alias whose signer is a classical key.
    let classical_owner = ed25519_keypair();
    let classical_address = MySoAddress::from(&classical_owner.public());
    let classical_alias = ed25519_keypair();
    add_alias(
        &test_cluster,
        &classical_owner,
        MySoAddress::from(&classical_alias.public()),
    )
    .await;

    // Off: both aliases authorize their address, classical weight included.
    let tx = transfer_from(&test_cluster, weak_address).await;
    assert_executes(
        multisig_signed(tx, &weak_keys, &weak_pk, &[0, 1]),
        &test_cluster,
    )
    .await;
    let tx = transfer_from(&test_cluster, classical_address).await;
    assert_executes(signed(tx, &classical_alias), &test_cluster).await;

    let tx = transfer_from(&test_cluster, weak_address).await;
    let weak_both = multisig_signed(tx, &weak_keys, &weak_pk, &[0, 1]);
    let tx = transfer_from(&test_cluster, weak_address).await;
    let weak_pq_only = multisig_signed(tx, &weak_keys, &weak_pk, &[0]);
    let tx = transfer_from(&test_cluster, classical_address).await;
    let by_classical_alias = signed(tx, &classical_alias);
    activate(&flag, &test_cluster).await;

    // On: the classical member can't add its weight, and alone the ML-DSA-65 member is short.
    assert_pq_refused(weak_both, &test_cluster).await;
    let err = submit(weak_pq_only, &test_cluster).await.unwrap_err();
    assert!(
        !is_pq_refusal(err.as_inner()),
        "weight 1 < threshold 2 must fail verification: {err:?}"
    );
    assert_pq_refused(by_classical_alias, &test_cluster).await;
}

#[sim_test]
async fn test_social_account_shaped_committee() {
    // {classical w1, ML-DSA-65 w1}, threshold 1: the social account's shape (its zkLogin member is
    // classical, like the Ed25519 member here).
    let (_guard, flag) = pq_switch(false);
    let test_cluster = TestClusterBuilder::new().build().await;
    let keys = || vec![ed25519_keypair(), mldsa_keypair()];
    let by_pq = Committee::funded(&test_cluster, keys(), vec![1, 1], 1).await;
    let by_classical = Committee::funded(&test_cluster, keys(), vec![1, 1], 1).await;
    activate(&flag, &test_cluster).await;

    assert_executes(by_pq.signed_by(&[1]), &test_cluster).await;
    assert_pq_refused(by_classical.signed_by(&[0]), &test_cluster).await;
    // A classical signature next to the ML-DSA-65 one is still refused.
    assert_pq_refused(by_classical.signed_by(&[0, 1]), &test_cluster).await;
}

#[sim_test]
async fn test_pq_weight_must_meet_threshold() {
    // 2-of-3 {ML-DSA-65 w1, Ed25519 w1, Ed25519 w1}: the ML-DSA-65 member alone can't reach the
    // threshold, and the classical member can't help once the flag is on.
    let keys = || vec![mldsa_keypair(), ed25519_keypair(), ed25519_keypair()];
    {
        let (_guard, _) = pq_switch(false);
        let test_cluster = TestClusterBuilder::new().build().await;
        let committee = Committee::funded(&test_cluster, keys(), vec![1, 1, 1], 2).await;
        assert_executes(committee.signed_by(&[0, 1]), &test_cluster).await;
    }
    let (_guard, flag) = pq_switch(false);
    let test_cluster = TestClusterBuilder::new().build().await;
    let committee = Committee::funded(&test_cluster, keys(), vec![1, 1, 1], 2).await;
    activate(&flag, &test_cluster).await;
    assert_pq_refused(committee.signed_by(&[0, 1]), &test_cluster).await;
    let err = submit(committee.signed_by(&[0]), &test_cluster)
        .await
        .unwrap_err();
    assert!(
        !matches!(
            err.as_inner(),
            MySoErrorKind::UserInputError {
                error: UserInputError::Unsupported(_)
            }
        ),
        "weight 1 < threshold 2 must fail verification: {err:?}"
    );
}

#[sim_test]
async fn test_legacy_multisig_refused() {
    let (_guard, flag) = pq_switch(false);
    let test_cluster = TestClusterBuilder::new().build().await;
    let classical = || vec![ed25519_keypair(), ed25519_keypair()];

    // Off: the legacy format still works for classical members, and never for an ML-DSA-65 one.
    let before = Committee::funded(&test_cluster, classical(), vec![1, 1], 1).await;
    assert_executes(before.legacy_signed_by(&[0]), &test_cluster).await;
    let with_mldsa = Committee::funded(
        &test_cluster,
        vec![mldsa_keypair(), ed25519_keypair()],
        vec![1, 1],
        1,
    )
    .await;
    let err = submit(with_mldsa.legacy_signed_by(&[0]), &test_cluster)
        .await
        .unwrap_err();
    assert!(
        err.to_string().contains("legacy multisig format"),
        "{err:?}"
    );

    let after = Committee::funded(&test_cluster, classical(), vec![1, 1], 1).await;
    activate(&flag, &test_cluster).await;
    assert_pq_refused(after.legacy_signed_by(&[0]), &test_cluster).await;

    // The fullnode RPC can't even decode a legacy multisig with an ML-DSA-65 member (the SDK
    // types only support the classical schemes in that format), so it refuses at the RPC layer;
    // the validator refuses it under the post-quantum rule.
    let mldsa_legacy = with_mldsa.legacy_signed_by(&[0]);
    let err = submit(mldsa_legacy.clone(), &test_cluster)
        .await
        .unwrap_err();
    assert!(
        is_pq_refusal(err.as_inner()),
        "validator: expected the post-quantum refusal, got {err:?}"
    );
    assert!(
        test_cluster
            .wallet
            .execute_transaction_may_fail(mldsa_legacy)
            .await
            .is_err()
    );
}

/// A transfer of 1 MIST to the sponsor, from `sender`, paid with the sponsor's gas.
async fn sponsored(
    test_cluster: &TestCluster,
    sender: &MySoKeyPair,
    sponsor: &MySoKeyPair,
) -> Transaction {
    let sender_address = MySoAddress::from(&sender.public());
    let sponsor_address = MySoAddress::from(&sponsor.public());
    let gas = fund(test_cluster, sponsor_address).await;
    let rgp = test_cluster.get_reference_gas_price().await;
    let mut builder = ProgrammableTransactionBuilder::new();
    builder.pay_myso(vec![sponsor_address], vec![1]).unwrap();
    let tx_data = TransactionData::new_with_gas_data(
        TransactionKind::programmable(builder.finish()),
        sender_address,
        GasData {
            payment: vec![gas],
            owner: sponsor_address,
            price: rgp,
            budget: 50_000_000,
        },
    );
    Transaction::from_data_and_signer(tx_data, vec![sender, sponsor])
}

#[sim_test]
async fn test_sponsor_is_held_to_the_same_rule() {
    let (_guard, flag) = pq_switch(false);
    let test_cluster = TestClusterBuilder::new().build().await;
    let both_pq = sponsored(&test_cluster, &mldsa_keypair(), &mldsa_keypair()).await;
    let classical_sponsor = sponsored(&test_cluster, &mldsa_keypair(), &ed25519_keypair()).await;
    let classical_sender = sponsored(&test_cluster, &ed25519_keypair(), &mldsa_keypair()).await;
    activate(&flag, &test_cluster).await;

    // PQ sender, PQ sponsor (the gas pool's shape): accepted. Either side classical: refused.
    assert_executes(both_pq, &test_cluster).await;
    assert_pq_refused(classical_sponsor, &test_cluster).await;
    assert_pq_refused(classical_sender, &test_cluster).await;
}

#[sim_test]
async fn test_pq_alias_keeps_a_classical_address_working_after_activation() {
    // While the flag is off, an Ed25519 address adds an ML-DSA-65 key as its alias
    // (`myso client add-pq-alias`). After activation the alias still authorizes the address and
    // the original Ed25519 key no longer does.
    let (_guard, pq) = pq_switch(false);
    let test_cluster = TestClusterBuilder::new().build().await;
    let classical = ed25519_keypair();
    let address = MySoAddress::from(&classical.public());
    let alias = mldsa_keypair();
    add_alias(
        &test_cluster,
        &classical,
        MySoAddress::from(&alias.public()),
    )
    .await;

    let by_classical = transfer_from(&test_cluster, address).await;
    let by_alias = transfer_from(&test_cluster, address).await;

    // Activation: the next epoch requires post-quantum authorization.
    activate(&pq, &test_cluster).await;

    assert_pq_refused(signed(by_classical, &classical), &test_cluster).await;
    assert_executes(
        Transaction::from_data_and_signer(by_alias, vec![&alias]),
        &test_cluster,
    )
    .await;
}
