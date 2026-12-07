// Copyright (c) Mysten Labs, Inc.
// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

use fastcrypto::traits::KeyPair;
use fastcrypto_pq::mldsa65::MLDSA65KeyPair;
use myso_macros::sim_test;
use myso_rpc::proto::myso::rpc::v2::Bcs;
use myso_rpc::proto::myso::rpc::v2::UserSignature;
use myso_rpc::proto::myso::rpc::v2::VerifySignatureRequest;
use myso_rpc::proto::myso::rpc::v2::signature_verification_service_client::SignatureVerificationServiceClient;
use myso_test_transaction_builder::TestTransactionBuilder;
use myso_types::base_types::MySoAddress;
use myso_types::crypto::{MySoKeyPair, Signature, get_key_pair};
use myso_types::multisig::{MultiSig, MultiSigPublicKey};
use myso_types::signature::GenericSignature;
use myso_types::zk_login_authenticator::ZkLoginAuthenticator;
use shared_crypto::intent::{Intent, IntentMessage, PersonalMessage};
use test_cluster::TestClusterBuilder;

#[sim_test]
async fn test_verify_signature_zklogin() -> Result<(), anyhow::Error> {
    if myso_simulator::has_mainnet_protocol_config_override() {
        return Ok(());
    }

    let test_cluster = TestClusterBuilder::new()
        .with_epoch_duration_ms(10000)
        .with_default_jwks()
        .build()
        .await;
    test_cluster.wait_for_epoch(Some(1)).await;
    test_cluster.wait_for_authenticator_state_update().await;

    let mut client = SignatureVerificationServiceClient::connect(test_cluster.rpc_url().to_owned())
        .await
        .unwrap();

    // Construct a valid zkLogin transaction data, signature.
    let (kp, pk_zklogin, inputs) = &myso_types::utils::load_test_vectors(
        "../myso-types/src/unit_tests/zklogin_test_vectors.json",
    )[1];

    let zklogin_addr = (pk_zklogin).into();
    let rgp = test_cluster.get_reference_gas_price().await;
    let gas = test_cluster
        .fund_address_and_return_gas(rgp, Some(20000000000), zklogin_addr)
        .await;

    let tx_data = TestTransactionBuilder::new(zklogin_addr, gas, rgp)
        .transfer_myso(None, MySoAddress::ZERO)
        .build();
    let msg = IntentMessage::new(Intent::myso_transaction(), tx_data.clone());
    let eph_sig = Signature::new_secure(&msg, kp);
    let generic_sig = GenericSignature::ZkLoginAuthenticator(ZkLoginAuthenticator::new(
        inputs.clone(),
        2,
        eph_sig.clone(),
    ));

    // construct all parameters for the query
    let message = Bcs::from(bcs::to_bytes(&tx_data).unwrap());
    let signature = Bcs::from(generic_sig.as_ref().to_owned());

    let response = client
        .verify_signature({
            let mut request = VerifySignatureRequest::default();
            request.message = Some(message.clone());
            request.signature = Some({
                let mut message = UserSignature::default();
                message.bcs = Some(signature.clone());
                message
            });
            request
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(response.is_valid, Some(true));
    assert_eq!(response.reason, None);

    // address checks pass
    let response = client
        .verify_signature({
            let mut request = VerifySignatureRequest::default();
            request.message = Some(message.clone());
            request.signature = Some({
                let mut message = UserSignature::default();
                message.bcs = Some(signature.clone());
                message
            });
            request.address = Some(zklogin_addr.to_string());
            request
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(response.is_valid, Some(true));
    assert_eq!(response.reason, None);

    // address checks fail
    let wrong_address = MySoAddress::random_for_testing_only();
    let response = client
        .verify_signature({
            let mut request = VerifySignatureRequest::default();
            request.message = Some(message.clone());
            request.signature = Some({
                let mut message = UserSignature::default();
                message.bcs = Some(signature.clone());
                message
            });
            request.address = Some(wrong_address.to_string());
            request
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(response.is_valid, Some(false));
    assert_eq!(
        response.reason,
        Some(format!(
            "provided address `{}` does not match derived address `{}`",
            wrong_address, zklogin_addr
        ))
    );

    // Use the same signature but a different message so force verification failure
    let response = client
        .verify_signature({
            let mut message = VerifySignatureRequest::default();
            message.message = Some(Bcs::from(bcs::to_bytes("some personal message").unwrap()));
            message.signature = Some({
                let mut message = UserSignature::default();
                message.bcs = Some(signature);
                message
            });
            message
        })
        .await
        .unwrap()
        .into_inner();
    assert_eq!(response.is_valid, Some(false));
    assert!(response.reason.is_some());

    Ok(())
}

#[sim_test]
async fn test_verify_signature_mldsa65() {
    let test_cluster = TestClusterBuilder::new()
        .with_num_validators(1)
        .build()
        .await;
    let mut client = SignatureVerificationServiceClient::connect(test_cluster.rpc_url().to_owned())
        .await
        .unwrap();

    let kp = MySoKeyPair::MLDSA65(MLDSA65KeyPair::generate(&mut rand::thread_rng()));
    let address = MySoAddress::from(&kp.public());
    let personal_message = PersonalMessage {
        message: b"hello".to_vec(),
    };
    let intent_msg = IntentMessage::new(Intent::personal_message(), personal_message.clone());
    let signature = GenericSignature::Signature(Signature::new_secure(&intent_msg, &kp));

    let verify = |message: Vec<u8>, signature: &GenericSignature, address: Option<MySoAddress>| {
        let mut request = VerifySignatureRequest::default();
        request.message = Some(Bcs::from(message));
        request.signature = Some({
            let mut proto = UserSignature::default();
            proto.bcs = Some(Bcs::from(signature.as_ref().to_owned()));
            proto
        });
        request.address = address.map(|a| a.to_string());
        request
    };
    let message = bcs::to_bytes(&personal_message).unwrap();

    let response = client
        .verify_signature(verify(message.clone(), &signature, Some(address)))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(response.is_valid, Some(true), "{:?}", response.reason);

    let response = client
        .verify_signature(verify(
            bcs::to_bytes(&PersonalMessage {
                message: b"other".to_vec(),
            })
            .unwrap(),
            &signature,
            None,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(response.is_valid, Some(false));
    assert!(response.reason.is_some());

    // A hybrid committee: both members sign, the ML-DSA member verifies too.
    let ed_kp = MySoKeyPair::Ed25519(get_key_pair().1);
    let multisig_pk =
        MultiSigPublicKey::new(vec![kp.public(), ed_kp.public()], vec![1, 1], 2).unwrap();
    let multisig_address = MySoAddress::from(&multisig_pk);
    let ed_signature: GenericSignature = Signature::new_secure(&intent_msg, &ed_kp).into();
    let multisig = GenericSignature::MultiSig(
        MultiSig::combine(vec![signature.clone(), ed_signature], multisig_pk).unwrap(),
    );
    let response = client
        .verify_signature(verify(message, &multisig, Some(multisig_address)))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(response.is_valid, Some(true), "{:?}", response.reason);
}
