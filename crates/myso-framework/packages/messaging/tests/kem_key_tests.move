#[test_only]
module messaging::kem_key_tests;

use messaging::kem_key::{Self, KemKeyRegistry};
use messaging::messaging::{Self as msg};
use messaging::version::Version;
use myso::test_scenario::{Self as ts};

const ALICE: address = @0xA11CE;
const BOB: address = @0xB0B;

fun pk(byte: u8): vector<u8> {
    vector::tabulate!(1184, |_| byte)
}

fun sig(byte: u8): vector<u8> {
    vector::tabulate!(64, |_| byte)
}

fun setup(): ts::Scenario {
    let mut s = ts::begin(@0x0);
    msg::init_for_testing(s.ctx());
    s
}

#[test]
fun publish_stores_and_replaces_sender_key() {
    let mut s = setup();

    s.next_tx(ALICE);
    let mut registry = s.take_shared<KemKeyRegistry>();
    let version = s.take_shared<Version>();
    kem_key::publish(&mut registry, &version, pk(0x11), sig(0x22), s.ctx());
    assert!(*kem_key::public_key(&registry, ALICE) == pk(0x11));
    // The signature argument is ignored; nothing is stored for it.
    assert!(kem_key::signature(&registry, ALICE).is_empty());

    kem_key::publish(&mut registry, &version, pk(0x33), sig(0x44), s.ctx());
    assert!(*kem_key::public_key(&registry, ALICE) == pk(0x33));
    assert!(kem_key::signature(&registry, ALICE).is_empty());

    ts::return_shared(registry);
    ts::return_shared(version);
    s.end();
}

#[test]
fun publish_keeps_keys_per_sender() {
    let mut s = setup();

    s.next_tx(ALICE);
    {
        let mut registry = s.take_shared<KemKeyRegistry>();
        let version = s.take_shared<Version>();
        kem_key::publish(&mut registry, &version, pk(0x11), sig(0x22), s.ctx());
        ts::return_shared(registry);
        ts::return_shared(version);
    };

    s.next_tx(BOB);
    let mut registry = s.take_shared<KemKeyRegistry>();
    let version = s.take_shared<Version>();
    kem_key::publish(&mut registry, &version, pk(0x55), sig(0x66), s.ctx());
    assert!(*kem_key::public_key(&registry, ALICE) == pk(0x11));
    assert!(*kem_key::public_key(&registry, BOB) == pk(0x55));
    ts::return_shared(registry);
    ts::return_shared(version);
    s.end();
}

#[test, expected_failure(abort_code = kem_key::EBadPublicKey)]
fun publish_rejects_short_public_key() {
    let mut s = setup();
    s.next_tx(ALICE);
    let mut registry = s.take_shared<KemKeyRegistry>();
    let version = s.take_shared<Version>();
    kem_key::publish(&mut registry, &version, vector[0x11], sig(0x22), s.ctx());
    ts::return_shared(registry);
    ts::return_shared(version);
    abort
}

#[test]
fun publish_accepts_any_signature_argument() {
    // ML-DSA-65 accounts can't produce a 64-byte Ed25519 signature; the key is bound by
    // the transaction sender instead, so an empty or short signature argument is fine.
    let mut s = setup();
    s.next_tx(ALICE);
    let mut registry = s.take_shared<KemKeyRegistry>();
    let version = s.take_shared<Version>();
    kem_key::publish(&mut registry, &version, pk(0x11), vector[], s.ctx());
    kem_key::publish(&mut registry, &version, pk(0x12), vector[0x22], s.ctx());
    assert!(*kem_key::public_key(&registry, ALICE) == pk(0x12));
    assert!(kem_key::signature(&registry, ALICE).is_empty());
    ts::return_shared(registry);
    ts::return_shared(version);
    s.end();
}
