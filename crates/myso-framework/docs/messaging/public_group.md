---
title: Module `messaging::public_group`
---



-  [Struct `PublicGroupModerator`](#messaging_public_group_PublicGroupModerator)
-  [Struct `PublicGroupConfigKey`](#messaging_public_group_PublicGroupConfigKey)
-  [Struct `PublicGroupConfig`](#messaging_public_group_PublicGroupConfig)
-  [Struct `CreatorAllowlistKey`](#messaging_public_group_CreatorAllowlistKey)
-  [Struct `CreatorAllowlist`](#messaging_public_group_CreatorAllowlist)
-  [Struct `PublicGroupCreated`](#messaging_public_group_PublicGroupCreated)
-  [Struct `PublicGroupJoined`](#messaging_public_group_PublicGroupJoined)
-  [Struct `PublicGroupLeft`](#messaging_public_group_PublicGroupLeft)
-  [Struct `PublicGroupMemberBanned`](#messaging_public_group_PublicGroupMemberBanned)
-  [Struct `PublicGroupMemberUnbanned`](#messaging_public_group_PublicGroupMemberUnbanned)
-  [Struct `PublicGroupMemberMuted`](#messaging_public_group_PublicGroupMemberMuted)
-  [Struct `PublicGroupModeratorUpdated`](#messaging_public_group_PublicGroupModeratorUpdated)
-  [Struct `PublicGroupConfigUpdated`](#messaging_public_group_PublicGroupConfigUpdated)
-  [Struct `PublicGroupCreatorAllowlistUpdated`](#messaging_public_group_PublicGroupCreatorAllowlistUpdated)
-  [Struct `PublicGroupCreatorAllowlistToggled`](#messaging_public_group_PublicGroupCreatorAllowlistToggled)
-  [Constants](#@Constants_0)
-  [Function `create_public_group`](#messaging_public_group_create_public_group)
-  [Function `create_and_share_public_group`](#messaging_public_group_create_and_share_public_group)
-  [Function `attach_config`](#messaging_public_group_attach_config)
-  [Function `join_public_group`](#messaging_public_group_join_public_group)
-  [Function `leave_public_group`](#messaging_public_group_leave_public_group)
-  [Function `ban_member`](#messaging_public_group_ban_member)
-  [Function `unban_member`](#messaging_public_group_unban_member)
-  [Function `set_member_muted`](#messaging_public_group_set_member_muted)
-  [Function `set_moderator`](#messaging_public_group_set_moderator)
-  [Function `set_join_mode`](#messaging_public_group_set_join_mode)
-  [Function `set_slow_mode`](#messaging_public_group_set_slow_mode)
-  [Function `set_posting_mode`](#messaging_public_group_set_posting_mode)
-  [Function `set_member_cap`](#messaging_public_group_set_member_cap)
-  [Function `allow_public_group_creator`](#messaging_public_group_allow_public_group_creator)
-  [Function `disallow_public_group_creator`](#messaging_public_group_disallow_public_group_creator)
-  [Function `set_public_group_allowlist_enabled`](#messaging_public_group_set_public_group_allowlist_enabled)
-  [Function `is_public`](#messaging_public_group_is_public)
-  [Function `join_mode`](#messaging_public_group_join_mode)
-  [Function `slow_mode_secs`](#messaging_public_group_slow_mode_secs)
-  [Function `posting_mode`](#messaging_public_group_posting_mode)
-  [Function `member_cap`](#messaging_public_group_member_cap)
-  [Function `is_banned`](#messaging_public_group_is_banned)
-  [Function `is_muted`](#messaging_public_group_is_muted)
-  [Function `member_count`](#messaging_public_group_member_count)
-  [Function `is_moderator`](#messaging_public_group_is_moderator)
-  [Function `is_allowed_creator`](#messaging_public_group_is_allowed_creator)
-  [Function `join_mode_open`](#messaging_public_group_join_mode_open)
-  [Function `join_mode_approval`](#messaging_public_group_join_mode_approval)
-  [Function `join_mode_closed`](#messaging_public_group_join_mode_closed)
-  [Function `posting_all_members`](#messaging_public_group_posting_all_members)
-  [Function `posting_admins_only`](#messaging_public_group_posting_admins_only)
-  [Function `permanent_ban`](#messaging_public_group_permanent_ban)
-  [Function `borrow_config`](#messaging_public_group_borrow_config)
-  [Function `borrow_config_mut`](#messaging_public_group_borrow_config_mut)
-  [Function `borrow_config_for_admin`](#messaging_public_group_borrow_config_for_admin)
-  [Function `emit_config_updated`](#messaging_public_group_emit_config_updated)
-  [Function `assert_is_staff`](#messaging_public_group_assert_is_staff)
-  [Function `assert_can_moderate`](#messaging_public_group_assert_can_moderate)
-  [Function `borrow_allowlist_mut`](#messaging_public_group_borrow_allowlist_mut)


<pre><code><b>use</b> <a href="../messaging/encryption_history.md#messaging_encryption_history">messaging::encryption_history</a>;
<b>use</b> <a href="../messaging/group_handle_registry.md#messaging_group_handle_registry">messaging::group_handle_registry</a>;
<b>use</b> <a href="../messaging/group_leaver.md#messaging_group_leaver">messaging::group_leaver</a>;
<b>use</b> <a href="../messaging/group_manager.md#messaging_group_manager">messaging::group_manager</a>;
<b>use</b> <a href="../messaging/kem_key.md#messaging_kem_key">messaging::kem_key</a>;
<b>use</b> <a href="../messaging/message_log.md#messaging_message_log">messaging::message_log</a>;
<b>use</b> <a href="../messaging/messaging.md#messaging_messaging">messaging::messaging</a>;
<b>use</b> <a href="../messaging/messaging_config.md#messaging_messaging_config">messaging::messaging_config</a>;
<b>use</b> <a href="../messaging/metadata.md#messaging_metadata">messaging::metadata</a>;
<b>use</b> <a href="../messaging/mls_device_registry.md#messaging_mls_device_registry">messaging::mls_device_registry</a>;
<b>use</b> <a href="../messaging/paid_escrow_settlement.md#messaging_paid_escrow_settlement">messaging::paid_escrow_settlement</a>;
<b>use</b> <a href="../messaging/paid_messaging_policy.md#messaging_paid_messaging_policy">messaging::paid_messaging_policy</a>;
<b>use</b> <a href="../messaging/version.md#messaging_version">messaging::version</a>;
<b>use</b> <a href="../mydata/bf_hmac_encryption.md#mydata_bf_hmac_encryption">mydata::bf_hmac_encryption</a>;
<b>use</b> <a href="../mydata/gf256.md#mydata_gf256">mydata::gf256</a>;
<b>use</b> <a href="../mydata/hmac256ctr.md#mydata_hmac256ctr">mydata::hmac256ctr</a>;
<b>use</b> <a href="../mydata/kdf.md#mydata_kdf">mydata::kdf</a>;
<b>use</b> <a href="../mydata/merkle.md#mydata_merkle">mydata::merkle</a>;
<b>use</b> <a href="../mydata/polynomial.md#mydata_polynomial">mydata::polynomial</a>;
<b>use</b> <a href="../myso/accumulator.md#myso_accumulator">myso::accumulator</a>;
<b>use</b> <a href="../myso/accumulator_settlement.md#myso_accumulator_settlement">myso::accumulator_settlement</a>;
<b>use</b> <a href="../myso/address.md#myso_address">myso::address</a>;
<b>use</b> <a href="../myso/bag.md#myso_bag">myso::bag</a>;
<b>use</b> <a href="../myso/balance.md#myso_balance">myso::balance</a>;
<b>use</b> <a href="../myso/bcs.md#myso_bcs">myso::bcs</a>;
<b>use</b> <a href="../myso/bls12381.md#myso_bls12381">myso::bls12381</a>;
<b>use</b> <a href="../myso/bootstrap_key.md#myso_bootstrap_key">myso::bootstrap_key</a>;
<b>use</b> <a href="../myso/clock.md#myso_clock">myso::clock</a>;
<b>use</b> <a href="../myso/coin.md#myso_coin">myso::coin</a>;
<b>use</b> <a href="../myso/config.md#myso_config">myso::config</a>;
<b>use</b> <a href="../myso/deny_list.md#myso_deny_list">myso::deny_list</a>;
<b>use</b> <a href="../myso/derived_object.md#myso_derived_object">myso::derived_object</a>;
<b>use</b> <a href="../myso/dynamic_field.md#myso_dynamic_field">myso::dynamic_field</a>;
<b>use</b> <a href="../myso/dynamic_object_field.md#myso_dynamic_object_field">myso::dynamic_object_field</a>;
<b>use</b> <a href="../myso/ed25519.md#myso_ed25519">myso::ed25519</a>;
<b>use</b> <a href="../myso/event.md#myso_event">myso::event</a>;
<b>use</b> <a href="../myso/funds_accumulator.md#myso_funds_accumulator">myso::funds_accumulator</a>;
<b>use</b> <a href="../myso/group_ops.md#myso_group_ops">myso::group_ops</a>;
<b>use</b> <a href="../myso/hash.md#myso_hash">myso::hash</a>;
<b>use</b> <a href="../myso/hex.md#myso_hex">myso::hex</a>;
<b>use</b> <a href="../myso/hmac.md#myso_hmac">myso::hmac</a>;
<b>use</b> <a href="../myso/myso.md#myso_myso">myso::myso</a>;
<b>use</b> <a href="../myso/object.md#myso_object">myso::object</a>;
<b>use</b> <a href="../myso/package.md#myso_package">myso::package</a>;
<b>use</b> <a href="../myso/party.md#myso_party">myso::party</a>;
<b>use</b> <a href="../myso/permissioned_group.md#myso_permissioned_group">myso::permissioned_group</a>;
<b>use</b> <a href="../myso/permissions_table.md#myso_permissions_table">myso::permissions_table</a>;
<b>use</b> <a href="../myso/protocol_config.md#myso_protocol_config">myso::protocol_config</a>;
<b>use</b> <a href="../myso/random.md#myso_random">myso::random</a>;
<b>use</b> <a href="../myso/table.md#myso_table">myso::table</a>;
<b>use</b> <a href="../myso/table_vec.md#myso_table_vec">myso::table_vec</a>;
<b>use</b> <a href="../myso/transfer.md#myso_transfer">myso::transfer</a>;
<b>use</b> <a href="../myso/tx_context.md#myso_tx_context">myso::tx_context</a>;
<b>use</b> <a href="../myso/types.md#myso_types">myso::types</a>;
<b>use</b> <a href="../myso/unpause_cap.md#myso_unpause_cap">myso::unpause_cap</a>;
<b>use</b> <a href="../myso/url.md#myso_url">myso::url</a>;
<b>use</b> <a href="../myso/vec_map.md#myso_vec_map">myso::vec_map</a>;
<b>use</b> <a href="../myso/vec_set.md#myso_vec_set">myso::vec_set</a>;
<b>use</b> <a href="../myso/versioned.md#myso_versioned">myso::versioned</a>;
<b>use</b> <a href="../orderbook/constants.md#orderbook_constants">orderbook::constants</a>;
<b>use</b> <a href="../orderbook/registry.md#orderbook_registry">orderbook::registry</a>;
<b>use</b> <a href="../social_contracts/agent_task.md#social_contracts_agent_task">social_contracts::agent_task</a>;
<b>use</b> <a href="../social_contracts/ai_credit.md#social_contracts_ai_credit">social_contracts::ai_credit</a>;
<b>use</b> <a href="../social_contracts/block_list.md#social_contracts_block_list">social_contracts::block_list</a>;
<b>use</b> <a href="../social_contracts/bootstrap.md#social_contracts_bootstrap">social_contracts::bootstrap</a>;
<b>use</b> <a href="../social_contracts/media_asset.md#social_contracts_derivative_graph">social_contracts::derivative_graph</a>;
<b>use</b> <a href="../social_contracts/governance.md#social_contracts_governance">social_contracts::governance</a>;
<b>use</b> <a href="../social_contracts/insurance.md#social_contracts_insurance">social_contracts::insurance</a>;
<b>use</b> <a href="../social_contracts/jury.md#social_contracts_jury">social_contracts::jury</a>;
<b>use</b> <a href="../social_contracts/media_asset.md#social_contracts_license_template">social_contracts::license_template</a>;
<b>use</b> <a href="../social_contracts/media_asset.md#social_contracts_media_asset">social_contracts::media_asset</a>;
<b>use</b> <a href="../social_contracts/memory.md#social_contracts_memory">social_contracts::memory</a>;
<b>use</b> <a href="../social_contracts/mydata.md#social_contracts_mydata">social_contracts::mydata</a>;
<b>use</b> <a href="../social_contracts/platform.md#social_contracts_platform">social_contracts::platform</a>;
<b>use</b> <a href="../social_contracts/proof_of_creativity.md#social_contracts_poc_username_beneficiary">social_contracts::poc_username_beneficiary</a>;
<b>use</b> <a href="../social_contracts/proof_of_creativity.md#social_contracts_poc_vault">social_contracts::poc_vault</a>;
<b>use</b> <a href="../social_contracts/post.md#social_contracts_post">social_contracts::post</a>;
<b>use</b> <a href="../social_contracts/profile.md#social_contracts_profile">social_contracts::profile</a>;
<b>use</b> <a href="../social_contracts/proof_of_creativity.md#social_contracts_proof_of_creativity">social_contracts::proof_of_creativity</a>;
<b>use</b> <a href="../social_contracts/social_graph.md#social_contracts_social_graph">social_contracts::social_graph</a>;
<b>use</b> <a href="../social_contracts/social_proof_of_truth.md#social_contracts_social_proof_of_truth">social_contracts::social_proof_of_truth</a>;
<b>use</b> <a href="../social_contracts/social_proof_tokens.md#social_contracts_social_proof_tokens">social_contracts::social_proof_tokens</a>;
<b>use</b> <a href="../social_contracts/subscription.md#social_contracts_subscription">social_contracts::subscription</a>;
<b>use</b> <a href="../social_contracts/upgrade.md#social_contracts_upgrade">social_contracts::upgrade</a>;
<b>use</b> <a href="../std/address.md#std_address">std::address</a>;
<b>use</b> <a href="../std/ascii.md#std_ascii">std::ascii</a>;
<b>use</b> <a href="../std/bcs.md#std_bcs">std::bcs</a>;
<b>use</b> <a href="../std/hash.md#std_hash">std::hash</a>;
<b>use</b> <a href="../std/internal.md#std_internal">std::internal</a>;
<b>use</b> <a href="../std/option.md#std_option">std::option</a>;
<b>use</b> <a href="../std/string.md#std_string">std::string</a>;
<b>use</b> <a href="../std/type_name.md#std_type_name">std::type_name</a>;
<b>use</b> <a href="../std/u128.md#std_u128">std::u128</a>;
<b>use</b> <a href="../std/u256.md#std_u256">std::u256</a>;
<b>use</b> <a href="../std/u64.md#std_u64">std::u64</a>;
<b>use</b> <a href="../std/vector.md#std_vector">std::vector</a>;
</code></pre>



<a name="messaging_public_group_PublicGroupModerator"></a>

## Struct `PublicGroupModerator`



<pre><code><b>public</b> <b>struct</b> <a href="../messaging/public_group.md#messaging_public_group_PublicGroupModerator">PublicGroupModerator</a> <b>has</b> drop
</code></pre>



<details>
<summary>Fields</summary>


<dl>
</dl>


</details>

<a name="messaging_public_group_PublicGroupConfigKey"></a>

## Struct `PublicGroupConfigKey`



<pre><code><b>public</b> <b>struct</b> <a href="../messaging/public_group.md#messaging_public_group_PublicGroupConfigKey">PublicGroupConfigKey</a> <b>has</b> <b>copy</b>, drop, store
</code></pre>



<details>
<summary>Fields</summary>


<dl>
</dl>


</details>

<a name="messaging_public_group_PublicGroupConfig"></a>

## Struct `PublicGroupConfig`



<pre><code><b>public</b> <b>struct</b> <a href="../messaging/public_group.md#messaging_public_group_PublicGroupConfig">PublicGroupConfig</a> <b>has</b> store
</code></pre>



<details>
<summary>Fields</summary>


<dl>
<dt>
<code><a href="../messaging/public_group.md#messaging_public_group_join_mode">join_mode</a>: u8</code>
</dt>
<dd>
</dd>
<dt>
<code><a href="../messaging/public_group.md#messaging_public_group_slow_mode_secs">slow_mode_secs</a>: u32</code>
</dt>
<dd>
</dd>
<dt>
<code><a href="../messaging/public_group.md#messaging_public_group_posting_mode">posting_mode</a>: u8</code>
</dt>
<dd>
</dd>
<dt>
<code><a href="../messaging/public_group.md#messaging_public_group_member_cap">member_cap</a>: u64</code>
</dt>
<dd>
</dd>
<dt>
<code>bans: <a href="../myso/table.md#myso_table_Table">myso::table::Table</a>&lt;<b>address</b>, u64&gt;</code>
</dt>
<dd>
</dd>
<dt>
<code>muted: <a href="../myso/table.md#myso_table_Table">myso::table::Table</a>&lt;<b>address</b>, bool&gt;</code>
</dt>
<dd>
 Survives leave and rejoin, so a muted member can't regain <code>MessagingSender</code> by rejoining.
</dd>
</dl>


</details>

<a name="messaging_public_group_CreatorAllowlistKey"></a>

## Struct `CreatorAllowlistKey`



<pre><code><b>public</b> <b>struct</b> <a href="../messaging/public_group.md#messaging_public_group_CreatorAllowlistKey">CreatorAllowlistKey</a> <b>has</b> <b>copy</b>, drop, store
</code></pre>



<details>
<summary>Fields</summary>


<dl>
</dl>


</details>

<a name="messaging_public_group_CreatorAllowlist"></a>

## Struct `CreatorAllowlist`



<pre><code><b>public</b> <b>struct</b> <a href="../messaging/public_group.md#messaging_public_group_CreatorAllowlist">CreatorAllowlist</a> <b>has</b> store
</code></pre>



<details>
<summary>Fields</summary>


<dl>
<dt>
<code>enabled: bool</code>
</dt>
<dd>
</dd>
<dt>
<code>creators: <a href="../myso/table.md#myso_table_Table">myso::table::Table</a>&lt;<b>address</b>, bool&gt;</code>
</dt>
<dd>
</dd>
</dl>


</details>

<a name="messaging_public_group_PublicGroupCreated"></a>

## Struct `PublicGroupCreated`



<pre><code><b>public</b> <b>struct</b> <a href="../messaging/public_group.md#messaging_public_group_PublicGroupCreated">PublicGroupCreated</a> <b>has</b> <b>copy</b>, drop
</code></pre>



<details>
<summary>Fields</summary>


<dl>
<dt>
<code>group_id: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a></code>
</dt>
<dd>
</dd>
<dt>
<code>creator: <b>address</b></code>
</dt>
<dd>
</dd>
<dt>
<code>name: <a href="../std/string.md#std_string_String">std::string::String</a></code>
</dt>
<dd>
</dd>
<dt>
<code>uuid: <a href="../std/string.md#std_string_String">std::string::String</a></code>
</dt>
<dd>
</dd>
</dl>


</details>

<a name="messaging_public_group_PublicGroupJoined"></a>

## Struct `PublicGroupJoined`



<pre><code><b>public</b> <b>struct</b> <a href="../messaging/public_group.md#messaging_public_group_PublicGroupJoined">PublicGroupJoined</a> <b>has</b> <b>copy</b>, drop
</code></pre>



<details>
<summary>Fields</summary>


<dl>
<dt>
<code>group_id: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a></code>
</dt>
<dd>
</dd>
<dt>
<code>member: <b>address</b></code>
</dt>
<dd>
</dd>
<dt>
<code><a href="../messaging/public_group.md#messaging_public_group_member_count">member_count</a>: u64</code>
</dt>
<dd>
</dd>
</dl>


</details>

<a name="messaging_public_group_PublicGroupLeft"></a>

## Struct `PublicGroupLeft`



<pre><code><b>public</b> <b>struct</b> <a href="../messaging/public_group.md#messaging_public_group_PublicGroupLeft">PublicGroupLeft</a> <b>has</b> <b>copy</b>, drop
</code></pre>



<details>
<summary>Fields</summary>


<dl>
<dt>
<code>group_id: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a></code>
</dt>
<dd>
</dd>
<dt>
<code>member: <b>address</b></code>
</dt>
<dd>
</dd>
<dt>
<code><a href="../messaging/public_group.md#messaging_public_group_member_count">member_count</a>: u64</code>
</dt>
<dd>
</dd>
</dl>


</details>

<a name="messaging_public_group_PublicGroupMemberBanned"></a>

## Struct `PublicGroupMemberBanned`



<pre><code><b>public</b> <b>struct</b> <a href="../messaging/public_group.md#messaging_public_group_PublicGroupMemberBanned">PublicGroupMemberBanned</a> <b>has</b> <b>copy</b>, drop
</code></pre>



<details>
<summary>Fields</summary>


<dl>
<dt>
<code>group_id: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a></code>
</dt>
<dd>
</dd>
<dt>
<code>member: <b>address</b></code>
</dt>
<dd>
</dd>
<dt>
<code>until_ms: u64</code>
</dt>
<dd>
</dd>
<dt>
<code>by: <b>address</b></code>
</dt>
<dd>
</dd>
</dl>


</details>

<a name="messaging_public_group_PublicGroupMemberUnbanned"></a>

## Struct `PublicGroupMemberUnbanned`



<pre><code><b>public</b> <b>struct</b> <a href="../messaging/public_group.md#messaging_public_group_PublicGroupMemberUnbanned">PublicGroupMemberUnbanned</a> <b>has</b> <b>copy</b>, drop
</code></pre>



<details>
<summary>Fields</summary>


<dl>
<dt>
<code>group_id: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a></code>
</dt>
<dd>
</dd>
<dt>
<code>member: <b>address</b></code>
</dt>
<dd>
</dd>
<dt>
<code>by: <b>address</b></code>
</dt>
<dd>
</dd>
</dl>


</details>

<a name="messaging_public_group_PublicGroupMemberMuted"></a>

## Struct `PublicGroupMemberMuted`



<pre><code><b>public</b> <b>struct</b> <a href="../messaging/public_group.md#messaging_public_group_PublicGroupMemberMuted">PublicGroupMemberMuted</a> <b>has</b> <b>copy</b>, drop
</code></pre>



<details>
<summary>Fields</summary>


<dl>
<dt>
<code>group_id: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a></code>
</dt>
<dd>
</dd>
<dt>
<code>member: <b>address</b></code>
</dt>
<dd>
</dd>
<dt>
<code>muted: bool</code>
</dt>
<dd>
</dd>
<dt>
<code>by: <b>address</b></code>
</dt>
<dd>
</dd>
</dl>


</details>

<a name="messaging_public_group_PublicGroupModeratorUpdated"></a>

## Struct `PublicGroupModeratorUpdated`



<pre><code><b>public</b> <b>struct</b> <a href="../messaging/public_group.md#messaging_public_group_PublicGroupModeratorUpdated">PublicGroupModeratorUpdated</a> <b>has</b> <b>copy</b>, drop
</code></pre>



<details>
<summary>Fields</summary>


<dl>
<dt>
<code>group_id: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a></code>
</dt>
<dd>
</dd>
<dt>
<code>member: <b>address</b></code>
</dt>
<dd>
</dd>
<dt>
<code><a href="../messaging/public_group.md#messaging_public_group_is_moderator">is_moderator</a>: bool</code>
</dt>
<dd>
</dd>
<dt>
<code>by: <b>address</b></code>
</dt>
<dd>
</dd>
</dl>


</details>

<a name="messaging_public_group_PublicGroupConfigUpdated"></a>

## Struct `PublicGroupConfigUpdated`



<pre><code><b>public</b> <b>struct</b> <a href="../messaging/public_group.md#messaging_public_group_PublicGroupConfigUpdated">PublicGroupConfigUpdated</a> <b>has</b> <b>copy</b>, drop
</code></pre>



<details>
<summary>Fields</summary>


<dl>
<dt>
<code>group_id: <a href="../myso/object.md#myso_object_ID">myso::object::ID</a></code>
</dt>
<dd>
</dd>
<dt>
<code><a href="../messaging/public_group.md#messaging_public_group_join_mode">join_mode</a>: u8</code>
</dt>
<dd>
</dd>
<dt>
<code><a href="../messaging/public_group.md#messaging_public_group_slow_mode_secs">slow_mode_secs</a>: u32</code>
</dt>
<dd>
</dd>
<dt>
<code><a href="../messaging/public_group.md#messaging_public_group_posting_mode">posting_mode</a>: u8</code>
</dt>
<dd>
</dd>
<dt>
<code><a href="../messaging/public_group.md#messaging_public_group_member_cap">member_cap</a>: u64</code>
</dt>
<dd>
</dd>
<dt>
<code>by: <b>address</b></code>
</dt>
<dd>
</dd>
</dl>


</details>

<a name="messaging_public_group_PublicGroupCreatorAllowlistUpdated"></a>

## Struct `PublicGroupCreatorAllowlistUpdated`



<pre><code><b>public</b> <b>struct</b> <a href="../messaging/public_group.md#messaging_public_group_PublicGroupCreatorAllowlistUpdated">PublicGroupCreatorAllowlistUpdated</a> <b>has</b> <b>copy</b>, drop
</code></pre>



<details>
<summary>Fields</summary>


<dl>
<dt>
<code>creator: <b>address</b></code>
</dt>
<dd>
</dd>
<dt>
<code>allowed: bool</code>
</dt>
<dd>
</dd>
</dl>


</details>

<a name="messaging_public_group_PublicGroupCreatorAllowlistToggled"></a>

## Struct `PublicGroupCreatorAllowlistToggled`



<pre><code><b>public</b> <b>struct</b> <a href="../messaging/public_group.md#messaging_public_group_PublicGroupCreatorAllowlistToggled">PublicGroupCreatorAllowlistToggled</a> <b>has</b> <b>copy</b>, drop
</code></pre>



<details>
<summary>Fields</summary>


<dl>
<dt>
<code>enabled: bool</code>
</dt>
<dd>
</dd>
</dl>


</details>

<a name="@Constants_0"></a>

## Constants


<a name="messaging_public_group_ENotPublic"></a>



<pre><code><b>const</b> <a href="../messaging/public_group.md#messaging_public_group_ENotPublic">ENotPublic</a>: u64 = 0;
</code></pre>



<a name="messaging_public_group_ECreatorNotAllowed"></a>



<pre><code><b>const</b> <a href="../messaging/public_group.md#messaging_public_group_ECreatorNotAllowed">ECreatorNotAllowed</a>: u64 = 1;
</code></pre>



<a name="messaging_public_group_EJoinClosed"></a>



<pre><code><b>const</b> <a href="../messaging/public_group.md#messaging_public_group_EJoinClosed">EJoinClosed</a>: u64 = 2;
</code></pre>



<a name="messaging_public_group_EMemberCapReached"></a>



<pre><code><b>const</b> <a href="../messaging/public_group.md#messaging_public_group_EMemberCapReached">EMemberCapReached</a>: u64 = 3;
</code></pre>



<a name="messaging_public_group_EBanned"></a>



<pre><code><b>const</b> <a href="../messaging/public_group.md#messaging_public_group_EBanned">EBanned</a>: u64 = 4;
</code></pre>



<a name="messaging_public_group_EAlreadyMember"></a>



<pre><code><b>const</b> <a href="../messaging/public_group.md#messaging_public_group_EAlreadyMember">EAlreadyMember</a>: u64 = 5;
</code></pre>



<a name="messaging_public_group_ENotPermitted"></a>



<pre><code><b>const</b> <a href="../messaging/public_group.md#messaging_public_group_ENotPermitted">ENotPermitted</a>: u64 = 6;
</code></pre>



<a name="messaging_public_group_EInvalidJoinMode"></a>



<pre><code><b>const</b> <a href="../messaging/public_group.md#messaging_public_group_EInvalidJoinMode">EInvalidJoinMode</a>: u64 = 7;
</code></pre>



<a name="messaging_public_group_EInvalidPostingMode"></a>



<pre><code><b>const</b> <a href="../messaging/public_group.md#messaging_public_group_EInvalidPostingMode">EInvalidPostingMode</a>: u64 = 8;
</code></pre>



<a name="messaging_public_group_EInvalidSlowMode"></a>



<pre><code><b>const</b> <a href="../messaging/public_group.md#messaging_public_group_EInvalidSlowMode">EInvalidSlowMode</a>: u64 = 9;
</code></pre>



<a name="messaging_public_group_ECannotModerateStaff"></a>



<pre><code><b>const</b> <a href="../messaging/public_group.md#messaging_public_group_ECannotModerateStaff">ECannotModerateStaff</a>: u64 = 10;
</code></pre>



<a name="messaging_public_group_ENotMember"></a>



<pre><code><b>const</b> <a href="../messaging/public_group.md#messaging_public_group_ENotMember">ENotMember</a>: u64 = 11;
</code></pre>



<a name="messaging_public_group_EInvalidBanExpiry"></a>



<pre><code><b>const</b> <a href="../messaging/public_group.md#messaging_public_group_EInvalidBanExpiry">EInvalidBanExpiry</a>: u64 = 12;
</code></pre>



<a name="messaging_public_group_EGroupArchived"></a>



<pre><code><b>const</b> <a href="../messaging/public_group.md#messaging_public_group_EGroupArchived">EGroupArchived</a>: u64 = 13;
</code></pre>



<a name="messaging_public_group_JOIN_MODE_OPEN"></a>



<pre><code><b>const</b> <a href="../messaging/public_group.md#messaging_public_group_JOIN_MODE_OPEN">JOIN_MODE_OPEN</a>: u8 = 0;
</code></pre>



<a name="messaging_public_group_JOIN_MODE_APPROVAL"></a>



<pre><code><b>const</b> <a href="../messaging/public_group.md#messaging_public_group_JOIN_MODE_APPROVAL">JOIN_MODE_APPROVAL</a>: u8 = 1;
</code></pre>



<a name="messaging_public_group_JOIN_MODE_CLOSED"></a>



<pre><code><b>const</b> <a href="../messaging/public_group.md#messaging_public_group_JOIN_MODE_CLOSED">JOIN_MODE_CLOSED</a>: u8 = 2;
</code></pre>



<a name="messaging_public_group_POSTING_ALL_MEMBERS"></a>



<pre><code><b>const</b> <a href="../messaging/public_group.md#messaging_public_group_POSTING_ALL_MEMBERS">POSTING_ALL_MEMBERS</a>: u8 = 0;
</code></pre>



<a name="messaging_public_group_POSTING_ADMINS_ONLY"></a>



<pre><code><b>const</b> <a href="../messaging/public_group.md#messaging_public_group_POSTING_ADMINS_ONLY">POSTING_ADMINS_ONLY</a>: u8 = 1;
</code></pre>



<a name="messaging_public_group_MAX_SLOW_MODE_SECS"></a>



<pre><code><b>const</b> <a href="../messaging/public_group.md#messaging_public_group_MAX_SLOW_MODE_SECS">MAX_SLOW_MODE_SECS</a>: u32 = 86400;
</code></pre>



<a name="messaging_public_group_PERMANENT_BAN"></a>



<pre><code><b>const</b> <a href="../messaging/public_group.md#messaging_public_group_PERMANENT_BAN">PERMANENT_BAN</a>: u64 = 0;
</code></pre>



<a name="messaging_public_group_ACTOR_MEMBERS"></a>

<code>GroupLeaver</code> and <code>GroupManager</code> hold permissions on every public group, so the permissions
table always lists them next to the people in it.


<pre><code><b>const</b> <a href="../messaging/public_group.md#messaging_public_group_ACTOR_MEMBERS">ACTOR_MEMBERS</a>: u64 = 2;
</code></pre>



<a name="messaging_public_group_create_public_group"></a>

## Function `create_public_group`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_create_public_group">create_public_group</a>(<a href="../messaging/version.md#messaging_version">version</a>: &<a href="../messaging/version.md#messaging_version_Version">messaging::version::Version</a>, namespace: &<b>mut</b> <a href="../messaging/messaging.md#messaging_messaging_MessagingNamespace">messaging::messaging::MessagingNamespace</a>, <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &<a href="../messaging/group_manager.md#messaging_group_manager_GroupManager">messaging::group_manager::GroupManager</a>, creator_memory_account: &<a href="../social_contracts/memory.md#social_contracts_memory_MemoryAccount">social_contracts::memory::MemoryAccount</a>, name: <a href="../std/string.md#std_string_String">std::string::String</a>, uuid: <a href="../std/string.md#std_string_String">std::string::String</a>, ctx: &<b>mut</b> <a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>): <a href="../myso/permissioned_group.md#myso_permissioned_group_PermissionedGroup">myso::permissioned_group::PermissionedGroup</a>&lt;<a href="../messaging/messaging.md#messaging_messaging_Messaging">messaging::messaging::Messaging</a>&gt;
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_create_public_group">create_public_group</a>(
    <a href="../messaging/version.md#messaging_version">version</a>: &Version,
    namespace: &<b>mut</b> MessagingNamespace,
    <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &GroupManager,
    creator_memory_account: &MemoryAccount,
    name: String,
    uuid: String,
    ctx: &<b>mut</b> TxContext,
): PermissionedGroup&lt;Messaging&gt; {
    <b>assert</b>!(<a href="../messaging/public_group.md#messaging_public_group_is_allowed_creator">is_allowed_creator</a>(namespace, ctx.sender()), <a href="../messaging/public_group.md#messaging_public_group_ECreatorNotAllowed">ECreatorNotAllowed</a>);
    <b>let</b> <b>mut</b> group = msg::new_public_group(
        <a href="../messaging/version.md#messaging_version">version</a>,
        namespace,
        <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>,
        creator_memory_account,
        name,
        uuid,
        ctx,
    );
    <a href="../messaging/public_group.md#messaging_public_group_attach_config">attach_config</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, &<b>mut</b> group, name, uuid, ctx);
    group
}
</code></pre>



</details>

<a name="messaging_public_group_create_and_share_public_group"></a>

## Function `create_and_share_public_group`



<pre><code><b>entry</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_create_and_share_public_group">create_and_share_public_group</a>(<a href="../messaging/version.md#messaging_version">version</a>: &<a href="../messaging/version.md#messaging_version_Version">messaging::version::Version</a>, namespace: &<b>mut</b> <a href="../messaging/messaging.md#messaging_messaging_MessagingNamespace">messaging::messaging::MessagingNamespace</a>, <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &<a href="../messaging/group_manager.md#messaging_group_manager_GroupManager">messaging::group_manager::GroupManager</a>, creator_memory_account: &<a href="../social_contracts/memory.md#social_contracts_memory_MemoryAccount">social_contracts::memory::MemoryAccount</a>, name: <a href="../std/string.md#std_string_String">std::string::String</a>, uuid: <a href="../std/string.md#std_string_String">std::string::String</a>, ctx: &<b>mut</b> <a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>entry</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_create_and_share_public_group">create_and_share_public_group</a>(
    <a href="../messaging/version.md#messaging_version">version</a>: &Version,
    namespace: &<b>mut</b> MessagingNamespace,
    <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &GroupManager,
    creator_memory_account: &MemoryAccount,
    name: String,
    uuid: String,
    ctx: &<b>mut</b> TxContext,
) {
    <b>let</b> group = <a href="../messaging/public_group.md#messaging_public_group_create_public_group">create_public_group</a>(
        <a href="../messaging/version.md#messaging_version">version</a>,
        namespace,
        <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>,
        creator_memory_account,
        name,
        uuid,
        ctx,
    );
    transfer::public_share_object(group);
}
</code></pre>



</details>

<a name="messaging_public_group_attach_config"></a>

## Function `attach_config`



<pre><code><b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_attach_config">attach_config</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &<a href="../messaging/group_manager.md#messaging_group_manager_GroupManager">messaging::group_manager::GroupManager</a>, group: &<b>mut</b> <a href="../myso/permissioned_group.md#myso_permissioned_group_PermissionedGroup">myso::permissioned_group::PermissionedGroup</a>&lt;<a href="../messaging/messaging.md#messaging_messaging_Messaging">messaging::messaging::Messaging</a>&gt;, name: <a href="../std/string.md#std_string_String">std::string::String</a>, uuid: <a href="../std/string.md#std_string_String">std::string::String</a>, ctx: &<b>mut</b> <a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_attach_config">attach_config</a>(
    <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &GroupManager,
    group: &<b>mut</b> PermissionedGroup&lt;Messaging&gt;,
    name: String,
    uuid: String,
    ctx: &<b>mut</b> TxContext,
) {
    <b>let</b> config = <a href="../messaging/public_group.md#messaging_public_group_PublicGroupConfig">PublicGroupConfig</a> {
        <a href="../messaging/public_group.md#messaging_public_group_join_mode">join_mode</a>: <a href="../messaging/public_group.md#messaging_public_group_JOIN_MODE_OPEN">JOIN_MODE_OPEN</a>,
        <a href="../messaging/public_group.md#messaging_public_group_slow_mode_secs">slow_mode_secs</a>: 0,
        <a href="../messaging/public_group.md#messaging_public_group_posting_mode">posting_mode</a>: <a href="../messaging/public_group.md#messaging_public_group_POSTING_ALL_MEMBERS">POSTING_ALL_MEMBERS</a>,
        <a href="../messaging/public_group.md#messaging_public_group_member_cap">member_cap</a>: 0,
        bans: table::new(ctx),
        muted: table::new(ctx),
    };
    <a href="../messaging/group_manager.md#messaging_group_manager_add_field">group_manager::add_field</a>&lt;Messaging, <a href="../messaging/public_group.md#messaging_public_group_PublicGroupConfigKey">PublicGroupConfigKey</a>, <a href="../messaging/public_group.md#messaging_public_group_PublicGroupConfig">PublicGroupConfig</a>&gt;(
        <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>,
        group,
        <a href="../messaging/public_group.md#messaging_public_group_PublicGroupConfigKey">PublicGroupConfigKey</a>(),
        config,
    );
    event::emit(<a href="../messaging/public_group.md#messaging_public_group_PublicGroupCreated">PublicGroupCreated</a> {
        group_id: object::id(group),
        creator: ctx.sender(),
        name,
        uuid,
    });
}
</code></pre>



</details>

<a name="messaging_public_group_join_public_group"></a>

## Function `join_public_group`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_join_public_group">join_public_group</a>(<a href="../messaging/version.md#messaging_version">version</a>: &<a href="../messaging/version.md#messaging_version_Version">messaging::version::Version</a>, <a href="../messaging/group_leaver.md#messaging_group_leaver">group_leaver</a>: &<a href="../messaging/group_leaver.md#messaging_group_leaver_GroupLeaver">messaging::group_leaver::GroupLeaver</a>, <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &<a href="../messaging/group_manager.md#messaging_group_manager_GroupManager">messaging::group_manager::GroupManager</a>, group: &<b>mut</b> <a href="../myso/permissioned_group.md#myso_permissioned_group_PermissionedGroup">myso::permissioned_group::PermissionedGroup</a>&lt;<a href="../messaging/messaging.md#messaging_messaging_Messaging">messaging::messaging::Messaging</a>&gt;, clock: &<a href="../myso/clock.md#myso_clock_Clock">myso::clock::Clock</a>, ctx: &<a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_join_public_group">join_public_group</a>(
    <a href="../messaging/version.md#messaging_version">version</a>: &Version,
    <a href="../messaging/group_leaver.md#messaging_group_leaver">group_leaver</a>: &GroupLeaver,
    <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &GroupManager,
    group: &<b>mut</b> PermissionedGroup&lt;Messaging&gt;,
    clock: &Clock,
    ctx: &TxContext,
) {
    <a href="../messaging/version.md#messaging_version">version</a>.validate_version();
    <b>assert</b>!(!group.is_paused(), <a href="../messaging/public_group.md#messaging_public_group_EGroupArchived">EGroupArchived</a>);
    <b>assert</b>!(<a href="../messaging/public_group.md#messaging_public_group_is_public">is_public</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, group), <a href="../messaging/public_group.md#messaging_public_group_ENotPublic">ENotPublic</a>);
    <b>let</b> member = ctx.sender();
    <b>assert</b>!(!group.is_member(member), <a href="../messaging/public_group.md#messaging_public_group_EAlreadyMember">EAlreadyMember</a>);
    <b>let</b> current_members = <a href="../messaging/public_group.md#messaging_public_group_member_count">member_count</a>(group);
    <b>let</b> config = <a href="../messaging/public_group.md#messaging_public_group_borrow_config_mut">borrow_config_mut</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, group);
    <b>assert</b>!(config.<a href="../messaging/public_group.md#messaging_public_group_join_mode">join_mode</a> == <a href="../messaging/public_group.md#messaging_public_group_JOIN_MODE_OPEN">JOIN_MODE_OPEN</a>, <a href="../messaging/public_group.md#messaging_public_group_EJoinClosed">EJoinClosed</a>);
    <b>assert</b>!(config.<a href="../messaging/public_group.md#messaging_public_group_member_cap">member_cap</a> == 0 || current_members &lt; config.<a href="../messaging/public_group.md#messaging_public_group_member_cap">member_cap</a>, <a href="../messaging/public_group.md#messaging_public_group_EMemberCapReached">EMemberCapReached</a>);
    <b>if</b> (config.bans.contains(member)) {
        <b>let</b> until = *config.bans.borrow(member);
        <b>assert</b>!(until != <a href="../messaging/public_group.md#messaging_public_group_PERMANENT_BAN">PERMANENT_BAN</a> && until &lt;= clock.timestamp_ms(), <a href="../messaging/public_group.md#messaging_public_group_EBanned">EBanned</a>);
        config.bans.remove(member);
    };
    <b>let</b> muted = config.muted.contains(member);
    <a href="../messaging/group_leaver.md#messaging_group_leaver_grant">group_leaver::grant</a>&lt;Messaging, MessagingReader&gt;(<a href="../messaging/group_leaver.md#messaging_group_leaver">group_leaver</a>, group, member);
    <b>if</b> (!muted) {
        <a href="../messaging/group_leaver.md#messaging_group_leaver_grant">group_leaver::grant</a>&lt;Messaging, MessagingSender&gt;(<a href="../messaging/group_leaver.md#messaging_group_leaver">group_leaver</a>, group, member);
    };
    event::emit(<a href="../messaging/public_group.md#messaging_public_group_PublicGroupJoined">PublicGroupJoined</a> {
        group_id: object::id(group),
        member,
        <a href="../messaging/public_group.md#messaging_public_group_member_count">member_count</a>: <a href="../messaging/public_group.md#messaging_public_group_member_count">member_count</a>(group),
    });
}
</code></pre>



</details>

<a name="messaging_public_group_leave_public_group"></a>

## Function `leave_public_group`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_leave_public_group">leave_public_group</a>(<a href="../messaging/version.md#messaging_version">version</a>: &<a href="../messaging/version.md#messaging_version_Version">messaging::version::Version</a>, <a href="../messaging/group_leaver.md#messaging_group_leaver">group_leaver</a>: &<a href="../messaging/group_leaver.md#messaging_group_leaver_GroupLeaver">messaging::group_leaver::GroupLeaver</a>, <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &<a href="../messaging/group_manager.md#messaging_group_manager_GroupManager">messaging::group_manager::GroupManager</a>, group: &<b>mut</b> <a href="../myso/permissioned_group.md#myso_permissioned_group_PermissionedGroup">myso::permissioned_group::PermissionedGroup</a>&lt;<a href="../messaging/messaging.md#messaging_messaging_Messaging">messaging::messaging::Messaging</a>&gt;, ctx: &<a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_leave_public_group">leave_public_group</a>(
    <a href="../messaging/version.md#messaging_version">version</a>: &Version,
    <a href="../messaging/group_leaver.md#messaging_group_leaver">group_leaver</a>: &GroupLeaver,
    <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &GroupManager,
    group: &<b>mut</b> PermissionedGroup&lt;Messaging&gt;,
    ctx: &TxContext,
) {
    <a href="../messaging/version.md#messaging_version">version</a>.validate_version();
    <b>assert</b>!(<a href="../messaging/public_group.md#messaging_public_group_is_public">is_public</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, group), <a href="../messaging/public_group.md#messaging_public_group_ENotPublic">ENotPublic</a>);
    msg::leave(<a href="../messaging/group_leaver.md#messaging_group_leaver">group_leaver</a>, group, ctx);
    event::emit(<a href="../messaging/public_group.md#messaging_public_group_PublicGroupLeft">PublicGroupLeft</a> {
        group_id: object::id(group),
        member: ctx.sender(),
        <a href="../messaging/public_group.md#messaging_public_group_member_count">member_count</a>: <a href="../messaging/public_group.md#messaging_public_group_member_count">member_count</a>(group),
    });
}
</code></pre>



</details>

<a name="messaging_public_group_ban_member"></a>

## Function `ban_member`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_ban_member">ban_member</a>(<a href="../messaging/version.md#messaging_version">version</a>: &<a href="../messaging/version.md#messaging_version_Version">messaging::version::Version</a>, <a href="../messaging/group_leaver.md#messaging_group_leaver">group_leaver</a>: &<a href="../messaging/group_leaver.md#messaging_group_leaver_GroupLeaver">messaging::group_leaver::GroupLeaver</a>, <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &<a href="../messaging/group_manager.md#messaging_group_manager_GroupManager">messaging::group_manager::GroupManager</a>, group: &<b>mut</b> <a href="../myso/permissioned_group.md#myso_permissioned_group_PermissionedGroup">myso::permissioned_group::PermissionedGroup</a>&lt;<a href="../messaging/messaging.md#messaging_messaging_Messaging">messaging::messaging::Messaging</a>&gt;, member: <b>address</b>, until_ms: u64, clock: &<a href="../myso/clock.md#myso_clock_Clock">myso::clock::Clock</a>, ctx: &<a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_ban_member">ban_member</a>(
    <a href="../messaging/version.md#messaging_version">version</a>: &Version,
    <a href="../messaging/group_leaver.md#messaging_group_leaver">group_leaver</a>: &GroupLeaver,
    <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &GroupManager,
    group: &<b>mut</b> PermissionedGroup&lt;Messaging&gt;,
    member: <b>address</b>,
    until_ms: u64,
    clock: &Clock,
    ctx: &TxContext,
) {
    <a href="../messaging/version.md#messaging_version">version</a>.validate_version();
    <b>assert</b>!(!group.is_paused(), <a href="../messaging/public_group.md#messaging_public_group_EGroupArchived">EGroupArchived</a>);
    <a href="../messaging/public_group.md#messaging_public_group_assert_can_moderate">assert_can_moderate</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, group, member, ctx);
    <b>assert</b>!(until_ms == <a href="../messaging/public_group.md#messaging_public_group_PERMANENT_BAN">PERMANENT_BAN</a> || until_ms &gt; clock.timestamp_ms(), <a href="../messaging/public_group.md#messaging_public_group_EInvalidBanExpiry">EInvalidBanExpiry</a>);
    <b>let</b> config = <a href="../messaging/public_group.md#messaging_public_group_borrow_config_mut">borrow_config_mut</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, group);
    <b>if</b> (config.bans.contains(member)) {
        *config.bans.borrow_mut(member) = until_ms;
    } <b>else</b> {
        config.bans.add(member, until_ms);
    };
    <b>if</b> (group.is_member(member)) {
        <a href="../messaging/group_leaver.md#messaging_group_leaver_remove_member">group_leaver::remove_member</a>&lt;Messaging&gt;(<a href="../messaging/group_leaver.md#messaging_group_leaver">group_leaver</a>, group, member);
    };
    event::emit(<a href="../messaging/public_group.md#messaging_public_group_PublicGroupMemberBanned">PublicGroupMemberBanned</a> {
        group_id: object::id(group),
        member,
        until_ms,
        by: ctx.sender(),
    });
}
</code></pre>



</details>

<a name="messaging_public_group_unban_member"></a>

## Function `unban_member`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_unban_member">unban_member</a>(<a href="../messaging/version.md#messaging_version">version</a>: &<a href="../messaging/version.md#messaging_version_Version">messaging::version::Version</a>, <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &<a href="../messaging/group_manager.md#messaging_group_manager_GroupManager">messaging::group_manager::GroupManager</a>, group: &<b>mut</b> <a href="../myso/permissioned_group.md#myso_permissioned_group_PermissionedGroup">myso::permissioned_group::PermissionedGroup</a>&lt;<a href="../messaging/messaging.md#messaging_messaging_Messaging">messaging::messaging::Messaging</a>&gt;, member: <b>address</b>, ctx: &<a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_unban_member">unban_member</a>(
    <a href="../messaging/version.md#messaging_version">version</a>: &Version,
    <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &GroupManager,
    group: &<b>mut</b> PermissionedGroup&lt;Messaging&gt;,
    member: <b>address</b>,
    ctx: &TxContext,
) {
    <a href="../messaging/version.md#messaging_version">version</a>.validate_version();
    <b>assert</b>!(<a href="../messaging/public_group.md#messaging_public_group_is_public">is_public</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, group), <a href="../messaging/public_group.md#messaging_public_group_ENotPublic">ENotPublic</a>);
    <a href="../messaging/public_group.md#messaging_public_group_assert_is_staff">assert_is_staff</a>(group, ctx.sender());
    <b>let</b> config = <a href="../messaging/public_group.md#messaging_public_group_borrow_config_mut">borrow_config_mut</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, group);
    <b>if</b> (config.bans.contains(member)) {
        config.bans.remove(member);
    };
    event::emit(<a href="../messaging/public_group.md#messaging_public_group_PublicGroupMemberUnbanned">PublicGroupMemberUnbanned</a> {
        group_id: object::id(group),
        member,
        by: ctx.sender(),
    });
}
</code></pre>



</details>

<a name="messaging_public_group_set_member_muted"></a>

## Function `set_member_muted`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_set_member_muted">set_member_muted</a>(<a href="../messaging/version.md#messaging_version">version</a>: &<a href="../messaging/version.md#messaging_version_Version">messaging::version::Version</a>, <a href="../messaging/group_leaver.md#messaging_group_leaver">group_leaver</a>: &<a href="../messaging/group_leaver.md#messaging_group_leaver_GroupLeaver">messaging::group_leaver::GroupLeaver</a>, <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &<a href="../messaging/group_manager.md#messaging_group_manager_GroupManager">messaging::group_manager::GroupManager</a>, group: &<b>mut</b> <a href="../myso/permissioned_group.md#myso_permissioned_group_PermissionedGroup">myso::permissioned_group::PermissionedGroup</a>&lt;<a href="../messaging/messaging.md#messaging_messaging_Messaging">messaging::messaging::Messaging</a>&gt;, member: <b>address</b>, muted: bool, ctx: &<a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_set_member_muted">set_member_muted</a>(
    <a href="../messaging/version.md#messaging_version">version</a>: &Version,
    <a href="../messaging/group_leaver.md#messaging_group_leaver">group_leaver</a>: &GroupLeaver,
    <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &GroupManager,
    group: &<b>mut</b> PermissionedGroup&lt;Messaging&gt;,
    member: <b>address</b>,
    muted: bool,
    ctx: &TxContext,
) {
    <a href="../messaging/version.md#messaging_version">version</a>.validate_version();
    <b>assert</b>!(!group.is_paused(), <a href="../messaging/public_group.md#messaging_public_group_EGroupArchived">EGroupArchived</a>);
    <a href="../messaging/public_group.md#messaging_public_group_assert_can_moderate">assert_can_moderate</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, group, member, ctx);
    <b>let</b> config = <a href="../messaging/public_group.md#messaging_public_group_borrow_config_mut">borrow_config_mut</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, group);
    <b>if</b> (muted && !config.muted.contains(member)) {
        config.muted.add(member, <b>true</b>);
    } <b>else</b> <b>if</b> (!muted && config.muted.contains(member)) {
        config.muted.remove(member);
    };
    // Non-members only have their mute recorded; it applies when they join.
    <b>if</b> (group.has_permission&lt;Messaging, MessagingReader&gt;(member)) {
        <b>let</b> can_send = group.has_permission&lt;Messaging, MessagingSender&gt;(member);
        <b>if</b> (muted && can_send) {
            <a href="../messaging/group_leaver.md#messaging_group_leaver_revoke">group_leaver::revoke</a>&lt;Messaging, MessagingSender&gt;(<a href="../messaging/group_leaver.md#messaging_group_leaver">group_leaver</a>, group, member);
        } <b>else</b> <b>if</b> (!muted && !can_send) {
            <a href="../messaging/group_leaver.md#messaging_group_leaver_grant">group_leaver::grant</a>&lt;Messaging, MessagingSender&gt;(<a href="../messaging/group_leaver.md#messaging_group_leaver">group_leaver</a>, group, member);
        };
    };
    event::emit(<a href="../messaging/public_group.md#messaging_public_group_PublicGroupMemberMuted">PublicGroupMemberMuted</a> {
        group_id: object::id(group),
        member,
        muted,
        by: ctx.sender(),
    });
}
</code></pre>



</details>

<a name="messaging_public_group_set_moderator"></a>

## Function `set_moderator`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_set_moderator">set_moderator</a>(<a href="../messaging/version.md#messaging_version">version</a>: &<a href="../messaging/version.md#messaging_version_Version">messaging::version::Version</a>, <a href="../messaging/group_leaver.md#messaging_group_leaver">group_leaver</a>: &<a href="../messaging/group_leaver.md#messaging_group_leaver_GroupLeaver">messaging::group_leaver::GroupLeaver</a>, <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &<a href="../messaging/group_manager.md#messaging_group_manager_GroupManager">messaging::group_manager::GroupManager</a>, group: &<b>mut</b> <a href="../myso/permissioned_group.md#myso_permissioned_group_PermissionedGroup">myso::permissioned_group::PermissionedGroup</a>&lt;<a href="../messaging/messaging.md#messaging_messaging_Messaging">messaging::messaging::Messaging</a>&gt;, member: <b>address</b>, <a href="../messaging/public_group.md#messaging_public_group_is_moderator">is_moderator</a>: bool, ctx: &<a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_set_moderator">set_moderator</a>(
    <a href="../messaging/version.md#messaging_version">version</a>: &Version,
    <a href="../messaging/group_leaver.md#messaging_group_leaver">group_leaver</a>: &GroupLeaver,
    <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &GroupManager,
    group: &<b>mut</b> PermissionedGroup&lt;Messaging&gt;,
    member: <b>address</b>,
    <a href="../messaging/public_group.md#messaging_public_group_is_moderator">is_moderator</a>: bool,
    ctx: &TxContext,
) {
    <a href="../messaging/version.md#messaging_version">version</a>.validate_version();
    <b>assert</b>!(<a href="../messaging/public_group.md#messaging_public_group_is_public">is_public</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, group), <a href="../messaging/public_group.md#messaging_public_group_ENotPublic">ENotPublic</a>);
    <b>assert</b>!(group.has_permission&lt;Messaging, PermissionsAdmin&gt;(ctx.sender()), <a href="../messaging/public_group.md#messaging_public_group_ENotPermitted">ENotPermitted</a>);
    <b>assert</b>!(group.has_permission&lt;Messaging, MessagingReader&gt;(member), <a href="../messaging/public_group.md#messaging_public_group_ENotMember">ENotMember</a>);
    <b>let</b> has_role = group.has_permission&lt;Messaging, <a href="../messaging/public_group.md#messaging_public_group_PublicGroupModerator">PublicGroupModerator</a>&gt;(member);
    <b>if</b> (<a href="../messaging/public_group.md#messaging_public_group_is_moderator">is_moderator</a> && !has_role) {
        <a href="../messaging/group_leaver.md#messaging_group_leaver_grant">group_leaver::grant</a>&lt;Messaging, <a href="../messaging/public_group.md#messaging_public_group_PublicGroupModerator">PublicGroupModerator</a>&gt;(<a href="../messaging/group_leaver.md#messaging_group_leaver">group_leaver</a>, group, member);
        <b>if</b> (!group.has_permission&lt;Messaging, MessagingDeleter&gt;(member)) {
            <a href="../messaging/group_leaver.md#messaging_group_leaver_grant">group_leaver::grant</a>&lt;Messaging, MessagingDeleter&gt;(<a href="../messaging/group_leaver.md#messaging_group_leaver">group_leaver</a>, group, member);
        };
    } <b>else</b> <b>if</b> (!<a href="../messaging/public_group.md#messaging_public_group_is_moderator">is_moderator</a> && has_role) {
        <a href="../messaging/group_leaver.md#messaging_group_leaver_revoke">group_leaver::revoke</a>&lt;Messaging, <a href="../messaging/public_group.md#messaging_public_group_PublicGroupModerator">PublicGroupModerator</a>&gt;(<a href="../messaging/group_leaver.md#messaging_group_leaver">group_leaver</a>, group, member);
        <b>if</b> (!group.has_permission&lt;Messaging, PermissionsAdmin&gt;(member)
            && group.has_permission&lt;Messaging, MessagingDeleter&gt;(member)) {
            <a href="../messaging/group_leaver.md#messaging_group_leaver_revoke">group_leaver::revoke</a>&lt;Messaging, MessagingDeleter&gt;(<a href="../messaging/group_leaver.md#messaging_group_leaver">group_leaver</a>, group, member);
        };
    };
    event::emit(<a href="../messaging/public_group.md#messaging_public_group_PublicGroupModeratorUpdated">PublicGroupModeratorUpdated</a> {
        group_id: object::id(group),
        member,
        <a href="../messaging/public_group.md#messaging_public_group_is_moderator">is_moderator</a>,
        by: ctx.sender(),
    });
}
</code></pre>



</details>

<a name="messaging_public_group_set_join_mode"></a>

## Function `set_join_mode`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_set_join_mode">set_join_mode</a>(<a href="../messaging/version.md#messaging_version">version</a>: &<a href="../messaging/version.md#messaging_version_Version">messaging::version::Version</a>, <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &<a href="../messaging/group_manager.md#messaging_group_manager_GroupManager">messaging::group_manager::GroupManager</a>, group: &<b>mut</b> <a href="../myso/permissioned_group.md#myso_permissioned_group_PermissionedGroup">myso::permissioned_group::PermissionedGroup</a>&lt;<a href="../messaging/messaging.md#messaging_messaging_Messaging">messaging::messaging::Messaging</a>&gt;, <a href="../messaging/public_group.md#messaging_public_group_join_mode">join_mode</a>: u8, ctx: &<a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_set_join_mode">set_join_mode</a>(
    <a href="../messaging/version.md#messaging_version">version</a>: &Version,
    <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &GroupManager,
    group: &<b>mut</b> PermissionedGroup&lt;Messaging&gt;,
    <a href="../messaging/public_group.md#messaging_public_group_join_mode">join_mode</a>: u8,
    ctx: &TxContext,
) {
    <b>assert</b>!(<a href="../messaging/public_group.md#messaging_public_group_join_mode">join_mode</a> == <a href="../messaging/public_group.md#messaging_public_group_JOIN_MODE_OPEN">JOIN_MODE_OPEN</a> || <a href="../messaging/public_group.md#messaging_public_group_join_mode">join_mode</a> == <a href="../messaging/public_group.md#messaging_public_group_JOIN_MODE_CLOSED">JOIN_MODE_CLOSED</a>, <a href="../messaging/public_group.md#messaging_public_group_EInvalidJoinMode">EInvalidJoinMode</a>);
    <b>let</b> config = <a href="../messaging/public_group.md#messaging_public_group_borrow_config_for_admin">borrow_config_for_admin</a>(<a href="../messaging/version.md#messaging_version">version</a>, <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, group, ctx);
    config.<a href="../messaging/public_group.md#messaging_public_group_join_mode">join_mode</a> = <a href="../messaging/public_group.md#messaging_public_group_join_mode">join_mode</a>;
    <a href="../messaging/public_group.md#messaging_public_group_emit_config_updated">emit_config_updated</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, group, ctx);
}
</code></pre>



</details>

<a name="messaging_public_group_set_slow_mode"></a>

## Function `set_slow_mode`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_set_slow_mode">set_slow_mode</a>(<a href="../messaging/version.md#messaging_version">version</a>: &<a href="../messaging/version.md#messaging_version_Version">messaging::version::Version</a>, <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &<a href="../messaging/group_manager.md#messaging_group_manager_GroupManager">messaging::group_manager::GroupManager</a>, group: &<b>mut</b> <a href="../myso/permissioned_group.md#myso_permissioned_group_PermissionedGroup">myso::permissioned_group::PermissionedGroup</a>&lt;<a href="../messaging/messaging.md#messaging_messaging_Messaging">messaging::messaging::Messaging</a>&gt;, <a href="../messaging/public_group.md#messaging_public_group_slow_mode_secs">slow_mode_secs</a>: u32, ctx: &<a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_set_slow_mode">set_slow_mode</a>(
    <a href="../messaging/version.md#messaging_version">version</a>: &Version,
    <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &GroupManager,
    group: &<b>mut</b> PermissionedGroup&lt;Messaging&gt;,
    <a href="../messaging/public_group.md#messaging_public_group_slow_mode_secs">slow_mode_secs</a>: u32,
    ctx: &TxContext,
) {
    <b>assert</b>!(<a href="../messaging/public_group.md#messaging_public_group_slow_mode_secs">slow_mode_secs</a> &lt;= <a href="../messaging/public_group.md#messaging_public_group_MAX_SLOW_MODE_SECS">MAX_SLOW_MODE_SECS</a>, <a href="../messaging/public_group.md#messaging_public_group_EInvalidSlowMode">EInvalidSlowMode</a>);
    <b>let</b> config = <a href="../messaging/public_group.md#messaging_public_group_borrow_config_for_admin">borrow_config_for_admin</a>(<a href="../messaging/version.md#messaging_version">version</a>, <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, group, ctx);
    config.<a href="../messaging/public_group.md#messaging_public_group_slow_mode_secs">slow_mode_secs</a> = <a href="../messaging/public_group.md#messaging_public_group_slow_mode_secs">slow_mode_secs</a>;
    <a href="../messaging/public_group.md#messaging_public_group_emit_config_updated">emit_config_updated</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, group, ctx);
}
</code></pre>



</details>

<a name="messaging_public_group_set_posting_mode"></a>

## Function `set_posting_mode`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_set_posting_mode">set_posting_mode</a>(<a href="../messaging/version.md#messaging_version">version</a>: &<a href="../messaging/version.md#messaging_version_Version">messaging::version::Version</a>, <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &<a href="../messaging/group_manager.md#messaging_group_manager_GroupManager">messaging::group_manager::GroupManager</a>, group: &<b>mut</b> <a href="../myso/permissioned_group.md#myso_permissioned_group_PermissionedGroup">myso::permissioned_group::PermissionedGroup</a>&lt;<a href="../messaging/messaging.md#messaging_messaging_Messaging">messaging::messaging::Messaging</a>&gt;, <a href="../messaging/public_group.md#messaging_public_group_posting_mode">posting_mode</a>: u8, ctx: &<a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_set_posting_mode">set_posting_mode</a>(
    <a href="../messaging/version.md#messaging_version">version</a>: &Version,
    <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &GroupManager,
    group: &<b>mut</b> PermissionedGroup&lt;Messaging&gt;,
    <a href="../messaging/public_group.md#messaging_public_group_posting_mode">posting_mode</a>: u8,
    ctx: &TxContext,
) {
    <b>assert</b>!(
        <a href="../messaging/public_group.md#messaging_public_group_posting_mode">posting_mode</a> == <a href="../messaging/public_group.md#messaging_public_group_POSTING_ALL_MEMBERS">POSTING_ALL_MEMBERS</a> || <a href="../messaging/public_group.md#messaging_public_group_posting_mode">posting_mode</a> == <a href="../messaging/public_group.md#messaging_public_group_POSTING_ADMINS_ONLY">POSTING_ADMINS_ONLY</a>,
        <a href="../messaging/public_group.md#messaging_public_group_EInvalidPostingMode">EInvalidPostingMode</a>,
    );
    <b>let</b> config = <a href="../messaging/public_group.md#messaging_public_group_borrow_config_for_admin">borrow_config_for_admin</a>(<a href="../messaging/version.md#messaging_version">version</a>, <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, group, ctx);
    config.<a href="../messaging/public_group.md#messaging_public_group_posting_mode">posting_mode</a> = <a href="../messaging/public_group.md#messaging_public_group_posting_mode">posting_mode</a>;
    <a href="../messaging/public_group.md#messaging_public_group_emit_config_updated">emit_config_updated</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, group, ctx);
}
</code></pre>



</details>

<a name="messaging_public_group_set_member_cap"></a>

## Function `set_member_cap`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_set_member_cap">set_member_cap</a>(<a href="../messaging/version.md#messaging_version">version</a>: &<a href="../messaging/version.md#messaging_version_Version">messaging::version::Version</a>, <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &<a href="../messaging/group_manager.md#messaging_group_manager_GroupManager">messaging::group_manager::GroupManager</a>, group: &<b>mut</b> <a href="../myso/permissioned_group.md#myso_permissioned_group_PermissionedGroup">myso::permissioned_group::PermissionedGroup</a>&lt;<a href="../messaging/messaging.md#messaging_messaging_Messaging">messaging::messaging::Messaging</a>&gt;, <a href="../messaging/public_group.md#messaging_public_group_member_cap">member_cap</a>: u64, ctx: &<a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_set_member_cap">set_member_cap</a>(
    <a href="../messaging/version.md#messaging_version">version</a>: &Version,
    <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &GroupManager,
    group: &<b>mut</b> PermissionedGroup&lt;Messaging&gt;,
    <a href="../messaging/public_group.md#messaging_public_group_member_cap">member_cap</a>: u64,
    ctx: &TxContext,
) {
    <b>let</b> config = <a href="../messaging/public_group.md#messaging_public_group_borrow_config_for_admin">borrow_config_for_admin</a>(<a href="../messaging/version.md#messaging_version">version</a>, <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, group, ctx);
    config.<a href="../messaging/public_group.md#messaging_public_group_member_cap">member_cap</a> = <a href="../messaging/public_group.md#messaging_public_group_member_cap">member_cap</a>;
    <a href="../messaging/public_group.md#messaging_public_group_emit_config_updated">emit_config_updated</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, group, ctx);
}
</code></pre>



</details>

<a name="messaging_public_group_allow_public_group_creator"></a>

## Function `allow_public_group_creator`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_allow_public_group_creator">allow_public_group_creator</a>(_admin: &<a href="../social_contracts/bootstrap.md#social_contracts_bootstrap_MessagingAdminCap">social_contracts::bootstrap::MessagingAdminCap</a>, namespace: &<b>mut</b> <a href="../messaging/messaging.md#messaging_messaging_MessagingNamespace">messaging::messaging::MessagingNamespace</a>, creator: <b>address</b>, ctx: &<b>mut</b> <a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_allow_public_group_creator">allow_public_group_creator</a>(
    _admin: &MessagingAdminCap,
    namespace: &<b>mut</b> MessagingNamespace,
    creator: <b>address</b>,
    ctx: &<b>mut</b> TxContext,
) {
    <b>let</b> allowlist = <a href="../messaging/public_group.md#messaging_public_group_borrow_allowlist_mut">borrow_allowlist_mut</a>(namespace, ctx);
    <b>if</b> (!allowlist.creators.contains(creator)) {
        allowlist.creators.add(creator, <b>true</b>);
    };
    event::emit(<a href="../messaging/public_group.md#messaging_public_group_PublicGroupCreatorAllowlistUpdated">PublicGroupCreatorAllowlistUpdated</a> { creator, allowed: <b>true</b> });
}
</code></pre>



</details>

<a name="messaging_public_group_disallow_public_group_creator"></a>

## Function `disallow_public_group_creator`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_disallow_public_group_creator">disallow_public_group_creator</a>(_admin: &<a href="../social_contracts/bootstrap.md#social_contracts_bootstrap_MessagingAdminCap">social_contracts::bootstrap::MessagingAdminCap</a>, namespace: &<b>mut</b> <a href="../messaging/messaging.md#messaging_messaging_MessagingNamespace">messaging::messaging::MessagingNamespace</a>, creator: <b>address</b>, ctx: &<b>mut</b> <a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_disallow_public_group_creator">disallow_public_group_creator</a>(
    _admin: &MessagingAdminCap,
    namespace: &<b>mut</b> MessagingNamespace,
    creator: <b>address</b>,
    ctx: &<b>mut</b> TxContext,
) {
    <b>let</b> allowlist = <a href="../messaging/public_group.md#messaging_public_group_borrow_allowlist_mut">borrow_allowlist_mut</a>(namespace, ctx);
    <b>if</b> (allowlist.creators.contains(creator)) {
        allowlist.creators.remove(creator);
    };
    event::emit(<a href="../messaging/public_group.md#messaging_public_group_PublicGroupCreatorAllowlistUpdated">PublicGroupCreatorAllowlistUpdated</a> { creator, allowed: <b>false</b> });
}
</code></pre>



</details>

<a name="messaging_public_group_set_public_group_allowlist_enabled"></a>

## Function `set_public_group_allowlist_enabled`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_set_public_group_allowlist_enabled">set_public_group_allowlist_enabled</a>(_admin: &<a href="../social_contracts/bootstrap.md#social_contracts_bootstrap_MessagingAdminCap">social_contracts::bootstrap::MessagingAdminCap</a>, namespace: &<b>mut</b> <a href="../messaging/messaging.md#messaging_messaging_MessagingNamespace">messaging::messaging::MessagingNamespace</a>, enabled: bool, ctx: &<b>mut</b> <a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_set_public_group_allowlist_enabled">set_public_group_allowlist_enabled</a>(
    _admin: &MessagingAdminCap,
    namespace: &<b>mut</b> MessagingNamespace,
    enabled: bool,
    ctx: &<b>mut</b> TxContext,
) {
    <b>let</b> allowlist = <a href="../messaging/public_group.md#messaging_public_group_borrow_allowlist_mut">borrow_allowlist_mut</a>(namespace, ctx);
    allowlist.enabled = enabled;
    event::emit(<a href="../messaging/public_group.md#messaging_public_group_PublicGroupCreatorAllowlistToggled">PublicGroupCreatorAllowlistToggled</a> { enabled });
}
</code></pre>



</details>

<a name="messaging_public_group_is_public"></a>

## Function `is_public`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_is_public">is_public</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &<a href="../messaging/group_manager.md#messaging_group_manager_GroupManager">messaging::group_manager::GroupManager</a>, group: &<a href="../myso/permissioned_group.md#myso_permissioned_group_PermissionedGroup">myso::permissioned_group::PermissionedGroup</a>&lt;<a href="../messaging/messaging.md#messaging_messaging_Messaging">messaging::messaging::Messaging</a>&gt;): bool
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_is_public">is_public</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &GroupManager, group: &PermissionedGroup&lt;Messaging&gt;): bool {
    <a href="../messaging/group_manager.md#messaging_group_manager_has_field">group_manager::has_field</a>&lt;Messaging, <a href="../messaging/public_group.md#messaging_public_group_PublicGroupConfigKey">PublicGroupConfigKey</a>&gt;(
        <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>,
        group,
        <a href="../messaging/public_group.md#messaging_public_group_PublicGroupConfigKey">PublicGroupConfigKey</a>(),
    )
}
</code></pre>



</details>

<a name="messaging_public_group_join_mode"></a>

## Function `join_mode`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_join_mode">join_mode</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &<a href="../messaging/group_manager.md#messaging_group_manager_GroupManager">messaging::group_manager::GroupManager</a>, group: &<a href="../myso/permissioned_group.md#myso_permissioned_group_PermissionedGroup">myso::permissioned_group::PermissionedGroup</a>&lt;<a href="../messaging/messaging.md#messaging_messaging_Messaging">messaging::messaging::Messaging</a>&gt;): u8
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_join_mode">join_mode</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &GroupManager, group: &PermissionedGroup&lt;Messaging&gt;): u8 {
    <a href="../messaging/public_group.md#messaging_public_group_borrow_config">borrow_config</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, group).<a href="../messaging/public_group.md#messaging_public_group_join_mode">join_mode</a>
}
</code></pre>



</details>

<a name="messaging_public_group_slow_mode_secs"></a>

## Function `slow_mode_secs`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_slow_mode_secs">slow_mode_secs</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &<a href="../messaging/group_manager.md#messaging_group_manager_GroupManager">messaging::group_manager::GroupManager</a>, group: &<a href="../myso/permissioned_group.md#myso_permissioned_group_PermissionedGroup">myso::permissioned_group::PermissionedGroup</a>&lt;<a href="../messaging/messaging.md#messaging_messaging_Messaging">messaging::messaging::Messaging</a>&gt;): u32
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_slow_mode_secs">slow_mode_secs</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &GroupManager, group: &PermissionedGroup&lt;Messaging&gt;): u32 {
    <a href="../messaging/public_group.md#messaging_public_group_borrow_config">borrow_config</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, group).<a href="../messaging/public_group.md#messaging_public_group_slow_mode_secs">slow_mode_secs</a>
}
</code></pre>



</details>

<a name="messaging_public_group_posting_mode"></a>

## Function `posting_mode`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_posting_mode">posting_mode</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &<a href="../messaging/group_manager.md#messaging_group_manager_GroupManager">messaging::group_manager::GroupManager</a>, group: &<a href="../myso/permissioned_group.md#myso_permissioned_group_PermissionedGroup">myso::permissioned_group::PermissionedGroup</a>&lt;<a href="../messaging/messaging.md#messaging_messaging_Messaging">messaging::messaging::Messaging</a>&gt;): u8
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_posting_mode">posting_mode</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &GroupManager, group: &PermissionedGroup&lt;Messaging&gt;): u8 {
    <a href="../messaging/public_group.md#messaging_public_group_borrow_config">borrow_config</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, group).<a href="../messaging/public_group.md#messaging_public_group_posting_mode">posting_mode</a>
}
</code></pre>



</details>

<a name="messaging_public_group_member_cap"></a>

## Function `member_cap`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_member_cap">member_cap</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &<a href="../messaging/group_manager.md#messaging_group_manager_GroupManager">messaging::group_manager::GroupManager</a>, group: &<a href="../myso/permissioned_group.md#myso_permissioned_group_PermissionedGroup">myso::permissioned_group::PermissionedGroup</a>&lt;<a href="../messaging/messaging.md#messaging_messaging_Messaging">messaging::messaging::Messaging</a>&gt;): u64
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_member_cap">member_cap</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &GroupManager, group: &PermissionedGroup&lt;Messaging&gt;): u64 {
    <a href="../messaging/public_group.md#messaging_public_group_borrow_config">borrow_config</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, group).<a href="../messaging/public_group.md#messaging_public_group_member_cap">member_cap</a>
}
</code></pre>



</details>

<a name="messaging_public_group_is_banned"></a>

## Function `is_banned`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_is_banned">is_banned</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &<a href="../messaging/group_manager.md#messaging_group_manager_GroupManager">messaging::group_manager::GroupManager</a>, group: &<a href="../myso/permissioned_group.md#myso_permissioned_group_PermissionedGroup">myso::permissioned_group::PermissionedGroup</a>&lt;<a href="../messaging/messaging.md#messaging_messaging_Messaging">messaging::messaging::Messaging</a>&gt;, member: <b>address</b>, clock: &<a href="../myso/clock.md#myso_clock_Clock">myso::clock::Clock</a>): bool
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_is_banned">is_banned</a>(
    <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &GroupManager,
    group: &PermissionedGroup&lt;Messaging&gt;,
    member: <b>address</b>,
    clock: &Clock,
): bool {
    <b>let</b> config = <a href="../messaging/public_group.md#messaging_public_group_borrow_config">borrow_config</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, group);
    <b>if</b> (!config.bans.contains(member)) <b>return</b> <b>false</b>;
    <b>let</b> until = *config.bans.borrow(member);
    until == <a href="../messaging/public_group.md#messaging_public_group_PERMANENT_BAN">PERMANENT_BAN</a> || until &gt; clock.timestamp_ms()
}
</code></pre>



</details>

<a name="messaging_public_group_is_muted"></a>

## Function `is_muted`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_is_muted">is_muted</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &<a href="../messaging/group_manager.md#messaging_group_manager_GroupManager">messaging::group_manager::GroupManager</a>, group: &<a href="../myso/permissioned_group.md#myso_permissioned_group_PermissionedGroup">myso::permissioned_group::PermissionedGroup</a>&lt;<a href="../messaging/messaging.md#messaging_messaging_Messaging">messaging::messaging::Messaging</a>&gt;, member: <b>address</b>): bool
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_is_muted">is_muted</a>(
    <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &GroupManager,
    group: &PermissionedGroup&lt;Messaging&gt;,
    member: <b>address</b>,
): bool {
    <a href="../messaging/public_group.md#messaging_public_group_borrow_config">borrow_config</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, group).muted.contains(member)
}
</code></pre>



</details>

<a name="messaging_public_group_member_count"></a>

## Function `member_count`

People in the group, excluding the <code>GroupLeaver</code> and <code>GroupManager</code> actor addresses.


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_member_count">member_count</a>(group: &<a href="../myso/permissioned_group.md#myso_permissioned_group_PermissionedGroup">myso::permissioned_group::PermissionedGroup</a>&lt;<a href="../messaging/messaging.md#messaging_messaging_Messaging">messaging::messaging::Messaging</a>&gt;): u64
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_member_count">member_count</a>(group: &PermissionedGroup&lt;Messaging&gt;): u64 {
    group.<a href="../messaging/public_group.md#messaging_public_group_member_count">member_count</a>() - <a href="../messaging/public_group.md#messaging_public_group_ACTOR_MEMBERS">ACTOR_MEMBERS</a>
}
</code></pre>



</details>

<a name="messaging_public_group_is_moderator"></a>

## Function `is_moderator`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_is_moderator">is_moderator</a>(group: &<a href="../myso/permissioned_group.md#myso_permissioned_group_PermissionedGroup">myso::permissioned_group::PermissionedGroup</a>&lt;<a href="../messaging/messaging.md#messaging_messaging_Messaging">messaging::messaging::Messaging</a>&gt;, member: <b>address</b>): bool
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_is_moderator">is_moderator</a>(group: &PermissionedGroup&lt;Messaging&gt;, member: <b>address</b>): bool {
    group.has_permission&lt;Messaging, <a href="../messaging/public_group.md#messaging_public_group_PublicGroupModerator">PublicGroupModerator</a>&gt;(member)
}
</code></pre>



</details>

<a name="messaging_public_group_is_allowed_creator"></a>

## Function `is_allowed_creator`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_is_allowed_creator">is_allowed_creator</a>(namespace: &<a href="../messaging/messaging.md#messaging_messaging_MessagingNamespace">messaging::messaging::MessagingNamespace</a>, creator: <b>address</b>): bool
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_is_allowed_creator">is_allowed_creator</a>(namespace: &MessagingNamespace, creator: <b>address</b>): bool {
    <b>let</b> uid = msg::namespace_uid(namespace);
    <b>if</b> (!dynamic_field::exists_(uid, <a href="../messaging/public_group.md#messaging_public_group_CreatorAllowlistKey">CreatorAllowlistKey</a>())) <b>return</b> <b>true</b>;
    <b>let</b> allowlist: &<a href="../messaging/public_group.md#messaging_public_group_CreatorAllowlist">CreatorAllowlist</a> = dynamic_field::borrow(uid, <a href="../messaging/public_group.md#messaging_public_group_CreatorAllowlistKey">CreatorAllowlistKey</a>());
    !allowlist.enabled || allowlist.creators.contains(creator)
}
</code></pre>



</details>

<a name="messaging_public_group_join_mode_open"></a>

## Function `join_mode_open`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_join_mode_open">join_mode_open</a>(): u8
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_join_mode_open">join_mode_open</a>(): u8 { <a href="../messaging/public_group.md#messaging_public_group_JOIN_MODE_OPEN">JOIN_MODE_OPEN</a> }
</code></pre>



</details>

<a name="messaging_public_group_join_mode_approval"></a>

## Function `join_mode_approval`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_join_mode_approval">join_mode_approval</a>(): u8
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_join_mode_approval">join_mode_approval</a>(): u8 { <a href="../messaging/public_group.md#messaging_public_group_JOIN_MODE_APPROVAL">JOIN_MODE_APPROVAL</a> }
</code></pre>



</details>

<a name="messaging_public_group_join_mode_closed"></a>

## Function `join_mode_closed`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_join_mode_closed">join_mode_closed</a>(): u8
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_join_mode_closed">join_mode_closed</a>(): u8 { <a href="../messaging/public_group.md#messaging_public_group_JOIN_MODE_CLOSED">JOIN_MODE_CLOSED</a> }
</code></pre>



</details>

<a name="messaging_public_group_posting_all_members"></a>

## Function `posting_all_members`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_posting_all_members">posting_all_members</a>(): u8
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_posting_all_members">posting_all_members</a>(): u8 { <a href="../messaging/public_group.md#messaging_public_group_POSTING_ALL_MEMBERS">POSTING_ALL_MEMBERS</a> }
</code></pre>



</details>

<a name="messaging_public_group_posting_admins_only"></a>

## Function `posting_admins_only`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_posting_admins_only">posting_admins_only</a>(): u8
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_posting_admins_only">posting_admins_only</a>(): u8 { <a href="../messaging/public_group.md#messaging_public_group_POSTING_ADMINS_ONLY">POSTING_ADMINS_ONLY</a> }
</code></pre>



</details>

<a name="messaging_public_group_permanent_ban"></a>

## Function `permanent_ban`



<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_permanent_ban">permanent_ban</a>(): u64
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>public</b> <b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_permanent_ban">permanent_ban</a>(): u64 { <a href="../messaging/public_group.md#messaging_public_group_PERMANENT_BAN">PERMANENT_BAN</a> }
</code></pre>



</details>

<a name="messaging_public_group_borrow_config"></a>

## Function `borrow_config`



<pre><code><b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_borrow_config">borrow_config</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &<a href="../messaging/group_manager.md#messaging_group_manager_GroupManager">messaging::group_manager::GroupManager</a>, group: &<a href="../myso/permissioned_group.md#myso_permissioned_group_PermissionedGroup">myso::permissioned_group::PermissionedGroup</a>&lt;<a href="../messaging/messaging.md#messaging_messaging_Messaging">messaging::messaging::Messaging</a>&gt;): &<a href="../messaging/public_group.md#messaging_public_group_PublicGroupConfig">messaging::public_group::PublicGroupConfig</a>
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_borrow_config">borrow_config</a>(
    <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &GroupManager,
    group: &PermissionedGroup&lt;Messaging&gt;,
): &<a href="../messaging/public_group.md#messaging_public_group_PublicGroupConfig">PublicGroupConfig</a> {
    <b>assert</b>!(<a href="../messaging/public_group.md#messaging_public_group_is_public">is_public</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, group), <a href="../messaging/public_group.md#messaging_public_group_ENotPublic">ENotPublic</a>);
    <a href="../messaging/group_manager.md#messaging_group_manager_borrow_field">group_manager::borrow_field</a>&lt;Messaging, <a href="../messaging/public_group.md#messaging_public_group_PublicGroupConfigKey">PublicGroupConfigKey</a>, <a href="../messaging/public_group.md#messaging_public_group_PublicGroupConfig">PublicGroupConfig</a>&gt;(
        <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>,
        group,
        <a href="../messaging/public_group.md#messaging_public_group_PublicGroupConfigKey">PublicGroupConfigKey</a>(),
    )
}
</code></pre>



</details>

<a name="messaging_public_group_borrow_config_mut"></a>

## Function `borrow_config_mut`



<pre><code><b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_borrow_config_mut">borrow_config_mut</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &<a href="../messaging/group_manager.md#messaging_group_manager_GroupManager">messaging::group_manager::GroupManager</a>, group: &<b>mut</b> <a href="../myso/permissioned_group.md#myso_permissioned_group_PermissionedGroup">myso::permissioned_group::PermissionedGroup</a>&lt;<a href="../messaging/messaging.md#messaging_messaging_Messaging">messaging::messaging::Messaging</a>&gt;): &<b>mut</b> <a href="../messaging/public_group.md#messaging_public_group_PublicGroupConfig">messaging::public_group::PublicGroupConfig</a>
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_borrow_config_mut">borrow_config_mut</a>(
    <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &GroupManager,
    group: &<b>mut</b> PermissionedGroup&lt;Messaging&gt;,
): &<b>mut</b> <a href="../messaging/public_group.md#messaging_public_group_PublicGroupConfig">PublicGroupConfig</a> {
    <b>assert</b>!(<a href="../messaging/public_group.md#messaging_public_group_is_public">is_public</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, group), <a href="../messaging/public_group.md#messaging_public_group_ENotPublic">ENotPublic</a>);
    <a href="../messaging/group_manager.md#messaging_group_manager_borrow_field_mut">group_manager::borrow_field_mut</a>&lt;Messaging, <a href="../messaging/public_group.md#messaging_public_group_PublicGroupConfigKey">PublicGroupConfigKey</a>, <a href="../messaging/public_group.md#messaging_public_group_PublicGroupConfig">PublicGroupConfig</a>&gt;(
        <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>,
        group,
        <a href="../messaging/public_group.md#messaging_public_group_PublicGroupConfigKey">PublicGroupConfigKey</a>(),
    )
}
</code></pre>



</details>

<a name="messaging_public_group_borrow_config_for_admin"></a>

## Function `borrow_config_for_admin`



<pre><code><b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_borrow_config_for_admin">borrow_config_for_admin</a>(<a href="../messaging/version.md#messaging_version">version</a>: &<a href="../messaging/version.md#messaging_version_Version">messaging::version::Version</a>, <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &<a href="../messaging/group_manager.md#messaging_group_manager_GroupManager">messaging::group_manager::GroupManager</a>, group: &<b>mut</b> <a href="../myso/permissioned_group.md#myso_permissioned_group_PermissionedGroup">myso::permissioned_group::PermissionedGroup</a>&lt;<a href="../messaging/messaging.md#messaging_messaging_Messaging">messaging::messaging::Messaging</a>&gt;, ctx: &<a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>): &<b>mut</b> <a href="../messaging/public_group.md#messaging_public_group_PublicGroupConfig">messaging::public_group::PublicGroupConfig</a>
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_borrow_config_for_admin">borrow_config_for_admin</a>(
    <a href="../messaging/version.md#messaging_version">version</a>: &Version,
    <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &GroupManager,
    group: &<b>mut</b> PermissionedGroup&lt;Messaging&gt;,
    ctx: &TxContext,
): &<b>mut</b> <a href="../messaging/public_group.md#messaging_public_group_PublicGroupConfig">PublicGroupConfig</a> {
    <a href="../messaging/version.md#messaging_version">version</a>.validate_version();
    <b>assert</b>!(!group.is_paused(), <a href="../messaging/public_group.md#messaging_public_group_EGroupArchived">EGroupArchived</a>);
    <b>assert</b>!(group.has_permission&lt;Messaging, PermissionsAdmin&gt;(ctx.sender()), <a href="../messaging/public_group.md#messaging_public_group_ENotPermitted">ENotPermitted</a>);
    <a href="../messaging/public_group.md#messaging_public_group_borrow_config_mut">borrow_config_mut</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, group)
}
</code></pre>



</details>

<a name="messaging_public_group_emit_config_updated"></a>

## Function `emit_config_updated`



<pre><code><b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_emit_config_updated">emit_config_updated</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &<a href="../messaging/group_manager.md#messaging_group_manager_GroupManager">messaging::group_manager::GroupManager</a>, group: &<a href="../myso/permissioned_group.md#myso_permissioned_group_PermissionedGroup">myso::permissioned_group::PermissionedGroup</a>&lt;<a href="../messaging/messaging.md#messaging_messaging_Messaging">messaging::messaging::Messaging</a>&gt;, ctx: &<a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_emit_config_updated">emit_config_updated</a>(
    <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &GroupManager,
    group: &PermissionedGroup&lt;Messaging&gt;,
    ctx: &TxContext,
) {
    <b>let</b> config = <a href="../messaging/public_group.md#messaging_public_group_borrow_config">borrow_config</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, group);
    event::emit(<a href="../messaging/public_group.md#messaging_public_group_PublicGroupConfigUpdated">PublicGroupConfigUpdated</a> {
        group_id: object::id(group),
        <a href="../messaging/public_group.md#messaging_public_group_join_mode">join_mode</a>: config.<a href="../messaging/public_group.md#messaging_public_group_join_mode">join_mode</a>,
        <a href="../messaging/public_group.md#messaging_public_group_slow_mode_secs">slow_mode_secs</a>: config.<a href="../messaging/public_group.md#messaging_public_group_slow_mode_secs">slow_mode_secs</a>,
        <a href="../messaging/public_group.md#messaging_public_group_posting_mode">posting_mode</a>: config.<a href="../messaging/public_group.md#messaging_public_group_posting_mode">posting_mode</a>,
        <a href="../messaging/public_group.md#messaging_public_group_member_cap">member_cap</a>: config.<a href="../messaging/public_group.md#messaging_public_group_member_cap">member_cap</a>,
        by: ctx.sender(),
    });
}
</code></pre>



</details>

<a name="messaging_public_group_assert_is_staff"></a>

## Function `assert_is_staff`



<pre><code><b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_assert_is_staff">assert_is_staff</a>(group: &<a href="../myso/permissioned_group.md#myso_permissioned_group_PermissionedGroup">myso::permissioned_group::PermissionedGroup</a>&lt;<a href="../messaging/messaging.md#messaging_messaging_Messaging">messaging::messaging::Messaging</a>&gt;, actor: <b>address</b>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_assert_is_staff">assert_is_staff</a>(group: &PermissionedGroup&lt;Messaging&gt;, actor: <b>address</b>) {
    <b>assert</b>!(
        group.has_permission&lt;Messaging, PermissionsAdmin&gt;(actor)
            || group.has_permission&lt;Messaging, <a href="../messaging/public_group.md#messaging_public_group_PublicGroupModerator">PublicGroupModerator</a>&gt;(actor),
        <a href="../messaging/public_group.md#messaging_public_group_ENotPermitted">ENotPermitted</a>,
    );
}
</code></pre>



</details>

<a name="messaging_public_group_assert_can_moderate"></a>

## Function `assert_can_moderate`



<pre><code><b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_assert_can_moderate">assert_can_moderate</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &<a href="../messaging/group_manager.md#messaging_group_manager_GroupManager">messaging::group_manager::GroupManager</a>, group: &<a href="../myso/permissioned_group.md#myso_permissioned_group_PermissionedGroup">myso::permissioned_group::PermissionedGroup</a>&lt;<a href="../messaging/messaging.md#messaging_messaging_Messaging">messaging::messaging::Messaging</a>&gt;, target: <b>address</b>, ctx: &<a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>)
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_assert_can_moderate">assert_can_moderate</a>(
    <a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>: &GroupManager,
    group: &PermissionedGroup&lt;Messaging&gt;,
    target: <b>address</b>,
    ctx: &TxContext,
) {
    <b>assert</b>!(<a href="../messaging/public_group.md#messaging_public_group_is_public">is_public</a>(<a href="../messaging/group_manager.md#messaging_group_manager">group_manager</a>, group), <a href="../messaging/public_group.md#messaging_public_group_ENotPublic">ENotPublic</a>);
    <b>let</b> actor = ctx.sender();
    <a href="../messaging/public_group.md#messaging_public_group_assert_is_staff">assert_is_staff</a>(group, actor);
    <b>assert</b>!(!group.has_permission&lt;Messaging, PermissionsAdmin&gt;(target), <a href="../messaging/public_group.md#messaging_public_group_ECannotModerateStaff">ECannotModerateStaff</a>);
    <b>if</b> (!group.has_permission&lt;Messaging, PermissionsAdmin&gt;(actor)) {
        <b>assert</b>!(!group.has_permission&lt;Messaging, <a href="../messaging/public_group.md#messaging_public_group_PublicGroupModerator">PublicGroupModerator</a>&gt;(target), <a href="../messaging/public_group.md#messaging_public_group_ECannotModerateStaff">ECannotModerateStaff</a>);
    };
}
</code></pre>



</details>

<a name="messaging_public_group_borrow_allowlist_mut"></a>

## Function `borrow_allowlist_mut`



<pre><code><b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_borrow_allowlist_mut">borrow_allowlist_mut</a>(namespace: &<b>mut</b> <a href="../messaging/messaging.md#messaging_messaging_MessagingNamespace">messaging::messaging::MessagingNamespace</a>, ctx: &<b>mut</b> <a href="../myso/tx_context.md#myso_tx_context_TxContext">myso::tx_context::TxContext</a>): &<b>mut</b> <a href="../messaging/public_group.md#messaging_public_group_CreatorAllowlist">messaging::public_group::CreatorAllowlist</a>
</code></pre>



<details>
<summary>Implementation</summary>


<pre><code><b>fun</b> <a href="../messaging/public_group.md#messaging_public_group_borrow_allowlist_mut">borrow_allowlist_mut</a>(
    namespace: &<b>mut</b> MessagingNamespace,
    ctx: &<b>mut</b> TxContext,
): &<b>mut</b> <a href="../messaging/public_group.md#messaging_public_group_CreatorAllowlist">CreatorAllowlist</a> {
    <b>let</b> uid = msg::namespace_uid_mut(namespace);
    <b>if</b> (!dynamic_field::exists_(uid, <a href="../messaging/public_group.md#messaging_public_group_CreatorAllowlistKey">CreatorAllowlistKey</a>())) {
        dynamic_field::add(
            uid,
            <a href="../messaging/public_group.md#messaging_public_group_CreatorAllowlistKey">CreatorAllowlistKey</a>(),
            <a href="../messaging/public_group.md#messaging_public_group_CreatorAllowlist">CreatorAllowlist</a> { enabled: <b>false</b>, creators: table::new(ctx) },
        );
    };
    dynamic_field::borrow_mut(uid, <a href="../messaging/public_group.md#messaging_public_group_CreatorAllowlistKey">CreatorAllowlistKey</a>())
}
</code></pre>



</details>
