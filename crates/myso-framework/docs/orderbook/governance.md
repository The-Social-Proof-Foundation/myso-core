---
title: Module `orderbook::governance`
---

Governance module holds the fee parameters of the <code>Pool</code> it is attached to.
The orderbook admin schedules changes, which apply at the start of the next epoch
so fills in the current epoch always use the terms they were quoted at.


-  [Struct `Governance`](#orderbook_governance_Governance)
-  [Struct `TradeParamsUpdateEvent`](#orderbook_governance_TradeParamsUpdateEvent)
-  [Constants](#@Constants_0)
-  [Function `empty`](#orderbook_governance_empty)
-  [Function `whitelisted`](#orderbook_governance_whitelisted)
-  [Function `epoch`](#orderbook_governance_epoch)
-  [Function `stable`](#orderbook_governance_stable)
-  [Function `update`](#orderbook_governance_update)
-  [Function `set_next_taker_fee`](#orderbook_governance_set_next_taker_fee)
-  [Function `set_next_maker_rebate_share`](#orderbook_governance_set_next_maker_rebate_share)
-  [Function `trade_params`](#orderbook_governance_trade_params)
-  [Function `next_trade_params`](#orderbook_governance_next_trade_params)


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
<b>use</b> <a href="../orderbook/constants.md#orderbook_constants">orderbook::constants</a>;
<b>use</b> <a href="../orderbook/trade_params.md#orderbook_trade_params">orderbook::trade_params</a>;
<b>use</b> <a href="../std/address.md#std_address">std::address</a>;
<b>use</b> <a href="../std/ascii.md#std_ascii">std::ascii</a>;
<b>use</b> <a href="../std/bcs.md#std_bcs">std::bcs</a>;
<b>use</b> <a href="../std/option.md#std_option">std::option</a>;
<b>use</b> <a href="../std/string.md#std_string">std::string</a>;
<b>use</b> <a href="../std/type_name.md#std_type_name">std::type_name</a>;
<b>use</b> <a href="../std/vector.md#std_vector">std::vector</a>;
</code></pre>



<a name="orderbook_governance_Governance"></a>

## Struct `Governance`



<pre><code><b>public</b> <b>struct</b> <a href="../orderbook/governance.md#orderbook_governance_Governance">Governance</a> <b>has</b> store
</code></pre>



<details>
<summary>Fields</summary>


<dl>
<dt>
<code><a href="../orderbook/governance.md#orderbook_governance_epoch">epoch</a>: u64</code>
</dt>
<dd>
 Tracks refreshes.
</dd>
<dt>
<code><a href="../orderbook/governance.md#orderbook_governance_whitelisted">whitelisted</a>: bool</code>
</dt>
<dd>
 If Pool is whitelisted.
</dd>
<dt>
<code><a href="../orderbook/governance.md#orderbook_governance_stable">stable</a>: bool</code>
</dt>
<dd>
 If Pool is stable or volatile.
</dd>
<dt>
<code><a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>: <a href="../orderbook/trade_params.md#orderbook_trade_params_TradeParams">orderbook::trade_params::TradeParams</a></code>
</dt>
<dd>
 Trade parameters for the current epoch.
</dd>
<dt>
<code><a href="../orderbook/governance.md#orderbook_governance_next_trade_params">next_trade_params</a>: <a href="../orderbook/trade_params.md#orderbook_trade_params_TradeParams">orderbook::trade_params::TradeParams</a></code>
</dt>
<dd>
 Trade parameters for the next epoch.
</dd>
</dl>


</details>

<a name="orderbook_governance_TradeParamsUpdateEvent"></a>

## Struct `TradeParamsUpdateEvent`

Event emitted when trade parameters take effect for a new epoch.


<pre><code><b>public</b> <b>struct</b> <a href="../orderbook/governance.md#orderbook_governance_TradeParamsUpdateEvent">TradeParamsUpdateEvent</a> <b>has</b> <b>copy</b>, drop
</code></pre>



<details>
<summary>Fields</summary>


<dl>
<dt>
<code>pool_id: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a></code>
</dt>
<dd>
</dd>
<dt>
<code>taker_fee: u64</code>
</dt>
<dd>
</dd>
<dt>
<code>maker_fee: u64</code>
</dt>
<dd>
</dd>
<dt>
<code>maker_rebate_share: u64</code>
</dt>
<dd>
</dd>
</dl>


</details>

<a name="@Constants_0"></a>

## Constants


<a name="orderbook_governance_EInvalidTakerFee"></a>



<pre><code><b>const</b> <a href="../orderbook/governance.md#orderbook_governance_EInvalidTakerFee">EInvalidTakerFee</a>: u64 = 2;
</code></pre>



<a name="orderbook_governance_EWhitelistedPoolCannotChange"></a>



<pre><code><b>const</b> <a href="../orderbook/governance.md#orderbook_governance_EWhitelistedPoolCannotChange">EWhitelistedPoolCannotChange</a>: u64 = 5;
</code></pre>



<a name="orderbook_governance_EInvalidMakerRebateShare"></a>



<pre><code><b>const</b> <a href="../orderbook/governance.md#orderbook_governance_EInvalidMakerRebateShare">EInvalidMakerRebateShare</a>: u64 = 6;
</code></pre>



<a name="orderbook_governance_FEE_MULTIPLE"></a>



<pre><code><b>const</b> <a href="../orderbook/governance.md#orderbook_governance_FEE_MULTIPLE">FEE_MULTIPLE</a>: u64 = 1000;
</code></pre>



<a name="orderbook_governance_MIN_TAKER_STABLE"></a>



<pre><code><b>const</b> <a href="../orderbook/governance.md#orderbook_governance_MIN_TAKER_STABLE">MIN_TAKER_STABLE</a>: u64 = 10000;
</code></pre>



<a name="orderbook_governance_MAX_TAKER_STABLE"></a>



<pre><code><b>const</b> <a href="../orderbook/governance.md#orderbook_governance_MAX_TAKER_STABLE">MAX_TAKER_STABLE</a>: u64 = 100000;
</code></pre>



<a name="orderbook_governance_MIN_TAKER_VOLATILE"></a>



<pre><code><b>const</b> <a href="../orderbook/governance.md#orderbook_governance_MIN_TAKER_VOLATILE">MIN_TAKER_VOLATILE</a>: u64 = 100000;
</code></pre>



<a name="orderbook_governance_MAX_TAKER_VOLATILE"></a>



<pre><code><b>const</b> <a href="../orderbook/governance.md#orderbook_governance_MAX_TAKER_VOLATILE">MAX_TAKER_VOLATILE</a>: u64 = 1000000;
</code></pre>



<a name="orderbook_governance_empty"></a>

## Function `empty`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/governance.md#orderbook_governance_empty">empty</a>(<a href="../orderbook/governance.md#orderbook_governance_whitelisted">whitelisted</a>: bool, stable_pool: bool, ctx: &<a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>): <a href="../orderbook/governance.md#orderbook_governance_Governance">orderbook::governance::Governance</a>
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/governance.md#orderbook_governance_empty">empty</a>(<a href="../orderbook/governance.md#orderbook_governance_whitelisted">whitelisted</a>: bool, stable_pool: bool, ctx: &TxContext): <a href="../orderbook/governance.md#orderbook_governance_Governance">Governance</a> {
    <b>let</b> default_taker = <b>if</b> (<a href="../orderbook/governance.md#orderbook_governance_whitelisted">whitelisted</a>) {
        0
    } <b>else</b> <b>if</b> (stable_pool) {
        <a href="../orderbook/governance.md#orderbook_governance_MAX_TAKER_STABLE">MAX_TAKER_STABLE</a>
    } <b>else</b> {
        <a href="../orderbook/governance.md#orderbook_governance_MAX_TAKER_VOLATILE">MAX_TAKER_VOLATILE</a>
    };
    <b>let</b> params = <a href="../orderbook/trade_params.md#orderbook_trade_params_new">trade_params::new</a>(default_taker, 0, <a href="../orderbook/constants.md#orderbook_constants_default_maker_rebate_share">constants::default_maker_rebate_share</a>());
    <a href="../orderbook/governance.md#orderbook_governance_Governance">Governance</a> {
        <a href="../orderbook/governance.md#orderbook_governance_epoch">epoch</a>: ctx.<a href="../orderbook/governance.md#orderbook_governance_epoch">epoch</a>(),
        <a href="../orderbook/governance.md#orderbook_governance_whitelisted">whitelisted</a>,
        <a href="../orderbook/governance.md#orderbook_governance_stable">stable</a>: stable_pool,
        <a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>: params,
        <a href="../orderbook/governance.md#orderbook_governance_next_trade_params">next_trade_params</a>: params,
    }
}
</code></pre>



</details>

<a name="orderbook_governance_whitelisted"></a>

## Function `whitelisted`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/governance.md#orderbook_governance_whitelisted">whitelisted</a>(self: &<a href="../orderbook/governance.md#orderbook_governance_Governance">orderbook::governance::Governance</a>): bool
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/governance.md#orderbook_governance_whitelisted">whitelisted</a>(self: &<a href="../orderbook/governance.md#orderbook_governance_Governance">Governance</a>): bool {
    self.<a href="../orderbook/governance.md#orderbook_governance_whitelisted">whitelisted</a>
}
</code></pre>



</details>

<a name="orderbook_governance_epoch"></a>

## Function `epoch`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/governance.md#orderbook_governance_epoch">epoch</a>(self: &<a href="../orderbook/governance.md#orderbook_governance_Governance">orderbook::governance::Governance</a>): u64
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/governance.md#orderbook_governance_epoch">epoch</a>(self: &<a href="../orderbook/governance.md#orderbook_governance_Governance">Governance</a>): u64 {
    self.<a href="../orderbook/governance.md#orderbook_governance_epoch">epoch</a>
}
</code></pre>



</details>

<a name="orderbook_governance_stable"></a>

## Function `stable`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/governance.md#orderbook_governance_stable">stable</a>(self: &<a href="../orderbook/governance.md#orderbook_governance_Governance">orderbook::governance::Governance</a>): bool
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/governance.md#orderbook_governance_stable">stable</a>(self: &<a href="../orderbook/governance.md#orderbook_governance_Governance">Governance</a>): bool {
    self.<a href="../orderbook/governance.md#orderbook_governance_stable">stable</a>
}
</code></pre>



</details>

<a name="orderbook_governance_update"></a>

## Function `update`

Update the governance state. This is called at the start of every epoch.


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/governance.md#orderbook_governance_update">update</a>(self: &<b>mut</b> <a href="../orderbook/governance.md#orderbook_governance_Governance">orderbook::governance::Governance</a>, pool_id: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a>, ctx: &<a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/governance.md#orderbook_governance_update">update</a>(self: &<b>mut</b> <a href="../orderbook/governance.md#orderbook_governance_Governance">Governance</a>, pool_id: ID, ctx: &TxContext) {
    <b>let</b> <a href="../orderbook/governance.md#orderbook_governance_epoch">epoch</a> = ctx.<a href="../orderbook/governance.md#orderbook_governance_epoch">epoch</a>();
    <b>if</b> (self.<a href="../orderbook/governance.md#orderbook_governance_epoch">epoch</a> == <a href="../orderbook/governance.md#orderbook_governance_epoch">epoch</a>) <b>return</b>;
    self.<a href="../orderbook/governance.md#orderbook_governance_epoch">epoch</a> = <a href="../orderbook/governance.md#orderbook_governance_epoch">epoch</a>;
    self.<a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a> = self.<a href="../orderbook/governance.md#orderbook_governance_next_trade_params">next_trade_params</a>;
    event::emit(<a href="../orderbook/governance.md#orderbook_governance_TradeParamsUpdateEvent">TradeParamsUpdateEvent</a> {
        pool_id,
        taker_fee: self.<a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>.taker_fee(),
        maker_fee: self.<a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>.maker_fee(),
        maker_rebate_share: self.<a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>.maker_rebate_share(),
    });
}
</code></pre>



</details>

<a name="orderbook_governance_set_next_taker_fee"></a>

## Function `set_next_taker_fee`

Schedule the taker fee for the next epoch, within the pool class bounds.


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/governance.md#orderbook_governance_set_next_taker_fee">set_next_taker_fee</a>(self: &<b>mut</b> <a href="../orderbook/governance.md#orderbook_governance_Governance">orderbook::governance::Governance</a>, taker_fee: u64)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/governance.md#orderbook_governance_set_next_taker_fee">set_next_taker_fee</a>(self: &<b>mut</b> <a href="../orderbook/governance.md#orderbook_governance_Governance">Governance</a>, taker_fee: u64) {
    <b>assert</b>!(!self.<a href="../orderbook/governance.md#orderbook_governance_whitelisted">whitelisted</a>, <a href="../orderbook/governance.md#orderbook_governance_EWhitelistedPoolCannotChange">EWhitelistedPoolCannotChange</a>);
    <b>assert</b>!(taker_fee % <a href="../orderbook/governance.md#orderbook_governance_FEE_MULTIPLE">FEE_MULTIPLE</a> == 0, <a href="../orderbook/governance.md#orderbook_governance_EInvalidTakerFee">EInvalidTakerFee</a>);
    <b>let</b> (min, max) = <b>if</b> (self.<a href="../orderbook/governance.md#orderbook_governance_stable">stable</a>) {
        (<a href="../orderbook/governance.md#orderbook_governance_MIN_TAKER_STABLE">MIN_TAKER_STABLE</a>, <a href="../orderbook/governance.md#orderbook_governance_MAX_TAKER_STABLE">MAX_TAKER_STABLE</a>)
    } <b>else</b> {
        (<a href="../orderbook/governance.md#orderbook_governance_MIN_TAKER_VOLATILE">MIN_TAKER_VOLATILE</a>, <a href="../orderbook/governance.md#orderbook_governance_MAX_TAKER_VOLATILE">MAX_TAKER_VOLATILE</a>)
    };
    <b>assert</b>!(taker_fee &gt;= min && taker_fee &lt;= max, <a href="../orderbook/governance.md#orderbook_governance_EInvalidTakerFee">EInvalidTakerFee</a>);
    self.<a href="../orderbook/governance.md#orderbook_governance_next_trade_params">next_trade_params</a> =
        <a href="../orderbook/trade_params.md#orderbook_trade_params_new">trade_params::new</a>(
            taker_fee,
            self.<a href="../orderbook/governance.md#orderbook_governance_next_trade_params">next_trade_params</a>.maker_fee(),
            self.<a href="../orderbook/governance.md#orderbook_governance_next_trade_params">next_trade_params</a>.maker_rebate_share(),
        );
}
</code></pre>



</details>

<a name="orderbook_governance_set_next_maker_rebate_share"></a>

## Function `set_next_maker_rebate_share`

Schedule the maker rebate share for the next epoch, within the protocol bounds.


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/governance.md#orderbook_governance_set_next_maker_rebate_share">set_next_maker_rebate_share</a>(self: &<b>mut</b> <a href="../orderbook/governance.md#orderbook_governance_Governance">orderbook::governance::Governance</a>, maker_rebate_share: u64)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/governance.md#orderbook_governance_set_next_maker_rebate_share">set_next_maker_rebate_share</a>(self: &<b>mut</b> <a href="../orderbook/governance.md#orderbook_governance_Governance">Governance</a>, maker_rebate_share: u64) {
    <b>assert</b>!(!self.<a href="../orderbook/governance.md#orderbook_governance_whitelisted">whitelisted</a>, <a href="../orderbook/governance.md#orderbook_governance_EWhitelistedPoolCannotChange">EWhitelistedPoolCannotChange</a>);
    <b>assert</b>!(
        maker_rebate_share &gt;= <a href="../orderbook/constants.md#orderbook_constants_min_maker_rebate_share">constants::min_maker_rebate_share</a>()
            && maker_rebate_share &lt;= <a href="../orderbook/constants.md#orderbook_constants_max_maker_rebate_share">constants::max_maker_rebate_share</a>(),
        <a href="../orderbook/governance.md#orderbook_governance_EInvalidMakerRebateShare">EInvalidMakerRebateShare</a>,
    );
    self.<a href="../orderbook/governance.md#orderbook_governance_next_trade_params">next_trade_params</a> =
        <a href="../orderbook/trade_params.md#orderbook_trade_params_new">trade_params::new</a>(
            self.<a href="../orderbook/governance.md#orderbook_governance_next_trade_params">next_trade_params</a>.taker_fee(),
            self.<a href="../orderbook/governance.md#orderbook_governance_next_trade_params">next_trade_params</a>.maker_fee(),
            maker_rebate_share,
        );
}
</code></pre>



</details>

<a name="orderbook_governance_trade_params"></a>

## Function `trade_params`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>(self: &<a href="../orderbook/governance.md#orderbook_governance_Governance">orderbook::governance::Governance</a>): <a href="../orderbook/trade_params.md#orderbook_trade_params_TradeParams">orderbook::trade_params::TradeParams</a>
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>(self: &<a href="../orderbook/governance.md#orderbook_governance_Governance">Governance</a>): TradeParams {
    self.<a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>
}
</code></pre>



</details>

<a name="orderbook_governance_next_trade_params"></a>

## Function `next_trade_params`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/governance.md#orderbook_governance_next_trade_params">next_trade_params</a>(self: &<a href="../orderbook/governance.md#orderbook_governance_Governance">orderbook::governance::Governance</a>): <a href="../orderbook/trade_params.md#orderbook_trade_params_TradeParams">orderbook::trade_params::TradeParams</a>
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/governance.md#orderbook_governance_next_trade_params">next_trade_params</a>(self: &<a href="../orderbook/governance.md#orderbook_governance_Governance">Governance</a>): TradeParams {
    self.<a href="../orderbook/governance.md#orderbook_governance_next_trade_params">next_trade_params</a>
}
</code></pre>



</details>
