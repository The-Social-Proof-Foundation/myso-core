// Copyright (c) Mysten Labs, Inc.
// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::str::FromStr;

use fastcrypto::hash::HashFunction;
use fastcrypto::traits::EncodeDecodeBase64;
use myso_keys::key_derive::generate_new_key;
use tempfile::TempDir;

use myso_keys::keystore::{
    ALIASES_FILE_EXTENSION, AccountKeystore, Alias, FileBasedKeystore, GenerateOptions,
    GeneratedKey, InMemKeystore, Keystore,
};
use myso_types::crypto::{DefaultHash, MySoSignatureInner, SignatureScheme};
use myso_types::{
    base_types::{MYSO_ADDRESS_LENGTH, MySoAddress},
    crypto::Ed25519MySoSignature,
};

#[tokio::test]
async fn alias_exists_test() {
    let temp_dir = TempDir::new().unwrap();
    let keystore_path = temp_dir.path().join("myso.keystore");
    let mut keystore = Keystore::from(FileBasedKeystore::load_or_create(&keystore_path).unwrap());
    keystore
        .generate(
            Some("my_alias_test".to_string()),
            GenerateOptions::default(),
        )
        .await
        .unwrap();
    let aliases = alias_names(keystore.aliases());
    assert_eq!(1, aliases.len());
    assert_eq!(vec!["my_alias_test"], aliases);
    assert!(!aliases.contains(&"alias_does_not_exist"));
}

#[tokio::test]
async fn create_alias_keystore_file_test() {
    let temp_dir = TempDir::new().unwrap();
    let mut keystore_path = temp_dir.path().join("myso.keystore");
    let mut keystore = Keystore::from(FileBasedKeystore::load_or_create(&keystore_path).unwrap());
    keystore
        .generate(None, GenerateOptions::default())
        .await
        .unwrap();

    keystore_path.set_extension(ALIASES_FILE_EXTENSION);
    assert!(keystore_path.exists());

    keystore_path = temp_dir.path().join("myfile.keystore");
    let mut keystore = Keystore::from(FileBasedKeystore::load_or_create(&keystore_path).unwrap());
    keystore
        .generate(None, GenerateOptions::default())
        .await
        .unwrap();

    keystore_path.set_extension(ALIASES_FILE_EXTENSION);
    assert!(keystore_path.exists());
}

#[tokio::test]
async fn check_reading_aliases_file_correctly() {
    // when reading the alias file containing alias + public key base 64,
    // make sure the addresses are correctly converted back from pk

    let temp_dir = TempDir::new().unwrap();
    let mut keystore_path = temp_dir.path().join("myso.keystore");
    let keystore_path_keep = temp_dir.path().join("myso.keystore");
    let mut keystore = Keystore::from(FileBasedKeystore::load_or_create(&keystore_path).unwrap());
    let GeneratedKey { address, .. } = keystore
        .generate(None, GenerateOptions::default())
        .await
        .unwrap();
    keystore_path.set_extension(ALIASES_FILE_EXTENSION);
    assert!(keystore_path.exists());

    let new_keystore =
        Keystore::from(FileBasedKeystore::load_or_create(&keystore_path_keep).unwrap());
    let addresses = new_keystore.addresses_with_alias();
    assert_eq!(address, *addresses.first().unwrap().0)
}

#[tokio::test]
async fn create_alias_if_not_exists_test() {
    let temp_dir = TempDir::new().unwrap();
    let keystore_path = temp_dir.path().join("myso.keystore");
    let mut keystore = Keystore::from(FileBasedKeystore::load_or_create(&keystore_path).unwrap());

    let alias = Some("my_alias_test".to_string());
    keystore
        .generate(alias.clone(), GenerateOptions::default())
        .await
        .unwrap();
    // test error first
    let create_alias_result = keystore.create_alias(alias);
    assert!(create_alias_result.is_err());
    // test expected result
    let create_alias_result = keystore.create_alias(Some("test".to_string()));
    assert_eq!("test".to_string(), create_alias_result.unwrap());
    assert!(keystore.create_alias(Some("_test".to_string())).is_err());
    assert!(keystore.create_alias(Some("-A".to_string())).is_err());
    assert!(keystore.create_alias(Some("1A".to_string())).is_err());
    assert!(keystore.create_alias(Some("&&AA".to_string())).is_err());
}

#[test]
fn keystore_no_aliases() {
    // this tests if when calling FileBasedKeystore::load_or_create(, it creates a
    // myso.aliases file with the existing address in the myso.keystore,
    // and a new alias for it.
    // This idea is to test the correct conversion
    // from the old type (which only contains keys and an optional path)
    // to the new type which contains keys and aliases (and an optional path), and if it creates the aliases file.

    let temp_dir = TempDir::new().unwrap();
    let mut keystore_path = temp_dir.path().join("myso.keystore");
    let (_, keypair, _, _) = generate_new_key(SignatureScheme::ED25519, None, None).unwrap();
    let private_keys = vec![keypair.encode_base64()];
    let keystore_data = serde_json::to_string_pretty(&private_keys).unwrap();
    fs::write(&keystore_path, keystore_data).unwrap();

    let keystore = Keystore::from(FileBasedKeystore::load_or_create(&keystore_path).unwrap());
    keystore_path.set_extension(ALIASES_FILE_EXTENSION);
    assert!(keystore_path.exists());
    assert_eq!(1, keystore.aliases().len());
}

#[tokio::test]
async fn update_alias_test() {
    let temp_dir = TempDir::new().unwrap();
    let keystore_path = temp_dir.path().join("myso.keystore");
    let mut keystore = Keystore::from(FileBasedKeystore::load_or_create(&keystore_path).unwrap());

    keystore
        .generate(
            Some("my_alias_test".to_string()),
            GenerateOptions::default(),
        )
        .await
        .unwrap();

    let aliases = alias_names(keystore.aliases());
    assert_eq!(1, aliases.len());
    assert_eq!(vec!["my_alias_test"], aliases);

    // read the alias file again and check if it was saved
    let keystore1 = Keystore::from(FileBasedKeystore::load_or_create(&keystore_path).unwrap());
    let aliases1 = alias_names(keystore1.aliases());
    assert_eq!(vec!["my_alias_test"], aliases1);

    let update = keystore.update_alias("alias_does_not_exist", None).await;
    assert!(update.is_err());

    let _ = keystore
        .update_alias("my_alias_test", Some("new_alias"))
        .await;
    let aliases = alias_names(keystore.aliases());
    assert_eq!(vec!["new_alias"], aliases);

    // check that it errors on empty alias
    assert!(keystore.update_alias("new_alias", Some(" ")).await.is_err());
    assert!(
        keystore
            .update_alias("new_alias", Some("   "))
            .await
            .is_err()
    );
    // check that alias is trimmed
    assert!(
        keystore
            .update_alias("new_alias", Some("  o "))
            .await
            .is_ok()
    );
    assert_eq!(vec!["o"], alias_names(keystore.aliases()));
    // check the regex works and new alias can be only [A-Za-z][A-Za-z0-9-_]*
    assert!(keystore.update_alias("o", Some("_alias")).await.is_err());
    assert!(keystore.update_alias("o", Some("-alias")).await.is_err());
    assert!(keystore.update_alias("o", Some("123")).await.is_err());

    let update = keystore.update_alias("o", None).await.unwrap();
    let aliases = alias_names(keystore.aliases());
    assert_eq!(vec![&update], aliases);

    // check that updating alias does not allow duplicates
    keystore
        .generate(
            Some("my_alias_test".to_string()),
            GenerateOptions::default(),
        )
        .await
        .unwrap();

    assert!(
        keystore
            .update_alias("my_alias_test", Some(&update))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn update_alias_in_memory_test() {
    let mut keystore = Keystore::InMem(InMemKeystore::new_insecure_for_tests(0));
    keystore
        .generate(
            Some("my_alias_test".to_string()),
            GenerateOptions::default(),
        )
        .await
        .unwrap();
    let aliases = alias_names(keystore.aliases());
    assert_eq!(1, aliases.len());
    assert_eq!(vec!["my_alias_test"], aliases);

    let update = keystore.update_alias("alias_does_not_exist", None).await;
    assert!(update.is_err());

    let _ = keystore
        .update_alias("my_alias_test", Some("new_alias"))
        .await;
    let aliases = alias_names(keystore.aliases());
    assert_eq!(vec!["new_alias"], aliases);

    let update = keystore.update_alias("new_alias", None).await.unwrap();
    let aliases = alias_names(keystore.aliases());
    assert_eq!(vec![&update], aliases);
}

#[tokio::test]
async fn mnemonic_test() {
    let temp_dir = TempDir::new().unwrap();
    let (address, _keypair, scheme, phrase) =
        generate_new_key(SignatureScheme::ED25519, None, None).unwrap();

    let keystore_path_2 = temp_dir.path().join("myso2.keystore");
    let mut keystore2 =
        Keystore::from(FileBasedKeystore::load_or_create(&keystore_path_2).unwrap());
    let imported_address = keystore2
        .import_from_mnemonic(&phrase, SignatureScheme::ED25519, None, None)
        .await
        .unwrap();
    assert_eq!(scheme.flag(), Ed25519MySoSignature::SCHEME.flag());
    assert_eq!(address, imported_address);
}

/// This test confirms rust's implementation of mnemonic is the same with the MySo Wallet
#[tokio::test]
async fn myso_wallet_address_mnemonic_test() -> Result<(), anyhow::Error> {
    let phrase = "result crisp session latin must fruit genuine question prevent start coconut brave speak student dismiss";
    let expected_address = MySoAddress::from_str(
        "0xe1fd71888a01212e3191e47a461b86b13f574ad229fb2505f01a8bd48cf2439b",
    )?;

    let temp_dir = TempDir::new().unwrap();
    let keystore_path = temp_dir.path().join("myso.keystore");
    let mut keystore = Keystore::from(FileBasedKeystore::load_or_create(&keystore_path).unwrap());

    keystore
        .import_from_mnemonic(phrase, SignatureScheme::ED25519, None, None)
        .await
        .unwrap();

    let pubkey = keystore.entries()[0].clone();
    assert_eq!(pubkey.flag(), Ed25519MySoSignature::SCHEME.flag());

    let mut hasher = DefaultHash::default();
    hasher.update([pubkey.flag()]);
    hasher.update(pubkey);
    let g_arr = hasher.finalize();
    let mut res = [0u8; MYSO_ADDRESS_LENGTH];
    res.copy_from_slice(&AsRef::<[u8]>::as_ref(&g_arr)[..MYSO_ADDRESS_LENGTH]);
    let address = MySoAddress::try_from(res.as_slice())?;

    assert_eq!(expected_address, address);

    Ok(())
}

#[test]
fn keystore_display_test() -> Result<(), anyhow::Error> {
    let temp_dir = TempDir::new().unwrap();
    let keystore_path = temp_dir.path().join("myso.keystore");
    let keystore = Keystore::from(FileBasedKeystore::load_or_create(&keystore_path).unwrap());
    assert!(keystore.to_string().contains("myso.keystore"));
    assert!(!keystore.to_string().contains("keys:"));
    Ok(())
}

#[tokio::test]
async fn get_alias_by_address_test() {
    let temp_dir = TempDir::new().unwrap();
    let keystore_path = temp_dir.path().join("myso.keystore");
    let mut keystore = Keystore::from(FileBasedKeystore::load_or_create(&keystore_path).unwrap());
    let alias = "my_alias_test".to_string();
    let keypair = keystore
        .generate(Some(alias.clone()), GenerateOptions::default())
        .await
        .unwrap();
    assert_eq!(alias, keystore.get_alias(&keypair.address).unwrap());

    // Test getting an alias of an address that is not in keystore
    let address = generate_new_key(SignatureScheme::ED25519, None, None).unwrap();
    assert!(keystore.get_alias(&address.0).is_err())
}

#[tokio::test]
async fn remove_key_test() {
    let temp_dir = TempDir::new().unwrap();
    let keystore_path = temp_dir.path().join("myso.keystore");
    let mut keystore = Keystore::from(FileBasedKeystore::load_or_create(&keystore_path).unwrap());

    let GeneratedKey { address, .. } = keystore
        .generate(Some("test_key".to_string()), GenerateOptions::default())
        .await
        .unwrap();

    let mut aliases_path = keystore_path.clone();
    aliases_path.set_extension(ALIASES_FILE_EXTENSION);

    let aliases_content = fs::read_to_string(&aliases_path).unwrap();
    assert!(aliases_content.contains("test_key"));

    keystore.remove(address).await.unwrap();

    // Verify alias is removed from file
    let aliases_content = fs::read_to_string(&aliases_path).unwrap();
    assert!(!aliases_content.contains("test_key"));
}

fn alias_names(aliases: Vec<&Alias>) -> Vec<&str> {
    aliases
        .into_iter()
        .map(|alias| alias.alias.as_str())
        .collect()
}

#[cfg(unix)]
#[tokio::test]
async fn keystore_file_permissions_test() {
    use std::os::unix::fs::PermissionsExt;

    let temp_dir = TempDir::new().unwrap();
    let keystore_path = temp_dir.path().join("myso.keystore");

    let mut keystore = Keystore::from(FileBasedKeystore::load_or_create(&keystore_path).unwrap());
    keystore
        .generate(None, GenerateOptions::Default)
        .await
        .unwrap();

    let metadata = fs::metadata(&keystore_path).unwrap();
    let mode = metadata.permissions().mode();
    assert_eq!(
        mode & 0o777,
        0o600,
        "Keystore file should have 0o600 permissions"
    );

    keystore
        .generate(None, GenerateOptions::Default)
        .await
        .unwrap();

    let metadata_after = fs::metadata(&keystore_path).unwrap();
    let mode_after = metadata_after.permissions().mode();
    assert_eq!(
        mode_after & 0o777,
        0o600,
        "Keystore file permissions should remain 0o600 after operations"
    );
}

/// ML-DSA-65 derivation at the default path m/94'/6976'/0'/0'/0'. The vectors
/// are shared with the TypeScript SDK's mldsa65-keypair tests.
#[tokio::test]
async fn mldsa65_mnemonic_derivation() -> Result<(), anyhow::Error> {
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

    for [mnemonic, mysoprivkey, address] in TEST_CASES {
        let mut keystore = Keystore::from(InMemKeystore::new_insecure_for_tests(0));
        let derived = keystore
            .import_from_mnemonic(mnemonic, SignatureScheme::MLDSA65, None, None)
            .await?;
        assert_eq!(derived, MySoAddress::from_str(address)?);
        assert_eq!(keystore.export(&derived)?.encode().unwrap(), mysoprivkey);

        // Explicit default path gives the same key; a sibling account does not.
        let mut explicit = Keystore::from(InMemKeystore::new_insecure_for_tests(0));
        let same = explicit
            .import_from_mnemonic(
                mnemonic,
                SignatureScheme::MLDSA65,
                Some("m/94'/6976'/0'/0'/0'".parse().unwrap()),
                None,
            )
            .await?;
        assert_eq!(same, derived);
        let sibling = explicit
            .import_from_mnemonic(
                mnemonic,
                SignatureScheme::MLDSA65,
                Some("m/94'/6976'/1'/0'/0'".parse().unwrap()),
                None,
            )
            .await?;
        assert_ne!(sibling, derived);
    }

    // Wrong purpose, and an unhardened level, are both rejected.
    let mut keystore = Keystore::from(InMemKeystore::new_insecure_for_tests(0));
    for path in ["m/44'/6976'/0'/0'/0'", "m/94'/6976'/0'/0/0"] {
        assert!(
            keystore
                .import_from_mnemonic(
                    TEST_CASES[0][0],
                    SignatureScheme::MLDSA65,
                    Some(path.parse().unwrap()),
                    None,
                )
                .await
                .is_err()
        );
    }

    Ok(())
}

/// Cross-implementation check against the shared social-account vectors. The same JSON is
/// tested by myso-ts-sdks, myso-swift-kit, the salt service, the relayer and mls. Every derived
/// key and address must match byte for byte, and every signature in it verifies here whichever
/// implementation produced it (`producer`: rust, ts or swift).
#[test]
fn pq_social_account_vectors() {
    use fastcrypto::encoding::{Base64, Encoding};
    use fastcrypto::traits::{ToFromBytes, VerifyingKey};
    use fastcrypto_pq::mldsa65::{MLDSA65PublicKey, MLDSA65Signature};
    use fastcrypto_zkp::zk_login_utils::Bn254FrElement;
    use myso_keys::key_derive::derive_key_pair_from_path;
    use myso_types::crypto::{PublicKey, ZkLoginPublicIdentifier};
    use myso_types::multisig::MultiSigPublicKey;
    use myso_types::signature::{GenericSignature, VerifyParams};
    use myso_types::signature_verification::VerifiedDigestCache;
    use myso_types::transaction::TransactionData;
    use shared_crypto::intent::{Intent, IntentMessage};
    use std::collections::BTreeSet;
    use std::sync::Arc;

    let vectors: serde_json::Value =
        serde_json::from_str(include_str!("data/pq-social-account-vectors.json")).unwrap();
    let str_of = |v: &serde_json::Value, key: &str| v[key].as_str().unwrap().to_string();
    let derive = |mnemonic: &str, path: &str, scheme: SignatureScheme| {
        let mnemonic = bip39::Mnemonic::from_phrase(mnemonic, bip39::Language::English).unwrap();
        derive_key_pair_from_path(
            bip39::Seed::new(&mnemonic, "").as_bytes(),
            Some(path.parse().unwrap()),
            &scheme,
        )
        .unwrap()
    };

    let phrase = &vectors["phrase"];
    let (address, keypair) = derive(
        &str_of(phrase, "mnemonic"),
        &str_of(phrase, "derivationPath"),
        SignatureScheme::MLDSA65,
    );
    let phrase_pk = keypair.public();
    assert_eq!(
        hex::encode(&keypair.to_bytes()[1..]),
        str_of(phrase, "seedHex")
    );
    assert_eq!(
        hex::encode(phrase_pk.as_ref()),
        str_of(phrase, "publicKeyHex")
    );
    assert_eq!(address.to_string(), str_of(phrase, "address"));

    let accounts = vectors["accounts"].as_array().unwrap();
    for account in accounts {
        let iss = str_of(account, "iss");
        let seed = Bn254FrElement::from_str(&str_of(account, "addressSeed")).unwrap();
        let zk = PublicKey::ZkLogin(ZkLoginPublicIdentifier::new(&iss, &seed).unwrap());
        let multisig_pk =
            MultiSigPublicKey::new(vec![zk, phrase_pk.clone()], vec![1, 1], 1).unwrap();
        assert_eq!(
            MySoAddress::from(&multisig_pk).to_string(),
            str_of(account, "address"),
            "{iss}"
        );
        assert_eq!(
            hex::encode(bcs::to_bytes(&multisig_pk).unwrap()),
            str_of(account, "multisigPublicKeyHex"),
            "{iss}"
        );
    }

    // ML-DSA-65 at the default and sibling paths, and the Ed25519 key private balances and
    // message backup derive from the same phrase.
    let mnemonics = vectors["mnemonics"].as_array().unwrap();
    assert!(mnemonics.len() >= 3);
    for entry in mnemonics {
        let mnemonic = str_of(entry, "mnemonic");
        let keys = entry["mldsa65"].as_array().unwrap();
        assert!(keys.len() >= 3, "{mnemonic}");
        for key in keys {
            let path = str_of(key, "path");
            let (address, keypair) = derive(&mnemonic, &path, SignatureScheme::MLDSA65);
            assert_eq!(
                hex::encode(&keypair.to_bytes()[1..]),
                str_of(key, "seedHex"),
                "{path}"
            );
            assert_eq!(
                hex::encode(keypair.public().as_ref()),
                str_of(key, "publicKeyHex"),
                "{path}"
            );
            assert_eq!(address.to_string(), str_of(key, "address"), "{path}");
        }
        let ed = &entry["privateKeysSeed"];
        let (address, keypair) = derive(&mnemonic, &str_of(ed, "path"), SignatureScheme::ED25519);
        assert_eq!(
            hex::encode(&keypair.to_bytes()[1..]),
            str_of(ed, "privateKeyHex")
        );
        assert_eq!(
            hex::encode(keypair.public().as_ref()),
            str_of(ed, "publicKeyHex")
        );
        assert_eq!(address.to_string(), str_of(ed, "address"));
    }

    // Raw FIPS 204 signatures (empty context) over a fixed message.
    let mut producers = BTreeSet::new();
    for entry in vectors["messageSignatures"].as_array().unwrap() {
        let producer = str_of(entry, "producer");
        let pk = MLDSA65PublicKey::from_bytes(&hex::decode(str_of(entry, "publicKeyHex")).unwrap())
            .unwrap();
        let sig =
            MLDSA65Signature::from_bytes(&hex::decode(str_of(entry, "signatureHex")).unwrap())
                .unwrap();
        let message = hex::decode(str_of(entry, "messageHex")).unwrap();
        pk.verify(&message, &sig)
            .unwrap_or_else(|e| panic!("{producer} message signature: {e}"));
        let mut tampered = message.clone();
        tampered[0] ^= 1;
        assert!(pk.verify(&tampered, &sig).is_err(), "{producer}");
        producers.insert(producer);
    }

    // Social-account transactions signed by the ML-DSA-65 member, as the chain verifies them.
    for entry in vectors["transactionSignatures"].as_array().unwrap() {
        let producer = str_of(entry, "producer");
        let sender = str_of(entry, "sender");
        let account = &accounts[entry["account"].as_u64().unwrap() as usize];
        assert_eq!(sender, str_of(account, "address"), "{producer}");
        let data: TransactionData =
            bcs::from_bytes(&Base64::decode(&str_of(entry, "transactionDataBase64")).unwrap())
                .unwrap();
        let sig = GenericSignature::from_bytes(
            &Base64::decode(&str_of(entry, "signatureBase64")).unwrap(),
        )
        .unwrap();
        sig.verify_authenticator(
            &IntentMessage::new(Intent::myso_transaction(), data),
            MySoAddress::from_str(&sender).unwrap(),
            0,
            &VerifyParams::default().with_require_pq_authorization(true),
            Arc::new(VerifiedDigestCache::new_empty()),
        )
        .unwrap_or_else(|e| panic!("{producer} transaction signature: {e}"));
        producers.insert(producer);
    }

    for producer in &producers {
        assert!(
            ["rust", "ts", "swift"].contains(&producer.as_str()),
            "{producer}"
        );
    }
    assert!(
        producers.contains("ts"),
        "no TypeScript-made signature to cross-check"
    );
}

/// Adds Rust-made signatures (`producer: "rust"`) to the shared vectors, replacing any earlier
/// ones. ML-DSA-65 signing is randomized, so they are generated once and then pinned. Run after
/// changing the vectors, then copy the file to the other repos:
/// `cargo test -p myso-keys --test tests -- --ignored write_rust_signature_vectors`
#[test]
#[ignore]
fn write_rust_signature_vectors() {
    use fastcrypto::encoding::{Base64, Encoding};
    use fastcrypto::traits::Signer;
    use fastcrypto_pq::mldsa65::MLDSA65Signature;
    use myso_keys::key_derive::derive_key_pair_from_path;
    use myso_types::crypto::{MySoKeyPair, Signature};
    use myso_types::multisig::{MultiSig, MultiSigPublicKey};
    use myso_types::signature::GenericSignature;
    use myso_types::transaction::TransactionData;
    use shared_crypto::intent::{Intent, IntentMessage};

    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/data/pq-social-account-vectors.json"
    );
    let mut vectors: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let str_of = |v: &serde_json::Value, key: &str| v[key].as_str().unwrap().to_string();

    let phrase = vectors["phrase"].clone();
    let mnemonic =
        bip39::Mnemonic::from_phrase(&str_of(&phrase, "mnemonic"), bip39::Language::English)
            .unwrap();
    let (_, keypair) = derive_key_pair_from_path(
        bip39::Seed::new(&mnemonic, "").as_bytes(),
        Some(str_of(&phrase, "derivationPath").parse().unwrap()),
        &SignatureScheme::MLDSA65,
    )
    .unwrap();
    let MySoKeyPair::MLDSA65(mldsa) = &keypair else {
        panic!("the phrase key is ML-DSA-65");
    };

    let without_rust = |key: &str, vectors: &serde_json::Value| -> Vec<serde_json::Value> {
        vectors[key]
            .as_array()
            .unwrap()
            .iter()
            .filter(|s| s["producer"] != "rust")
            .cloned()
            .collect()
    };

    let mut message_signatures = without_rust("messageSignatures", &vectors);
    let message = hex::decode(str_of(&message_signatures[0], "messageHex")).unwrap();
    let message_signature: MLDSA65Signature = mldsa.sign(&message);
    message_signatures.push(serde_json::json!({
        "producer": "rust",
        "publicKeyHex": str_of(&phrase, "publicKeyHex"),
        "messageHex": hex::encode(&message),
        "signatureHex": hex::encode(message_signature.as_ref()),
    }));

    // Re-sign each account's transaction from the TypeScript entries with the Rust signer.
    let mut transaction_signatures = without_rust("transactionSignatures", &vectors);
    let accounts = vectors["accounts"].as_array().unwrap().clone();
    let ts_entries: Vec<_> = transaction_signatures
        .iter()
        .filter(|s| s["producer"] == "ts")
        .cloned()
        .collect();
    for entry in ts_entries {
        let account = &accounts[entry["account"].as_u64().unwrap() as usize];
        let multisig_pk: MultiSigPublicKey =
            bcs::from_bytes(&hex::decode(str_of(account, "multisigPublicKeyHex")).unwrap())
                .unwrap();
        let tx_bytes = Base64::decode(&str_of(&entry, "transactionDataBase64")).unwrap();
        let data: TransactionData = bcs::from_bytes(&tx_bytes).unwrap();
        let member: GenericSignature = Signature::new_secure(
            &IntentMessage::new(Intent::myso_transaction(), data),
            &keypair,
        )
        .into();
        let multisig =
            GenericSignature::MultiSig(MultiSig::combine(vec![member], multisig_pk).unwrap());
        transaction_signatures.push(serde_json::json!({
            "producer": "rust",
            "account": entry["account"],
            "signer": "mldsa65",
            "sender": entry["sender"],
            "transactionDataBase64": Base64::encode(&tx_bytes),
            "signatureBase64": Base64::encode(multisig.as_ref()),
        }));
    }

    vectors["messageSignatures"] = message_signatures.into();
    vectors["transactionSignatures"] = transaction_signatures.into();
    fs::write(path, serde_json::to_string_pretty(&vectors).unwrap() + "\n").unwrap();
}
