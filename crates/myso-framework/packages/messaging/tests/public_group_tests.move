#[test_only]
module messaging::public_group_tests;

use messaging::group_leaver::GroupLeaver;
use messaging::group_manager::GroupManager;
use messaging::messaging::{
    Self as msg,
    Messaging,
    MessagingNamespace,
    MessagingReader,
    MessagingSender,
    MessagingDeleter,
};
use messaging::public_group;
use messaging::version::{Self, Version};
use social_contracts::bootstrap;
use myso::clock::{Self, Clock};
use myso::permissioned_group::PermissionedGroup;
use myso::test_scenario::{Self as ts, Scenario};
use std::string;
use std::unit_test::{assert_eq, destroy};

const ALICE: address = @0xA11CE;
const BOB: address = @0xB0B;
const CAROL: address = @0xCA401;
const DAVE: address = @0xDA7E;

const TEST_UUID: vector<u8> = b"550e8400-e29b-41d4-a716-446655440300";
const TEST_NAME: vector<u8> = b"Public Room";

fun setup(): (Scenario, Clock) {
    let mut ts = ts::begin(ALICE);
    msg::init_for_testing(ts.ctx());
    version::init_for_testing(ts.ctx());
    let clock = clock::create_for_testing(ts.ctx());

    ts.next_tx(ALICE);
    let mut namespace = ts.take_shared<MessagingNamespace>();
    let version = ts.take_shared<Version>();
    let group_manager = ts.take_shared<GroupManager>();
    let group = public_group::create_public_group_unchecked(
        &version,
        &mut namespace,
        &group_manager,
        string::utf8(TEST_NAME),
        string::utf8(TEST_UUID),
        ts.ctx(),
    );
    transfer::public_share_object(group);
    ts::return_shared(namespace);
    ts::return_shared(version);
    ts::return_shared(group_manager);
    (ts, clock)
}

fun join(ts: &mut Scenario, who: address, clock: &Clock) {
    ts.next_tx(who);
    let version = ts.take_shared<Version>();
    let group_leaver = ts.take_shared<GroupLeaver>();
    let group_manager = ts.take_shared<GroupManager>();
    let mut group = ts.take_shared<PermissionedGroup<Messaging>>();
    public_group::join_public_group(
        &version,
        &group_leaver,
        &group_manager,
        &mut group,
        clock,
        ts.ctx(),
    );
    ts::return_shared(version);
    ts::return_shared(group_leaver);
    ts::return_shared(group_manager);
    ts::return_shared(group);
}

fun leave(ts: &mut Scenario, who: address) {
    ts.next_tx(who);
    let version = ts.take_shared<Version>();
    let group_leaver = ts.take_shared<GroupLeaver>();
    let group_manager = ts.take_shared<GroupManager>();
    let mut group = ts.take_shared<PermissionedGroup<Messaging>>();
    public_group::leave_public_group(&version, &group_leaver, &group_manager, &mut group, ts.ctx());
    ts::return_shared(version);
    ts::return_shared(group_leaver);
    ts::return_shared(group_manager);
    ts::return_shared(group);
}

fun ban(ts: &mut Scenario, by: address, member: address, until_ms: u64, clock: &Clock) {
    ts.next_tx(by);
    let version = ts.take_shared<Version>();
    let group_leaver = ts.take_shared<GroupLeaver>();
    let group_manager = ts.take_shared<GroupManager>();
    let mut group = ts.take_shared<PermissionedGroup<Messaging>>();
    public_group::ban_member(
        &version,
        &group_leaver,
        &group_manager,
        &mut group,
        member,
        until_ms,
        clock,
        ts.ctx(),
    );
    ts::return_shared(version);
    ts::return_shared(group_leaver);
    ts::return_shared(group_manager);
    ts::return_shared(group);
}

fun set_moderator(ts: &mut Scenario, by: address, member: address, is_moderator: bool) {
    ts.next_tx(by);
    let version = ts.take_shared<Version>();
    let group_leaver = ts.take_shared<GroupLeaver>();
    let group_manager = ts.take_shared<GroupManager>();
    let mut group = ts.take_shared<PermissionedGroup<Messaging>>();
    public_group::set_moderator(
        &version,
        &group_leaver,
        &group_manager,
        &mut group,
        member,
        is_moderator,
        ts.ctx(),
    );
    ts::return_shared(version);
    ts::return_shared(group_leaver);
    ts::return_shared(group_manager);
    ts::return_shared(group);
}

fun set_muted(ts: &mut Scenario, by: address, member: address, muted: bool) {
    ts.next_tx(by);
    let version = ts.take_shared<Version>();
    let group_leaver = ts.take_shared<GroupLeaver>();
    let group_manager = ts.take_shared<GroupManager>();
    let mut group = ts.take_shared<PermissionedGroup<Messaging>>();
    public_group::set_member_muted(
        &version,
        &group_leaver,
        &group_manager,
        &mut group,
        member,
        muted,
        ts.ctx(),
    );
    ts::return_shared(version);
    ts::return_shared(group_leaver);
    ts::return_shared(group_manager);
    ts::return_shared(group);
}

fun set_join_mode(ts: &mut Scenario, by: address, mode: u8) {
    ts.next_tx(by);
    let version = ts.take_shared<Version>();
    let group_manager = ts.take_shared<GroupManager>();
    let mut group = ts.take_shared<PermissionedGroup<Messaging>>();
    public_group::set_join_mode(&version, &group_manager, &mut group, mode, ts.ctx());
    ts::return_shared(version);
    ts::return_shared(group_manager);
    ts::return_shared(group);
}

fun set_member_cap(ts: &mut Scenario, by: address, cap: u64) {
    ts.next_tx(by);
    let version = ts.take_shared<Version>();
    let group_manager = ts.take_shared<GroupManager>();
    let mut group = ts.take_shared<PermissionedGroup<Messaging>>();
    public_group::set_member_cap(&version, &group_manager, &mut group, cap, ts.ctx());
    ts::return_shared(version);
    ts::return_shared(group_manager);
    ts::return_shared(group);
}

fun assert_member_count(ts: &mut Scenario, expected: u64) {
    ts.next_tx(ALICE);
    let group = ts.take_shared<PermissionedGroup<Messaging>>();
    assert_eq!(public_group::member_count(&group), expected);
    ts::return_shared(group);
}

fun finish(ts: Scenario, clock: Clock) {
    clock.destroy_for_testing();
    ts.end();
}

// === Creation ===

#[test]
fun create_sets_defaults() {
    let (mut ts, clock) = setup();

    ts.next_tx(ALICE);
    let group_manager = ts.take_shared<GroupManager>();
    let group = ts.take_shared<PermissionedGroup<Messaging>>();
    assert!(public_group::is_public(&group_manager, &group));
    assert_eq!(public_group::join_mode(&group_manager, &group), public_group::join_mode_open());
    assert_eq!(public_group::slow_mode_secs(&group_manager, &group), 0);
    assert_eq!(
        public_group::posting_mode(&group_manager, &group),
        public_group::posting_all_members(),
    );
    assert_eq!(public_group::member_cap(&group_manager, &group), 0);
    assert_eq!(public_group::member_count(&group), 1);
    assert!(group.has_permission<Messaging, MessagingSender>(ALICE));
    ts::return_shared(group_manager);
    ts::return_shared(group);

    finish(ts, clock);
}

#[test]
fun anyone_can_create_by_default() {
    let (mut ts, clock) = setup();

    ts.next_tx(BOB);
    let mut namespace = ts.take_shared<MessagingNamespace>();
    let version = ts.take_shared<Version>();
    let group_manager = ts.take_shared<GroupManager>();
    assert!(public_group::is_allowed_creator(&namespace, BOB));
    let group = public_group::create_public_group_unchecked(
        &version,
        &mut namespace,
        &group_manager,
        string::utf8(TEST_NAME),
        string::utf8(b"550e8400-e29b-41d4-a716-446655440301"),
        ts.ctx(),
    );
    assert!(public_group::is_public(&group_manager, &group));
    transfer::public_share_object(group);
    ts::return_shared(namespace);
    ts::return_shared(version);
    ts::return_shared(group_manager);

    finish(ts, clock);
}

#[test, expected_failure(abort_code = public_group::ECreatorNotAllowed)]
fun create_fails_when_allowlist_enabled_and_not_listed() {
    let (mut ts, clock) = setup();

    ts.next_tx(ALICE);
    let mut namespace = ts.take_shared<MessagingNamespace>();
    let cap = bootstrap::create_messaging_admin_cap_for_testing(ts.ctx());
    public_group::set_public_group_allowlist_enabled(&cap, &mut namespace, true, ts.ctx());
    destroy(cap);
    ts::return_shared(namespace);

    ts.next_tx(BOB);
    let mut namespace = ts.take_shared<MessagingNamespace>();
    let version = ts.take_shared<Version>();
    let group_manager = ts.take_shared<GroupManager>();
    let group = public_group::create_public_group_unchecked(
        &version,
        &mut namespace,
        &group_manager,
        string::utf8(TEST_NAME),
        string::utf8(b"550e8400-e29b-41d4-a716-446655440301"),
        ts.ctx(),
    );

    destroy(group);
    destroy(clock);
    abort
}

#[test]
fun allowlist_toggle_and_disallow() {
    let (mut ts, clock) = setup();

    ts.next_tx(ALICE);
    let mut namespace = ts.take_shared<MessagingNamespace>();
    let cap = bootstrap::create_messaging_admin_cap_for_testing(ts.ctx());
    public_group::allow_public_group_creator(&cap, &mut namespace, ALICE, ts.ctx());
    assert!(public_group::is_allowed_creator(&namespace, BOB));

    public_group::set_public_group_allowlist_enabled(&cap, &mut namespace, true, ts.ctx());
    assert!(public_group::is_allowed_creator(&namespace, ALICE));
    assert!(!public_group::is_allowed_creator(&namespace, BOB));

    public_group::disallow_public_group_creator(&cap, &mut namespace, ALICE, ts.ctx());
    assert!(!public_group::is_allowed_creator(&namespace, ALICE));

    public_group::set_public_group_allowlist_enabled(&cap, &mut namespace, false, ts.ctx());
    assert!(public_group::is_allowed_creator(&namespace, BOB));

    destroy(cap);
    ts::return_shared(namespace);
    finish(ts, clock);
}

// === Join / Leave ===

#[test]
fun join_leave_rejoin() {
    let (mut ts, clock) = setup();

    join(&mut ts, BOB, &clock);
    ts.next_tx(BOB);
    let group = ts.take_shared<PermissionedGroup<Messaging>>();
    assert!(group.has_permission<Messaging, MessagingReader>(BOB));
    assert!(group.has_permission<Messaging, MessagingSender>(BOB));
    ts::return_shared(group);

    leave(&mut ts, BOB);
    ts.next_tx(BOB);
    let group = ts.take_shared<PermissionedGroup<Messaging>>();
    assert!(!group.is_member(BOB));
    ts::return_shared(group);

    join(&mut ts, BOB, &clock);
    ts.next_tx(BOB);
    let group = ts.take_shared<PermissionedGroup<Messaging>>();
    assert!(group.is_member(BOB));
    ts::return_shared(group);

    finish(ts, clock);
}

#[test]
fun member_count_tracks_join_leave_ban() {
    let (mut ts, clock) = setup();
    join(&mut ts, BOB, &clock);
    join(&mut ts, CAROL, &clock);
    join(&mut ts, DAVE, &clock);
    assert_member_count(&mut ts, 4);

    leave(&mut ts, BOB);
    assert_member_count(&mut ts, 3);

    ban(&mut ts, ALICE, CAROL, public_group::permanent_ban(), &clock);
    assert_member_count(&mut ts, 2);

    // Banning someone who isn't a member doesn't change the count.
    ban(&mut ts, ALICE, BOB, public_group::permanent_ban(), &clock);
    assert_member_count(&mut ts, 2);

    finish(ts, clock);
}

#[test, expected_failure(abort_code = public_group::EAlreadyMember)]
fun join_twice_fails() {
    let (mut ts, clock) = setup();
    join(&mut ts, BOB, &clock);
    join(&mut ts, BOB, &clock);
    finish(ts, clock);
}

#[test, expected_failure(abort_code = public_group::EJoinClosed)]
fun join_closed_group_fails() {
    let (mut ts, clock) = setup();
    set_join_mode(&mut ts, ALICE, public_group::join_mode_closed());
    join(&mut ts, BOB, &clock);
    finish(ts, clock);
}

#[test, expected_failure(abort_code = public_group::EInvalidJoinMode)]
fun approval_join_mode_rejected() {
    let (mut ts, clock) = setup();
    set_join_mode(&mut ts, ALICE, public_group::join_mode_approval());
    finish(ts, clock);
}

#[test, expected_failure(abort_code = public_group::EMemberCapReached)]
fun member_cap_enforced() {
    let (mut ts, clock) = setup();

    // The cap counts people only: ALICE plus BOB fills a cap of 2.
    set_member_cap(&mut ts, ALICE, 2);
    join(&mut ts, BOB, &clock);
    join(&mut ts, CAROL, &clock);
    finish(ts, clock);
}

#[test, expected_failure(abort_code = public_group::ENotPublic)]
fun join_private_group_fails() {
    let mut ts = ts::begin(ALICE);
    msg::init_for_testing(ts.ctx());
    version::init_for_testing(ts.ctx());
    let clock = clock::create_for_testing(ts.ctx());

    ts.next_tx(ALICE);
    let mut namespace = ts.take_shared<MessagingNamespace>();
    let version = ts.take_shared<Version>();
    let group_manager = ts.take_shared<GroupManager>();
    let block_list = ts.take_shared<social_contracts::block_list::BlockListRegistry>();
    let (group, encryption_history, msg_log) = msg::create_group_unchecked(
        &version,
        &mut namespace,
        &group_manager,
        &block_list,
        string::utf8(TEST_NAME),
        string::utf8(TEST_UUID),
        b"test_encrypted_dek",
        myso::vec_set::empty(),
        ts.ctx(),
    );
    transfer::public_share_object(group);
    transfer::public_share_object(encryption_history);
    destroy(msg_log);
    ts::return_shared(namespace);
    ts::return_shared(version);
    ts::return_shared(group_manager);
    ts::return_shared(block_list);

    join(&mut ts, BOB, &clock);
    finish(ts, clock);
}

// === Bans ===

#[test, expected_failure(abort_code = public_group::EBanned)]
fun banned_member_cannot_rejoin() {
    let (mut ts, clock) = setup();
    join(&mut ts, BOB, &clock);
    ban(&mut ts, ALICE, BOB, public_group::permanent_ban(), &clock);

    ts.next_tx(ALICE);
    let group_manager = ts.take_shared<GroupManager>();
    let group = ts.take_shared<PermissionedGroup<Messaging>>();
    assert!(!group.is_member(BOB));
    assert!(public_group::is_banned(&group_manager, &group, BOB, &clock));
    ts::return_shared(group_manager);
    ts::return_shared(group);

    join(&mut ts, BOB, &clock);
    finish(ts, clock);
}

#[test]
fun expired_ban_allows_rejoin() {
    let (mut ts, mut clock) = setup();
    clock.set_for_testing(1_000);
    join(&mut ts, BOB, &clock);
    ban(&mut ts, ALICE, BOB, 5_000, &clock);

    clock.set_for_testing(5_000);
    join(&mut ts, BOB, &clock);

    ts.next_tx(BOB);
    let group_manager = ts.take_shared<GroupManager>();
    let group = ts.take_shared<PermissionedGroup<Messaging>>();
    assert!(group.is_member(BOB));
    assert!(!public_group::is_banned(&group_manager, &group, BOB, &clock));
    ts::return_shared(group_manager);
    ts::return_shared(group);

    finish(ts, clock);
}

#[test]
fun unban_allows_rejoin() {
    let (mut ts, clock) = setup();
    ban(&mut ts, ALICE, BOB, public_group::permanent_ban(), &clock);

    ts.next_tx(ALICE);
    let version = ts.take_shared<Version>();
    let group_manager = ts.take_shared<GroupManager>();
    let mut group = ts.take_shared<PermissionedGroup<Messaging>>();
    public_group::unban_member(&version, &group_manager, &mut group, BOB, ts.ctx());
    ts::return_shared(version);
    ts::return_shared(group_manager);
    ts::return_shared(group);

    join(&mut ts, BOB, &clock);
    finish(ts, clock);
}

#[test, expected_failure(abort_code = public_group::EInvalidBanExpiry)]
fun ban_expiry_in_past_fails() {
    let (mut ts, mut clock) = setup();
    clock.set_for_testing(10_000);
    join(&mut ts, BOB, &clock);
    ban(&mut ts, ALICE, BOB, 9_000, &clock);
    finish(ts, clock);
}

#[test, expected_failure(abort_code = public_group::ENotPermitted)]
fun member_cannot_ban() {
    let (mut ts, clock) = setup();
    join(&mut ts, BOB, &clock);
    join(&mut ts, CAROL, &clock);
    ban(&mut ts, BOB, CAROL, public_group::permanent_ban(), &clock);
    finish(ts, clock);
}

#[test, expected_failure(abort_code = public_group::ECannotModerateStaff)]
fun moderator_cannot_ban_admin() {
    let (mut ts, clock) = setup();
    join(&mut ts, BOB, &clock);
    set_moderator(&mut ts, ALICE, BOB, true);
    ban(&mut ts, BOB, ALICE, public_group::permanent_ban(), &clock);
    finish(ts, clock);
}

#[test, expected_failure(abort_code = public_group::ECannotModerateStaff)]
fun moderator_cannot_ban_moderator() {
    let (mut ts, clock) = setup();
    join(&mut ts, BOB, &clock);
    join(&mut ts, CAROL, &clock);
    set_moderator(&mut ts, ALICE, BOB, true);
    set_moderator(&mut ts, ALICE, CAROL, true);
    ban(&mut ts, BOB, CAROL, public_group::permanent_ban(), &clock);
    finish(ts, clock);
}

#[test]
fun moderator_can_ban_member() {
    let (mut ts, clock) = setup();
    join(&mut ts, BOB, &clock);
    join(&mut ts, DAVE, &clock);
    set_moderator(&mut ts, ALICE, BOB, true);
    ban(&mut ts, BOB, DAVE, public_group::permanent_ban(), &clock);

    ts.next_tx(BOB);
    let group = ts.take_shared<PermissionedGroup<Messaging>>();
    assert!(!group.is_member(DAVE));
    ts::return_shared(group);

    finish(ts, clock);
}

// === Moderators ===

#[test]
fun moderator_role_grant_and_revoke() {
    let (mut ts, clock) = setup();
    join(&mut ts, BOB, &clock);
    set_moderator(&mut ts, ALICE, BOB, true);

    ts.next_tx(ALICE);
    let group = ts.take_shared<PermissionedGroup<Messaging>>();
    assert!(public_group::is_moderator(&group, BOB));
    assert!(group.has_permission<Messaging, MessagingDeleter>(BOB));
    ts::return_shared(group);

    set_moderator(&mut ts, ALICE, BOB, false);
    ts.next_tx(ALICE);
    let group = ts.take_shared<PermissionedGroup<Messaging>>();
    assert!(!public_group::is_moderator(&group, BOB));
    assert!(!group.has_permission<Messaging, MessagingDeleter>(BOB));
    assert!(group.has_permission<Messaging, MessagingSender>(BOB));
    ts::return_shared(group);

    finish(ts, clock);
}

#[test, expected_failure(abort_code = public_group::ENotPermitted)]
fun moderator_cannot_appoint_moderators() {
    let (mut ts, clock) = setup();
    join(&mut ts, BOB, &clock);
    join(&mut ts, CAROL, &clock);
    set_moderator(&mut ts, ALICE, BOB, true);
    set_moderator(&mut ts, BOB, CAROL, true);
    finish(ts, clock);
}

#[test, expected_failure(abort_code = public_group::ENotMember)]
fun moderator_must_be_member() {
    let (mut ts, clock) = setup();
    set_moderator(&mut ts, ALICE, BOB, true);
    finish(ts, clock);
}

// === Mute ===

#[test]
fun mute_and_unmute() {
    let (mut ts, clock) = setup();
    join(&mut ts, BOB, &clock);
    set_muted(&mut ts, ALICE, BOB, true);

    ts.next_tx(ALICE);
    let group = ts.take_shared<PermissionedGroup<Messaging>>();
    assert!(group.has_permission<Messaging, MessagingReader>(BOB));
    assert!(!group.has_permission<Messaging, MessagingSender>(BOB));
    ts::return_shared(group);

    set_muted(&mut ts, ALICE, BOB, false);
    ts.next_tx(ALICE);
    let group = ts.take_shared<PermissionedGroup<Messaging>>();
    assert!(group.has_permission<Messaging, MessagingSender>(BOB));
    ts::return_shared(group);

    finish(ts, clock);
}

#[test]
fun mute_survives_leave_and_rejoin() {
    let (mut ts, clock) = setup();
    join(&mut ts, BOB, &clock);
    set_muted(&mut ts, ALICE, BOB, true);
    leave(&mut ts, BOB);
    join(&mut ts, BOB, &clock);

    ts.next_tx(ALICE);
    let group_manager = ts.take_shared<GroupManager>();
    let group = ts.take_shared<PermissionedGroup<Messaging>>();
    assert!(public_group::is_muted(&group_manager, &group, BOB));
    assert!(group.has_permission<Messaging, MessagingReader>(BOB));
    assert!(!group.has_permission<Messaging, MessagingSender>(BOB));
    ts::return_shared(group_manager);
    ts::return_shared(group);

    set_muted(&mut ts, ALICE, BOB, false);
    ts.next_tx(ALICE);
    let group_manager = ts.take_shared<GroupManager>();
    let group = ts.take_shared<PermissionedGroup<Messaging>>();
    assert!(!public_group::is_muted(&group_manager, &group, BOB));
    assert!(group.has_permission<Messaging, MessagingSender>(BOB));
    ts::return_shared(group_manager);
    ts::return_shared(group);

    finish(ts, clock);
}

#[test]
fun mute_non_member_applies_on_join() {
    let (mut ts, clock) = setup();
    set_muted(&mut ts, ALICE, BOB, true);

    ts.next_tx(ALICE);
    let group = ts.take_shared<PermissionedGroup<Messaging>>();
    assert!(!group.is_member(BOB));
    ts::return_shared(group);

    join(&mut ts, BOB, &clock);
    ts.next_tx(ALICE);
    let group = ts.take_shared<PermissionedGroup<Messaging>>();
    assert!(group.has_permission<Messaging, MessagingReader>(BOB));
    assert!(!group.has_permission<Messaging, MessagingSender>(BOB));
    ts::return_shared(group);

    finish(ts, clock);
}

#[test]
fun unmute_after_leaving_clears_mute() {
    let (mut ts, clock) = setup();
    join(&mut ts, BOB, &clock);
    set_muted(&mut ts, ALICE, BOB, true);
    leave(&mut ts, BOB);
    set_muted(&mut ts, ALICE, BOB, false);
    join(&mut ts, BOB, &clock);

    ts.next_tx(ALICE);
    let group = ts.take_shared<PermissionedGroup<Messaging>>();
    assert!(group.has_permission<Messaging, MessagingSender>(BOB));
    ts::return_shared(group);

    finish(ts, clock);
}

#[test, expected_failure(abort_code = public_group::ENotPermitted)]
fun member_cannot_mute() {
    let (mut ts, clock) = setup();
    join(&mut ts, BOB, &clock);
    join(&mut ts, CAROL, &clock);
    set_muted(&mut ts, BOB, CAROL, true);
    finish(ts, clock);
}

// === Settings ===

#[test]
fun admin_updates_settings() {
    let (mut ts, clock) = setup();

    ts.next_tx(ALICE);
    let version = ts.take_shared<Version>();
    let group_manager = ts.take_shared<GroupManager>();
    let mut group = ts.take_shared<PermissionedGroup<Messaging>>();
    public_group::set_slow_mode(&version, &group_manager, &mut group, 30, ts.ctx());
    public_group::set_posting_mode(
        &version,
        &group_manager,
        &mut group,
        public_group::posting_admins_only(),
        ts.ctx(),
    );
    public_group::set_member_cap(&version, &group_manager, &mut group, 10_000, ts.ctx());
    assert_eq!(public_group::slow_mode_secs(&group_manager, &group), 30);
    assert_eq!(
        public_group::posting_mode(&group_manager, &group),
        public_group::posting_admins_only(),
    );
    assert_eq!(public_group::member_cap(&group_manager, &group), 10_000);
    ts::return_shared(version);
    ts::return_shared(group_manager);
    ts::return_shared(group);

    finish(ts, clock);
}

#[test, expected_failure(abort_code = public_group::ENotPermitted)]
fun non_admin_cannot_change_settings() {
    let (mut ts, clock) = setup();
    join(&mut ts, BOB, &clock);
    set_join_mode(&mut ts, BOB, public_group::join_mode_closed());
    finish(ts, clock);
}

#[test, expected_failure(abort_code = public_group::EInvalidSlowMode)]
fun slow_mode_over_limit_fails() {
    let (mut ts, _clock) = setup();

    ts.next_tx(ALICE);
    let version = ts.take_shared<Version>();
    let group_manager = ts.take_shared<GroupManager>();
    let mut group = ts.take_shared<PermissionedGroup<Messaging>>();
    public_group::set_slow_mode(&version, &group_manager, &mut group, 86_401, ts.ctx());

    abort
}
