---
title: Module `orderbook::trade_params`
---

TradeParams module contains the trade parameters for a trading pair.


-  [Struct `TradeParams`](#orderbook_trade_params_TradeParams)
-  [Function `new`](#orderbook_trade_params_new)
-  [Function `maker_fee`](#orderbook_trade_params_maker_fee)
-  [Function `taker_fee`](#orderbook_trade_params_taker_fee)
-  [Function `maker_rebate_share`](#orderbook_trade_params_maker_rebate_share)


<pre><code><b>use</b> <a href="../orderbook/constants.md#orderbook_constants">orderbook::constants</a>;
</code></pre>



<a name="orderbook_trade_params_TradeParams"></a>

## Struct `TradeParams`



<pre><code><b>public</b> <b>struct</b> <a href="../orderbook/trade_params.md#orderbook_trade_params_TradeParams">TradeParams</a> <b>has</b> <b>copy</b>, drop, store
</code></pre>



<details>
<summary>Fields</summary>


<dl>
<dt>
<code><a href="../orderbook/trade_params.md#orderbook_trade_params_taker_fee">taker_fee</a>: u64</code>
</dt>
<dd>
</dd>
<dt>
<code><a href="../orderbook/trade_params.md#orderbook_trade_params_maker_fee">maker_fee</a>: u64</code>
</dt>
<dd>
</dd>
<dt>
<code><a href="../orderbook/trade_params.md#orderbook_trade_params_maker_rebate_share">maker_rebate_share</a>: u64</code>
</dt>
<dd>
 Fraction of each fill's taker fee credited to the filled maker, scaled by 1e9.
</dd>
</dl>


</details>

<a name="orderbook_trade_params_new"></a>

## Function `new`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/trade_params.md#orderbook_trade_params_new">new</a>(<a href="../orderbook/trade_params.md#orderbook_trade_params_taker_fee">taker_fee</a>: u64, <a href="../orderbook/trade_params.md#orderbook_trade_params_maker_fee">maker_fee</a>: u64, <a href="../orderbook/trade_params.md#orderbook_trade_params_maker_rebate_share">maker_rebate_share</a>: u64): <a href="../orderbook/trade_params.md#orderbook_trade_params_TradeParams">orderbook::trade_params::TradeParams</a>
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/trade_params.md#orderbook_trade_params_new">new</a>(<a href="../orderbook/trade_params.md#orderbook_trade_params_taker_fee">taker_fee</a>: u64, <a href="../orderbook/trade_params.md#orderbook_trade_params_maker_fee">maker_fee</a>: u64, <a href="../orderbook/trade_params.md#orderbook_trade_params_maker_rebate_share">maker_rebate_share</a>: u64): <a href="../orderbook/trade_params.md#orderbook_trade_params_TradeParams">TradeParams</a> {
    <b>assert</b>!(<a href="../orderbook/trade_params.md#orderbook_trade_params_maker_fee">maker_fee</a> == 0, 0);
    <b>assert</b>!(<a href="../orderbook/trade_params.md#orderbook_trade_params_maker_rebate_share">maker_rebate_share</a> &lt;= <a href="../orderbook/constants.md#orderbook_constants_float_scaling">orderbook::constants::float_scaling</a>(), 1);
    <a href="../orderbook/trade_params.md#orderbook_trade_params_TradeParams">TradeParams</a> { <a href="../orderbook/trade_params.md#orderbook_trade_params_taker_fee">taker_fee</a>, <a href="../orderbook/trade_params.md#orderbook_trade_params_maker_fee">maker_fee</a>, <a href="../orderbook/trade_params.md#orderbook_trade_params_maker_rebate_share">maker_rebate_share</a> }
}
</code></pre>



</details>

<a name="orderbook_trade_params_maker_fee"></a>

## Function `maker_fee`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/trade_params.md#orderbook_trade_params_maker_fee">maker_fee</a>(<a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>: &<a href="../orderbook/trade_params.md#orderbook_trade_params_TradeParams">orderbook::trade_params::TradeParams</a>): u64
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/trade_params.md#orderbook_trade_params_maker_fee">maker_fee</a>(<a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>: &<a href="../orderbook/trade_params.md#orderbook_trade_params_TradeParams">TradeParams</a>): u64 {
    <a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>.<a href="../orderbook/trade_params.md#orderbook_trade_params_maker_fee">maker_fee</a>
}
</code></pre>



</details>

<a name="orderbook_trade_params_taker_fee"></a>

## Function `taker_fee`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/trade_params.md#orderbook_trade_params_taker_fee">taker_fee</a>(<a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>: &<a href="../orderbook/trade_params.md#orderbook_trade_params_TradeParams">orderbook::trade_params::TradeParams</a>): u64
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/trade_params.md#orderbook_trade_params_taker_fee">taker_fee</a>(<a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>: &<a href="../orderbook/trade_params.md#orderbook_trade_params_TradeParams">TradeParams</a>): u64 {
    <a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>.<a href="../orderbook/trade_params.md#orderbook_trade_params_taker_fee">taker_fee</a>
}
</code></pre>



</details>

<a name="orderbook_trade_params_maker_rebate_share"></a>

## Function `maker_rebate_share`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/trade_params.md#orderbook_trade_params_maker_rebate_share">maker_rebate_share</a>(self: &<a href="../orderbook/trade_params.md#orderbook_trade_params_TradeParams">orderbook::trade_params::TradeParams</a>): u64
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/trade_params.md#orderbook_trade_params_maker_rebate_share">maker_rebate_share</a>(self: &<a href="../orderbook/trade_params.md#orderbook_trade_params_TradeParams">TradeParams</a>): u64 {
    self.<a href="../orderbook/trade_params.md#orderbook_trade_params_maker_rebate_share">maker_rebate_share</a>
}
</code></pre>



</details>
