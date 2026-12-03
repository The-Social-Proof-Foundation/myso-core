// Copyright (c) Mysten Labs, Inc.
// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

/// Registry holds all created pools.
module orderbook::registry;

use orderbook::constants;
use std::type_name::{Self, TypeName};
#[test_only]
use myso::myso::MYSO;
use myso::{
    bag::{Self, Bag},
    bootstrap_key::BootstrapKey,
    dynamic_field::{Self, Self as df},
    table::{Self, Table},
    vec_set::{Self, VecSet},
    versioned::{Self, Versioned}
};

use fun df::add as UID.add;
use fun df::exists_ as UID.exists_;
use fun df::remove as UID.remove;

// === Errors ===
const EPoolAlreadyExists: u64 = 1;
const EPoolDoesNotExist: u64 = 2;
const EPackageVersionNotEnabled: u64 = 3;
const EVersionNotEnabled: u64 = 4;
const EVersionAlreadyEnabled: u64 = 5;
const ECannotDisableCurrentVersion: u64 = 6;
const ECoinAlreadyWhitelisted: u64 = 7;
const ECoinNotWhitelisted: u64 = 8;
const EMaxBalanceManagersReached: u64 = 9;
const EAppNotAuthorized: u64 = 10;
const ENotSystemAddress: u64 = 12;
const EInvalidFeeRoute: u64 = 14;
const ETreasuryNotBound: u64 = 15;

// === Structs ===
/// OrderbookAdminCap is used to call admin functions.
public struct OrderbookAdminCap has key, store {
    id: UID,
}

public struct Registry has key {
    id: UID,
    inner: Versioned,
}

public struct RegistryInner has store {
    allowed_versions: VecSet<u64>,
    pools: Bag,
    pool_ids: vector<ID>,
    ecosystem_treasury: Option<ID>,
}

public struct PoolKey has copy, drop, store {
    base: TypeName,
    quote: TypeName,
}

public struct StableCoinKey has copy, drop, store {}
public struct BalanceManagerKey has copy, drop, store {}

// === App Auth ===

/// An authorization Key kept in the Registry - allows applications access protected features of the Orderbook
/// The `App` type parameter is a witness which should be defined in the original module
public struct AppKey<phantom App: drop> has copy, drop, store {}

/// Authorize an application to access protected features of the Orderbook.
public fun authorize_app<App: drop>(self: &mut Registry, _admin_cap: &OrderbookAdminCap) {
    self.id.add(AppKey<App> {}, true);
}

/// Deauthorize an application by removing its authorization key.
public fun deauthorize_app<App: drop>(self: &mut Registry, _admin_cap: &OrderbookAdminCap): bool {
    self.id.remove(AppKey<App> {})
}

/// Assert that an application is authorized to access protected features of Orderbook.
public fun assert_app_is_authorized<App: drop>(self: &Registry) {
    assert!(self.id.exists_(AppKey<App> {}), EAppNotAuthorized);
}

/// Create OrderbookAdminCap for bootstrap (called by bootstrap module).
/// Requires BootstrapKey parameter for security; bootstrap entry asserts single use before calling.
public fun create_orderbook_admin_cap_for_bootstrap(
    _bootstrap_key: &BootstrapKey,
    ctx: &mut TxContext,
): OrderbookAdminCap {
    OrderbookAdminCap {
        id: object::new(ctx),
    }
}

#[allow(unused_function)]
fun create(id: UID, ctx: &mut TxContext) {
    assert!(ctx.sender() == @0x0, ENotSystemAddress);
    let registry_inner = RegistryInner {
        allowed_versions: vec_set::singleton(constants::current_version()),
        pools: bag::new(ctx),
        pool_ids: vector[],
        ecosystem_treasury: option::none(),
    };
    let registry = Registry {
        id,
        inner: versioned::create(
            constants::current_version(),
            registry_inner,
            ctx,
        ),
    };
    transfer::share_object(registry);
}

// === Ecosystem Treasury ===
fun assert_social_route<Route>() {
    let name = type_name::with_original_ids<Route>();
    assert!(type_name::original_id<Route>() == @0x50c1, EInvalidFeeRoute);
    assert!(name.module_string().as_bytes() == &b"bootstrap", EInvalidFeeRoute);
    assert!(name.datatype_string().as_bytes() == &b"OrderbookFeeRoute", EInvalidFeeRoute);
}

/// Social bootstrap binds the treasury identity once. Payout wallets are resolved
/// per transaction, and an orderbook admin cannot substitute a different treasury.
public fun bind_ecosystem_treasury<Route: drop>(self: &mut Registry, _route: Route, treasury: ID) {
    assert_social_route<Route>();
    let inner = self.load_inner_mut();
    assert!(inner.ecosystem_treasury.is_none(), EInvalidFeeRoute);
    inner.ecosystem_treasury = option::some(treasury);
}

public fun ecosystem_treasury_id(self: &Registry): Option<ID> {
    self.load_inner().ecosystem_treasury
}

/// A transaction-scoped lookup of Social's configured payout wallet. It cannot be stored
/// or supplied as a pure transaction argument; only Social can authenticate its contents.
public struct FeeRecipient has drop {
    treasury: ID,
    wallet: address,
}

public fun new_fee_recipient<Route: drop>(_route: Route, treasury: ID, wallet: address): FeeRecipient {
    let name = type_name::with_original_ids<Route>();
    assert!(type_name::original_id<Route>() == @0x50c1, EInvalidFeeRoute);
    assert!(name.module_string().as_bytes() == &b"profile", EInvalidFeeRoute);
    assert!(name.datatype_string().as_bytes() == &b"OrderbookFeeRoute", EInvalidFeeRoute);
    assert!(wallet != @0x0, EInvalidFeeRoute);
    FeeRecipient { treasury, wallet }
}

public(package) fun bound_treasury(self: &Registry): ID {
    let treasury = &self.load_inner().ecosystem_treasury;
    assert!(treasury.is_some(), ETreasuryNotBound);
    *treasury.borrow()
}

public(package) fun recipient(self: &FeeRecipient, treasury: ID): address {
    assert!(self.treasury == treasury, EInvalidFeeRoute);
    self.wallet
}

// === Public Admin Functions ===
/// Enables a package version
/// Only Admin can enable a package version
/// This function does not have version restrictions
public fun enable_version(self: &mut Registry, version: u64, _cap: &OrderbookAdminCap) {
    let self: &mut RegistryInner = self.inner.load_value_mut();
    assert!(!self.allowed_versions.contains(&version), EVersionAlreadyEnabled);
    self.allowed_versions.insert(version);
}

/// Disables a package version
/// Only Admin can disable a package version
/// This function does not have version restrictions
public fun disable_version(self: &mut Registry, version: u64, _cap: &OrderbookAdminCap) {
    let self: &mut RegistryInner = self.inner.load_value_mut();
    assert!(version != constants::current_version(), ECannotDisableCurrentVersion);
    assert!(self.allowed_versions.contains(&version), EVersionNotEnabled);
    self.allowed_versions.remove(&version);
}

/// Adds a stablecoin to the whitelist
/// Only Admin can add stablecoin
public fun add_stablecoin<StableCoin>(self: &mut Registry, _cap: &OrderbookAdminCap) {
    let _: &mut RegistryInner = self.load_inner_mut();
    let stable_type = type_name::with_defining_ids<StableCoin>();
    if (
        !dynamic_field::exists_(
            &self.id,
            StableCoinKey {},
        )
    ) {
        dynamic_field::add(
            &mut self.id,
            StableCoinKey {},
            vec_set::singleton(stable_type),
        );
    } else {
        let stable_coins: &mut VecSet<TypeName> = dynamic_field::borrow_mut(
            &mut self.id,
            StableCoinKey {},
        );
        assert!(!stable_coins.contains(&stable_type), ECoinAlreadyWhitelisted);
        stable_coins.insert(stable_type);
    };
}

/// Removes a stablecoin from the whitelist
/// Only Admin can remove stablecoin
public fun remove_stablecoin<StableCoin>(self: &mut Registry, _cap: &OrderbookAdminCap) {
    let _: &mut RegistryInner = self.load_inner_mut();
    let stable_type = type_name::with_defining_ids<StableCoin>();
    assert!(
        dynamic_field::exists_(
            &self.id,
            StableCoinKey {},
        ),
        ECoinNotWhitelisted,
    );
    let stable_coins: &mut VecSet<TypeName> = dynamic_field::borrow_mut(
        &mut self.id,
        StableCoinKey {},
    );
    assert!(stable_coins.contains(&stable_type), ECoinNotWhitelisted);
    stable_coins.remove(&stable_type);
}

/// Adds the BalanceManagerKey dynamic field to the registry
public fun init_balance_manager_map(
    self: &mut Registry,
    _cap: &OrderbookAdminCap,
    ctx: &mut TxContext,
) {
    let _: &mut RegistryInner = self.load_inner_mut();
    if (
        !dynamic_field::exists_(
            &self.id,
            BalanceManagerKey {},
        )
    ) {
        dynamic_field::add(
            &mut self.id,
            BalanceManagerKey {},
            table::new<address, VecSet<ID>>(ctx),
        );
    };
}

/// Get the balance manager IDs for a given owner
public fun get_balance_manager_ids(self: &Registry, owner: address): VecSet<ID> {
    let balance_manager_map: &Table<address, VecSet<ID>> = dynamic_field::borrow(
        &self.id,
        BalanceManagerKey {},
    );
    if (balance_manager_map.contains(owner)) {
        *balance_manager_map.borrow<address, VecSet<ID>>(owner)
    } else {
        vec_set::empty()
    }
}

/// Returns whether the given coin is whitelisted
public fun is_stablecoin(self: &Registry, stable_type: TypeName): bool {
    let _: &RegistryInner = self.load_inner();
    if (
        !dynamic_field::exists_(
            &self.id,
            StableCoinKey {},
        )
    ) {
        false
    } else {
        let stable_coins: &VecSet<TypeName> = dynamic_field::borrow(
            &self.id,
            StableCoinKey {},
        );

        stable_coins.contains(&stable_type)
    }
}

// === Public-Package Functions ===
public(package) fun load_inner_mut(self: &mut Registry): &mut RegistryInner {
    let inner: &mut RegistryInner = self.inner.load_value_mut();
    let package_version = constants::current_version();
    assert!(inner.allowed_versions.contains(&package_version), EPackageVersionNotEnabled);

    inner
}

/// Register a new pool in the registry.
/// Asserts if (Base, Quote) pool already exists or
/// (Quote, Base) pool already exists.
public(package) fun register_pool<BaseAsset, QuoteAsset>(self: &mut Registry, pool_id: ID) {
    let self = self.load_inner_mut();
    let key = PoolKey {
        base: type_name::with_defining_ids<QuoteAsset>(),
        quote: type_name::with_defining_ids<BaseAsset>(),
    };
    assert!(!self.pools.contains(key), EPoolAlreadyExists);

    let key = PoolKey {
        base: type_name::with_defining_ids<BaseAsset>(),
        quote: type_name::with_defining_ids<QuoteAsset>(),
    };
    assert!(!self.pools.contains(key), EPoolAlreadyExists);

    self.pools.add(key, pool_id);
    self.pool_ids.push_back(pool_id);
}

/// Only admin can call this function
public(package) fun unregister_pool<BaseAsset, QuoteAsset>(self: &mut Registry) {
    let self = self.load_inner_mut();
    let key = PoolKey {
        base: type_name::with_defining_ids<BaseAsset>(),
        quote: type_name::with_defining_ids<QuoteAsset>(),
    };
    assert!(self.pools.contains(key), EPoolDoesNotExist);
    self.pools.remove<PoolKey, ID>(key);
    // Keep the collection catalog: unregistering does not remove vault fees or
    // prevent existing pool objects from requiring settlement.
}

public(package) fun load_inner(self: &Registry): &RegistryInner {
    let inner: &RegistryInner = self.inner.load_value();
    let package_version = constants::current_version();
    assert!(inner.allowed_versions.contains(&package_version), EPackageVersionNotEnabled);

    inner
}

/// Adds a balance_manager to the registry
public(package) fun add_balance_manager(self: &mut Registry, owner: address, manager_id: ID) {
    let _: &mut RegistryInner = self.load_inner_mut();
    let balance_manager_map: &mut Table<address, VecSet<ID>> = dynamic_field::borrow_mut(
        &mut self.id,
        BalanceManagerKey {},
    );
    if (!balance_manager_map.contains(owner)) {
        balance_manager_map.add(owner, vec_set::empty());
    };
    let balance_manager_ids = balance_manager_map.borrow_mut(owner);
    if (!balance_manager_ids.contains(&manager_id)) {
        balance_manager_ids.insert(manager_id);
    };
    assert!(
        balance_manager_ids.length() <= constants::max_balance_managers(),
        EMaxBalanceManagersReached,
    );
}

/// Get the pool id for the given base and quote assets.
public(package) fun get_pool_id<BaseAsset, QuoteAsset>(self: &Registry): ID {
    let self = self.load_inner();
    let key = PoolKey {
        base: type_name::with_defining_ids<BaseAsset>(),
        quote: type_name::with_defining_ids<QuoteAsset>(),
    };
    assert!(self.pools.contains(key), EPoolDoesNotExist);

    *self.pools.borrow<PoolKey, ID>(key)
}

/// Enumerate every created pool, including unregistered pools with outstanding fees.
public fun pool_ids(self: &Registry, start: u64, limit: u64): vector<ID> {
    let ids = &self.load_inner().pool_ids;
    let mut page = vector[];
    let mut i = start;
    let end = ids.length().min(start + limit.min(100));
    while (i < end) {
        page.push_back(ids[i]);
        i = i + 1;
    };
    page
}

public(package) fun allowed_versions(self: &Registry): VecSet<u64> {
    let self = self.load_inner();

    self.allowed_versions
}

// === Test Functions ===
#[test_only]
public fun test_registry(ctx: &mut TxContext): ID {
    test_registry_for_treasury(object::id_from_address(ctx.sender()), ctx)
}

#[test_only]
public fun test_registry_for_treasury(treasury: ID, ctx: &mut TxContext): ID {
    let registry_inner = RegistryInner {
        allowed_versions: vec_set::singleton(constants::current_version()),
        pools: bag::new(ctx),
        pool_ids: vector[],
        // Tests receive fees at the sender address.
        ecosystem_treasury: option::some(treasury),
    };
    let registry = Registry {
        id: object::new(ctx),
        inner: versioned::create(
            constants::current_version(),
            registry_inner,
            ctx,
        ),
    };
    let id = object::id(&registry);
    transfer::share_object(registry);

    id
}

#[test_only]
public fun get_admin_cap_for_testing(ctx: &mut TxContext): OrderbookAdminCap {
    OrderbookAdminCap { id: object::new(ctx) }
}

#[test_only]
public fun fee_route_for_testing(treasury: ID, wallet: address): FeeRecipient {
    FeeRecipient { treasury, wallet }
}

#[test_only]
public struct TreasuryCoin has drop {}

#[test]
#[expected_failure(abort_code = 14, location = orderbook::registry)]
fun only_social_route_can_bind_treasury() {
    use myso::test_scenario;
    let mut scenario = test_scenario::begin(@0xAD);
    test_registry(test_scenario::ctx(&mut scenario));
    test_scenario::next_tx(&mut scenario, @0xAD);
    let mut registry = test_scenario::take_shared<Registry>(&scenario);
    bind_ecosystem_treasury(&mut registry, TreasuryCoin {}, object::id_from_address(@0xBAD));
    test_scenario::return_shared(registry);
    test_scenario::end(scenario);
}

#[test]
fun collection_catalog_is_paginated_and_keeps_unregistered_pools() {
    use myso::test_scenario;
    let mut scenario = test_scenario::begin(@0xAD);
    test_registry(test_scenario::ctx(&mut scenario));
    test_scenario::next_tx(&mut scenario, @0xAD);
    let mut registry = test_scenario::take_shared<Registry>(&scenario);
    let first = object::id_from_address(@0xA);
    let second = object::id_from_address(@0xB);
    register_pool<MYSO, TreasuryCoin>(&mut registry, first);
    assert!(pool_ids(&registry, 0, 1) == vector[first], 0);
    unregister_pool<MYSO, TreasuryCoin>(&mut registry);
    register_pool<MYSO, TreasuryCoin>(&mut registry, second);
    assert!(pool_ids(&registry, 0, 1) == vector[first], 1);
    assert!(pool_ids(&registry, 1, 100) == vector[second], 2);
    assert!(pool_ids(&registry, 2, 100).is_empty(), 3);
    test_scenario::return_shared(registry);
    test_scenario::end(scenario);
}

#[test]
#[expected_failure(abort_code = 14, location = orderbook::registry)]
fun outside_callers_cannot_authenticate_an_arbitrary_fee_wallet() {
    let route = new_fee_recipient(TreasuryCoin {}, object::id_from_address(@0xAD), @0xBAD);
    route.recipient(object::id_from_address(@0xAD));
}
