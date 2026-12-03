/// Wallet ML-KEM-768 public keys for hybrid messaging data keys.
///
/// The secret stays on the device. `signature` is the owner's Ed25519 signature
/// over `public_key`. The registry is a derived object of `MessagingNamespace`
/// (key `kem_key_registry`), created once at genesis.
module messaging::kem_key;

use messaging::version::Version;
use myso::derived_object;
use myso::event;
use myso::table::{Self, Table};

const EBadPublicKey: u64 = 0;
const MLKEM768_PK_LEN: u64 = 1184;
const ED25519_SIG_LEN: u64 = 64;
const KEM_KEY_REGISTRY_DERIVATION_KEY: vector<u8> = b"kem_key_registry";

public struct KemKeyRegistry has key {
    id: UID,
    keys: Table<address, KemKeyRecord>,
}

public struct KemKeyRecord has copy, drop, store {
    public_key: vector<u8>,
    signature: vector<u8>,
}

public struct KemKeyPublished has copy, drop {
    owner: address,
    public_key: vector<u8>,
}

public(package) fun new(namespace_uid: &mut UID, ctx: &mut TxContext): KemKeyRegistry {
    KemKeyRegistry {
        id: derived_object::claim(namespace_uid, KEM_KEY_REGISTRY_DERIVATION_KEY.to_string()),
        keys: table::new(ctx),
    }
}

public(package) fun share(self: KemKeyRegistry) {
    transfer::share_object(self);
}

public(package) fun derivation_key(): vector<u8> {
    KEM_KEY_REGISTRY_DERIVATION_KEY
}

/// Publish or replace the sender's ML-KEM-768 public key.
public fun publish(
    registry: &mut KemKeyRegistry,
    version: &Version,
    public_key: vector<u8>,
    signature: vector<u8>,
    ctx: &TxContext,
) {
    version.validate_version();
    assert!(public_key.length() == MLKEM768_PK_LEN, EBadPublicKey);
    assert!(signature.length() == ED25519_SIG_LEN, EBadPublicKey);
    let owner = ctx.sender();
    if (registry.keys.contains(owner)) {
        let record = registry.keys.borrow_mut(owner);
        record.public_key = public_key;
        record.signature = signature;
    } else {
        registry.keys.add(owner, KemKeyRecord { public_key, signature });
    };
    let stored = registry.keys.borrow(owner);
    event::emit(KemKeyPublished { owner, public_key: stored.public_key });
}

public fun public_key(registry: &KemKeyRegistry, owner: address): &vector<u8> {
    &registry.keys.borrow(owner).public_key
}

public fun signature(registry: &KemKeyRegistry, owner: address): &vector<u8> {
    &registry.keys.borrow(owner).signature
}
