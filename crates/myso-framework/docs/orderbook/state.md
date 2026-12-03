---
title: Module `orderbook::state`
---

State module represents the current state of the pool. It maintains all
the accounts, history, and fee parameters. It also processes all the
transactions and updates the state accordingly.


-  [Struct `State`](#orderbook_state_State)
-  [Struct `TakerFeePenaltyApplied`](#orderbook_state_TakerFeePenaltyApplied)
-  [Constants](#@Constants_0)
-  [Function `empty`](#orderbook_state_empty)
-  [Function `process_create`](#orderbook_state_process_create)
-  [Function `withdraw_settled_amounts`](#orderbook_state_withdraw_settled_amounts)
-  [Function `process_cancel`](#orderbook_state_process_cancel)
-  [Function `process_modify`](#orderbook_state_process_modify)
-  [Function `set_next_taker_fee`](#orderbook_state_set_next_taker_fee)
-  [Function `set_next_maker_rebate_share`](#orderbook_state_set_next_maker_rebate_share)
-  [Function `governance`](#orderbook_state_governance)
-  [Function `account_exists`](#orderbook_state_account_exists)
-  [Function `account`](#orderbook_state_account)
-  [Function `history`](#orderbook_state_history)
-  [Function `refresh`](#orderbook_state_refresh)
-  [Function `process_fills`](#orderbook_state_process_fills)
-  [Function `credit_maker_rebates`](#orderbook_state_credit_maker_rebates)
-  [Function `update_account`](#orderbook_state_update_account)


<pre><code><b>use</b> <a href="../myso/accumulator.md#myso_accumulator">myso::accumulator</a>;
<b>use</b> <a href="../myso/accumulator_settlement.md#myso_accumulator_settlement">myso::accumulator_settlement</a>;
<b>use</b> <a href="../myso/address.md#myso_address">myso::address</a>;
<b>use</b> <a href="../myso/bcs.md#myso_bcs">myso::bcs</a>;
<b>use</b> <a href="../myso/clock.md#myso_clock">myso::clock</a>;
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
<b>use</b> <a href="../myso/vec_set.md#myso_vec_set">myso::vec_set</a>;
<b>use</b> <a href="../orderbook/account.md#orderbook_account">orderbook::account</a>;
<b>use</b> <a href="../orderbook/balances.md#orderbook_balances">orderbook::balances</a>;
<b>use</b> <a href="../orderbook/constants.md#orderbook_constants">orderbook::constants</a>;
<b>use</b> <a href="../orderbook/ewma.md#orderbook_ewma">orderbook::ewma</a>;
<b>use</b> <a href="../orderbook/fill.md#orderbook_fill">orderbook::fill</a>;
<b>use</b> <a href="../orderbook/governance.md#orderbook_governance">orderbook::governance</a>;
<b>use</b> <a href="../orderbook/history.md#orderbook_history">orderbook::history</a>;
<b>use</b> <a href="../orderbook/math.md#orderbook_math">orderbook::math</a>;
<b>use</b> <a href="../orderbook/myso_price.md#orderbook_myso_price">orderbook::myso_price</a>;
<b>use</b> <a href="../orderbook/order.md#orderbook_order">orderbook::order</a>;
<b>use</b> <a href="../orderbook/order_info.md#orderbook_order_info">orderbook::order_info</a>;
<b>use</b> <a href="../orderbook/trade_params.md#orderbook_trade_params">orderbook::trade_params</a>;
<b>use</b> <a href="../orderbook/utils.md#orderbook_utils">orderbook::utils</a>;
<b>use</b> <a href="../std/address.md#std_address">std::address</a>;
<b>use</b> <a href="../std/ascii.md#std_ascii">std::ascii</a>;
<b>use</b> <a href="../std/bcs.md#std_bcs">std::bcs</a>;
<b>use</b> <a href="../std/option.md#std_option">std::option</a>;
<b>use</b> <a href="../std/string.md#std_string">std::string</a>;
<b>use</b> <a href="../std/type_name.md#std_type_name">std::type_name</a>;
<b>use</b> <a href="../std/u128.md#std_u128">std::u128</a>;
<b>use</b> <a href="../std/u64.md#std_u64">std::u64</a>;
<b>use</b> <a href="../std/vector.md#std_vector">std::vector</a>;
</code></pre>



<a name="orderbook_state_State"></a>

## Struct `State`



<pre><code><b>public</b> <b>struct</b> <a href="../orderbook/state.md#orderbook_state_State">State</a> <b>has</b> store
</code></pre>



<details>
<summary>Fields</summary>


<dl>
<dt>
<code>accounts: <a href="../myso/table.md#myso_table_Table">myso::table::Table</a>&lt;<a href="../myso/object.md#myso_object_ID">myso::object::ID</a>, <a href="../orderbook/account.md#orderbook_account_Account">orderbook::account::Account</a>&gt;</code>
</dt>
<dd>
</dd>
<dt>
<code><a href="../orderbook/history.md#orderbook_history">history</a>: <a href="../orderbook/history.md#orderbook_history_History">orderbook::history::History</a></code>
</dt>
<dd>
</dd>
<dt>
<code><a href="../orderbook/governance.md#orderbook_governance">governance</a>: <a href="../orderbook/governance.md#orderbook_governance_Governance">orderbook::governance::Governance</a></code>
</dt>
<dd>
</dd>
</dl>


</details>

<a name="orderbook_state_TakerFeePenaltyApplied"></a>

## Struct `TakerFeePenaltyApplied`



<pre><code><b>public</b> <b>struct</b> <a href="../orderbook/state.md#orderbook_state_TakerFeePenaltyApplied">TakerFeePenaltyApplied</a> <b>has</b> <b>copy</b>, drop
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
<code>balance_manager_id: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a></code>
</dt>
<dd>
</dd>
<dt>
<code>order_id: u128</code>
</dt>
<dd>
</dd>
<dt>
<code>taker_fee_without_penalty: u64</code>
</dt>
<dd>
</dd>
<dt>
<code>taker_fee: u64</code>
</dt>
<dd>
</dd>
</dl>


</details>

<a name="@Constants_0"></a>

## Constants


<a name="orderbook_state_EMaxOpenOrders"></a>



<pre><code><b>const</b> <a href="../orderbook/state.md#orderbook_state_EMaxOpenOrders">EMaxOpenOrders</a>: u64 = 2;
</code></pre>



<a name="orderbook_state_empty"></a>

## Function `empty`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/state.md#orderbook_state_empty">empty</a>(whitelisted: bool, stable_pool: bool, ctx: &<b>mut</b> <a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>): <a href="../orderbook/state.md#orderbook_state_State">orderbook::state::State</a>
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/state.md#orderbook_state_empty">empty</a>(whitelisted: bool, stable_pool: bool, ctx: &<b>mut</b> TxContext): <a href="../orderbook/state.md#orderbook_state_State">State</a> {
    <b>let</b> <a href="../orderbook/governance.md#orderbook_governance">governance</a> = <a href="../orderbook/governance.md#orderbook_governance_empty">governance::empty</a>(whitelisted, stable_pool, ctx);
    <b>let</b> <a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a> = <a href="../orderbook/governance.md#orderbook_governance">governance</a>.<a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>();
    <b>let</b> <a href="../orderbook/history.md#orderbook_history">history</a> = <a href="../orderbook/history.md#orderbook_history_empty">history::empty</a>(<a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>, ctx);
    <a href="../orderbook/state.md#orderbook_state_State">State</a> { <a href="../orderbook/history.md#orderbook_history">history</a>, <a href="../orderbook/governance.md#orderbook_governance">governance</a>, accounts: table::new(ctx) }
}
</code></pre>



</details>

<a name="orderbook_state_process_create"></a>

## Function `process_create`

Up until this point, an OrderInfo object has been created and potentially
filled. The OrderInfo object contains all of the necessary information to
update the state of the pool. This includes the volumes for the taker and
potentially multiple makers.
Fills are processed first, settling funds for those makers. Then the taker's
fee is charged and each filled maker is credited its share of that fee on its
own fill. Finally, the taker's balances are settled.
Also returns the fees not credited to makers; the pool pays them to the
ecosystem wallet in the same transaction.


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/state.md#orderbook_state_process_create">process_create</a>(self: &<b>mut</b> <a href="../orderbook/state.md#orderbook_state_State">orderbook::state::State</a>, <a href="../orderbook/order_info.md#orderbook_order_info">order_info</a>: &<b>mut</b> <a href="../orderbook/order_info.md#orderbook_order_info_OrderInfo">orderbook::order_info::OrderInfo</a>, ewma_state: &<a href="../orderbook/ewma.md#orderbook_ewma_EWMAState">orderbook::ewma::EWMAState</a>, pool_id: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a>, ctx: &<a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>): (<a href="../orderbook/balances.md#orderbook_balances_Balances">orderbook::balances::Balances</a>, <a href="../orderbook/balances.md#orderbook_balances_Balances">orderbook::balances::Balances</a>, <a href="../orderbook/balances.md#orderbook_balances_Balances">orderbook::balances::Balances</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/state.md#orderbook_state_process_create">process_create</a>(
    self: &<b>mut</b> <a href="../orderbook/state.md#orderbook_state_State">State</a>,
    <a href="../orderbook/order_info.md#orderbook_order_info">order_info</a>: &<b>mut</b> OrderInfo,
    ewma_state: &EWMAState,
    pool_id: ID,
    ctx: &TxContext,
): (Balances, Balances, Balances) {
    self.<a href="../orderbook/state.md#orderbook_state_refresh">refresh</a>(pool_id, ctx);
    <b>let</b> <b>mut</b> ecosystem_fees = self.<a href="../orderbook/state.md#orderbook_state_process_fills">process_fills</a>(<a href="../orderbook/order_info.md#orderbook_order_info">order_info</a>.fills_ref(), ctx);
    <b>let</b> taker = <a href="../orderbook/order_info.md#orderbook_order_info">order_info</a>.balance_manager_id();
    self.<a href="../orderbook/state.md#orderbook_state_update_account">update_account</a>(taker, ctx);
    // Whitelisted pools store a zero taker fee. `apply_taker_penalty` leaves that zero alone.
    <b>let</b> taker_fee_without_penalty = self.<a href="../orderbook/governance.md#orderbook_governance">governance</a>.<a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>().taker_fee();
    <b>let</b> taker_fee = ewma_state.apply_taker_penalty(taker_fee_without_penalty, ctx);
    <b>if</b> (taker_fee &gt; taker_fee_without_penalty) {
        event::emit(<a href="../orderbook/state.md#orderbook_state_TakerFeePenaltyApplied">TakerFeePenaltyApplied</a> {
            pool_id,
            balance_manager_id: taker,
            order_id: <a href="../orderbook/order_info.md#orderbook_order_info">order_info</a>.order_id(),
            taker_fee_without_penalty,
            taker_fee,
        });
    };
    <b>let</b> maker_fee = self.<a href="../orderbook/governance.md#orderbook_governance">governance</a>.<a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>().maker_fee();
    {
        <b>let</b> <a href="../orderbook/account.md#orderbook_account">account</a> = &<b>mut</b> self.accounts[taker];
        <b>if</b> (<a href="../orderbook/order_info.md#orderbook_order_info">order_info</a>.order_inserted()) {
            <b>assert</b>!(<a href="../orderbook/account.md#orderbook_account">account</a>.open_orders().length() &lt; <a href="../orderbook/constants.md#orderbook_constants_max_open_orders">constants::max_open_orders</a>(), <a href="../orderbook/state.md#orderbook_state_EMaxOpenOrders">EMaxOpenOrders</a>);
            <a href="../orderbook/account.md#orderbook_account">account</a>.add_order(<a href="../orderbook/order_info.md#orderbook_order_info">order_info</a>.order_id());
        };
        <a href="../orderbook/account.md#orderbook_account">account</a>.add_taker_volume(<a href="../orderbook/order_info.md#orderbook_order_info">order_info</a>.executed_quantity());
    };
    <b>let</b> (<b>mut</b> settled, <b>mut</b> owed) = <a href="../orderbook/order_info.md#orderbook_order_info">order_info</a>.calculate_partial_fill_balances(
        taker_fee,
        maker_fee,
    );
    <b>let</b> paid_fees = <a href="../orderbook/order_info.md#orderbook_order_info">order_info</a>.paid_fees_balances();
    self.<a href="../orderbook/history.md#orderbook_history">history</a>.add_total_fees_collected(paid_fees);
    ecosystem_fees.add_balances(paid_fees);
    // Credited before the taker settles, so a self-matching taker receives its own rebate now.
    <b>let</b> rebates = self.<a href="../orderbook/state.md#orderbook_state_credit_maker_rebates">credit_maker_rebates</a>(<a href="../orderbook/order_info.md#orderbook_order_info">order_info</a>.fills_ref());
    ecosystem_fees.sub_base(rebates.base());
    ecosystem_fees.sub_quote(rebates.quote());
    ecosystem_fees.sub_myso(rebates.myso());
    <b>let</b> (old_settled, old_owed) = self.accounts[taker].settle();
    settled.add_balances(old_settled);
    owed.add_balances(old_owed);
    (settled, owed, ecosystem_fees)
}
</code></pre>



</details>

<a name="orderbook_state_withdraw_settled_amounts"></a>

## Function `withdraw_settled_amounts`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/state.md#orderbook_state_withdraw_settled_amounts">withdraw_settled_amounts</a>(self: &<b>mut</b> <a href="../orderbook/state.md#orderbook_state_State">orderbook::state::State</a>, balance_manager_id: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a>): (<a href="../orderbook/balances.md#orderbook_balances_Balances">orderbook::balances::Balances</a>, <a href="../orderbook/balances.md#orderbook_balances_Balances">orderbook::balances::Balances</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/state.md#orderbook_state_withdraw_settled_amounts">withdraw_settled_amounts</a>(
    self: &<b>mut</b> <a href="../orderbook/state.md#orderbook_state_State">State</a>,
    balance_manager_id: ID,
): (Balances, Balances) {
    <b>if</b> (self.accounts.contains(balance_manager_id)) {
        <b>let</b> <a href="../orderbook/account.md#orderbook_account">account</a> = &<b>mut</b> self.accounts[balance_manager_id];
        <a href="../orderbook/account.md#orderbook_account">account</a>.settle()
    } <b>else</b> {
        (<a href="../orderbook/balances.md#orderbook_balances_empty">balances::empty</a>(), <a href="../orderbook/balances.md#orderbook_balances_empty">balances::empty</a>())
    }
}
</code></pre>



</details>

<a name="orderbook_state_process_cancel"></a>

## Function `process_cancel`

Update account settled balances and volumes.
Remove order from account orders.


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/state.md#orderbook_state_process_cancel">process_cancel</a>(self: &<b>mut</b> <a href="../orderbook/state.md#orderbook_state_State">orderbook::state::State</a>, <a href="../orderbook/order.md#orderbook_order">order</a>: &<b>mut</b> <a href="../orderbook/order.md#orderbook_order_Order">orderbook::order::Order</a>, balance_manager_id: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a>, pool_id: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a>, ctx: &<a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>): (<a href="../orderbook/balances.md#orderbook_balances_Balances">orderbook::balances::Balances</a>, <a href="../orderbook/balances.md#orderbook_balances_Balances">orderbook::balances::Balances</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/state.md#orderbook_state_process_cancel">process_cancel</a>(
    self: &<b>mut</b> <a href="../orderbook/state.md#orderbook_state_State">State</a>,
    <a href="../orderbook/order.md#orderbook_order">order</a>: &<b>mut</b> Order,
    balance_manager_id: ID,
    pool_id: ID,
    ctx: &TxContext,
): (Balances, Balances) {
    self.<a href="../orderbook/state.md#orderbook_state_refresh">refresh</a>(pool_id, ctx);
    self.<a href="../orderbook/state.md#orderbook_state_update_account">update_account</a>(balance_manager_id, ctx);
    <a href="../orderbook/order.md#orderbook_order">order</a>.set_canceled();
    <b>let</b> epoch = <a href="../orderbook/order.md#orderbook_order">order</a>.epoch();
    <b>let</b> maker_fee = self.<a href="../orderbook/history.md#orderbook_history">history</a>.historic_maker_fee(epoch);
    <b>let</b> <a href="../orderbook/balances.md#orderbook_balances">balances</a> = <a href="../orderbook/order.md#orderbook_order">order</a>.calculate_cancel_refund(maker_fee, option::none());
    <b>let</b> <a href="../orderbook/account.md#orderbook_account">account</a> = &<b>mut</b> self.accounts[balance_manager_id];
    <a href="../orderbook/account.md#orderbook_account">account</a>.remove_order(<a href="../orderbook/order.md#orderbook_order">order</a>.order_id());
    <a href="../orderbook/account.md#orderbook_account">account</a>.add_settled_balances(<a href="../orderbook/balances.md#orderbook_balances">balances</a>);
    <a href="../orderbook/account.md#orderbook_account">account</a>.settle()
}
</code></pre>



</details>

<a name="orderbook_state_process_modify"></a>

## Function `process_modify`

Given the modified quantity, update account settled balances and volumes.


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/state.md#orderbook_state_process_modify">process_modify</a>(self: &<b>mut</b> <a href="../orderbook/state.md#orderbook_state_State">orderbook::state::State</a>, balance_manager_id: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a>, cancel_quantity: u64, <a href="../orderbook/order.md#orderbook_order">order</a>: &<a href="../orderbook/order.md#orderbook_order_Order">orderbook::order::Order</a>, pool_id: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a>, ctx: &<a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>): (<a href="../orderbook/balances.md#orderbook_balances_Balances">orderbook::balances::Balances</a>, <a href="../orderbook/balances.md#orderbook_balances_Balances">orderbook::balances::Balances</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/state.md#orderbook_state_process_modify">process_modify</a>(
    self: &<b>mut</b> <a href="../orderbook/state.md#orderbook_state_State">State</a>,
    balance_manager_id: ID,
    cancel_quantity: u64,
    <a href="../orderbook/order.md#orderbook_order">order</a>: &Order,
    pool_id: ID,
    ctx: &TxContext,
): (Balances, Balances) {
    self.<a href="../orderbook/state.md#orderbook_state_refresh">refresh</a>(pool_id, ctx);
    self.<a href="../orderbook/state.md#orderbook_state_update_account">update_account</a>(balance_manager_id, ctx);
    <b>let</b> epoch = <a href="../orderbook/order.md#orderbook_order">order</a>.epoch();
    <b>let</b> maker_fee = self.<a href="../orderbook/history.md#orderbook_history">history</a>.historic_maker_fee(epoch);
    <b>let</b> <a href="../orderbook/balances.md#orderbook_balances">balances</a> = <a href="../orderbook/order.md#orderbook_order">order</a>.calculate_cancel_refund(
        maker_fee,
        option::some(cancel_quantity),
    );
    self.accounts[balance_manager_id].add_settled_balances(<a href="../orderbook/balances.md#orderbook_balances">balances</a>);
    self.accounts[balance_manager_id].settle()
}
</code></pre>



</details>

<a name="orderbook_state_set_next_taker_fee"></a>

## Function `set_next_taker_fee`

Schedule the taker fee for the next epoch.


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/state.md#orderbook_state_set_next_taker_fee">set_next_taker_fee</a>(self: &<b>mut</b> <a href="../orderbook/state.md#orderbook_state_State">orderbook::state::State</a>, pool_id: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a>, taker_fee: u64, ctx: &<a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/state.md#orderbook_state_set_next_taker_fee">set_next_taker_fee</a>(
    self: &<b>mut</b> <a href="../orderbook/state.md#orderbook_state_State">State</a>,
    pool_id: ID,
    taker_fee: u64,
    ctx: &TxContext,
) {
    self.<a href="../orderbook/state.md#orderbook_state_refresh">refresh</a>(pool_id, ctx);
    self.<a href="../orderbook/governance.md#orderbook_governance">governance</a>.<a href="../orderbook/state.md#orderbook_state_set_next_taker_fee">set_next_taker_fee</a>(taker_fee);
}
</code></pre>



</details>

<a name="orderbook_state_set_next_maker_rebate_share"></a>

## Function `set_next_maker_rebate_share`

Schedule the maker rebate share for the next epoch.


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/state.md#orderbook_state_set_next_maker_rebate_share">set_next_maker_rebate_share</a>(self: &<b>mut</b> <a href="../orderbook/state.md#orderbook_state_State">orderbook::state::State</a>, pool_id: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a>, maker_rebate_share: u64, ctx: &<a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/state.md#orderbook_state_set_next_maker_rebate_share">set_next_maker_rebate_share</a>(
    self: &<b>mut</b> <a href="../orderbook/state.md#orderbook_state_State">State</a>,
    pool_id: ID,
    maker_rebate_share: u64,
    ctx: &TxContext,
) {
    self.<a href="../orderbook/state.md#orderbook_state_refresh">refresh</a>(pool_id, ctx);
    self.<a href="../orderbook/governance.md#orderbook_governance">governance</a>.<a href="../orderbook/state.md#orderbook_state_set_next_maker_rebate_share">set_next_maker_rebate_share</a>(maker_rebate_share);
}
</code></pre>



</details>

<a name="orderbook_state_governance"></a>

## Function `governance`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/governance.md#orderbook_governance">governance</a>(self: &<a href="../orderbook/state.md#orderbook_state_State">orderbook::state::State</a>): &<a href="../orderbook/governance.md#orderbook_governance_Governance">orderbook::governance::Governance</a>
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/governance.md#orderbook_governance">governance</a>(self: &<a href="../orderbook/state.md#orderbook_state_State">State</a>): &Governance {
    &self.<a href="../orderbook/governance.md#orderbook_governance">governance</a>
}
</code></pre>



</details>

<a name="orderbook_state_account_exists"></a>

## Function `account_exists`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/state.md#orderbook_state_account_exists">account_exists</a>(self: &<a href="../orderbook/state.md#orderbook_state_State">orderbook::state::State</a>, balance_manager_id: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a>): bool
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/state.md#orderbook_state_account_exists">account_exists</a>(self: &<a href="../orderbook/state.md#orderbook_state_State">State</a>, balance_manager_id: ID): bool {
    self.accounts.contains(balance_manager_id)
}
</code></pre>



</details>

<a name="orderbook_state_account"></a>

## Function `account`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/account.md#orderbook_account">account</a>(self: &<a href="../orderbook/state.md#orderbook_state_State">orderbook::state::State</a>, balance_manager_id: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a>): &<a href="../orderbook/account.md#orderbook_account_Account">orderbook::account::Account</a>
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/account.md#orderbook_account">account</a>(self: &<a href="../orderbook/state.md#orderbook_state_State">State</a>, balance_manager_id: ID): &Account {
    &self.accounts[balance_manager_id]
}
</code></pre>



</details>

<a name="orderbook_state_history"></a>

## Function `history`



<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/history.md#orderbook_history">history</a>(self: &<a href="../orderbook/state.md#orderbook_state_State">orderbook::state::State</a>): &<a href="../orderbook/history.md#orderbook_history_History">orderbook::history::History</a>
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b>(package) <b>fun</b> <a href="../orderbook/history.md#orderbook_history">history</a>(self: &<a href="../orderbook/state.md#orderbook_state_State">State</a>): &History {
    &self.<a href="../orderbook/history.md#orderbook_history">history</a>
}
</code></pre>



</details>

<a name="orderbook_state_refresh"></a>

## Function `refresh`

Roll fee parameters and history into the current epoch.


<pre><code><b>fun</b> <a href="../orderbook/state.md#orderbook_state_refresh">refresh</a>(self: &<b>mut</b> <a href="../orderbook/state.md#orderbook_state_State">orderbook::state::State</a>, pool_id: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a>, ctx: &<a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>fun</b> <a href="../orderbook/state.md#orderbook_state_refresh">refresh</a>(self: &<b>mut</b> <a href="../orderbook/state.md#orderbook_state_State">State</a>, pool_id: ID, ctx: &TxContext) {
    self.<a href="../orderbook/governance.md#orderbook_governance">governance</a>.update(pool_id, ctx);
    self.<a href="../orderbook/history.md#orderbook_history">history</a>.update(self.<a href="../orderbook/governance.md#orderbook_governance">governance</a>.<a href="../orderbook/trade_params.md#orderbook_trade_params">trade_params</a>(), pool_id, ctx);
}
</code></pre>



</details>

<a name="orderbook_state_process_fills"></a>

## Function `process_fills`

Process fills for all makers. Update maker accounts and history.
Returns the maker fees collected on these fills (0 under current fee rules).


<pre><code><b>fun</b> <a href="../orderbook/state.md#orderbook_state_process_fills">process_fills</a>(self: &<b>mut</b> <a href="../orderbook/state.md#orderbook_state_State">orderbook::state::State</a>, fills: &<b>mut</b> vector&lt;<a href="../orderbook/fill.md#orderbook_fill_Fill">orderbook::fill::Fill</a>&gt;, ctx: &<a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>): <a href="../orderbook/balances.md#orderbook_balances_Balances">orderbook::balances::Balances</a>
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>fun</b> <a href="../orderbook/state.md#orderbook_state_process_fills">process_fills</a>(self: &<b>mut</b> <a href="../orderbook/state.md#orderbook_state_State">State</a>, fills: &<b>mut</b> vector&lt;Fill&gt;, ctx: &TxContext): Balances {
    <b>let</b> <b>mut</b> maker_fees = <a href="../orderbook/balances.md#orderbook_balances_empty">balances::empty</a>();
    <b>let</b> <b>mut</b> i = 0;
    <b>let</b> num_fills = fills.length();
    <b>while</b> (i &lt; num_fills) {
        <b>let</b> <a href="../orderbook/fill.md#orderbook_fill">fill</a> = &<b>mut</b> fills[i];
        <b>let</b> maker = <a href="../orderbook/fill.md#orderbook_fill">fill</a>.balance_manager_id();
        self.<a href="../orderbook/state.md#orderbook_state_update_account">update_account</a>(maker, ctx);
        <b>let</b> <a href="../orderbook/account.md#orderbook_account">account</a> = &<b>mut</b> self.accounts[maker];
        <a href="../orderbook/account.md#orderbook_account">account</a>.process_maker_fill(<a href="../orderbook/fill.md#orderbook_fill">fill</a>);
        <b>let</b> base_volume = <a href="../orderbook/fill.md#orderbook_fill">fill</a>.base_quantity();
        <b>let</b> quote_volume = <a href="../orderbook/fill.md#orderbook_fill">fill</a>.quote_quantity();
        <b>let</b> historic_maker_fee = self.<a href="../orderbook/history.md#orderbook_history">history</a>.historic_maker_fee(<a href="../orderbook/fill.md#orderbook_fill">fill</a>.maker_epoch());
        <b>let</b> maker_is_bid = !<a href="../orderbook/fill.md#orderbook_fill">fill</a>.taker_is_bid();
        <b>let</b> maker_pays_myso = <a href="../orderbook/fill.md#orderbook_fill">fill</a>.maker_fee_is_myso();
        <b>let</b> <b>mut</b> fee_quantity = <a href="../orderbook/fill.md#orderbook_fill">fill</a>
            .maker_myso_price()
            .fee_quantity(base_volume, quote_volume, maker_is_bid);
        fee_quantity.apply_fee_rate(historic_maker_fee, !maker_pays_myso);
        <b>if</b> (!<a href="../orderbook/fill.md#orderbook_fill">fill</a>.expired()) {
            <a href="../orderbook/fill.md#orderbook_fill">fill</a>.set_fill_maker_fee(&fee_quantity);
            self.<a href="../orderbook/history.md#orderbook_history">history</a>.add_volume(base_volume);
            self.<a href="../orderbook/history.md#orderbook_history">history</a>.add_total_fees_collected(fee_quantity);
            maker_fees.add_balances(fee_quantity);
            <b>if</b> (!maker_pays_myso) {
                <a href="../orderbook/account.md#orderbook_account">account</a>.debit_received_fee(fee_quantity);
            };
        } <b>else</b> <b>if</b> (maker_pays_myso) {
            <a href="../orderbook/account.md#orderbook_account">account</a>.add_settled_balances(fee_quantity);
        };
        i = i + 1;
    };
    maker_fees
}
</code></pre>



</details>

<a name="orderbook_state_credit_maker_rebates"></a>

## Function `credit_maker_rebates`

Credit each filled maker its share of the taker fee charged on its own fill.
The credit sits in the maker's settled balance, withdrawn with its trade proceeds.
Returns the total credited.


<pre><code><b>fun</b> <a href="../orderbook/state.md#orderbook_state_credit_maker_rebates">credit_maker_rebates</a>(self: &<b>mut</b> <a href="../orderbook/state.md#orderbook_state_State">orderbook::state::State</a>, fills: &<b>mut</b> vector&lt;<a href="../orderbook/fill.md#orderbook_fill_Fill">orderbook::fill::Fill</a>&gt;): <a href="../orderbook/balances.md#orderbook_balances_Balances">orderbook::balances::Balances</a>
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>fun</b> <a href="../orderbook/state.md#orderbook_state_credit_maker_rebates">credit_maker_rebates</a>(self: &<b>mut</b> <a href="../orderbook/state.md#orderbook_state_State">State</a>, fills: &<b>mut</b> vector&lt;Fill&gt;): Balances {
    <b>let</b> <b>mut</b> total = <a href="../orderbook/balances.md#orderbook_balances_empty">balances::empty</a>();
    <b>let</b> <b>mut</b> i = 0;
    <b>let</b> num_fills = fills.length();
    <b>while</b> (i &lt; num_fills) {
        <b>let</b> <a href="../orderbook/fill.md#orderbook_fill">fill</a> = &<b>mut</b> fills[i];
        <b>if</b> (!<a href="../orderbook/fill.md#orderbook_fill">fill</a>.expired()) {
            <b>let</b> rebate = self.<a href="../orderbook/history.md#orderbook_history">history</a>.maker_rebate(<a href="../orderbook/fill.md#orderbook_fill">fill</a>.taker_fee_balances());
            <a href="../orderbook/fill.md#orderbook_fill">fill</a>.set_fill_maker_rebate(&rebate);
            self.accounts[<a href="../orderbook/fill.md#orderbook_fill">fill</a>.balance_manager_id()].add_settled_balances(rebate);
            total.add_balances(rebate);
        };
        i = i + 1;
    };
    self.<a href="../orderbook/history.md#orderbook_history">history</a>.add_maker_rebates_paid(total);
    total
}
</code></pre>



</details>

<a name="orderbook_state_update_account"></a>

## Function `update_account`

If account doesn't exist, create it. Roll its volumes into the current epoch.


<pre><code><b>fun</b> <a href="../orderbook/state.md#orderbook_state_update_account">update_account</a>(self: &<b>mut</b> <a href="../orderbook/state.md#orderbook_state_State">orderbook::state::State</a>, balance_manager_id: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a>, ctx: &<a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>fun</b> <a href="../orderbook/state.md#orderbook_state_update_account">update_account</a>(self: &<b>mut</b> <a href="../orderbook/state.md#orderbook_state_State">State</a>, balance_manager_id: ID, ctx: &TxContext) {
    <b>if</b> (!self.accounts.contains(balance_manager_id)) {
        self.accounts.add(balance_manager_id, <a href="../orderbook/account.md#orderbook_account_empty">account::empty</a>(ctx));
    };
    self.accounts[balance_manager_id].update(ctx);
}
</code></pre>



</details>
