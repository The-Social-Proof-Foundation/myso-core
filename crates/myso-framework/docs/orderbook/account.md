---
title: Module `orderbook::account`
---

Account module manages the account data for each user.


-  [Struct `Account`](#orderbook_account_Account)
-  [Constants](#@Constants_0)
-  [Function `open_orders`](#orderbook_account_open_orders)
-  [Function `taker_volume`](#orderbook_account_taker_volume)
-  [Function `maker_volume`](#orderbook_account_maker_volume)
-  [Function `total_volume`](#orderbook_account_total_volume)
-  [Function `epoch`](#orderbook_account_epoch)
-  [Function `settled_balances`](#orderbook_account_settled_balances)
-  [Function `empty`](#orderbook_account_empty)
-  [Function `update`](#orderbook_account_update)
-  [Function `process_maker_fill`](#orderbook_account_process_maker_fill)
-  [Function `add_taker_volume`](#orderbook_account_add_taker_volume)
-  [Function `add_settled_balances`](#orderbook_account_add_settled_balances)
-  [Function `debit_received_fee`](#orderbook_account_debit_received_fee)
-  [Function `add_owed_balances`](#orderbook_account_add_owed_balances)
-  [Function `settle`](#orderbook_account_settle)
-  [Function `add_order`](#orderbook_account_add_order)
-  [Function `remove_order`](#orderbook_account_remove_order)


<pre><code><b>use</b> <a href="../myso/accumulator.md#myso_accumulator">myso::accumulator</a>;
<b>use</b> <a href="../myso/accumulator_settlement.md#myso_accumulator_settlement">myso::accumulator_settlement</a>;
<b>use</b> <a href="../myso/address.md#myso_address">myso::address</a>;
<b>use</b> <a href="../myso/bcs.md#myso_bcs">myso::bcs</a>;
<b>use</b> <a href="../myso/dynamic_field.md#myso_dynamic_field">myso::dynamic_field</a>;
<b>use</b> <a href="../myso/event.md#myso_event">myso::event</a>;
<b>use</b> <a href="../myso/hash.md#myso_hash">myso::hash</a>;
<b>use</b> <a href="../myso/hex.md#myso_hex">myso::hex</a>;
<b>use</b> <a href="../myso/object.md#myso_object">myso::object</a>;
<b>use</b> <a href="../myso/party.md#myso_party">myso::party</a>;
<b>use</b> <a href="../myso/transfer.md#myso_transfer">myso::transfer</a>;
<b>use</b> <a href="../myso/tx_context.md#myso_tx_context">myso::tx_context</a>;
<b>use</b> <a href="../myso/vec_map.md#myso_vec_map">myso::vec_map</a>;
<b>use</b> <a href="../myso/vec_set.md#myso_vec_set">myso::vec_set</a>;
<b>use</b> <a href="../orderbook/balances.md#orderbook_balances">orderbook::balances</a>;
<b>use</b> <a href="../orderbook/constants.md#orderbook_constants">orderbook::constants</a>;
<b>use</b> <a href="../orderbook/fill.md#orderbook_fill">orderbook::fill</a>;
<b>use</b> <a href="../orderbook/math.md#orderbook_math">orderbook::math</a>;
<b>use</b> <a href="../orderbook/myso_price.md#orderbook_myso_price">orderbook::myso_price</a>;
<b>use</b> <a href="../std/address.md#std_address">std::address</a>;
<b>use</b> <a href="../std/ascii.md#std_ascii">std::ascii</a>;
<b>use</b> <a href="../std/bcs.md#std_bcs">std::bcs</a>;
<b>use</b> <a href="../std/option.md#std_option">std::option</a>;
<b>use</b> <a href="../std/string.md#std_string">std::string</a>;
<b>use</b> <a href="../std/type_name.md#std_type_name">std::type_name</a>;
<b>use</b> <a href="../std/u128.md#std_u128">std::u128</a>;
<b>use</b> <a href="../std/vector.md#std_vector">std::vector</a>;
</code></pre>



<a name="orderbook_account_Account"></a>

## Struct `Account`

Account data that is updated every epoch.
One Account struct per BalanceManager object.


<pre><code><b>public</b> <b>struct</b> <a href="../orderbook/account.md#orderbook_account_Account">Account</a> <b>has</b> <b>copy</b>, drop, store
</code></pre>



<details>
<summary>Fields</summary>


<dl>
<dt>
<code><a href="../orderbook/account.md#orderbook_account_epoch">epoch</a>: u64</code>
</dt>
<dd>
</dd>
<dt>
<code><a href="../orderbook/account.md#orderbook_account_open_orders">open_orders</a>: <a href="../myso/vec_set.md#myso_vec_set_VecSet">myso::vec_set::VecSet</a>&lt;u128&gt;</code>
</dt>
<dd>
</dd>
<dt>
<code><a href="../orderbook/account.md#orderbook_account_taker_volume">taker_volume</a>: u128</code>
</dt>
<dd>
</dd>
<dt>
<code><a href="../orderbook/account.md#orderbook_account_maker_volume">maker_volume</a>: u128</code>
</dt>
<dd>
</dd>
<dt>
<code><a href="../orderbook/account.md#orderbook_account_settled_balances">settled_balances</a>: <a href="../orderbook/balances.md#orderbook_balances_Balances">orderbook::balances::Balances</a></code>
</dt>
<dd>
</dd>
<dt>
<code>owed_balances: <a href="../orderbook/balances.md#orderbook_balances_Balances">orderbook::balances::Balances</a></code>
</dt>
<dd>
</dd>
</dl>


</details>

<a name="@Constants_0"></a>

## Constants


<a name="orderbook_account_EFeeConsumesOutput"></a>



<pre><code><b>const</b> <a href="../orderbook/account.md#orderbook_account_EFeeConsumesOutput">EFeeConsumesOutput</a>: u64 = 0;
</code></pre>



<a name="orderbook_account_open_orders"></a>

## Function `open_orders`



<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/account.md#orderbook_account_open_orders">open_orders</a>(self: &<a href="../orderbook/account.md#orderbook_account_Account">orderbook::account::Account</a>): <a href="../myso/vec_set.md#myso_vec_set_VecSet">myso::vec_set::VecSet</a>&lt;u128&gt;
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/account.md#orderbook_account_open_orders">open_orders</a>(self: &<a href="../orderbook/account.md#orderbook_account_Account">Account</a>): VecSet&lt;u128&gt; {
    self.<a href="../orderbook/account.md#orderbook_account_open_orders">open_orders</a>
}
</code></pre>



</details>

<a name="orderbook_account_taker_volume"></a>

## Function `taker_volume`



<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/account.md#orderbook_account_taker_volume">taker_volume</a>(self: &<a href="../orderbook/account.md#orderbook_account_Account">orderbook::account::Account</a>): u128
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/account.md#orderbook_account_taker_volume">taker_volume</a>(self: &<a href="../orderbook/account.md#orderbook_account_Account">Account</a>): u128 {
    self.<a href="../orderbook/account.md#orderbook_account_taker_volume">taker_volume</a>
}
</code></pre>



</details>

<a name="orderbook_account_maker_volume"></a>

## Function `maker_volume`



<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/account.md#orderbook_account_maker_volume">maker_volume</a>(self: &<a href="../orderbook/account.md#orderbook_account_Account">orderbook::account::Account</a>): u128
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/account.md#orderbook_account_maker_volume">maker_volume</a>(self: &<a href="../orderbook/account.md#orderbook_account_Account">Account</a>): u128 {
    self.<a href="../orderbook/account.md#orderbook_account_maker_volume">maker_volume</a>
}
</code></pre>



</details>

<a name="orderbook_account_total_volume"></a>

## Function `total_volume`



<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/account.md#orderbook_account_total_volume">total_volume</a>(self: &<a href="../orderbook/account.md#orderbook_account_Account">orderbook::account::Account</a>): u128
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/account.md#orderbook_account_total_volume">total_volume</a>(self: &<a href="../orderbook/account.md#orderbook_account_Account">Account</a>): u128 {
    self.<a href="../orderbook/account.md#orderbook_account_taker_volume">taker_volume</a> + self.<a href="../orderbook/account.md#orderbook_account_maker_volume">maker_volume</a>
}
</code></pre>



</details>

<a name="orderbook_account_epoch"></a>

## Function `epoch`



<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/account.md#orderbook_account_epoch">epoch</a>(self: &<a href="../orderbook/account.md#orderbook_account_Account">orderbook::account::Account</a>): u64
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/account.md#orderbook_account_epoch">epoch</a>(self: &<a href="../orderbook/account.md#orderbook_account_Account">Account</a>): u64 {
    self.<a href="../orderbook/account.md#orderbook_account_epoch">epoch</a>
}
</code></pre>



</details>

<a name="orderbook_account_settled_balances"></a>

## Function `settled_balances`



<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/account.md#orderbook_account_settled_balances">settled_balances</a>(self: &<a href="../orderbook/account.md#orderbook_account_Account">orderbook::account::Account</a>): <a href="../orderbook/balances.md#orderbook_balances_Balances">orderbook::balances::Balances</a>
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../orderbook/account.md#orderbook_account_settled_balances">settled_balances</a>(self: &<a href="../orderbook/account.md#orderbook_account_Account">Account</a>): Balances {
    self.<a href="../orderbook/account.md#orderbook_account_settled_balances">settled_balances</a>
}
</code></pre>



</details>

<a name="orderbook_account_empty"></a>

## Function `empty`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/account.md#orderbook_account_empty">empty</a>(ctx: &<a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>): <a href="../orderbook/account.md#orderbook_account_Account">orderbook::account::Account</a>
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/account.md#orderbook_account_empty">empty</a>(ctx: &TxContext): <a href="../orderbook/account.md#orderbook_account_Account">Account</a> {
    <a href="../orderbook/account.md#orderbook_account_Account">Account</a> {
        <a href="../orderbook/account.md#orderbook_account_epoch">epoch</a>: ctx.<a href="../orderbook/account.md#orderbook_account_epoch">epoch</a>(),
        <a href="../orderbook/account.md#orderbook_account_open_orders">open_orders</a>: vec_set::empty(),
        <a href="../orderbook/account.md#orderbook_account_taker_volume">taker_volume</a>: 0,
        <a href="../orderbook/account.md#orderbook_account_maker_volume">maker_volume</a>: 0,
        <a href="../orderbook/account.md#orderbook_account_settled_balances">settled_balances</a>: <a href="../orderbook/balances.md#orderbook_balances_empty">balances::empty</a>(),
        owed_balances: <a href="../orderbook/balances.md#orderbook_balances_empty">balances::empty</a>(),
    }
}
</code></pre>



</details>

<a name="orderbook_account_update"></a>

## Function `update`

Reset the per-epoch volumes when the epoch changes.


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/account.md#orderbook_account_update">update</a>(self: &<b>mut</b> <a href="../orderbook/account.md#orderbook_account_Account">orderbook::account::Account</a>, ctx: &<a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/account.md#orderbook_account_update">update</a>(self: &<b>mut</b> <a href="../orderbook/account.md#orderbook_account_Account">Account</a>, ctx: &TxContext) {
    <b>if</b> (self.<a href="../orderbook/account.md#orderbook_account_epoch">epoch</a> == ctx.<a href="../orderbook/account.md#orderbook_account_epoch">epoch</a>()) <b>return</b>;
    self.<a href="../orderbook/account.md#orderbook_account_epoch">epoch</a> = ctx.<a href="../orderbook/account.md#orderbook_account_epoch">epoch</a>();
    self.<a href="../orderbook/account.md#orderbook_account_maker_volume">maker_volume</a> = 0;
    self.<a href="../orderbook/account.md#orderbook_account_taker_volume">taker_volume</a> = 0;
}
</code></pre>



</details>

<a name="orderbook_account_process_maker_fill"></a>

## Function `process_maker_fill`

Given a fill, update the account balances and volumes as the maker.


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/account.md#orderbook_account_process_maker_fill">process_maker_fill</a>(self: &<b>mut</b> <a href="../orderbook/account.md#orderbook_account_Account">orderbook::account::Account</a>, <a href="../orderbook/fill.md#orderbook_fill">fill</a>: &<a href="../orderbook/fill.md#orderbook_fill_Fill">orderbook::fill::Fill</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/account.md#orderbook_account_process_maker_fill">process_maker_fill</a>(self: &<b>mut</b> <a href="../orderbook/account.md#orderbook_account_Account">Account</a>, <a href="../orderbook/fill.md#orderbook_fill">fill</a>: &Fill) {
    <b>let</b> <a href="../orderbook/account.md#orderbook_account_settled_balances">settled_balances</a> = <a href="../orderbook/fill.md#orderbook_fill">fill</a>.get_settled_maker_quantities();
    self.<a href="../orderbook/account.md#orderbook_account_settled_balances">settled_balances</a>.add_balances(<a href="../orderbook/account.md#orderbook_account_settled_balances">settled_balances</a>);
    <b>if</b> (!<a href="../orderbook/fill.md#orderbook_fill">fill</a>.expired()) {
        self.<a href="../orderbook/account.md#orderbook_account_maker_volume">maker_volume</a> = self.<a href="../orderbook/account.md#orderbook_account_maker_volume">maker_volume</a> + (<a href="../orderbook/fill.md#orderbook_fill">fill</a>.base_quantity() <b>as</b> u128);
    };
    <b>if</b> (<a href="../orderbook/fill.md#orderbook_fill">fill</a>.expired() || <a href="../orderbook/fill.md#orderbook_fill">fill</a>.completed()) {
        self.<a href="../orderbook/account.md#orderbook_account_open_orders">open_orders</a>.remove(&<a href="../orderbook/fill.md#orderbook_fill">fill</a>.maker_order_id());
    }
}
</code></pre>



</details>

<a name="orderbook_account_add_taker_volume"></a>

## Function `add_taker_volume`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/account.md#orderbook_account_add_taker_volume">add_taker_volume</a>(self: &<b>mut</b> <a href="../orderbook/account.md#orderbook_account_Account">orderbook::account::Account</a>, volume: u64)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/account.md#orderbook_account_add_taker_volume">add_taker_volume</a>(self: &<b>mut</b> <a href="../orderbook/account.md#orderbook_account_Account">Account</a>, volume: u64) {
    self.<a href="../orderbook/account.md#orderbook_account_taker_volume">taker_volume</a> = self.<a href="../orderbook/account.md#orderbook_account_taker_volume">taker_volume</a> + (volume <b>as</b> u128);
}
</code></pre>



</details>

<a name="orderbook_account_add_settled_balances"></a>

## Function `add_settled_balances`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/account.md#orderbook_account_add_settled_balances">add_settled_balances</a>(self: &<b>mut</b> <a href="../orderbook/account.md#orderbook_account_Account">orderbook::account::Account</a>, <a href="../orderbook/balances.md#orderbook_balances">balances</a>: <a href="../orderbook/balances.md#orderbook_balances_Balances">orderbook::balances::Balances</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/account.md#orderbook_account_add_settled_balances">add_settled_balances</a>(self: &<b>mut</b> <a href="../orderbook/account.md#orderbook_account_Account">Account</a>, <a href="../orderbook/balances.md#orderbook_balances">balances</a>: Balances) {
    self.<a href="../orderbook/account.md#orderbook_account_settled_balances">settled_balances</a>.add_balances(<a href="../orderbook/balances.md#orderbook_balances">balances</a>);
}
</code></pre>



</details>

<a name="orderbook_account_debit_received_fee"></a>

## Function `debit_received_fee`

Remove a received-asset trading fee from a maker credit. The fee must be smaller than the output.


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/account.md#orderbook_account_debit_received_fee">debit_received_fee</a>(self: &<b>mut</b> <a href="../orderbook/account.md#orderbook_account_Account">orderbook::account::Account</a>, fee: <a href="../orderbook/balances.md#orderbook_balances_Balances">orderbook::balances::Balances</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/account.md#orderbook_account_debit_received_fee">debit_received_fee</a>(self: &<b>mut</b> <a href="../orderbook/account.md#orderbook_account_Account">Account</a>, fee: Balances) {
    <b>if</b> (fee.base() &gt; 0) {
        <b>assert</b>!(self.<a href="../orderbook/account.md#orderbook_account_settled_balances">settled_balances</a>.base() &gt; fee.base(), <a href="../orderbook/account.md#orderbook_account_EFeeConsumesOutput">EFeeConsumesOutput</a>);
        self.<a href="../orderbook/account.md#orderbook_account_settled_balances">settled_balances</a>.sub_base(fee.base());
    };
    <b>if</b> (fee.quote() &gt; 0) {
        <b>assert</b>!(self.<a href="../orderbook/account.md#orderbook_account_settled_balances">settled_balances</a>.quote() &gt; fee.quote(), <a href="../orderbook/account.md#orderbook_account_EFeeConsumesOutput">EFeeConsumesOutput</a>);
        self.<a href="../orderbook/account.md#orderbook_account_settled_balances">settled_balances</a>.sub_quote(fee.quote());
    };
}
</code></pre>



</details>

<a name="orderbook_account_add_owed_balances"></a>

## Function `add_owed_balances`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/account.md#orderbook_account_add_owed_balances">add_owed_balances</a>(self: &<b>mut</b> <a href="../orderbook/account.md#orderbook_account_Account">orderbook::account::Account</a>, <a href="../orderbook/balances.md#orderbook_balances">balances</a>: <a href="../orderbook/balances.md#orderbook_balances_Balances">orderbook::balances::Balances</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/account.md#orderbook_account_add_owed_balances">add_owed_balances</a>(self: &<b>mut</b> <a href="../orderbook/account.md#orderbook_account_Account">Account</a>, <a href="../orderbook/balances.md#orderbook_balances">balances</a>: Balances) {
    self.owed_balances.add_balances(<a href="../orderbook/balances.md#orderbook_balances">balances</a>);
}
</code></pre>



</details>

<a name="orderbook_account_settle"></a>

## Function `settle`

Settle the account balances. Returns the settled and
owed balances by this account. Vault uses these values
to perform any necessary transfers.


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/account.md#orderbook_account_settle">settle</a>(self: &<b>mut</b> <a href="../orderbook/account.md#orderbook_account_Account">orderbook::account::Account</a>): (<a href="../orderbook/balances.md#orderbook_balances_Balances">orderbook::balances::Balances</a>, <a href="../orderbook/balances.md#orderbook_balances_Balances">orderbook::balances::Balances</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/account.md#orderbook_account_settle">settle</a>(self: &<b>mut</b> <a href="../orderbook/account.md#orderbook_account_Account">Account</a>): (Balances, Balances) {
    <b>let</b> settled = self.<a href="../orderbook/account.md#orderbook_account_settled_balances">settled_balances</a>.reset();
    <b>let</b> owed = self.owed_balances.reset();
    (settled, owed)
}
</code></pre>



</details>

<a name="orderbook_account_add_order"></a>

## Function `add_order`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/account.md#orderbook_account_add_order">add_order</a>(self: &<b>mut</b> <a href="../orderbook/account.md#orderbook_account_Account">orderbook::account::Account</a>, order_id: u128)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/account.md#orderbook_account_add_order">add_order</a>(self: &<b>mut</b> <a href="../orderbook/account.md#orderbook_account_Account">Account</a>, order_id: u128) {
    self.<a href="../orderbook/account.md#orderbook_account_open_orders">open_orders</a>.insert(order_id);
}
</code></pre>



</details>

<a name="orderbook_account_remove_order"></a>

## Function `remove_order`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/account.md#orderbook_account_remove_order">remove_order</a>(self: &<b>mut</b> <a href="../orderbook/account.md#orderbook_account_Account">orderbook::account::Account</a>, order_id: u128)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/account.md#orderbook_account_remove_order">remove_order</a>(self: &<b>mut</b> <a href="../orderbook/account.md#orderbook_account_Account">Account</a>, order_id: u128) {
    self.<a href="../orderbook/account.md#orderbook_account_open_orders">open_orders</a>.remove(&order_id)
}
</code></pre>



</details>
