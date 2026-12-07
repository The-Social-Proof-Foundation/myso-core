// Copyright (c) Mysten Labs, Inc.
// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

use std::str::FromStr;

use crate::keytool::CommandOutput;
use crate::keytool::read_authority_keypair_from_file;
use crate::keytool::read_keypair_from_file;

use super::Key;
use super::KeyToolCommand;
use super::write_keypair_to_file;
use anyhow::Ok;
use fastcrypto::ed25519::Ed25519KeyPair;
use fastcrypto::encoding::Base64;
use fastcrypto::encoding::Encoding;
use fastcrypto::encoding::Hex;
use fastcrypto::traits::ToFromBytes;
use rand::SeedableRng;
use rand::rngs::StdRng;
use shared_crypto::intent::Intent;
use shared_crypto::intent::IntentMessage;
use shared_crypto::intent::IntentScope;
use myso_keys::key_identity::KeyIdentity;
use myso_keys::keystore::{AccountKeystore, FileBasedKeystore, InMemKeystore, Keystore};
use myso_sdk::wallet_context::WalletContext;
use myso_types::base_types::MySoAddress;
use myso_types::base_types::ObjectDigest;
use myso_types::base_types::ObjectID;
use myso_types::base_types::SequenceNumber;
use myso_types::crypto::AuthorityKeyPair;
use myso_types::crypto::Ed25519MySoSignature;
use myso_types::crypto::EncodeDecodeBase64;
use myso_types::crypto::MLDSA65MySoSignature;
use myso_types::crypto::MySoKeyPair;
use myso_types::crypto::MySoSignatureInner;
use myso_types::crypto::Secp256k1MySoSignature;
use myso_types::crypto::Secp256r1MySoSignature;
use myso_types::crypto::Signature;
use myso_types::crypto::SignatureScheme;
use myso_types::crypto::get_key_pair;
use myso_types::crypto::get_key_pair_from_rng;
use myso_types::multisig::MultiSig;
use myso_types::multisig::MultiSigPublicKey;
use myso_types::signature::GenericSignature;
use myso_types::transaction::TEST_ONLY_GAS_UNIT_FOR_TRANSFER;
use myso_types::transaction::TransactionData;
use rand::SeedableRng;
use rand::rngs::StdRng;
use shared_crypto::intent::Intent;
use shared_crypto::intent::IntentScope;
use tempfile::TempDir;
use tokio::test;

// A valid ML-DSA-65 keystore blob (flag 0x07 || seed 0x02 * 32) in bech32;
// crate `myso` has no fastcrypto-pq dependency, so tests decode this instead
// of generating a keypair.
const MLDSA65_TEST_MYSOPRIVKEY: &str =
    "mysoprivkey1qupqyqszqgpqyqszqgpqyqszqgpqyqszqgpqyqszqgpqyqszqgpqytdc84a";

const TEST_MNEMONIC: &str = "result crisp session latin must fruit genuine question prevent start coconut brave speak student dismiss";

#[test]
async fn test_addresses_command() -> Result<(), anyhow::Error> {
    // Add 3 Ed25519 KeyPairs as default
    let mut keystore = Keystore::from(InMemKeystore::new_insecure_for_tests(3));

    // Add another 3 Secp256k1 KeyPairs
    for _ in 0..3 {
        keystore
            .import(None, MySoKeyPair::Secp256k1(get_key_pair().1))
            .await?;
    }

    let mut context = WalletContext::new_for_tests(keystore, None, None);

    // List all addresses with flag
    KeyToolCommand::List {
        sort_by_alias: true,
    }
    .execute(&mut context)
    .await
    .unwrap();
    Ok(())
}

#[test]
async fn test_flag_in_signature_and_keypair() -> Result<(), anyhow::Error> {
    let mut keystore = Keystore::from(InMemKeystore::new_insecure_for_tests(0));

    keystore
        .import(None, MySoKeyPair::Secp256k1(get_key_pair().1))
        .await?;
    keystore
        .import(None, MySoKeyPair::Ed25519(get_key_pair().1))
        .await?;
    keystore
        .import(None, MySoKeyPair::decode(MLDSA65_TEST_MYSOPRIVKEY).unwrap())
        .await?;

    for pk in keystore.entries() {
        let pk1 = pk.clone();
        let sig = keystore
            .sign_secure(&(&pk).into(), b"hello", Intent::myso_transaction())
            .await?;
        match sig {
            Signature::Ed25519MySoSignature(_) => {
                // signature contains corresponding flag
                assert_eq!(
                    *sig.as_ref().first().unwrap(),
                    Ed25519MySoSignature::SCHEME.flag()
                );
                // keystore stores pubkey with corresponding flag
                assert!(pk1.flag() == Ed25519MySoSignature::SCHEME.flag())
            }
            Signature::Secp256k1MySoSignature(_) => {
                assert_eq!(
                    *sig.as_ref().first().unwrap(),
                    Secp256k1MySoSignature::SCHEME.flag()
                );
                assert!(pk1.flag() == Secp256k1MySoSignature::SCHEME.flag())
            }
            Signature::Secp256r1MySoSignature(_) => {
                assert_eq!(
                    *sig.as_ref().first().unwrap(),
                    Secp256r1MySoSignature::SCHEME.flag()
                );
                assert!(pk1.flag() == Secp256r1MySoSignature::SCHEME.flag())
            }
            Signature::MLDSA65MySoSignature(_) => {
                assert_eq!(
                    *sig.as_ref().first().unwrap(),
                    MLDSA65MySoSignature::SCHEME.flag()
                );
                assert!(pk1.flag() == MLDSA65MySoSignature::SCHEME.flag())
            }
        }
    }
    Ok(())
}

#[test]
async fn test_read_write_keystore_with_flag() {
    let dir = tempfile::TempDir::new().unwrap();

    // create Secp256k1 keypair
    let kp_secp = MySoKeyPair::Secp256k1(get_key_pair().1);
    let addr_secp: MySoAddress = (&kp_secp.public()).into();
    let fp_secp = dir.path().join(format!("{}.key", addr_secp));
    let fp_secp_2 = fp_secp.clone();

    // write Secp256k1 keypair to file
    let res = write_keypair_to_file(&kp_secp, &fp_secp);
    assert!(res.is_ok());

    // read from file as enum KeyPair success
    let kp_secp_read = read_keypair_from_file(fp_secp);
    assert!(kp_secp_read.is_ok());

    // KeyPair wrote into file is the same as read
    assert_eq!(
        kp_secp_read.unwrap().public().as_ref(),
        kp_secp.public().as_ref()
    );

    // read as AuthorityKeyPair fails
    let kp_secp_read = read_authority_keypair_from_file(fp_secp_2);
    assert!(kp_secp_read.is_err());

    // create Ed25519 keypair
    let kp_ed = MySoKeyPair::Ed25519(get_key_pair().1);
    let addr_ed: MySoAddress = (&kp_ed.public()).into();
    let fp_ed = dir.path().join(format!("{}.key", addr_ed));
    let fp_ed_2 = fp_ed.clone();

    // write Ed25519 keypair to file
    let res = write_keypair_to_file(&kp_ed, &fp_ed);
    assert!(res.is_ok());

    // read from file as enum KeyPair success
    let kp_ed_read = read_keypair_from_file(fp_ed);
    assert!(kp_ed_read.is_ok());

    // KeyPair wrote into file is the same as read
    assert_eq!(
        kp_ed_read.unwrap().public().as_ref(),
        kp_ed.public().as_ref()
    );

    // read from file as AuthorityKeyPair success
    let kp_ed_read = read_authority_keypair_from_file(fp_ed_2);
    assert!(kp_ed_read.is_err());

    // create ML-DSA-65 keypair
    let kp_mldsa = MySoKeyPair::decode(MLDSA65_TEST_MYSOPRIVKEY).unwrap();
    let addr_mldsa: MySoAddress = (&kp_mldsa.public()).into();
    let fp_mldsa = dir.path().join(format!("{}.key", addr_mldsa));
    let fp_mldsa_2 = fp_mldsa.clone();

    // write ML-DSA-65 keypair to file
    let res = write_keypair_to_file(&kp_mldsa, &fp_mldsa);
    assert!(res.is_ok());

    // read from file as enum KeyPair success
    let kp_mldsa_read = read_keypair_from_file(fp_mldsa);
    assert!(kp_mldsa_read.is_ok());

    // KeyPair wrote into file is the same as read
    assert_eq!(
        kp_mldsa_read.unwrap().public().as_ref(),
        kp_mldsa.public().as_ref()
    );

    // read as AuthorityKeyPair fails
    let kp_mldsa_read = read_authority_keypair_from_file(fp_mldsa_2);
    assert!(kp_mldsa_read.is_err());
}

#[test]
async fn test_myso_operations_config() {
    let temp_dir = TempDir::new().unwrap();
    let path = temp_dir.path().join("myso.keystore");
    let path1 = path.clone();
    // This is the hardcoded keystore in myso-operation: https://github.com/the-social-proof-foundation/myso-core-operations/blob/af04c9d3b61610dbb36401aff6bef29d06ef89f8/docker/config/generate/static/myso.keystore
    // If this test fails, address hardcoded in myso-operations is likely needed be updated.
    let kp = MySoKeyPair::decode_base64("ANRj4Rx5FZRehqwrctiLgZDPrY/3tI5+uJLCdaXPCj6C").unwrap();
    let contents = vec![kp.encode_base64()];
    let res = std::fs::write(path, serde_json::to_string_pretty(&contents).unwrap());
    assert!(res.is_ok());
    let read = FileBasedKeystore::load_or_create(&path1);
    assert!(read.is_ok());
    assert_eq!(
        MySoAddress::from_str("7d20dcdb2bca4f508ea9613994683eb4e76e9c4ed371169677c1be02aaf0b58e")
            .unwrap(),
        read.unwrap().addresses()[0]
    );

    // This is the hardcoded keystore in myso-operation: https://github.com/the-social-proof-foundation/myso-core-operations/blob/af04c9d3b61610dbb36401aff6bef29d06ef89f8/docker/config/generate/static/myso-benchmark.keystore
    // If this test fails, address hardcoded in myso-operations is likely needed be updated.
    let path2 = temp_dir.path().join("myso-benchmark.keystore");
    let path3 = path2.clone();
    let kp = MySoKeyPair::decode_base64("APCWxPNCbgGxOYKeMfPqPmXmwdNVyau9y4IsyBcmC14A").unwrap();
    let contents = vec![kp.encode_base64()];
    let res = std::fs::write(path2, serde_json::to_string_pretty(&contents).unwrap());
    assert!(res.is_ok());
    let read = FileBasedKeystore::load_or_create(&path3);
    assert_eq!(
        MySoAddress::from_str("160ef6ce4f395208a12119c5011bf8d8ceb760e3159307c819bd0197d154d384")
            .unwrap(),
        read.unwrap().addresses()[0]
    );
}

#[test]
async fn test_load_keystore_err() {
    let temp_dir = TempDir::new().unwrap();
    let path = temp_dir.path().join("myso.keystore");
    let path2 = path.clone();

    // write encoded AuthorityKeyPair without flag byte to file
    let kp: AuthorityKeyPair = get_key_pair_from_rng(&mut StdRng::from_seed([0; 32])).1;
    let contents = kp.encode_base64();
    let res = std::fs::write(path, contents);
    assert!(res.is_ok());

    // cannot load keypair due to missing flag
    assert!(FileBasedKeystore::load_or_create(&path2).is_err());
}

#[test]
async fn test_private_keys_import_export() -> Result<(), anyhow::Error> {
    // private key in Bech32, private key in Hex, private key in Base64, derived MySo address in Hex
    const TEST_CASES: &[(&str, &str, &str, &str)] = &[
        (
            "mysoprivkey1qzwant3kaegmjy4qxex93s0jzvemekkjmyv3r2sjwgnv2y479pgsywhveae",
            "0x9dd9ae36ee51b912a0364c58c1f21333bcdad2d91911aa127226c512be285102",
            "AJ3ZrjbuUbkSoDZMWMHyEzO82tLZGRGqEnImxRK+KFEC",
            "0x90f3e6d73b5730f16974f4df1d3441394ebae62186baf83608599f226455afa7",
        ),
        (
            "mysoprivkey1qrh2sjl88rze74hwjndw3l26dqyz63tea5u9frtwcsqhmfk9vxdlx8cpv0g",
            "0xeea84be738c59f56ee94dae8fd5a68082d4579ed38548d6ec4017da6c5619bf3",
            "AO6oS+c4xZ9W7pTa6P1aaAgtRXntOFSNbsQBfabFYZvz",
            "0xfd233cd9a5dd7e577f16fa523427c75fbc382af1583c39fdf1c6747d2ed807a3",
        ),
        (
            "mysoprivkey1qzg73qyvfz0wpnyectkl08nrhe4pgnu0vqx8gydu96qx7uj4wyr8gcrjlh3",
            "0x91e8808c489ee0cc99c2edf79e63be6a144f8f600c7411bc2e806f7255710674",
            "AJHogIxInuDMmcLt955jvmoUT49gDHQRvC6Ab3JVcQZ0",
            "0x81aaefa4a883e72e8b6ccd3bec307e25fe3d79b14e43b778695c55dcec42f4f0",
        ),
    ];
    // assert correctness
    for (private_key, private_key_hex, private_key_base64, address) in TEST_CASES {
        let keystore = Keystore::from(InMemKeystore::new_insecure_for_tests(0));
        let mut context = WalletContext::new_for_tests(keystore, None, None);
        KeyToolCommand::Import {
            alias: None,
            input_string: private_key.to_string(),
            key_scheme: SignatureScheme::ED25519,
            derivation_path: None,
        }
        .execute(&mut context)
        .await?;
        let kp = MySoKeyPair::decode(private_key).unwrap();
        let kp_from_hex = MySoKeyPair::Ed25519(
            Ed25519KeyPair::from_bytes(&Hex::decode(private_key_hex).unwrap()).unwrap(),
        );
        assert_eq!(kp, kp_from_hex);

        let kp_from_base64 = MySoKeyPair::decode_base64(private_key_base64).unwrap();
        assert_eq!(kp, kp_from_base64);

        let addr = MySoAddress::from_str(address).unwrap();
        assert_eq!(MySoAddress::from(&kp.public()), addr);
        assert!(context.config.keystore.addresses().contains(&addr));

        // Export output shows the private key in Bech32
        let output = KeyToolCommand::Export {
            key_identity: KeyIdentity::Address(addr),
        }
        .execute(&mut context)
        .await?;
        match output {
            CommandOutput::Export(exported) => {
                assert_eq!(exported.exported_private_key, private_key.to_string());
            }
            _ => panic!("unexpected output"),
        }
    }

    for (private_key, _, _, addr) in TEST_CASES {
        let keystore = Keystore::from(InMemKeystore::new_insecure_for_tests(0));
        let mut context = WalletContext::new_for_tests(keystore, None, None);
        // assert failure when private key is malformed
        let output = KeyToolCommand::Import {
            alias: None,
            input_string: private_key[1..].to_string(),
            key_scheme: SignatureScheme::ED25519,
            derivation_path: None,
        }
        .execute(&mut context)
        .await;
        assert!(output.is_err());

        // importing an hex encoded string should fail
        let output = KeyToolCommand::Import {
            alias: None,
            input_string: addr.to_string(),
            key_scheme: SignatureScheme::ED25519,
            derivation_path: None,
        }
        .execute(&mut context)
        .await;
        assert!(output.is_err());
    }

    Ok(())
}

#[test]
async fn test_mnemonics_ed25519() -> Result<(), anyhow::Error> {
    // Test case matches with /mysten/myso/sdk/typescript/test/unit/cryptography/ed25519-keypair.test.ts
    const TEST_CASES: [[&str; 3]; 3] = [
        [
            "film crazy soon outside stand loop subway crumble thrive popular green nuclear struggle pistol arm wife phrase warfare march wheat nephew ask sunny firm",
            "mysoprivkey1qrwsjvr6gwaxmsvxk4cfun99ra8uwxg3c9pl0nhle7xxpe4s80y05ctazer",
            "a2d14fad60c56049ecf75246a481934691214ce413e6a8ae2fe6834c173a6133",
        ],
        [
            "require decline left thought grid priority false tiny gasp angle royal system attack beef setup reward aunt skill wasp tray vital bounce inflict level",
            "mysoprivkey1qzdvpa77ct272ultqcy20dkw78dysnfyg90fhcxkdm60el0qht9mvzlsh4j",
            "1ada6e6f3f3e4055096f606c746690f1108fcc2ca479055cc434a3e1d3f758aa",
        ],
        [
            "organ crash swim stick traffic remember army arctic mesh slice swear summer police vast chaos cradle squirrel hood useless evidence pet hub soap lake",
            "mysoprivkey1qqqscjyyr64jea849dfv9cukurqj2swx0m3rr4hr7sw955jy07tzgcde5ut",
            "e69e896ca10f5a77732769803cc2b5707f0ab9d4407afb5e4b4464b89769af14",
        ],
    ];

    for t in TEST_CASES {
        let keystore = Keystore::from(InMemKeystore::new_insecure_for_tests(0));
        let mut context = WalletContext::new_for_tests(keystore, None, None);
        KeyToolCommand::Import {
            alias: None,
            input_string: t[0].to_string(),
            key_scheme: SignatureScheme::ED25519,
            derivation_path: None,
        }
        .execute(&mut context)
        .await?;
        let kp = MySoKeyPair::decode(t[1]).unwrap();
        let addr = MySoAddress::from_str(t[2]).unwrap();
        assert_eq!(MySoAddress::from(&kp.public()), addr);
        assert!(context.config.keystore.addresses().contains(&addr));
    }
    Ok(())
}

#[test]
async fn test_mnemonics_secp256k1() -> Result<(), anyhow::Error> {
    // Test case matches with /mysten/myso/sdk/typescript/test/unit/cryptography/secp256k1-keypair.test.ts
    const TEST_CASES: [[&str; 3]; 3] = [
        [
            "film crazy soon outside stand loop subway crumble thrive popular green nuclear struggle pistol arm wife phrase warfare march wheat nephew ask sunny firm",
            "mysoprivkey1qyqr6yvxdqkh32ep4pk9caqvphmk9epn6rhkczcrhaeermsyvwsg783y9am",
            "9e8f732575cc5386f8df3c784cd3ed1b53ce538da79926b2ad54dcc1197d2532",
        ],
        [
            "require decline left thought grid priority false tiny gasp angle royal system attack beef setup reward aunt skill wasp tray vital bounce inflict level",
            "mysoprivkey1q8hexn5m2u36tx39ln5e22hfseadknp7d2qlkhe30ejy7fc6am5aqkqpqsj",
            "9fd5a804ed6b46d36949ff7434247f0fd594673973ece24aede6b86a7b5dae01",
        ],
        [
            "organ crash swim stick traffic remember army arctic mesh slice swear summer police vast chaos cradle squirrel hood useless evidence pet hub soap lake",
            "mysoprivkey1qxx6yf53jgxvsmccst8cuwnj0rx4k4uzvn9aalvag7ns0xf0g8j2x246jst",
            "60287d7c38dee783c2ab1077216124011774be6b0764d62bd05f32c88979d5c5",
        ],
    ];

    for t in TEST_CASES {
        let keystore = Keystore::from(InMemKeystore::new_insecure_for_tests(0));
        let mut context = WalletContext::new_for_tests(keystore, None, None);
        KeyToolCommand::Import {
            alias: None,
            input_string: t[0].to_string(),
            key_scheme: SignatureScheme::Secp256k1,
            derivation_path: None,
        }
        .execute(&mut context)
        .await?;
        let kp = MySoKeyPair::decode(t[1]).unwrap();
        let addr = MySoAddress::from_str(t[2]).unwrap();
        assert_eq!(MySoAddress::from(&kp.public()), addr);
        assert!(context.config.keystore.addresses().contains(&addr));
    }
    Ok(())
}

#[test]
async fn test_mnemonics_secp256r1() -> Result<(), anyhow::Error> {
    // Test case matches with /mysten/myso/sdk/typescript/test/unit/cryptography/secp256r1-keypair.test.ts
    const TEST_CASES: [[&str; 3]; 3] = [
        [
            "act wing dilemma glory episode region allow mad tourist humble muffin oblige",
            "mysoprivkey1qgj6vet4rstf2p00j860xctkg4fyqqq5hxgu4mm0eg60fq787ujnqs5wc8q",
            "0x4a822457f1970468d38dae8e63fb60eefdaa497d74d781f581ea2d137ec36f3a",
        ],
        [
            "flag rebel cabbage captain minimum purpose long already valley horn enrich salt",
            "mysoprivkey1qgmgr6dza8slgxn0rcxcy47xeas9l565cc5q440ngdzr575rc2356gzlq7a",
            "0xcd43ecb9dd32249ff5748f5e4d51855b01c9b1b8bbe7f8638bb8ab4cb463b920",
        ],
        [
            "area renew bar language pudding trial small host remind supreme cabbage era",
            "mysoprivkey1qt2gsye4dyn0lxey0ht6d5f2ada7ew9044a49y2f3mymy2uf0hr55jmfze3",
            "0x0d9047b7e7b698cc09c955ea97b0c68c2be7fb3aebeb59edcc84b1fb87e0f28e",
        ],
    ];

    for [mnemonics, sk, address] in TEST_CASES {
        let keystore = Keystore::from(InMemKeystore::new_insecure_for_tests(0));
        let mut context = WalletContext::new_for_tests(keystore, None, None);
        KeyToolCommand::Import {
            alias: None,
            input_string: mnemonics.to_string(),
            key_scheme: SignatureScheme::Secp256r1,
            derivation_path: None,
        }
        .execute(&mut context)
        .await?;

        let kp = MySoKeyPair::decode(sk).unwrap();
        let addr = MySoAddress::from_str(address).unwrap();
        assert_eq!(MySoAddress::from(&kp.public()), addr);
        assert!(context.config.keystore.addresses().contains(&addr));
    }

    Ok(())
}

#[test]
async fn test_mnemonics_mldsa65() -> Result<(), anyhow::Error> {
    // Test case matches with ts-sdks packages/myso/test/unit/cryptography/mldsa65-keypair.test.ts
    const TEST_CASES: [[&str; 3]; 3] = [
        [
            "act wing dilemma glory episode region allow mad tourist humble muffin oblige",
            "mysoprivkey1qlacvgltpmd02vd4vlhks6zr8qel6zvnam2urswgvvkterua0s0fq9cheps",
            "0x29218c76dd035aaa96bb644c7b615dd4ccdf435e99d829b194cf871880f7fc64",
        ],
        [
            "flag rebel cabbage captain minimum purpose long already valley horn enrich salt",
            "mysoprivkey1qlw2wdyshtttdqgux6x2pua52u8cuexkz292vdtjcrjh88my32g3zpemq2c",
            "0x57a6a56605b8417db10c0b1c4a06a9429ad40c289a5d845d2b467a6f41a19efb",
        ],
        [
            "area renew bar language pudding trial small host remind supreme cabbage era",
            "mysoprivkey1qa39eehld8cvmw80r0ssrtktmx90zxpvfgqjffewwrtcdlsg4fmdwygs4d6",
            "0x16acebbcfde380c5783cd9d409e4b92c0f0fac52012414f3b1e92520b2bacd3b",
        ],
    ];

    for [mnemonics, sk, address] in TEST_CASES {
        let keystore = Keystore::from(InMemKeystore::new_insecure_for_tests(0));
        let mut context = WalletContext::new_for_tests(keystore, None, None);
        KeyToolCommand::Import {
            alias: None,
            input_string: mnemonics.to_string(),
            key_scheme: SignatureScheme::MLDSA65,
            derivation_path: None,
        }
        .execute(&mut context)
        .await?;

        let kp = MySoKeyPair::decode(sk).unwrap();
        let addr = MySoAddress::from_str(address).unwrap();
        assert_eq!(MySoAddress::from(&kp.public()), addr);
        assert!(context.config.keystore.addresses().contains(&addr));
    }

    Ok(())
}

#[test]
async fn test_invalid_derivation_path() -> Result<(), anyhow::Error> {
    let keystore = Keystore::from(InMemKeystore::new_insecure_for_tests(0));
    let mut context = WalletContext::new_for_tests(keystore, None, None);
    assert!(
        KeyToolCommand::Import {
            alias: None,
            input_string: TEST_MNEMONIC.to_string(),
            key_scheme: SignatureScheme::ED25519,
            derivation_path: Some("m/44'/1'/0'/0/0".parse().unwrap()),
        }
        .execute(&mut context)
        .await
        .is_err()
    );

    assert!(
        KeyToolCommand::Import {
            alias: None,
            input_string: TEST_MNEMONIC.to_string(),
            key_scheme: SignatureScheme::ED25519,
            derivation_path: Some("m/0'/6976'/0'/0/0".parse().unwrap()),
        }
        .execute(&mut context)
        .await
        .is_err()
    );

    assert!(
        KeyToolCommand::Import {
            alias: None,
            input_string: TEST_MNEMONIC.to_string(),
            key_scheme: SignatureScheme::ED25519,
            derivation_path: Some("m/54'/6976'/0'/0/0".parse().unwrap()),
        }
        .execute(&mut context)
        .await
        .is_err()
    );

    assert!(
        KeyToolCommand::Import {
            alias: None,
            input_string: TEST_MNEMONIC.to_string(),
            key_scheme: SignatureScheme::Secp256k1,
            derivation_path: Some("m/54'/6976'/0'/0'/0'".parse().unwrap()),
        }
        .execute(&mut context)
        .await
        .is_err()
    );

    assert!(
        KeyToolCommand::Import {
            alias: None,
            input_string: TEST_MNEMONIC.to_string(),
            key_scheme: SignatureScheme::Secp256k1,
            derivation_path: Some("m/44'/6976'/0'/0/0".parse().unwrap()),
        }
        .execute(&mut context)
        .await
        .is_err()
    );

    // ML-DSA-65 takes purpose 94 and is hardened at every level.
    for path in ["m/44'/6976'/0'/0'/0'", "m/94'/6976'/0'/0/0"] {
        assert!(
            KeyToolCommand::Import {
                alias: None,
                input_string: TEST_MNEMONIC.to_string(),
                key_scheme: SignatureScheme::MLDSA65,
                derivation_path: Some(path.parse().unwrap()),
            }
            .execute(&mut context)
            .await
            .is_err()
        );
    }

    Ok(())
}

#[test]
async fn test_valid_derivation_path() -> Result<(), anyhow::Error> {
    let keystore = Keystore::from(InMemKeystore::new_insecure_for_tests(0));
    let mut context = WalletContext::new_for_tests(keystore, None, None);

    assert!(
        KeyToolCommand::Import {
            alias: None,
            input_string: TEST_MNEMONIC.to_string(),
            key_scheme: SignatureScheme::ED25519,
            derivation_path: Some("m/44'/6976'/0'/0'/0'".parse().unwrap()),
        }
        .execute(&mut context)
        .await
        .is_ok()
    );

    assert!(
        KeyToolCommand::Import {
            alias: None,
            input_string: TEST_MNEMONIC.to_string(),
            key_scheme: SignatureScheme::ED25519,
            derivation_path: Some("m/44'/6976'/0'/0'/1'".parse().unwrap()),
        }
        .execute(&mut context)
        .await
        .is_ok()
    );

    assert!(
        KeyToolCommand::Import {
            alias: None,
            input_string: TEST_MNEMONIC.to_string(),
            key_scheme: SignatureScheme::ED25519,
            derivation_path: Some("m/44'/6976'/1'/0'/1'".parse().unwrap()),
        }
        .execute(&mut context)
        .await
        .is_ok()
    );

    assert!(
        KeyToolCommand::Import {
            alias: None,
            input_string: TEST_MNEMONIC.to_string(),
            key_scheme: SignatureScheme::Secp256k1,
            derivation_path: Some("m/54'/6976'/0'/0/1".parse().unwrap()),
        }
        .execute(&mut context)
        .await
        .is_ok()
    );

    assert!(
        KeyToolCommand::Import {
            alias: None,
            input_string: TEST_MNEMONIC.to_string(),
            key_scheme: SignatureScheme::Secp256k1,
            derivation_path: Some("m/54'/6976'/1'/0/1".parse().unwrap()),
        }
        .execute(&mut context)
        .await
        .is_ok()
    );
    Ok(())
}

#[test]
async fn test_keytool_generate_mldsa65() -> Result<(), anyhow::Error> {
    let keystore = Keystore::from(InMemKeystore::new_insecure_for_tests(0));
    let mut context = WalletContext::new_for_tests(keystore, None, None);
    for derivation_path in [None, Some("m/94'/6976'/1'/0'/0'".parse().unwrap())] {
        KeyToolCommand::Generate {
            key_scheme: SignatureScheme::MLDSA65,
            derivation_path,
            word_length: None,
        }
        .execute(&mut context)
        .await?;
    }
    Ok(())
}

#[test]
async fn test_keytool_bls12381() -> Result<(), anyhow::Error> {
    let keystore = Keystore::from(InMemKeystore::new_insecure_for_tests(0));
    let mut context = WalletContext::new_for_tests(keystore, None, None);
    KeyToolCommand::Generate {
        key_scheme: SignatureScheme::BLS12381,
        derivation_path: None,
        word_length: None,
    }
    .execute(&mut context)
    .await?;
    Ok(())
}

#[test]
async fn test_sign_command() -> Result<(), anyhow::Error> {
    // Add a keypair
    let keystore = Keystore::from(InMemKeystore::new_insecure_for_tests(1));
    let mut context = WalletContext::new_for_tests(keystore, None, None);
    let binding = context.config.keystore.addresses();
    let sender = binding.first().unwrap();
    let alias = context.config.keystore.get_alias(sender).unwrap();

    // Create a dummy TransactionData
    let gas = (
        ObjectID::random(),
        SequenceNumber::new(),
        ObjectDigest::random(),
    );
    let gas_price = 1;
    let tx_data = TransactionData::new_pay_myso(
        *sender,
        vec![gas],
        vec![MySoAddress::random_for_testing_only()],
        vec![10000],
        gas,
        gas_price * TEST_ONLY_GAS_UNIT_FOR_TRANSFER,
        gas_price,
    )
    .unwrap();

    // Sign an intent message for the transaction data and a passed-in intent with scope as PersonalMessage.
    KeyToolCommand::Sign {
        address: KeyIdentity::Address(*sender),
        data: Base64::encode(bcs::to_bytes(&tx_data)?),
        intent: Some(Intent::myso_app(IntentScope::PersonalMessage)),
    }
    .execute(&mut context)
    .await?;

    // Sign an intent message for the transaction data without intent passed in, so default is used.
    KeyToolCommand::Sign {
        address: KeyIdentity::Address(*sender),
        data: Base64::encode(bcs::to_bytes(&tx_data)?),
        intent: None,
    }
    .execute(&mut context)
    .await?;

    // Sign an intent message for the transaction data without intent passed in, so default is used.
    // Use alias for signing instead of the address
    KeyToolCommand::Sign {
        address: KeyIdentity::Alias(alias),
        data: Base64::encode(bcs::to_bytes(&tx_data)?),
        intent: None,
    }
    .execute(&mut context)
    .await?;
    Ok(())
}

#[tokio::test]
async fn keytool_list_abbreviates_mldsa65_keys_only() {
    let mldsa = Key::from(&MySoKeyPair::decode(MLDSA65_TEST_MYSOPRIVKEY).unwrap());
    let ed25519_kp = MySoKeyPair::Ed25519(get_key_pair().1);
    let full_mldsa = mldsa.public_base64_key.clone();
    let full_ed25519 = Key::from(&ed25519_kp).public_base64_key.clone();

    let shown = format!(
        "{}",
        CommandOutput::List(vec![mldsa, Key::from(&ed25519_kp)])
    );
    assert!(!shown.contains(&full_mldsa));
    assert!(shown.contains("add --json for the full key"));
    assert!(shown.contains(&full_ed25519));

    // Without an ML-DSA-65 key the table is untouched.
    let shown = format!("{}", CommandOutput::List(vec![Key::from(&ed25519_kp)]));
    assert!(shown.contains(&full_ed25519));
    assert!(!shown.contains("add --json for the full key"));
}

#[test]
async fn keytool_abbreviates_mldsa65_signatures_and_multisig_keys() -> Result<(), anyhow::Error> {
    let mut keystore = Keystore::from(InMemKeystore::new_insecure_for_tests(1));
    let mldsa = MySoKeyPair::decode(MLDSA65_TEST_MYSOPRIVKEY).unwrap();
    let mldsa_pk = mldsa.public();
    keystore.import(None, mldsa).await?;
    let mut context = WalletContext::new_for_tests(keystore, None, None);
    let ed25519 = *context.config.keystore.addresses().first().unwrap();
    let ed25519_pk = context.config.keystore.export(&ed25519)?.public();
    let hint = "add --json for the full signature";

    let tx_data = TransactionData::new_pay_myso(
        ed25519,
        vec![],
        vec![MySoAddress::ZERO],
        vec![1],
        (ObjectID::ZERO, SequenceNumber::new(), ObjectDigest::MIN),
        TEST_ONLY_GAS_UNIT_FOR_TRANSFER,
        1,
    )
    .unwrap();
    let mut sign = async |address: MySoAddress| {
        let output = KeyToolCommand::Sign {
            address: KeyIdentity::Address(address),
            data: Base64::encode(bcs::to_bytes(&tx_data).unwrap()),
            intent: None,
        }
        .execute(&mut context)
        .await
        .unwrap();
        let CommandOutput::Sign(data) = &output else {
            panic!("expected a signature");
        };
        (data.myso_signature.clone(), format!("{output}"))
    };

    let (ed25519_sig, shown) = sign(ed25519).await;
    assert!(shown.contains(&ed25519_sig));
    assert!(!shown.contains(hint));
    let (mldsa_sig, shown) = sign(MySoAddress::from(&mldsa_pk)).await;
    assert!(!shown.contains(&mldsa_sig[..64]));
    assert!(shown.contains(hint));

    // A multisig with an ML-DSA-65 member: the address, the combined signature and its parts.
    let (pks, weights) = (vec![mldsa_pk.clone(), ed25519_pk.clone()], vec![1, 1]);
    let shown = format!(
        "{}",
        KeyToolCommand::MultiSigAddress {
            threshold: 2,
            pks: pks.clone(),
            weights: weights.clone(),
        }
        .execute(&mut context)
        .await?
    );
    assert!(!shown.contains(&mldsa_pk.encode_base64()));
    assert!(shown.contains("add --json for the full key"));
    assert!(shown.contains(&ed25519_pk.encode_base64()));

    let combined = KeyToolCommand::MultiSigCombinePartialSig {
        sigs: vec![
            GenericSignature::decode_base64(&mldsa_sig).unwrap(),
            GenericSignature::decode_base64(&ed25519_sig).unwrap(),
        ],
        pks,
        weights,
        threshold: 2,
    }
    .execute(&mut context)
    .await?;
    let CommandOutput::MultiSigCombinePartialSig(data) = &combined else {
        panic!("expected a multisig");
    };
    let GenericSignature::MultiSig(multisig) = data.multisig_parsed.clone() else {
        panic!("expected a multisig");
    };
    let ed25519_part = Base64::encode(multisig.get_sigs()[1].as_ref());
    let shown = format!("{combined}");
    assert!(!shown.contains(&data.multisig_serialized));
    assert!(shown.contains(hint));

    let shown = format!(
        "{}",
        KeyToolCommand::DecodeMultiSig {
            multisig,
            tx_bytes: None,
            cur_epoch: 0,
        }
        .execute(&mut context)
        .await?
    );
    assert!(!shown.contains(&mldsa_pk.encode_base64()));
    assert!(shown.contains(hint));
    // The Ed25519 member keeps its full key and signature.
    assert!(shown.contains(&ed25519_pk.encode_base64()));
    assert!(shown.contains(&ed25519_part));
    Ok(())
}

fn pay_myso_from(sender: MySoAddress) -> TransactionData {
    let gas = (
        ObjectID::random(),
        SequenceNumber::new(),
        ObjectDigest::random(),
    );
    TransactionData::new_pay_myso(
        sender,
        vec![gas],
        vec![MySoAddress::random_for_testing_only()],
        vec![10000],
        gas,
        TEST_ONLY_GAS_UNIT_FOR_TRANSFER,
        1,
    )
    .unwrap()
}

// Keytool verifies offline with `VerifyParams::default()`, so that has to accept
// ML-DSA-65.
#[tokio::test]
async fn keytool_verifies_mldsa65_offline() -> Result<(), anyhow::Error> {
    let kp = MySoKeyPair::decode(MLDSA65_TEST_MYSOPRIVKEY).unwrap();
    let keystore = Keystore::from(InMemKeystore::new_insecure_for_tests(0));
    let mut context = WalletContext::new_for_tests(keystore, None, None);

    let tx_data = pay_myso_from((&kp.public()).into());
    let sig = Signature::new_secure(
        &IntentMessage::new(Intent::myso_transaction(), tx_data.clone()),
        &kp,
    );
    let out = KeyToolCommand::DecodeOrVerifyTx {
        tx_bytes: Base64::encode(bcs::to_bytes(&tx_data)?),
        sig: Some(GenericSignature::Signature(sig)),
        cur_epoch: 0,
    }
    .execute(&mut context)
    .await?;
    match out {
        CommandOutput::DecodeOrVerifyTx(o) => o.result.expect("a signature was passed")?,
        other => panic!("unexpected output {other}"),
    }

    // (members, threshold, signers): ML-DSA-65 alone, both schemes signing, and a
    // mixed committee where only the Ed25519 member signs.
    let ed = MySoKeyPair::Ed25519(get_key_pair().1);
    let cases = [
        (vec![&kp], 1, vec![&kp]),
        (vec![&kp, &ed], 2, vec![&kp, &ed]),
        (vec![&kp, &ed], 1, vec![&ed]),
    ];
    for (members, threshold, signers) in cases {
        let pks = members.iter().map(|k| k.public()).collect();
        let multisig_pk = MultiSigPublicKey::new(pks, vec![1; members.len()], threshold)?;
        let tx_data = pay_myso_from((&multisig_pk).into());
        let msg = IntentMessage::new(Intent::myso_transaction(), tx_data.clone());
        let sigs = signers
            .iter()
            .map(|k| Signature::new_secure(&msg, *k).into())
            .collect();
        let multisig = MultiSig::combine(sigs, multisig_pk)?;
        let res = decode_multisig(&mut context, multisig, &tx_data).await?;
        assert_eq!(res, "OK");
    }
    Ok(())
}

async fn decode_multisig(
    context: &mut WalletContext,
    multisig: MultiSig,
    tx_data: &TransactionData,
) -> Result<String, anyhow::Error> {
    let out = KeyToolCommand::DecodeMultiSig {
        multisig,
        tx_bytes: Some(Base64::encode(bcs::to_bytes(tx_data)?)),
        cur_epoch: 0,
    }
    .execute(context)
    .await?;
    match out {
        CommandOutput::DecodeMultiSig(o) => Ok(o.sig_verify_result),
        other => panic!("unexpected output {other}"),
    }
}

// A valid multisig says nothing about a transaction that does not need its signature.
#[tokio::test]
async fn keytool_decode_multisig_checks_the_signer() -> Result<(), anyhow::Error> {
    let kp = MySoKeyPair::Ed25519(get_key_pair().1);
    let multisig_pk = MultiSigPublicKey::new(vec![kp.public()], vec![1], 1)?;
    let keystore = Keystore::from(InMemKeystore::new_insecure_for_tests(0));
    let mut context = WalletContext::new_for_tests(keystore, None, None);
    let sign = |tx_data: &TransactionData| {
        let msg = IntentMessage::new(Intent::myso_transaction(), tx_data.clone());
        let sig = Signature::new_secure(&msg, &kp).into();
        MultiSig::combine(vec![sig], multisig_pk.clone())
    };

    // Someone else's transaction: the signature verifies, but the multisig is not a signer.
    let other = MySoAddress::random_for_testing_only();
    let tx_data = pay_myso_from(other);
    let res = decode_multisig(&mut context, sign(&tx_data)?, &tx_data).await?;
    assert!(res.contains("is not the sender or gas owner"), "{res}");

    // As the gas owner of a sponsored transaction it is a required signer.
    let gas = (
        ObjectID::random(),
        SequenceNumber::new(),
        ObjectDigest::random(),
    );
    let tx_data = TransactionData::new_transfer_myso_allow_sponsor(
        MySoAddress::random_for_testing_only(),
        other,
        None,
        gas,
        TEST_ONLY_GAS_UNIT_FOR_TRANSFER,
        1,
        (&multisig_pk).into(),
    );
    let res = decode_multisig(&mut context, sign(&tx_data)?, &tx_data).await?;
    assert_eq!(res, "OK");
    Ok(())
}
