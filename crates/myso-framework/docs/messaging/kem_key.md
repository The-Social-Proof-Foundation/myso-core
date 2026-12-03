---
title: Module `messaging::kem_key`
---

Wallet ML-KEM-768 public keys for hybrid messaging data keys.

The secret stays on the device. <code><a href="../messaging/kem_key.md#messaging_kem_key_signature">signature</a></code> is the owner's Ed25519 signature
over <code><a href="../messaging/kem_key.md#messaging_kem_key_public_key">public_key</a></code>. The registry is a derived object of <code>MessagingNamespace</code>
(key <code>kem_key_registry</code>), created once at genesis.


-  [Struct `KemKeyRegistry`](#messaging_kem_key_KemKeyRegistry)
-  [Struct `KemKeyRecord`](#messaging_kem_key_KemKeyRecord)
-  [Struct `KemKeyPublished`](#messaging_kem_key_KemKeyPublished)
-  [Constants](#@Constants_0)
-  [Function `new`](#messaging_kem_key_new)
-  [Function `share`](#messaging_kem_key_share)
-  [Function `derivation_key`](#messaging_kem_key_derivation_key)
-  [Function `publish`](#messaging_kem_key_publish)
-  [Function `public_key`](#messaging_kem_key_public_key)
-  [Function `signature`](#messaging_kem_key_signature)


<pre><code><b>use</b> <a href="../messaging/version.md#messaging_version">messaging::version</a>;
<b>use</b> <a href="../myso/accumulator.md#myso_accumulator">myso::accumulator</a>;
<b>use</b> <a href="../myso/accumulator_settlement.md#myso_accumulator_settlement">myso::accumulator_settlement</a>;
<b>use</b> <a href="../myso/address.md#myso_address">myso::address</a>;
<b>use</b> <a href="../myso/bcs.md#myso_bcs">myso::bcs</a>;
<b>use</b> <a href="../myso/bootstrap_key.md#myso_bootstrap_key">myso::bootstrap_key</a>;
<b>use</b> <a href="../myso/derived_object.md#myso_derived_object">myso::derived_object</a>;
<b>use</b> <a href="../myso/dynamic_field.md#myso_dynamic_field">myso::dynamic_field</a>;
<b>use</b> <a href="../myso/event.md#myso_event">myso::event</a>;
<b>use</b> <a href="../myso/hash.md#myso_hash">myso::hash</a>;
<b>use</b> <a href="../myso/hex.md#myso_hex">myso::hex</a>;
<b>use</b> <a href="../myso/object.md#myso_object">myso::object</a>;
<b>use</b> <a href="../myso/package.md#myso_package">myso::package</a>;
<b>use</b> <a href="../myso/party.md#myso_party">myso::party</a>;
<b>use</b> <a href="../myso/table.md#myso_table">myso::table</a>;
<b>use</b> <a href="../myso/transfer.md#myso_transfer">myso::transfer</a>;
<b>use</b> <a href="../myso/tx_context.md#myso_tx_context">myso::tx_context</a>;
<b>use</b> <a href="../myso/types.md#myso_types">myso::types</a>;
<b>use</b> <a href="../myso/vec_map.md#myso_vec_map">myso::vec_map</a>;
<b>use</b> <a href="../std/address.md#std_address">std::address</a>;
<b>use</b> <a href="../std/ascii.md#std_ascii">std::ascii</a>;
<b>use</b> <a href="../std/bcs.md#std_bcs">std::bcs</a>;
<b>use</b> <a href="../std/option.md#std_option">std::option</a>;
<b>use</b> <a href="../std/string.md#std_string">std::string</a>;
<b>use</b> <a href="../std/type_name.md#std_type_name">std::type_name</a>;
<b>use</b> <a href="../std/vector.md#std_vector">std::vector</a>;
</code></pre>



<a name="messaging_kem_key_KemKeyRegistry"></a>

## Struct `KemKeyRegistry`



<pre><code><b>public</b> <b>struct</b> <a href="../messaging/kem_key.md#messaging_kem_key_KemKeyRegistry">KemKeyRegistry</a> <b>has</b> key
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
<code>keys: <a href="../myso/table.md#myso_table_Table">myso::table::Table</a>&lt;<b>address</b>, <a href="../messaging/kem_key.md#messaging_kem_key_KemKeyRecord">messaging::kem_key::KemKeyRecord</a>&gt;</code>
</dt>
<dd>
</dd>
</dl>


</details>

<a name="messaging_kem_key_KemKeyRecord"></a>

## Struct `KemKeyRecord`



<pre><code><b>public</b> <b>struct</b> <a href="../messaging/kem_key.md#messaging_kem_key_KemKeyRecord">KemKeyRecord</a> <b>has</b> <b>copy</b>, drop, store
</code></pre>



<details>
<summary>Fields</summary>


<dl>
<dt>
<code><a href="../messaging/kem_key.md#messaging_kem_key_public_key">public_key</a>: vector&lt;u8&gt;</code>
</dt>
<dd>
</dd>
<dt>
<code><a href="../messaging/kem_key.md#messaging_kem_key_signature">signature</a>: vector&lt;u8&gt;</code>
</dt>
<dd>
</dd>
</dl>


</details>

<a name="messaging_kem_key_KemKeyPublished"></a>

## Struct `KemKeyPublished`



<pre><code><b>public</b> <b>struct</b> <a href="../messaging/kem_key.md#messaging_kem_key_KemKeyPublished">KemKeyPublished</a> <b>has</b> <b>copy</b>, drop
</code></pre>



<details>
<summary>Fields</summary>


<dl>
<dt>
<code>owner: <b>address</b></code>
</dt>
<dd>
</dd>
<dt>
<code><a href="../messaging/kem_key.md#messaging_kem_key_public_key">public_key</a>: vector&lt;u8&gt;</code>
</dt>
<dd>
</dd>
</dl>


</details>

<a name="@Constants_0"></a>

## Constants


<a name="messaging_kem_key_EBadPublicKey"></a>



<pre><code><b>const</b> <a href="../messaging/kem_key.md#messaging_kem_key_EBadPublicKey">EBadPublicKey</a>: u64 = 0;
</code></pre>



<a name="messaging_kem_key_MLKEM768_PK_LEN"></a>



<pre><code><b>const</b> <a href="../messaging/kem_key.md#messaging_kem_key_MLKEM768_PK_LEN">MLKEM768_PK_LEN</a>: u64 = 1184;
</code></pre>



<a name="messaging_kem_key_ED25519_SIG_LEN"></a>



<pre><code><b>const</b> <a href="../messaging/kem_key.md#messaging_kem_key_ED25519_SIG_LEN">ED25519_SIG_LEN</a>: u64 = 64;
</code></pre>



<a name="messaging_kem_key_KEM_KEY_REGISTRY_DERIVATION_KEY"></a>



<pre><code><b>const</b> <a href="../messaging/kem_key.md#messaging_kem_key_KEM_KEY_REGISTRY_DERIVATION_KEY">KEM_KEY_REGISTRY_DERIVATION_KEY</a>: vector&lt;u8&gt; = vector[107, 101, 109, 95, 107, 101, 121, 95, 114, 101, 103, 105, 115, 116, 114, 121];
</code></pre>



<a name="messaging_kem_key_new"></a>

## Function `new`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../messaging/kem_key.md#messaging_kem_key_new">new</a>(namespace_uid: &<b>mut</b> <a href="../myso/object.md#myso_object_UID">myso::object::UID</a>, ctx: &<b>mut</b> <a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>): <a href="../messaging/kem_key.md#messaging_kem_key_KemKeyRegistry">messaging::kem_key::KemKeyRegistry</a>
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../messaging/kem_key.md#messaging_kem_key_new">new</a>(namespace_uid: &<b>mut</b> UID, ctx: &<b>mut</b> TxContext): <a href="../messaging/kem_key.md#messaging_kem_key_KemKeyRegistry">KemKeyRegistry</a> {
    <a href="../messaging/kem_key.md#messaging_kem_key_KemKeyRegistry">KemKeyRegistry</a> {
        id: derived_object::claim(namespace_uid, <a href="../messaging/kem_key.md#messaging_kem_key_KEM_KEY_REGISTRY_DERIVATION_KEY">KEM_KEY_REGISTRY_DERIVATION_KEY</a>.to_string()),
        keys: table::new(ctx),
    }
}
</code></pre>



</details>

<a name="messaging_kem_key_share"></a>

## Function `share`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../messaging/kem_key.md#messaging_kem_key_share">share</a>(self: <a href="../messaging/kem_key.md#messaging_kem_key_KemKeyRegistry">messaging::kem_key::KemKeyRegistry</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../messaging/kem_key.md#messaging_kem_key_share">share</a>(self: <a href="../messaging/kem_key.md#messaging_kem_key_KemKeyRegistry">KemKeyRegistry</a>) {
    transfer::share_object(self);
}
</code></pre>



</details>

<a name="messaging_kem_key_derivation_key"></a>

## Function `derivation_key`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../messaging/kem_key.md#messaging_kem_key_derivation_key">derivation_key</a>(): vector&lt;u8&gt;
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../messaging/kem_key.md#messaging_kem_key_derivation_key">derivation_key</a>(): vector&lt;u8&gt; {
    <a href="../messaging/kem_key.md#messaging_kem_key_KEM_KEY_REGISTRY_DERIVATION_KEY">KEM_KEY_REGISTRY_DERIVATION_KEY</a>
}
</code></pre>



</details>

<a name="messaging_kem_key_publish"></a>

## Function `publish`

Publish or replace the sender's ML-KEM-768 public key.


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/kem_key.md#messaging_kem_key_publish">publish</a>(registry: &<b>mut</b> <a href="../messaging/kem_key.md#messaging_kem_key_KemKeyRegistry">messaging::kem_key::KemKeyRegistry</a>, <a href="../messaging/version.md#messaging_version">version</a>: &<a href="../messaging/version.md#messaging_version_Version">messaging::version::Version</a>, <a href="../messaging/kem_key.md#messaging_kem_key_public_key">public_key</a>: vector&lt;u8&gt;, <a href="../messaging/kem_key.md#messaging_kem_key_signature">signature</a>: vector&lt;u8&gt;, ctx: &<a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/kem_key.md#messaging_kem_key_publish">publish</a>(
    registry: &<b>mut</b> <a href="../messaging/kem_key.md#messaging_kem_key_KemKeyRegistry">KemKeyRegistry</a>,
    <a href="../messaging/version.md#messaging_version">version</a>: &Version,
    <a href="../messaging/kem_key.md#messaging_kem_key_public_key">public_key</a>: vector&lt;u8&gt;,
    <a href="../messaging/kem_key.md#messaging_kem_key_signature">signature</a>: vector&lt;u8&gt;,
    ctx: &TxContext,
) {
    <a href="../messaging/version.md#messaging_version">version</a>.validate_version();
    <b>assert</b>!(<a href="../messaging/kem_key.md#messaging_kem_key_public_key">public_key</a>.length() == <a href="../messaging/kem_key.md#messaging_kem_key_MLKEM768_PK_LEN">MLKEM768_PK_LEN</a>, <a href="../messaging/kem_key.md#messaging_kem_key_EBadPublicKey">EBadPublicKey</a>);
    <b>assert</b>!(<a href="../messaging/kem_key.md#messaging_kem_key_signature">signature</a>.length() == <a href="../messaging/kem_key.md#messaging_kem_key_ED25519_SIG_LEN">ED25519_SIG_LEN</a>, <a href="../messaging/kem_key.md#messaging_kem_key_EBadPublicKey">EBadPublicKey</a>);
    <b>let</b> owner = ctx.sender();
    <b>if</b> (registry.keys.contains(owner)) {
        <b>let</b> record = registry.keys.borrow_mut(owner);
        record.<a href="../messaging/kem_key.md#messaging_kem_key_public_key">public_key</a> = <a href="../messaging/kem_key.md#messaging_kem_key_public_key">public_key</a>;
        record.<a href="../messaging/kem_key.md#messaging_kem_key_signature">signature</a> = <a href="../messaging/kem_key.md#messaging_kem_key_signature">signature</a>;
    } <b>else</b> {
        registry.keys.add(owner, <a href="../messaging/kem_key.md#messaging_kem_key_KemKeyRecord">KemKeyRecord</a> { <a href="../messaging/kem_key.md#messaging_kem_key_public_key">public_key</a>, <a href="../messaging/kem_key.md#messaging_kem_key_signature">signature</a> });
    };
    <b>let</b> stored = registry.keys.borrow(owner);
    event::emit(<a href="../messaging/kem_key.md#messaging_kem_key_KemKeyPublished">KemKeyPublished</a> { owner, <a href="../messaging/kem_key.md#messaging_kem_key_public_key">public_key</a>: stored.<a href="../messaging/kem_key.md#messaging_kem_key_public_key">public_key</a> });
}
</code></pre>



</details>

<a name="messaging_kem_key_public_key"></a>

## Function `public_key`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/kem_key.md#messaging_kem_key_public_key">public_key</a>(registry: &<a href="../messaging/kem_key.md#messaging_kem_key_KemKeyRegistry">messaging::kem_key::KemKeyRegistry</a>, owner: <b>address</b>): &vector&lt;u8&gt;
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/kem_key.md#messaging_kem_key_public_key">public_key</a>(registry: &<a href="../messaging/kem_key.md#messaging_kem_key_KemKeyRegistry">KemKeyRegistry</a>, owner: <b>address</b>): &vector&lt;u8&gt; {
    &registry.keys.borrow(owner).<a href="../messaging/kem_key.md#messaging_kem_key_public_key">public_key</a>
}
</code></pre>



</details>

<a name="messaging_kem_key_signature"></a>

## Function `signature`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/kem_key.md#messaging_kem_key_signature">signature</a>(registry: &<a href="../messaging/kem_key.md#messaging_kem_key_KemKeyRegistry">messaging::kem_key::KemKeyRegistry</a>, owner: <b>address</b>): &vector&lt;u8&gt;
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/kem_key.md#messaging_kem_key_signature">signature</a>(registry: &<a href="../messaging/kem_key.md#messaging_kem_key_KemKeyRegistry">KemKeyRegistry</a>, owner: <b>address</b>): &vector&lt;u8&gt; {
    &registry.keys.borrow(owner).<a href="../messaging/kem_key.md#messaging_kem_key_signature">signature</a>
}
</code></pre>



</details>
