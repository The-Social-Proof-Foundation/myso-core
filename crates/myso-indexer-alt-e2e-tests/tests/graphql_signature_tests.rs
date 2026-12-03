// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

//! Tests for the `verifySignature` GraphQL query, which accepts plain key, zkLogin and multisig
//! signatures. Social accounts are a 1-of-2 multisig of {zkLogin, Ed25519}, so the multisig cases
//! use that shape.

use std::time::Duration;

use anyhow::Context as _;
use anyhow::bail;
use fastcrypto::ed25519::Ed25519KeyPair;
use fastcrypto::encoding::Base64;
use fastcrypto::encoding::Encoding;
use fastcrypto::traits::KeyPair as _;
use insta::assert_debug_snapshot;
use myso_indexer_alt_framework::ingestion::ClientArgs;
use myso_indexer_alt_framework::ingestion::ingestion_client::IngestionClientArgs;
use myso_indexer_alt_graphql::config::RpcConfig as GraphQlConfig;
use myso_indexer_alt_graphql::config::ZkLoginConfig;
use myso_indexer_alt_graphql::config::ZkLoginEnv;
use myso_types::base_types::MySoAddress;
use myso_types::crypto::MySoKeyPair;
use myso_types::crypto::PublicKey;
use myso_types::crypto::Signature;
use myso_types::crypto::ZkLoginPublicIdentifier;
use myso_types::multisig::MultiSig;
use myso_types::multisig::MultiSigPublicKey;
use myso_types::signature::GenericSignature;
use myso_types::utils::load_test_vectors;
use myso_types::zk_login_authenticator::ZkLoginAuthenticator;
use prometheus::Registry;
use rand::SeedableRng;
use serde::Deserialize;
use serde_json::json;
use shared_crypto::intent::Intent;
use shared_crypto::intent::IntentMessage;
use shared_crypto::intent::PersonalMessage;
use tempfile::TempDir;
use test_cluster::TestCluster;
use test_cluster::TestClusterBuilder;
use tokio::time::interval;

use myso_indexer_alt_e2e_tests::OffchainCluster;
use myso_indexer_alt_e2e_tests::OffchainClusterConfig;

const QUERY: &str = r#"
query ($bytes: Base64!, $signature: Base64!, $scope: SignatureIntentScope!, $author: MySoAddress!) {
    verifySignature(bytes: $bytes, signature: $signature, intentScope: $scope, author: $author) {
        success
        error
    }
}
"#;

const ZKLOGIN_QUERY: &str = r#"
query ($bytes: Base64!, $signature: Base64!, $scope: ZkLoginIntentScope!, $author: MySoAddress!) {
    verifyZkLoginSignature(bytes: $bytes, signature: $signature, intentScope: $scope, author: $author) {
        success
        error
    }
}
"#;

struct FullCluster {
    _onchain: TestCluster,
    offchain: OffchainCluster,
    _temp_dir: TempDir,
}

#[derive(Deserialize, Eq, PartialEq, Debug)]
struct VerifyResult {
    success: bool,
    error: Option<String>,
}

impl FullCluster {
    async fn new() -> anyhow::Result<Self> {
        let temp_dir = TempDir::new()?;
        let ingestion_dir = temp_dir.path().to_path_buf();

        let onchain = TestClusterBuilder::new()
            .with_num_validators(1)
            .with_data_ingestion_dir(ingestion_dir.clone())
            .with_epoch_duration_ms(300_000)
            .build()
            .await;

        let offchain = OffchainCluster::new(
            ClientArgs {
                ingestion: IngestionClientArgs {
                    local_ingestion_path: Some(ingestion_dir),
                    ..Default::default()
                },
                ..Default::default()
            },
            OffchainClusterConfig {
                graphql_config: GraphQlConfig {
                    zklogin: ZkLoginConfig {
                        env: ZkLoginEnv::Test,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                ..Default::default()
            },
            &Registry::new(),
        )
        .await?;

        // zkLogin members need the JWKs that the first authenticator state update writes.
        onchain.trigger_reconfiguration().await;
        onchain.wait_for_authenticator_state_update().await;
        tokio::time::timeout(Duration::from_secs(5), async {
            let mut interval = interval(Duration::from_millis(200));
            loop {
                interval.tick().await;
                if matches!(offchain.latest_graphql_epoch().await, Ok(1)) {
                    break;
                }
            }
        })
        .await
        .unwrap();

        Ok(Self {
            _onchain: onchain,
            offchain,
            _temp_dir: temp_dir,
        })
    }

    async fn query(
        &self,
        query: &str,
        field: &str,
        bytes: Vec<u8>,
        signature: &GenericSignature,
        author: MySoAddress,
    ) -> anyhow::Result<VerifyResult> {
        let response: serde_json::Value = reqwest::Client::new()
            .post(self.offchain.graphql_url().as_str())
            .json(&json!({
                "query": query,
                "variables": {
                    "bytes": Base64::encode(bytes),
                    "signature": Base64::encode(signature.as_ref()),
                    "scope": "PERSONAL_MESSAGE",
                    "author": author.to_string(),
                },
            }))
            .send()
            .await?
            .json()
            .await?;

        if let Some(errors) = response.get("errors").and_then(|es| es.as_array()) {
            let errors: Vec<_> = errors
                .iter()
                .map(|e| e.get("message").unwrap().as_str().unwrap().to_owned())
                .collect();
            bail!(serde_json::to_string(&errors).unwrap());
        }

        let result = response
            .pointer(&format!("/data/{field}"))
            .with_context(|| format!("missing data.{field} in {response:#?}"))?;
        serde_json::from_value(result.clone()).context("failed to deserialize result")
    }

    async fn verify(
        &self,
        bytes: Vec<u8>,
        signature: &GenericSignature,
        author: MySoAddress,
    ) -> anyhow::Result<VerifyResult> {
        self.query(QUERY, "verifySignature", bytes, signature, author)
            .await
    }
}

fn phrase_key() -> MySoKeyPair {
    MySoKeyPair::Ed25519(Ed25519KeyPair::generate(&mut rand::rngs::StdRng::from_seed(
        [7; 32],
    )))
}

fn personal_message(bytes: &[u8]) -> IntentMessage<PersonalMessage> {
    IntentMessage::new(
        Intent::personal_message(),
        PersonalMessage {
            message: bytes.to_vec(),
        },
    )
}

/// The social account shape: 1-of-2 of {zkLogin member, Ed25519 phrase member}, zkLogin first.
fn social_account(phrase: &MySoKeyPair) -> (MultiSigPublicKey, ZkLoginSigner) {
    let (eph_kp, _, inputs) =
        load_test_vectors("../myso-types/src/unit_tests/zklogin_test_vectors.json")
            .swap_remove(1);
    let zklogin_pk = PublicKey::ZkLogin(
        ZkLoginPublicIdentifier::new(inputs.get_iss(), inputs.get_address_seed()).unwrap(),
    );
    let multisig_pk =
        MultiSigPublicKey::new(vec![zklogin_pk, phrase.public()], vec![1, 1], 1).unwrap();
    (multisig_pk, ZkLoginSigner { eph_kp, inputs })
}

struct ZkLoginSigner {
    eph_kp: MySoKeyPair,
    inputs: fastcrypto_zkp::bn254::zk_login::ZkLoginInputs,
}

impl ZkLoginSigner {
    fn sign(&self, message: &IntentMessage<PersonalMessage>, max_epoch: u64) -> GenericSignature {
        GenericSignature::ZkLoginAuthenticator(ZkLoginAuthenticator::new(
            self.inputs.clone(),
            max_epoch,
            Signature::new_secure(message, &self.eph_kp),
        ))
    }
}

#[tokio::test]
async fn test_ed25519_personal_message() {
    let cluster = FullCluster::new().await.unwrap();
    let kp = phrase_key();
    let author = MySoAddress::from(&kp.public());
    let bytes = b"Hello, World!".to_vec();
    let sig = GenericSignature::Signature(Signature::new_secure(&personal_message(&bytes), &kp));

    let result = cluster.verify(bytes.clone(), &sig, author).await.unwrap();
    assert_eq!(
        result,
        VerifyResult {
            success: true,
            error: None
        }
    );

    let wrong = cluster
        .verify(bytes, &sig, MySoAddress::ZERO)
        .await
        .unwrap();
    assert!(!wrong.success);
}

#[tokio::test]
async fn test_social_multisig_signed_by_phrase_member() {
    let cluster = FullCluster::new().await.unwrap();
    let phrase = phrase_key();
    let (multisig_pk, _) = social_account(&phrase);
    let author = MySoAddress::from(&multisig_pk);

    let bytes = b"certificate".to_vec();
    let member_sig =
        GenericSignature::Signature(Signature::new_secure(&personal_message(&bytes), &phrase));
    let sig =
        GenericSignature::MultiSig(MultiSig::combine(vec![member_sig], multisig_pk).unwrap());

    let result = cluster.verify(bytes, &sig, author).await.unwrap();
    assert_eq!(
        result,
        VerifyResult {
            success: true,
            error: None
        }
    );
}

#[tokio::test]
async fn test_social_multisig_signed_by_zklogin_member() {
    let cluster = FullCluster::new().await.unwrap();
    let phrase = phrase_key();
    let (multisig_pk, zklogin) = social_account(&phrase);
    let author = MySoAddress::from(&multisig_pk);

    let bytes = b"certificate".to_vec();
    let member_sig = zklogin.sign(&personal_message(&bytes), 2);
    let sig =
        GenericSignature::MultiSig(MultiSig::combine(vec![member_sig], multisig_pk).unwrap());

    // The zkLogin member path reaches proof verification: the multisig is accepted, the JWKs are
    // loaded, and the upstream test vector's proof is then rejected by the MySocial Test key.
    let result = cluster.verify(bytes, &sig, author).await.unwrap();
    assert!(!result.success);
    assert!(
        result.error.as_deref().unwrap().contains("Groth16 proof verify failed"),
        "{result:?}"
    );
}

#[tokio::test]
async fn test_social_multisig_wrong_author() {
    let cluster = FullCluster::new().await.unwrap();
    let phrase = phrase_key();
    let (multisig_pk, _) = social_account(&phrase);

    let bytes = b"certificate".to_vec();
    let member_sig =
        GenericSignature::Signature(Signature::new_secure(&personal_message(&bytes), &phrase));
    let sig =
        GenericSignature::MultiSig(MultiSig::combine(vec![member_sig], multisig_pk).unwrap());

    // The phrase member's own address is not the account address.
    let result = cluster
        .verify(bytes, &sig, MySoAddress::from(&phrase.public()))
        .await
        .unwrap();
    assert!(!result.success);
}

#[tokio::test]
async fn test_social_multisig_zklogin_member_past_max_epoch() {
    let cluster = FullCluster::new().await.unwrap();
    let phrase = phrase_key();
    let (multisig_pk, zklogin) = social_account(&phrase);
    let author = MySoAddress::from(&multisig_pk);

    // GraphQL is at epoch 1, so a proof bound to epoch 0 has expired.
    let bytes = b"certificate".to_vec();
    let member_sig = zklogin.sign(&personal_message(&bytes), 0);
    let sig =
        GenericSignature::MultiSig(MultiSig::combine(vec![member_sig], multisig_pk).unwrap());

    let result = cluster.verify(bytes, &sig, author).await.unwrap();
    assert!(!result.success);
    assert!(
        result.error.as_deref().unwrap().contains("epoch"),
        "{result:?}"
    );
}

#[tokio::test]
async fn test_zklogin_query_still_refuses_multisig() {
    let cluster = FullCluster::new().await.unwrap();
    let phrase = phrase_key();
    let (multisig_pk, _) = social_account(&phrase);
    let author = MySoAddress::from(&multisig_pk);

    let bytes = b"certificate".to_vec();
    let member_sig =
        GenericSignature::Signature(Signature::new_secure(&personal_message(&bytes), &phrase));
    let sig =
        GenericSignature::MultiSig(MultiSig::combine(vec![member_sig], multisig_pk).unwrap());

    let err = cluster
        .query(ZKLOGIN_QUERY, "verifyZkLoginSignature", bytes, &sig, author)
        .await
        .unwrap_err();
    assert_debug_snapshot!(err, @r###""[\"Not a zkLogin signature\"]""###);
}
