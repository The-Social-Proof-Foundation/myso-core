---
title: Module `orderbook::registry`
---

Registry holds all created pools.


-  [Struct `OrderbookAdminCap`](#orderbook_registry_OrderbookAdminCap)
-  [Struct `Registry`](#orderbook_registry_Registry)
-  [Struct `RegistryInner`](#orderbook_registry_RegistryInner)
-  [Struct `PoolKey`](#orderbook_registry_PoolKey)
-  [Struct `StableCoinKey`](#orderbook_registry_StableCoinKey)
-  [Struct `BalanceManagerKey`](#orderbook_registry_BalanceManagerKey)
-  [Struct `AppKey`](#orderbook_registry_AppKey)
-  [Struct `FeeRecipient`](#orderbook_registry_FeeRecipient)
-  [Constants](#@Constants_0)
-  [Function `authorize_app`](#orderbook_registry_authorize_app)
-  [Function `deauthorize_app`](#orderbook_registry_deauthorize_app)
-  [Function `assert_app_is_authorized`](#orderbook_registry_assert_app_is_authorized)
-  [Function `create_orderbook_admin_cap_for_bootstrap`](#orderbook_registry_create_orderbook_admin_cap_for_bootstrap)
-  [Function `create`](#orderbook_registry_create)
-  [Function `assert_social_route`](#orderbook_registry_assert_social_route)
-  [Function `bind_ecosystem_treasury`](#orderbook_registry_bind_ecosystem_treasury)
-  [Function `ecosystem_treasury_id`](#orderbook_registry_ecosystem_treasury_id)
-  [Function `new_fee_recipient`](#orderbook_registry_new_fee_recipient)
-  [Function `bound_treasury`](#orderbook_registry_bound_treasury)
-  [Function `recipient`](#orderbook_registry_recipient)
-  [Function `enable_version`](#orderbook_registry_enable_version)
-  [Function `disable_version`](#orderbook_registry_disable_version)
-  [Function `add_stablecoin`](#orderbook_registry_add_stablecoin)
-  [Function `remove_stablecoin`](#orderbook_registry_remove_stablecoin)
-  [Function `init_balance_manager_map`](#orderbook_registry_init_balance_manager_map)
-  [Function `get_balance_manager_ids`](#orderbook_registry_get_balance_manager_ids)
-  [Function `is_stablecoin`](#orderbook_registry_is_stablecoin)
-  [Function `load_inner_mut`](#orderbook_registry_load_inner_mut)
-  [Function `register_pool`](#orderbook_registry_register_pool)
-  [Function `unregister_pool`](#orderbook_registry_unregister_pool)
-  [Function `load_inner`](#orderbook_registry_load_inner)
-  [Function `add_balance_manager`](#orderbook_registry_add_balance_manager)
-  [Function `get_pool_id`](#orderbook_registry_get_pool_id)
-  [Function `pool_ids`](#orderbook_registry_pool_ids)
-  [Function `allowed_versions`](#orderbook_registry_allowed_versions)


<pre><code><b>use</b> <a href="../myso/address.md#myso_address">myso::address</a>;
<b>use</b> <a href="../myso/bag.md#myso_bag">myso::bag</a>;
<b>use</b> <a href="../myso/bootstrap_key.md#myso_bootstrap_key">myso::bootstrap_key</a>;
<b>use</b> <a href="../myso/dynamic_field.md#myso_dynamic_field">myso::dynamic_field</a>;
<b>use</b> <a href="../myso/hex.md#myso_hex">myso::hex</a>;
<b>use</b> <a href="../myso/object.md#myso_object">myso::object</a>;
<b>use</b> <a href="../myso/party.md#myso_party">myso::party</a>;
<b>use</b> <a href="../myso/table.md#myso_table">myso::table</a>;
<b>use</b> <a href="../myso/transfer.md#myso_transfer">myso::transfer</a>;
<b>use</b> <a href="../myso/tx_context.md#myso_tx_context">myso::tx_context</a>;
<b>use</b> <a href="../myso/vec_map.md#myso_vec_map">myso::vec_map</a>;
<b>use</b> <a href="../myso/vec_set.md#myso_vec_set">myso::vec_set</a>;
<b>use</b> <a href="../myso/versioned.md#myso_versioned">myso::versioned</a>;
<b>use</b> <a href="../orderbook/constants.md#orderbook_constants">orderbook::constants</a>;
<b>use</b> <a href="../std/address.md#std_address">std::address</a>;
<b>use</b> <a href="../std/ascii.md#std_ascii">std::ascii</a>;
<b>use</b> <a href="../std/bcs.md#std_bcs">std::bcs</a>;
<b>use</b> <a href="../std/option.md#std_option">std::option</a>;
<b>use</b> <a href="../std/string.md#std_string">std::string</a>;
<b>use</b> <a href="../std/type_name.md#std_type_name">std::type_name</a>;
<b>use</b> <a href="../std/u64.md#std_u64">std::u64</a>;
<b>use</b> <a href="../std/vector.md#std_vector">std::vector</a>;
</code></pre>



<a name="orderbook_registry_OrderbookAdminCap"></a>

## Struct `OrderbookAdminCap`

OrderbookAdminCap is used to call admin functions.


<pre><code><b>public</b> <b>struct</b> <a href="../orderbook/registry.md#orderbook_registry_OrderbookAdminCap">OrderbookAdminCap</a> <b>has</b> key, store
</code></pre>



<details>
<summary>Fields</summary>


<dl>
<dt>
<code>id: <a href="../myso/object.md#myso_object_UID">myso::object::UID</a></code>
</dt>
<dd>
</dd>
</dl>


</details>

<a name="orderbook_registry_Registry"></a>

## Struct `Registry`



<pre><code><b>public</b> <b>struct</b> <a href="../orderbook/registry.md#orderbook_registry_Registry">Registry</a> <b>has</b> key
</code></pre>



<details>
<summary>Fields</summary>


<dl>
<dt>
<code>id: <a href="../myso/object.md#myso_object_UID">myso::object::UID</a></code>
</dt>
<dd>
</dd>
<dt>
<code>inner: <a href="../myso/versioned.md#myso_versioned_Versioned">myso::versioned::Versioned</a></code>
</dt>
<dd>
</dd>
</dl>


</details>

<a name="orderbook_registry_RegistryInner"></a>

## Struct `RegistryInner`



<pre><code><b>public</b> <b>struct</b> <a href="../orderbook/registry.md#orderbook_registry_RegistryInner">RegistryInner</a> <b>has</b> store
</code></pre>



<details>
<summary>Fields</summary>


<dl>
<dt>
<code><a href="../orderbook/registry.md#orderbook_registry_allowed_versions">allowed_versions</a>: <a href="../myso/vec_set.md#myso_vec_set_VecSet">myso::vec_set::VecSet</a>&lt;u64&gt;</code>
</dt>
<dd>
</dd>
<dt>
<code>pools: <a href="../myso/bag.md#myso_bag_Bag">myso::bag::Bag</a></code>
</dt>
<dd>
</dd>
<dt>
<code><a href="../orderbook/registry.md#orderbook_registry_pool_ids">pool_ids</a>: vector&lt;<a href="../myso/object.md#myso_object_ID">myso::object::ID</a>&gt;</code>
</dt>
<dd>
</dd>
<dt>
<code>ecosystem_treasury: <a href="../std/option.md#std_option_Option">std::option::Option</a>&lt;<a href="../myso/object.md#myso_object_ID">myso::object::ID</a>&gt;</code>
</dt>
<dd>
</dd>
</dl>


</details>

<a name="orderbook_registry_PoolKey"></a>

## Struct `PoolKey`



<pre><code><b>public</b> <b>struct</b> <a href="../orderbook/registry.md#orderbook_registry_PoolKey">PoolKey</a> <b>has</b> <b>copy</b>, drop, store
</code></pre>



<details>
<summary>Fields</summary>


<dl>
<dt>
<code>base: <a href="../std/type_name.md#std_type_name_TypeName">std::type_name::TypeName</a></code>
</dt>
<dd>
</dd>
<dt>
<code>quote: <a href="../std/type_name.md#std_type_name_TypeName">std::type_name::TypeName</a></code>
</dt>
<dd>
</dd>
</dl>


</details>

<a name="orderbook_registry_StableCoinKey"></a>

## Struct `StableCoinKey`



<pre><code><b>public</b> <b>struct</b> <a href="../orderbook/registry.md#orderbook_registry_StableCoinKey">StableCoinKey</a> <b>has</b> <b>copy</b>, drop, store
</code></pre>



<details>
<summary>Fields</summary>


<dl>
</dl>


</details>

<a name="orderbook_registry_BalanceManagerKey"></a>

## Struct `BalanceManagerKey`



<pre><code><b>public</b> <b>struct</b> <a href="../orderbook/registry.md#orderbook_registry_BalanceManagerKey">BalanceManagerKey</a> <b>has</b> <b>copy</b>, drop, store
</code></pre>



<details>
<summary>Fields</summary>


<dl>
</dl>


</details>

<a name="orderbook_registry_AppKey"></a>

## Struct `AppKey`

An authorization Key kept in the Registry - allows applications access protected features of the Orderbook
The <code>App</code> type parameter is a witness which should be defined in the original module


<pre><code><b>public</b> <b>struct</b> <a href="../orderbook/registry.md#orderbook_registry_AppKey">AppKey</a>&lt;<b>phantom</b> App: drop&gt; <b>has</b> <b>copy</b>, drop, store
</code></pre>



<details>
<summary>Fields</summary>


<dl>
</dl>


</details>

<a name="orderbook_registry_FeeRecipient"></a>

## Struct `FeeRecipient`

A transaction-scoped lookup of Social's configured payout wallet. It cannot be stored
or supplied as a pure transaction argument; only Social can authenticate its contents.


<pre><code><b>public</b> <b>struct</b> <a href="../orderbook/registry.md#orderbook_registry_FeeRecipient">FeeRecipient</a> <b>has</b> drop
</code></pre>



<details>
<summary>Fields</summary>


<dl>
<dt>
<code>treasury: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a></code>
</dt>
<dd>
</dd>
<dt>
<code>wallet: <b>address</b></code>
</dt>
<dd>
</dd>
</dl>


</details>

<a name="@Constants_0"></a>

## Constants


<a name="orderbook_registry_EPoolAlreadyExists"></a>



<pre><code><b>const</b> <a href="../orderbook/registry.md#orderbook_registry_EPoolAlreadyExists">EPoolAlreadyExists</a>: u64 = 1;
</code></pre>



<a name="orderbook_registry_EPoolDoesNotExist"></a>



<pre><code><b>const</b> <a href="../orderbook/registry.md#orderbook_registry_EPoolDoesNotExist">EPoolDoesNotExist</a>: u64 = 2;
</code></pre>



<a name="orderbook_registry_EPackageVersionNotEnabled"></a>



<pre><code><b>const</b> <a href="../orderbook/registry.md#orderbook_registry_EPackageVersionNotEnabled">EPackageVersionNotEnabled</a>: u64 = 3;
</code></pre>



<a name="orderbook_registry_EVersionNotEnabled"></a>



<pre><code><b>const</b> <a href="../orderbook/registry.md#orderbook_registry_EVersionNotEnabled">EVersionNotEnabled</a>: u64 = 4;
</code></pre>



<a name="orderbook_registry_EVersionAlreadyEnabled"></a>



<pre><code><b>const</b> <a href="../orderbook/registry.md#orderbook_registry_EVersionAlreadyEnabled">EVersionAlreadyEnabled</a>: u64 = 5;
</code></pre>



<a name="orderbook_registry_ECannotDisableCurrentVersion"></a>



<pre><code><b>const</b> <a href="../orderbook/registry.md#orderbook_registry_ECannotDisableCurrentVersion">ECannotDisableCurrentVersion</a>: u64 = 6;
</code></pre>



<a name="orderbook_registry_ECoinAlreadyWhitelisted"></a>



<pre><code><b>const</b> <a href="../orderbook/registry.md#orderbook_registry_ECoinAlreadyWhitelisted">ECoinAlreadyWhitelisted</a>: u64 = 7;
</code></pre>



<a name="orderbook_registry_ECoinNotWhitelisted"></a>



<pre><code><b>const</b> <a href="../orderbook/registry.md#orderbook_registry_ECoinNotWhitelisted">ECoinNotWhitelisted</a>: u64 = 8;
</code></pre>



<a name="orderbook_registry_EMaxBalanceManagersReached"></a>



<pre><code><b>const</b> <a href="../orderbook/registry.md#orderbook_registry_EMaxBalanceManagersReached">EMaxBalanceManagersReached</a>: u64 = 9;
</code></pre>



<a name="orderbook_registry_EAppNotAuthorized"></a>



<pre><code><b>const</b> <a href="../orderbook/registry.md#orderbook_registry_EAppNotAuthorized">EAppNotAuthorized</a>: u64 = 10;
</code></pre>



<a name="orderbook_registry_ENotSystemAddress"></a>



<pre><code><b>const</b> <a href="../orderbook/registry.md#orderbook_registry_ENotSystemAddress">ENotSystemAddress</a>: u64 = 12;
</code></pre>



<a name="orderbook_registry_EInvalidFeeRoute"></a>



<pre><code><b>const</b> <a href="../orderbook/registry.md#orderbook_registry_EInvalidFeeRoute">EInvalidFeeRoute</a>: u64 = 14;
</code></pre>



<a name="orderbook_registry_ETreasuryNotBound"></a>



<pre><code><b>const</b> <a href="../orderbook/registry.md#orderbook_registry_ETreasuryNotBound">ETreasuryNotBound</a>: u64 = 15;
</code></pre>



<a name="orderbook_registry_authorize_app"></a>

## Function `authorize_app`

Authorize an application to access protected features of the Orderbook.


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_authorize_app">authorize_app</a>&lt;App: drop&gt;(self: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_Registry">orderbook::registry::Registry</a>, _admin_cap: &<a href="../orderbook/registry.md#orderbook_registry_OrderbookAdminCap">orderbook::registry::OrderbookAdminCap</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_authorize_app">authorize_app</a>&lt;App: drop&gt;(self: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_Registry">Registry</a>, _admin_cap: &<a href="../orderbook/registry.md#orderbook_registry_OrderbookAdminCap">OrderbookAdminCap</a>) {
    self.id.add(<a href="../orderbook/registry.md#orderbook_registry_AppKey">AppKey</a>&lt;App&gt; {}, <b>true</b>);
}
</code></pre>



</details>

<a name="orderbook_registry_deauthorize_app"></a>

## Function `deauthorize_app`

Deauthorize an application by removing its authorization key.


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_deauthorize_app">deauthorize_app</a>&lt;App: drop&gt;(self: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_Registry">orderbook::registry::Registry</a>, _admin_cap: &<a href="../orderbook/registry.md#orderbook_registry_OrderbookAdminCap">orderbook::registry::OrderbookAdminCap</a>): bool
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_deauthorize_app">deauthorize_app</a>&lt;App: drop&gt;(self: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_Registry">Registry</a>, _admin_cap: &<a href="../orderbook/registry.md#orderbook_registry_OrderbookAdminCap">OrderbookAdminCap</a>): bool {
    self.id.remove(<a href="../orderbook/registry.md#orderbook_registry_AppKey">AppKey</a>&lt;App&gt; {})
}
</code></pre>



</details>

<a name="orderbook_registry_assert_app_is_authorized"></a>

## Function `assert_app_is_authorized`

Assert that an application is authorized to access protected features of Orderbook.


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_assert_app_is_authorized">assert_app_is_authorized</a>&lt;App: drop&gt;(self: &<a href="../orderbook/registry.md#orderbook_registry_Registry">orderbook::registry::Registry</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_assert_app_is_authorized">assert_app_is_authorized</a>&lt;App: drop&gt;(self: &<a href="../orderbook/registry.md#orderbook_registry_Registry">Registry</a>) {
    <b>assert</b>!(self.id.exists_(<a href="../orderbook/registry.md#orderbook_registry_AppKey">AppKey</a>&lt;App&gt; {}), <a href="../orderbook/registry.md#orderbook_registry_EAppNotAuthorized">EAppNotAuthorized</a>);
}
</code></pre>



</details>

<a name="orderbook_registry_create_orderbook_admin_cap_for_bootstrap"></a>

## Function `create_orderbook_admin_cap_for_bootstrap`

Create OrderbookAdminCap for bootstrap (called by bootstrap module).
Requires BootstrapKey parameter for security; bootstrap entry asserts single use before calling.


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_create_orderbook_admin_cap_for_bootstrap">create_orderbook_admin_cap_for_bootstrap</a>(_bootstrap_key: &<a href="../myso/bootstrap_key.md#myso_bootstrap_key_BootstrapKey">myso::bootstrap_key::BootstrapKey</a>, ctx: &<b>mut</b> <a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>): <a href="../orderbook/registry.md#orderbook_registry_OrderbookAdminCap">orderbook::registry::OrderbookAdminCap</a>
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_create_orderbook_admin_cap_for_bootstrap">create_orderbook_admin_cap_for_bootstrap</a>(
    _bootstrap_key: &BootstrapKey,
    ctx: &<b>mut</b> TxContext,
): <a href="../orderbook/registry.md#orderbook_registry_OrderbookAdminCap">OrderbookAdminCap</a> {
    <a href="../orderbook/registry.md#orderbook_registry_OrderbookAdminCap">OrderbookAdminCap</a> {
        id: object::new(ctx),
    }
}
</code></pre>



</details>

<a name="orderbook_registry_create"></a>

## Function `create`



<pre><code><b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_create">create</a>(id: <a href="../myso/object.md#myso_object_UID">myso::object::UID</a>, ctx: &<b>mut</b> <a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_create">create</a>(id: UID, ctx: &<b>mut</b> TxContext) {
    <b>assert</b>!(ctx.sender() == @0x0, <a href="../orderbook/registry.md#orderbook_registry_ENotSystemAddress">ENotSystemAddress</a>);
    <b>let</b> registry_inner = <a href="../orderbook/registry.md#orderbook_registry_RegistryInner">RegistryInner</a> {
        <a href="../orderbook/registry.md#orderbook_registry_allowed_versions">allowed_versions</a>: vec_set::singleton(<a href="../orderbook/constants.md#orderbook_constants_current_version">constants::current_version</a>()),
        pools: bag::new(ctx),
        <a href="../orderbook/registry.md#orderbook_registry_pool_ids">pool_ids</a>: vector[],
        ecosystem_treasury: option::none(),
    };
    <b>let</b> <a href="../orderbook/registry.md#orderbook_registry">registry</a> = <a href="../orderbook/registry.md#orderbook_registry_Registry">Registry</a> {
        id,
        inner: versioned::create(
            <a href="../orderbook/constants.md#orderbook_constants_current_version">constants::current_version</a>(),
            registry_inner,
            ctx,
        ),
    };
    transfer::share_object(<a href="../orderbook/registry.md#orderbook_registry">registry</a>);
}
</code></pre>



</details>

<a name="orderbook_registry_assert_social_route"></a>

## Function `assert_social_route`



<pre><code><b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_assert_social_route">assert_social_route</a>&lt;Route&gt;()
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_assert_social_route">assert_social_route</a>&lt;Route&gt;() {
    <b>let</b> name = type_name::with_original_ids&lt;Route&gt;();
    <b>assert</b>!(type_name::original_id&lt;Route&gt;() == @0x50c1, <a href="../orderbook/registry.md#orderbook_registry_EInvalidFeeRoute">EInvalidFeeRoute</a>);
    <b>assert</b>!(name.module_string().as_bytes() == &b"bootstrap", <a href="../orderbook/registry.md#orderbook_registry_EInvalidFeeRoute">EInvalidFeeRoute</a>);
    <b>assert</b>!(name.datatype_string().as_bytes() == &b"OrderbookFeeRoute", <a href="../orderbook/registry.md#orderbook_registry_EInvalidFeeRoute">EInvalidFeeRoute</a>);
}
</code></pre>



</details>

<a name="orderbook_registry_bind_ecosystem_treasury"></a>

## Function `bind_ecosystem_treasury`

Social bootstrap binds the treasury identity once. Payout wallets are resolved
per transaction, and an orderbook admin cannot substitute a different treasury.


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_bind_ecosystem_treasury">bind_ecosystem_treasury</a>&lt;Route: drop&gt;(self: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_Registry">orderbook::registry::Registry</a>, _route: Route, treasury: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_bind_ecosystem_treasury">bind_ecosystem_treasury</a>&lt;Route: drop&gt;(self: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_Registry">Registry</a>, _route: Route, treasury: ID) {
    <a href="../orderbook/registry.md#orderbook_registry_assert_social_route">assert_social_route</a>&lt;Route&gt;();
    <b>let</b> inner = self.<a href="../orderbook/registry.md#orderbook_registry_load_inner_mut">load_inner_mut</a>();
    <b>assert</b>!(inner.ecosystem_treasury.is_none(), <a href="../orderbook/registry.md#orderbook_registry_EInvalidFeeRoute">EInvalidFeeRoute</a>);
    inner.ecosystem_treasury = option::some(treasury);
}
</code></pre>



</details>

<a name="orderbook_registry_ecosystem_treasury_id"></a>

## Function `ecosystem_treasury_id`



<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_ecosystem_treasury_id">ecosystem_treasury_id</a>(self: &<a href="../orderbook/registry.md#orderbook_registry_Registry">orderbook::registry::Registry</a>): <a href="../std/option.md#std_option_Option">std::option::Option</a>&lt;<a href="../myso/object.md#myso_object_ID">myso::object::ID</a>&gt;
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_ecosystem_treasury_id">ecosystem_treasury_id</a>(self: &<a href="../orderbook/registry.md#orderbook_registry_Registry">Registry</a>): Option&lt;ID&gt; {
    self.<a href="../orderbook/registry.md#orderbook_registry_load_inner">load_inner</a>().ecosystem_treasury
}
</code></pre>



</details>

<a name="orderbook_registry_new_fee_recipient"></a>

## Function `new_fee_recipient`



<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_new_fee_recipient">new_fee_recipient</a>&lt;Route: drop&gt;(_route: Route, treasury: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a>, wallet: <b>address</b>): <a href="../orderbook/registry.md#orderbook_registry_FeeRecipient">orderbook::registry::FeeRecipient</a>
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_new_fee_recipient">new_fee_recipient</a>&lt;Route: drop&gt;(_route: Route, treasury: ID, wallet: <b>address</b>): <a href="../orderbook/registry.md#orderbook_registry_FeeRecipient">FeeRecipient</a> {
    <b>let</b> name = type_name::with_original_ids&lt;Route&gt;();
    <b>assert</b>!(type_name::original_id&lt;Route&gt;() == @0x50c1, <a href="../orderbook/registry.md#orderbook_registry_EInvalidFeeRoute">EInvalidFeeRoute</a>);
    <b>assert</b>!(name.module_string().as_bytes() == &b"profile", <a href="../orderbook/registry.md#orderbook_registry_EInvalidFeeRoute">EInvalidFeeRoute</a>);
    <b>assert</b>!(name.datatype_string().as_bytes() == &b"OrderbookFeeRoute", <a href="../orderbook/registry.md#orderbook_registry_EInvalidFeeRoute">EInvalidFeeRoute</a>);
    <b>assert</b>!(wallet != @0x0, <a href="../orderbook/registry.md#orderbook_registry_EInvalidFeeRoute">EInvalidFeeRoute</a>);
    <a href="../orderbook/registry.md#orderbook_registry_FeeRecipient">FeeRecipient</a> { treasury, wallet }
}
</code></pre>



</details>

<a name="orderbook_registry_bound_treasury"></a>

## Function `bound_treasury`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_bound_treasury">bound_treasury</a>(self: &<a href="../orderbook/registry.md#orderbook_registry_Registry">orderbook::registry::Registry</a>): <a href="../myso/object.md#myso_object_ID">myso::object::ID</a>
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_bound_treasury">bound_treasury</a>(self: &<a href="../orderbook/registry.md#orderbook_registry_Registry">Registry</a>): ID {
    <b>let</b> treasury = &self.<a href="../orderbook/registry.md#orderbook_registry_load_inner">load_inner</a>().ecosystem_treasury;
    <b>assert</b>!(treasury.is_some(), <a href="../orderbook/registry.md#orderbook_registry_ETreasuryNotBound">ETreasuryNotBound</a>);
    *treasury.borrow()
}
</code></pre>



</details>

<a name="orderbook_registry_recipient"></a>

## Function `recipient`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_recipient">recipient</a>(self: &<a href="../orderbook/registry.md#orderbook_registry_FeeRecipient">orderbook::registry::FeeRecipient</a>, treasury: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a>): <b>address</b>
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_recipient">recipient</a>(self: &<a href="../orderbook/registry.md#orderbook_registry_FeeRecipient">FeeRecipient</a>, treasury: ID): <b>address</b> {
    <b>assert</b>!(self.treasury == treasury, <a href="../orderbook/registry.md#orderbook_registry_EInvalidFeeRoute">EInvalidFeeRoute</a>);
    self.wallet
}
</code></pre>



</details>

<a name="orderbook_registry_enable_version"></a>

## Function `enable_version`

Enables a package version
Only Admin can enable a package version
This function does not have version restrictions


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_enable_version">enable_version</a>(self: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_Registry">orderbook::registry::Registry</a>, version: u64, _cap: &<a href="../orderbook/registry.md#orderbook_registry_OrderbookAdminCap">orderbook::registry::OrderbookAdminCap</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_enable_version">enable_version</a>(self: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_Registry">Registry</a>, version: u64, _cap: &<a href="../orderbook/registry.md#orderbook_registry_OrderbookAdminCap">OrderbookAdminCap</a>) {
    <b>let</b> self: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_RegistryInner">RegistryInner</a> = self.inner.load_value_mut();
    <b>assert</b>!(!self.<a href="../orderbook/registry.md#orderbook_registry_allowed_versions">allowed_versions</a>.contains(&version), <a href="../orderbook/registry.md#orderbook_registry_EVersionAlreadyEnabled">EVersionAlreadyEnabled</a>);
    self.<a href="../orderbook/registry.md#orderbook_registry_allowed_versions">allowed_versions</a>.insert(version);
}
</code></pre>



</details>

<a name="orderbook_registry_disable_version"></a>

## Function `disable_version`

Disables a package version
Only Admin can disable a package version
This function does not have version restrictions


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_disable_version">disable_version</a>(self: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_Registry">orderbook::registry::Registry</a>, version: u64, _cap: &<a href="../orderbook/registry.md#orderbook_registry_OrderbookAdminCap">orderbook::registry::OrderbookAdminCap</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_disable_version">disable_version</a>(self: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_Registry">Registry</a>, version: u64, _cap: &<a href="../orderbook/registry.md#orderbook_registry_OrderbookAdminCap">OrderbookAdminCap</a>) {
    <b>let</b> self: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_RegistryInner">RegistryInner</a> = self.inner.load_value_mut();
    <b>assert</b>!(version != <a href="../orderbook/constants.md#orderbook_constants_current_version">constants::current_version</a>(), <a href="../orderbook/registry.md#orderbook_registry_ECannotDisableCurrentVersion">ECannotDisableCurrentVersion</a>);
    <b>assert</b>!(self.<a href="../orderbook/registry.md#orderbook_registry_allowed_versions">allowed_versions</a>.contains(&version), <a href="../orderbook/registry.md#orderbook_registry_EVersionNotEnabled">EVersionNotEnabled</a>);
    self.<a href="../orderbook/registry.md#orderbook_registry_allowed_versions">allowed_versions</a>.remove(&version);
}
</code></pre>



</details>

<a name="orderbook_registry_add_stablecoin"></a>

## Function `add_stablecoin`

Adds a stablecoin to the whitelist
Only Admin can add stablecoin


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_add_stablecoin">add_stablecoin</a>&lt;StableCoin&gt;(self: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_Registry">orderbook::registry::Registry</a>, _cap: &<a href="../orderbook/registry.md#orderbook_registry_OrderbookAdminCap">orderbook::registry::OrderbookAdminCap</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_add_stablecoin">add_stablecoin</a>&lt;StableCoin&gt;(self: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_Registry">Registry</a>, _cap: &<a href="../orderbook/registry.md#orderbook_registry_OrderbookAdminCap">OrderbookAdminCap</a>) {
    <b>let</b> _: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_RegistryInner">RegistryInner</a> = self.<a href="../orderbook/registry.md#orderbook_registry_load_inner_mut">load_inner_mut</a>();
    <b>let</b> stable_type = type_name::with_defining_ids&lt;StableCoin&gt;();
    <b>if</b> (
        !dynamic_field::exists_(
            &self.id,
            <a href="../orderbook/registry.md#orderbook_registry_StableCoinKey">StableCoinKey</a> {},
        )
    ) {
        dynamic_field::add(
            &<b>mut</b> self.id,
            <a href="../orderbook/registry.md#orderbook_registry_StableCoinKey">StableCoinKey</a> {},
            vec_set::singleton(stable_type),
        );
    } <b>else</b> {
        <b>let</b> stable_coins: &<b>mut</b> VecSet&lt;TypeName&gt; = dynamic_field::borrow_mut(
            &<b>mut</b> self.id,
            <a href="../orderbook/registry.md#orderbook_registry_StableCoinKey">StableCoinKey</a> {},
        );
        <b>assert</b>!(!stable_coins.contains(&stable_type), <a href="../orderbook/registry.md#orderbook_registry_ECoinAlreadyWhitelisted">ECoinAlreadyWhitelisted</a>);
        stable_coins.insert(stable_type);
    };
}
</code></pre>



</details>

<a name="orderbook_registry_remove_stablecoin"></a>

## Function `remove_stablecoin`

Removes a stablecoin from the whitelist
Only Admin can remove stablecoin


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_remove_stablecoin">remove_stablecoin</a>&lt;StableCoin&gt;(self: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_Registry">orderbook::registry::Registry</a>, _cap: &<a href="../orderbook/registry.md#orderbook_registry_OrderbookAdminCap">orderbook::registry::OrderbookAdminCap</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_remove_stablecoin">remove_stablecoin</a>&lt;StableCoin&gt;(self: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_Registry">Registry</a>, _cap: &<a href="../orderbook/registry.md#orderbook_registry_OrderbookAdminCap">OrderbookAdminCap</a>) {
    <b>let</b> _: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_RegistryInner">RegistryInner</a> = self.<a href="../orderbook/registry.md#orderbook_registry_load_inner_mut">load_inner_mut</a>();
    <b>let</b> stable_type = type_name::with_defining_ids&lt;StableCoin&gt;();
    <b>assert</b>!(
        dynamic_field::exists_(
            &self.id,
            <a href="../orderbook/registry.md#orderbook_registry_StableCoinKey">StableCoinKey</a> {},
        ),
        <a href="../orderbook/registry.md#orderbook_registry_ECoinNotWhitelisted">ECoinNotWhitelisted</a>,
    );
    <b>let</b> stable_coins: &<b>mut</b> VecSet&lt;TypeName&gt; = dynamic_field::borrow_mut(
        &<b>mut</b> self.id,
        <a href="../orderbook/registry.md#orderbook_registry_StableCoinKey">StableCoinKey</a> {},
    );
    <b>assert</b>!(stable_coins.contains(&stable_type), <a href="../orderbook/registry.md#orderbook_registry_ECoinNotWhitelisted">ECoinNotWhitelisted</a>);
    stable_coins.remove(&stable_type);
}
</code></pre>



</details>

<a name="orderbook_registry_init_balance_manager_map"></a>

## Function `init_balance_manager_map`

Adds the BalanceManagerKey dynamic field to the registry


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_init_balance_manager_map">init_balance_manager_map</a>(self: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_Registry">orderbook::registry::Registry</a>, _cap: &<a href="../orderbook/registry.md#orderbook_registry_OrderbookAdminCap">orderbook::registry::OrderbookAdminCap</a>, ctx: &<b>mut</b> <a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_init_balance_manager_map">init_balance_manager_map</a>(
    self: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_Registry">Registry</a>,
    _cap: &<a href="../orderbook/registry.md#orderbook_registry_OrderbookAdminCap">OrderbookAdminCap</a>,
    ctx: &<b>mut</b> TxContext,
) {
    <b>let</b> _: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_RegistryInner">RegistryInner</a> = self.<a href="../orderbook/registry.md#orderbook_registry_load_inner_mut">load_inner_mut</a>();
    <b>if</b> (
        !dynamic_field::exists_(
            &self.id,
            <a href="../orderbook/registry.md#orderbook_registry_BalanceManagerKey">BalanceManagerKey</a> {},
        )
    ) {
        dynamic_field::add(
            &<b>mut</b> self.id,
            <a href="../orderbook/registry.md#orderbook_registry_BalanceManagerKey">BalanceManagerKey</a> {},
            table::new&lt;<b>address</b>, VecSet&lt;ID&gt;&gt;(ctx),
        );
    };
}
</code></pre>



</details>

<a name="orderbook_registry_get_balance_manager_ids"></a>

## Function `get_balance_manager_ids`

Get the balance manager IDs for a given owner


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_get_balance_manager_ids">get_balance_manager_ids</a>(self: &<a href="../orderbook/registry.md#orderbook_registry_Registry">orderbook::registry::Registry</a>, owner: <b>address</b>): <a href="../myso/vec_set.md#myso_vec_set_VecSet">myso::vec_set::VecSet</a>&lt;<a href="../myso/object.md#myso_object_ID">myso::object::ID</a>&gt;
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_get_balance_manager_ids">get_balance_manager_ids</a>(self: &<a href="../orderbook/registry.md#orderbook_registry_Registry">Registry</a>, owner: <b>address</b>): VecSet&lt;ID&gt; {
    <b>let</b> balance_manager_map: &Table&lt;<b>address</b>, VecSet&lt;ID&gt;&gt; = dynamic_field::borrow(
        &self.id,
        <a href="../orderbook/registry.md#orderbook_registry_BalanceManagerKey">BalanceManagerKey</a> {},
    );
    <b>if</b> (balance_manager_map.contains(owner)) {
        *balance_manager_map.borrow&lt;<b>address</b>, VecSet&lt;ID&gt;&gt;(owner)
    } <b>else</b> {
        vec_set::empty()
    }
}
</code></pre>



</details>

<a name="orderbook_registry_is_stablecoin"></a>

## Function `is_stablecoin`

Returns whether the given coin is whitelisted


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_is_stablecoin">is_stablecoin</a>(self: &<a href="../orderbook/registry.md#orderbook_registry_Registry">orderbook::registry::Registry</a>, stable_type: <a href="../std/type_name.md#std_type_name_TypeName">std::type_name::TypeName</a>): bool
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_is_stablecoin">is_stablecoin</a>(self: &<a href="../orderbook/registry.md#orderbook_registry_Registry">Registry</a>, stable_type: TypeName): bool {
    <b>let</b> _: &<a href="../orderbook/registry.md#orderbook_registry_RegistryInner">RegistryInner</a> = self.<a href="../orderbook/registry.md#orderbook_registry_load_inner">load_inner</a>();
    <b>if</b> (
        !dynamic_field::exists_(
            &self.id,
            <a href="../orderbook/registry.md#orderbook_registry_StableCoinKey">StableCoinKey</a> {},
        )
    ) {
        <b>false</b>
    } <b>else</b> {
        <b>let</b> stable_coins: &VecSet&lt;TypeName&gt; = dynamic_field::borrow(
            &self.id,
            <a href="../orderbook/registry.md#orderbook_registry_StableCoinKey">StableCoinKey</a> {},
        );
        stable_coins.contains(&stable_type)
    }
}
</code></pre>



</details>

<a name="orderbook_registry_load_inner_mut"></a>

## Function `load_inner_mut`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_load_inner_mut">load_inner_mut</a>(self: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_Registry">orderbook::registry::Registry</a>): &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_RegistryInner">orderbook::registry::RegistryInner</a>
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_load_inner_mut">load_inner_mut</a>(self: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_Registry">Registry</a>): &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_RegistryInner">RegistryInner</a> {
    <b>let</b> inner: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_RegistryInner">RegistryInner</a> = self.inner.load_value_mut();
    <b>let</b> package_version = <a href="../orderbook/constants.md#orderbook_constants_current_version">constants::current_version</a>();
    <b>assert</b>!(inner.<a href="../orderbook/registry.md#orderbook_registry_allowed_versions">allowed_versions</a>.contains(&package_version), <a href="../orderbook/registry.md#orderbook_registry_EPackageVersionNotEnabled">EPackageVersionNotEnabled</a>);
    inner
}
</code></pre>



</details>

<a name="orderbook_registry_register_pool"></a>

## Function `register_pool`

Register a new pool in the registry.
Asserts if (Base, Quote) pool already exists or
(Quote, Base) pool already exists.


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_register_pool">register_pool</a>&lt;BaseAsset, QuoteAsset&gt;(self: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_Registry">orderbook::registry::Registry</a>, pool_id: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_register_pool">register_pool</a>&lt;BaseAsset, QuoteAsset&gt;(self: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_Registry">Registry</a>, pool_id: ID) {
    <b>let</b> self = self.<a href="../orderbook/registry.md#orderbook_registry_load_inner_mut">load_inner_mut</a>();
    <b>let</b> key = <a href="../orderbook/registry.md#orderbook_registry_PoolKey">PoolKey</a> {
        base: type_name::with_defining_ids&lt;QuoteAsset&gt;(),
        quote: type_name::with_defining_ids&lt;BaseAsset&gt;(),
    };
    <b>assert</b>!(!self.pools.contains(key), <a href="../orderbook/registry.md#orderbook_registry_EPoolAlreadyExists">EPoolAlreadyExists</a>);
    <b>let</b> key = <a href="../orderbook/registry.md#orderbook_registry_PoolKey">PoolKey</a> {
        base: type_name::with_defining_ids&lt;BaseAsset&gt;(),
        quote: type_name::with_defining_ids&lt;QuoteAsset&gt;(),
    };
    <b>assert</b>!(!self.pools.contains(key), <a href="../orderbook/registry.md#orderbook_registry_EPoolAlreadyExists">EPoolAlreadyExists</a>);
    self.pools.add(key, pool_id);
    self.<a href="../orderbook/registry.md#orderbook_registry_pool_ids">pool_ids</a>.push_back(pool_id);
}
</code></pre>



</details>

<a name="orderbook_registry_unregister_pool"></a>

## Function `unregister_pool`

Only admin can call this function


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_unregister_pool">unregister_pool</a>&lt;BaseAsset, QuoteAsset&gt;(self: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_Registry">orderbook::registry::Registry</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_unregister_pool">unregister_pool</a>&lt;BaseAsset, QuoteAsset&gt;(self: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_Registry">Registry</a>) {
    <b>let</b> self = self.<a href="../orderbook/registry.md#orderbook_registry_load_inner_mut">load_inner_mut</a>();
    <b>let</b> key = <a href="../orderbook/registry.md#orderbook_registry_PoolKey">PoolKey</a> {
        base: type_name::with_defining_ids&lt;BaseAsset&gt;(),
        quote: type_name::with_defining_ids&lt;QuoteAsset&gt;(),
    };
    <b>assert</b>!(self.pools.contains(key), <a href="../orderbook/registry.md#orderbook_registry_EPoolDoesNotExist">EPoolDoesNotExist</a>);
    self.pools.remove&lt;<a href="../orderbook/registry.md#orderbook_registry_PoolKey">PoolKey</a>, ID&gt;(key);
    // Keep the collection catalog: unregistering does not remove <a href="../orderbook/vault.md#orderbook_vault">vault</a> fees or
    // prevent existing <a href="../orderbook/pool.md#orderbook_pool">pool</a> objects from requiring settlement.
}
</code></pre>



</details>

<a name="orderbook_registry_load_inner"></a>

## Function `load_inner`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_load_inner">load_inner</a>(self: &<a href="../orderbook/registry.md#orderbook_registry_Registry">orderbook::registry::Registry</a>): &<a href="../orderbook/registry.md#orderbook_registry_RegistryInner">orderbook::registry::RegistryInner</a>
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_load_inner">load_inner</a>(self: &<a href="../orderbook/registry.md#orderbook_registry_Registry">Registry</a>): &<a href="../orderbook/registry.md#orderbook_registry_RegistryInner">RegistryInner</a> {
    <b>let</b> inner: &<a href="../orderbook/registry.md#orderbook_registry_RegistryInner">RegistryInner</a> = self.inner.load_value();
    <b>let</b> package_version = <a href="../orderbook/constants.md#orderbook_constants_current_version">constants::current_version</a>();
    <b>assert</b>!(inner.<a href="../orderbook/registry.md#orderbook_registry_allowed_versions">allowed_versions</a>.contains(&package_version), <a href="../orderbook/registry.md#orderbook_registry_EPackageVersionNotEnabled">EPackageVersionNotEnabled</a>);
    inner
}
</code></pre>



</details>

<a name="orderbook_registry_add_balance_manager"></a>

## Function `add_balance_manager`

Adds a balance_manager to the registry


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_add_balance_manager">add_balance_manager</a>(self: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_Registry">orderbook::registry::Registry</a>, owner: <b>address</b>, manager_id: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_add_balance_manager">add_balance_manager</a>(self: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_Registry">Registry</a>, owner: <b>address</b>, manager_id: ID) {
    <b>let</b> _: &<b>mut</b> <a href="../orderbook/registry.md#orderbook_registry_RegistryInner">RegistryInner</a> = self.<a href="../orderbook/registry.md#orderbook_registry_load_inner_mut">load_inner_mut</a>();
    <b>let</b> balance_manager_map: &<b>mut</b> Table&lt;<b>address</b>, VecSet&lt;ID&gt;&gt; = dynamic_field::borrow_mut(
        &<b>mut</b> self.id,
        <a href="../orderbook/registry.md#orderbook_registry_BalanceManagerKey">BalanceManagerKey</a> {},
    );
    <b>if</b> (!balance_manager_map.contains(owner)) {
        balance_manager_map.add(owner, vec_set::empty());
    };
    <b>let</b> balance_manager_ids = balance_manager_map.borrow_mut(owner);
    <b>if</b> (!balance_manager_ids.contains(&manager_id)) {
        balance_manager_ids.insert(manager_id);
    };
    <b>assert</b>!(
        balance_manager_ids.length() &lt;= <a href="../orderbook/constants.md#orderbook_constants_max_balance_managers">constants::max_balance_managers</a>(),
        <a href="../orderbook/registry.md#orderbook_registry_EMaxBalanceManagersReached">EMaxBalanceManagersReached</a>,
    );
}
</code></pre>



</details>

<a name="orderbook_registry_get_pool_id"></a>

## Function `get_pool_id`

Get the pool id for the given base and quote assets.


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_get_pool_id">get_pool_id</a>&lt;BaseAsset, QuoteAsset&gt;(self: &<a href="../orderbook/registry.md#orderbook_registry_Registry">orderbook::registry::Registry</a>): <a href="../myso/object.md#myso_object_ID">myso::object::ID</a>
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_get_pool_id">get_pool_id</a>&lt;BaseAsset, QuoteAsset&gt;(self: &<a href="../orderbook/registry.md#orderbook_registry_Registry">Registry</a>): ID {
    <b>let</b> self = self.<a href="../orderbook/registry.md#orderbook_registry_load_inner">load_inner</a>();
    <b>let</b> key = <a href="../orderbook/registry.md#orderbook_registry_PoolKey">PoolKey</a> {
        base: type_name::with_defining_ids&lt;BaseAsset&gt;(),
        quote: type_name::with_defining_ids&lt;QuoteAsset&gt;(),
    };
    <b>assert</b>!(self.pools.contains(key), <a href="../orderbook/registry.md#orderbook_registry_EPoolDoesNotExist">EPoolDoesNotExist</a>);
    *self.pools.borrow&lt;<a href="../orderbook/registry.md#orderbook_registry_PoolKey">PoolKey</a>, ID&gt;(key)
}
</code></pre>



</details>

<a name="orderbook_registry_pool_ids"></a>

## Function `pool_ids`

Enumerate every created pool, including unregistered pools with outstanding fees.


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_pool_ids">pool_ids</a>(self: &<a href="../orderbook/registry.md#orderbook_registry_Registry">orderbook::registry::Registry</a>, start: u64, limit: u64): vector&lt;<a href="../myso/object.md#myso_object_ID">myso::object::ID</a>&gt;
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_pool_ids">pool_ids</a>(self: &<a href="../orderbook/registry.md#orderbook_registry_Registry">Registry</a>, start: u64, limit: u64): vector&lt;ID&gt; {
    <b>let</b> ids = &self.<a href="../orderbook/registry.md#orderbook_registry_load_inner">load_inner</a>().<a href="../orderbook/registry.md#orderbook_registry_pool_ids">pool_ids</a>;
    <b>let</b> <b>mut</b> page = vector[];
    <b>let</b> <b>mut</b> i = start;
    <b>let</b> end = ids.length().min(start + limit.min(100));
    <b>while</b> (i &lt; end) {
        page.push_back(ids[i]);
        i = i + 1;
    };
    page
}
</code></pre>



</details>

<a name="orderbook_registry_allowed_versions"></a>

## Function `allowed_versions`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_allowed_versions">allowed_versions</a>(self: &<a href="../orderbook/registry.md#orderbook_registry_Registry">orderbook::registry::Registry</a>): <a href="../myso/vec_set.md#myso_vec_set_VecSet">myso::vec_set::VecSet</a>&lt;u64&gt;
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/registry.md#orderbook_registry_allowed_versions">allowed_versions</a>(self: &<a href="../orderbook/registry.md#orderbook_registry_Registry">Registry</a>): VecSet&lt;u64&gt; {
    <b>let</b> self = self.<a href="../orderbook/registry.md#orderbook_registry_load_inner">load_inner</a>();
    self.<a href="../orderbook/registry.md#orderbook_registry_allowed_versions">allowed_versions</a>
}
</code></pre>



</details>
