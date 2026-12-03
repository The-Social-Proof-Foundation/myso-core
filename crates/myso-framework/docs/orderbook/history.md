---
title: Module `orderbook::history`
---

History module tracks the volume and fee data for the current epoch and past
epochs. Past maker fees are used to calculate fills for old orders.


-  [Struct `Volumes`](#orderbook_history_Volumes)
-  [Struct `History`](#orderbook_history_History)
-  [Struct `EpochData`](#orderbook_history_EpochData)
-  [Constants](#@Constants_0)
-  [Function `empty`](#orderbook_history_empty)
-  [Function `update`](#orderbook_history_update)
-  [Function `reset_volumes`](#orderbook_history_reset_volumes)
-  [Function `add_volume`](#orderbook_history_add_volume)
-  [Function `maker_rebate`](#orderbook_history_maker_rebate)
-  [Function `add_maker_rebates_paid`](#orderbook_history_add_maker_rebates_paid)
-  [Function `historic_maker_fee`](#orderbook_history_historic_maker_fee)
-  [Function `add_total_fees_collected`](#orderbook_history_add_total_fees_collected)
-  [Function `new_volumes`](#orderbook_history_new_volumes)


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
<b>use</b> <a href="../myso/table.md#myso_table">myso::table</a>;
<b>use</b> <a href="../myso/transfer.md#myso_transfer">myso::transfer</a>;
<b>use</b> <a href="../myso/tx_context.md#myso_tx_context">myso::tx_context</a>;
<b>use</b> <a href="../myso/vec_map.md#myso_vec_map">myso::vec_map</a>;
<b>use</b> <a href="../orderbook/balances.md#orderbook_balances">orderbook::balances</a>;
<b>use</b> <a href="../orderbook/constants.md#orderbook_constants">orderbook::constants</a>;
<b>use</b> <a href="../orderbook/math.md#orderbook_math">orderbook::math</a>;
<b>use</b> <a href="../orderbook/trade_params.md#orderbook_trade_params">orderbook::trade_params</a>;
<b>use</b> <a href="../std/address.md#std_address">std::address</a>;
<b>use</b> <a href="../std/ascii.md#std_ascii">std::ascii</a>;
<b>use</b> <a href="../std/bcs.md#std_bcs">std::bcs</a>;
<b>use</b> <a href="../std/option.md#std_option">std::option</a>;
<b>use</b> <a href="../std/string.md#std_string">std::string</a>;
<b>use</b> <a href="../std/type_name.md#std_type_name">std::type_name</a>;
<b>use</b> <a href="../std/u128.md#std_u128">std::u128</a>;
<b>use</b> <a href="../std/vector.md#std_vector">std::vector</a>;
</code></pre>



<a name="orderbook_history_Volumes"></a>

## Struct `Volumes`

<code><a href="../orderbook/history.md#orderbook_history_Volumes">Volumes</a></code> represents volume data for a single epoch.
Using flashloans on a whitelisted pool, assuming 1_000_000 * 1_000_000_000
in volume per trade, at 1 trade per millisecond, the total volume can reach
1_000_000 * 1_000_000_000 * 1000 * 60 * 60 * 24 * 365 = 8.64e22 in one
epoch.


<pre><code><b>public</b> <b>struct</b> <a href="../orderbook/history.md#orderbook_history_Volumes">Volumes</a> <b>has</b> <b>copy</b>, drop, store
</code></pre>



<details>
<summary>Fields</summary>


<dl>
<dt>
<code>total_volume: u128</code>
</dt>
<dd>
</dd>
<dt>
<code>total_fees_collected: <a href="../orderbook/balances.md#orderbook_balances_Balances">orderbook::balances::Balances</a></code>
</dt>
<dd>
</dd>
<dt>
<code>maker_rebates_paid: <a href="../orderbook/balances.md#orderbook_balances_Balances">orderbook::balances::Balances</a></code>
</dt>
<dd>
</dd>
<dt>
<code><a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>: <a href="../orderbook/trade_params.md#orderbook_trade_params_TradeParams">orderbook::trade_params::TradeParams</a></code>
</dt>
<dd>
</dd>
</dl>


</details>

<a name="orderbook_history_History"></a>

## Struct `History`

<code><a href="../orderbook/history.md#orderbook_history_History">History</a></code> represents the volume data for the current epoch and past epochs.


<pre><code><b>public</b> <b>struct</b> <a href="../orderbook/history.md#orderbook_history_History">History</a> <b>has</b> store
</code></pre>



<details>
<summary>Fields</summary>


<dl>
<dt>
<code>epoch: u64</code>
</dt>
<dd>
</dd>
<dt>
<code>volumes: <a href="../orderbook/history.md#orderbook_history_Volumes">orderbook::history::Volumes</a></code>
</dt>
<dd>
</dd>
<dt>
<code>historic_volumes: <a href="../myso/table.md#myso_table_Table">myso::table::Table</a>&lt;u64, <a href="../orderbook/history.md#orderbook_history_Volumes">orderbook::history::Volumes</a>&gt;</code>
</dt>
<dd>
</dd>
</dl>


</details>

<a name="orderbook_history_EpochData"></a>

## Struct `EpochData`



<pre><code><b>public</b> <b>struct</b> <a href="../orderbook/history.md#orderbook_history_EpochData">EpochData</a> <b>has</b> <b>copy</b>, drop, store
</code></pre>



<details>
<summary>Fields</summary>


<dl>
<dt>
<code>epoch: u64</code>
</dt>
<dd>
</dd>
<dt>
<code>pool_id: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a></code>
</dt>
<dd>
</dd>
<dt>
<code>total_volume: u128</code>
</dt>
<dd>
</dd>
<dt>
<code>base_fees_collected: u64</code>
</dt>
<dd>
</dd>
<dt>
<code>quote_fees_collected: u64</code>
</dt>
<dd>
</dd>
<dt>
<code>myso_fees_collected: u64</code>
</dt>
<dd>
</dd>
<dt>
<code>base_maker_rebates: u64</code>
</dt>
<dd>
</dd>
<dt>
<code>quote_maker_rebates: u64</code>
</dt>
<dd>
</dd>
<dt>
<code>myso_maker_rebates: u64</code>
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


<a name="orderbook_history_EHistoricVolumesNotFound"></a>



<pre><code><b>const</b> <a href="../orderbook/history.md#orderbook_history_EHistoricVolumesNotFound">EHistoricVolumesNotFound</a>: u64 = 0;
</code></pre>



<a name="orderbook_history_empty"></a>

## Function `empty`

Create a new <code><a href="../orderbook/history.md#orderbook_history_History">History</a></code> instance. Called once upon pool creation. A single
blank <code><a href="../orderbook/history.md#orderbook_history_Volumes">Volumes</a></code> instance is created and added to the historic_volumes table.


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/history.md#orderbook_history_empty">empty</a>(<a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>: <a href="../orderbook/trade_params.md#orderbook_trade_params_TradeParams">orderbook::trade_params::TradeParams</a>, ctx: &<b>mut</b> <a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>): <a href="../orderbook/history.md#orderbook_history_History">orderbook::history::History</a>
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/history.md#orderbook_history_empty">empty</a>(<a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>: TradeParams, ctx: &<b>mut</b> TxContext): <a href="../orderbook/history.md#orderbook_history_History">History</a> {
    <b>let</b> volumes = <a href="../orderbook/history.md#orderbook_history_new_volumes">new_volumes</a>(<a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>);
    <b>let</b> <b>mut</b> <a href="../orderbook/history.md#orderbook_history">history</a> = <a href="../orderbook/history.md#orderbook_history_History">History</a> {
        epoch: ctx.epoch(),
        volumes,
        historic_volumes: table::new(ctx),
    };
    <a href="../orderbook/history.md#orderbook_history">history</a>.historic_volumes.add(ctx.epoch(), volumes);
    <a href="../orderbook/history.md#orderbook_history">history</a>
}
</code></pre>



</details>

<a name="orderbook_history_update"></a>

## Function `update`

Update the epoch if it has changed, archiving the closed epoch's volume data.


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/history.md#orderbook_history_update">update</a>(self: &<b>mut</b> <a href="../orderbook/history.md#orderbook_history_History">orderbook::history::History</a>, <a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>: <a href="../orderbook/trade_params.md#orderbook_trade_params_TradeParams">orderbook::trade_params::TradeParams</a>, pool_id: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a>, ctx: &<a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/history.md#orderbook_history_update">update</a>(
    self: &<b>mut</b> <a href="../orderbook/history.md#orderbook_history_History">History</a>,
    <a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>: TradeParams,
    pool_id: ID,
    ctx: &TxContext,
) {
    <b>let</b> epoch = ctx.epoch();
    <b>if</b> (self.epoch == epoch) <b>return</b>;
    <b>if</b> (self.historic_volumes.contains(self.epoch)) {
        self.historic_volumes.remove(self.epoch);
    };
    self.historic_volumes.add(self.epoch, self.volumes);
    event::emit(<a href="../orderbook/history.md#orderbook_history_EpochData">EpochData</a> {
        epoch: self.epoch,
        pool_id,
        total_volume: self.volumes.total_volume,
        base_fees_collected: self.volumes.total_fees_collected.base(),
        quote_fees_collected: self.volumes.total_fees_collected.quote(),
        myso_fees_collected: self.volumes.total_fees_collected.myso(),
        base_maker_rebates: self.volumes.maker_rebates_paid.base(),
        quote_maker_rebates: self.volumes.maker_rebates_paid.quote(),
        myso_maker_rebates: self.volumes.maker_rebates_paid.myso(),
        taker_fee: self.volumes.<a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>.taker_fee(),
        maker_fee: self.volumes.<a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>.maker_fee(),
        maker_rebate_share: self.volumes.<a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>.maker_rebate_share(),
    });
    self.epoch = epoch;
    self.<a href="../orderbook/history.md#orderbook_history_reset_volumes">reset_volumes</a>(<a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>);
    self.historic_volumes.add(self.epoch, self.volumes);
}
</code></pre>



</details>

<a name="orderbook_history_reset_volumes"></a>

## Function `reset_volumes`

Reset the current epoch's volume data.


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/history.md#orderbook_history_reset_volumes">reset_volumes</a>(self: &<b>mut</b> <a href="../orderbook/history.md#orderbook_history_History">orderbook::history::History</a>, <a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>: <a href="../orderbook/trade_params.md#orderbook_trade_params_TradeParams">orderbook::trade_params::TradeParams</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/history.md#orderbook_history_reset_volumes">reset_volumes</a>(self: &<b>mut</b> <a href="../orderbook/history.md#orderbook_history_History">History</a>, <a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>: TradeParams) {
    event::emit(self.volumes);
    self.volumes = <a href="../orderbook/history.md#orderbook_history_new_volumes">new_volumes</a>(<a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>);
}
</code></pre>



</details>

<a name="orderbook_history_add_volume"></a>

## Function `add_volume`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/history.md#orderbook_history_add_volume">add_volume</a>(self: &<b>mut</b> <a href="../orderbook/history.md#orderbook_history_History">orderbook::history::History</a>, maker_volume: u64)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/history.md#orderbook_history_add_volume">add_volume</a>(self: &<b>mut</b> <a href="../orderbook/history.md#orderbook_history_History">History</a>, maker_volume: u64) {
    self.volumes.total_volume = self.volumes.total_volume + (maker_volume <b>as</b> u128);
}
</code></pre>



</details>

<a name="orderbook_history_maker_rebate"></a>

## Function `maker_rebate`

The current epoch's share of <code>fees</code> that the filled maker earns. Rounds down, so
rounding dust stays with the treasury and a rebate can never exceed the fee.


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/history.md#orderbook_history_maker_rebate">maker_rebate</a>(self: &<a href="../orderbook/history.md#orderbook_history_History">orderbook::history::History</a>, fees: <a href="../orderbook/balances.md#orderbook_balances_Balances">orderbook::balances::Balances</a>): <a href="../orderbook/balances.md#orderbook_balances_Balances">orderbook::balances::Balances</a>
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/history.md#orderbook_history_maker_rebate">maker_rebate</a>(self: &<a href="../orderbook/history.md#orderbook_history_History">History</a>, fees: Balances): Balances {
    <b>let</b> <b>mut</b> rebate = fees;
    rebate.mul(self.volumes.<a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>.maker_rebate_share());
    rebate
}
</code></pre>



</details>

<a name="orderbook_history_add_maker_rebates_paid"></a>

## Function `add_maker_rebates_paid`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/history.md#orderbook_history_add_maker_rebates_paid">add_maker_rebates_paid</a>(self: &<b>mut</b> <a href="../orderbook/history.md#orderbook_history_History">orderbook::history::History</a>, rebates: <a href="../orderbook/balances.md#orderbook_balances_Balances">orderbook::balances::Balances</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/history.md#orderbook_history_add_maker_rebates_paid">add_maker_rebates_paid</a>(self: &<b>mut</b> <a href="../orderbook/history.md#orderbook_history_History">History</a>, rebates: Balances) {
    self.volumes.maker_rebates_paid.add_balances(rebates);
}
</code></pre>



</details>

<a name="orderbook_history_historic_maker_fee"></a>

## Function `historic_maker_fee`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/history.md#orderbook_history_historic_maker_fee">historic_maker_fee</a>(self: &<a href="../orderbook/history.md#orderbook_history_History">orderbook::history::History</a>, epoch: u64): u64
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/history.md#orderbook_history_historic_maker_fee">historic_maker_fee</a>(self: &<a href="../orderbook/history.md#orderbook_history_History">History</a>, epoch: u64): u64 {
    <b>assert</b>!(self.historic_volumes.contains(epoch), <a href="../orderbook/history.md#orderbook_history_EHistoricVolumesNotFound">EHistoricVolumesNotFound</a>);
    self.historic_volumes[epoch].<a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>.maker_fee()
}
</code></pre>



</details>

<a name="orderbook_history_add_total_fees_collected"></a>

## Function `add_total_fees_collected`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/history.md#orderbook_history_add_total_fees_collected">add_total_fees_collected</a>(self: &<b>mut</b> <a href="../orderbook/history.md#orderbook_history_History">orderbook::history::History</a>, fees: <a href="../orderbook/balances.md#orderbook_balances_Balances">orderbook::balances::Balances</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/history.md#orderbook_history_add_total_fees_collected">add_total_fees_collected</a>(self: &<b>mut</b> <a href="../orderbook/history.md#orderbook_history_History">History</a>, fees: Balances) {
    self.volumes.total_fees_collected.add_balances(fees);
}
</code></pre>



</details>

<a name="orderbook_history_new_volumes"></a>

## Function `new_volumes`



<pre><code><b>fun</b> <a href="../orderbook/history.md#orderbook_history_new_volumes">new_volumes</a>(<a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>: <a href="../orderbook/trade_params.md#orderbook_trade_params_TradeParams">orderbook::trade_params::TradeParams</a>): <a href="../orderbook/history.md#orderbook_history_Volumes">orderbook::history::Volumes</a>
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>fun</b> <a href="../orderbook/history.md#orderbook_history_new_volumes">new_volumes</a>(<a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>: TradeParams): <a href="../orderbook/history.md#orderbook_history_Volumes">Volumes</a> {
    <a href="../orderbook/history.md#orderbook_history_Volumes">Volumes</a> {
        total_volume: 0,
        total_fees_collected: <a href="../orderbook/balances.md#orderbook_balances_empty">balances::empty</a>(),
        maker_rebates_paid: <a href="../orderbook/balances.md#orderbook_balances_empty">balances::empty</a>(),
        <a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>,
    }
}
</code></pre>



</details>
