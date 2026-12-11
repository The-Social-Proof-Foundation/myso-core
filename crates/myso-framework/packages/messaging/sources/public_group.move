module messaging::public_group;

use messaging::group_leaver::{Self, GroupLeaver};
use messaging::group_manager::{Self, GroupManager};
use messaging::messaging::{
    Self as msg,
    Messaging,
    MessagingNamespace,
    MessagingReader,
    MessagingSender,
    MessagingDeleter,
};
use messaging::version::Version;
use social_contracts::bootstrap::MessagingAdminCap;
use social_contracts::memory::MemoryAccount;
use myso::clock::Clock;
use myso::dynamic_field;
use myso::event;
use myso::permissioned_group::{PermissionedGroup, PermissionsAdmin};
use myso::table::{Self, Table};
use std::string::String;

// === Errors ===

const ENotPublic: u64 = 0;
const ECreatorNotAllowed: u64 = 1;
const EJoinClosed: u64 = 2;
const EMemberCapReached: u64 = 3;
const EBanned: u64 = 4;
const EAlreadyMember: u64 = 5;
const ENotPermitted: u64 = 6;
const EInvalidJoinMode: u64 = 7;
const EInvalidPostingMode: u64 = 8;
const EInvalidSlowMode: u64 = 9;
const ECannotModerateStaff: u64 = 10;
const ENotMember: u64 = 11;
const EInvalidBanExpiry: u64 = 12;
const EGroupArchived: u64 = 13;

// === Constants ===

const JOIN_MODE_OPEN: u8 = 0;
const JOIN_MODE_APPROVAL: u8 = 1;
const JOIN_MODE_CLOSED: u8 = 2;

const POSTING_ALL_MEMBERS: u8 = 0;
const POSTING_ADMINS_ONLY: u8 = 1;

const MAX_SLOW_MODE_SECS: u32 = 86_400;

const PERMANENT_BAN: u64 = 0;

/// `GroupLeaver` and `GroupManager` hold permissions on every public group, so the permissions
/// table always lists them next to the people in it.
const ACTOR_MEMBERS: u64 = 2;

// === Permission Witnesses ===

public struct PublicGroupModerator() has drop;

// === Structs ===

public struct PublicGroupConfigKey() has copy, drop, store;

public struct PublicGroupConfig has store {
    join_mode: u8,
    slow_mode_secs: u32,
    posting_mode: u8,
    member_cap: u64,
    bans: Table<address, u64>,
    /// Survives leave and rejoin, so a muted member can't regain `MessagingSender` by rejoining.
    muted: Table<address, bool>,
}

public struct CreatorAllowlistKey() has copy, drop, store;

public struct CreatorAllowlist has store {
    enabled: bool,
    creators: Table<address, bool>,
}

// === Events ===

public struct PublicGroupCreated has copy, drop {
    group_id: ID,
    creator: address,
    name: String,
    uuid: String,
}

public struct PublicGroupJoined has copy, drop {
    group_id: ID,
    member: address,
    member_count: u64,
}

public struct PublicGroupLeft has copy, drop {
    group_id: ID,
    member: address,
    member_count: u64,
}

public struct PublicGroupMemberBanned has copy, drop {
    group_id: ID,
    member: address,
    until_ms: u64,
    by: address,
}

public struct PublicGroupMemberUnbanned has copy, drop {
    group_id: ID,
    member: address,
    by: address,
}

public struct PublicGroupMemberMuted has copy, drop {
    group_id: ID,
    member: address,
    muted: bool,
    by: address,
}

public struct PublicGroupModeratorUpdated has copy, drop {
    group_id: ID,
    member: address,
    is_moderator: bool,
    by: address,
}

public struct PublicGroupConfigUpdated has copy, drop {
    group_id: ID,
    join_mode: u8,
    slow_mode_secs: u32,
    posting_mode: u8,
    member_cap: u64,
    by: address,
}

public struct PublicGroupCreatorAllowlistUpdated has copy, drop {
    creator: address,
    allowed: bool,
}

public struct PublicGroupCreatorAllowlistToggled has copy, drop {
    enabled: bool,
}

// === Creation ===

public fun create_public_group(
    version: &Version,
    namespace: &mut MessagingNamespace,
    group_manager: &GroupManager,
    creator_memory_account: &MemoryAccount,
    name: String,
    uuid: String,
    ctx: &mut TxContext,
): PermissionedGroup<Messaging> {
    assert!(is_allowed_creator(namespace, ctx.sender()), ECreatorNotAllowed);
    let mut group = msg::new_public_group(
        version,
        namespace,
        group_manager,
        creator_memory_account,
        name,
        uuid,
        ctx,
    );
    attach_config(group_manager, &mut group, name, uuid, ctx);
    group
}

#[allow(lint(share_owned))]
entry fun create_and_share_public_group(
    version: &Version,
    namespace: &mut MessagingNamespace,
    group_manager: &GroupManager,
    creator_memory_account: &MemoryAccount,
    name: String,
    uuid: String,
    ctx: &mut TxContext,
) {
    let group = create_public_group(
        version,
        namespace,
        group_manager,
        creator_memory_account,
        name,
        uuid,
        ctx,
    );
    transfer::public_share_object(group);
}

#[test_only]
public fun create_public_group_unchecked(
    version: &Version,
    namespace: &mut MessagingNamespace,
    group_manager: &GroupManager,
    name: String,
    uuid: String,
    ctx: &mut TxContext,
): PermissionedGroup<Messaging> {
    assert!(is_allowed_creator(namespace, ctx.sender()), ECreatorNotAllowed);
    let mut group = msg::new_public_group_unchecked(
        version,
        namespace,
        group_manager,
        name,
        uuid,
        ctx,
    );
    attach_config(group_manager, &mut group, name, uuid, ctx);
    group
}

fun attach_config(
    group_manager: &GroupManager,
    group: &mut PermissionedGroup<Messaging>,
    name: String,
    uuid: String,
    ctx: &mut TxContext,
) {
    let config = PublicGroupConfig {
        join_mode: JOIN_MODE_OPEN,
        slow_mode_secs: 0,
        posting_mode: POSTING_ALL_MEMBERS,
        member_cap: 0,
        bans: table::new(ctx),
        muted: table::new(ctx),
    };
    group_manager::add_field<Messaging, PublicGroupConfigKey, PublicGroupConfig>(
        group_manager,
        group,
        PublicGroupConfigKey(),
        config,
    );
    event::emit(PublicGroupCreated {
        group_id: object::id(group),
        creator: ctx.sender(),
        name,
        uuid,
    });
}

// === Join / Leave ===

public fun join_public_group(
    version: &Version,
    group_leaver: &GroupLeaver,
    group_manager: &GroupManager,
    group: &mut PermissionedGroup<Messaging>,
    clock: &Clock,
    ctx: &TxContext,
) {
    version.validate_version();
    assert!(!group.is_paused(), EGroupArchived);
    assert!(is_public(group_manager, group), ENotPublic);
    let member = ctx.sender();
    assert!(!group.is_member(member), EAlreadyMember);

    let current_members = member_count(group);
    let config = borrow_config_mut(group_manager, group);
    assert!(config.join_mode == JOIN_MODE_OPEN, EJoinClosed);
    assert!(config.member_cap == 0 || current_members < config.member_cap, EMemberCapReached);
    if (config.bans.contains(member)) {
        let until = *config.bans.borrow(member);
        assert!(until != PERMANENT_BAN && until <= clock.timestamp_ms(), EBanned);
        config.bans.remove(member);
    };
    let muted = config.muted.contains(member);

    group_leaver::grant<Messaging, MessagingReader>(group_leaver, group, member);
    if (!muted) {
        group_leaver::grant<Messaging, MessagingSender>(group_leaver, group, member);
    };

    event::emit(PublicGroupJoined {
        group_id: object::id(group),
        member,
        member_count: member_count(group),
    });
}

public fun leave_public_group(
    version: &Version,
    group_leaver: &GroupLeaver,
    group_manager: &GroupManager,
    group: &mut PermissionedGroup<Messaging>,
    ctx: &TxContext,
) {
    version.validate_version();
    assert!(is_public(group_manager, group), ENotPublic);
    msg::leave(group_leaver, group, ctx);
    event::emit(PublicGroupLeft {
        group_id: object::id(group),
        member: ctx.sender(),
        member_count: member_count(group),
    });
}

// === Moderation ===

public fun ban_member(
    version: &Version,
    group_leaver: &GroupLeaver,
    group_manager: &GroupManager,
    group: &mut PermissionedGroup<Messaging>,
    member: address,
    until_ms: u64,
    clock: &Clock,
    ctx: &TxContext,
) {
    version.validate_version();
    assert!(!group.is_paused(), EGroupArchived);
    assert_can_moderate(group_manager, group, member, ctx);
    assert!(until_ms == PERMANENT_BAN || until_ms > clock.timestamp_ms(), EInvalidBanExpiry);

    let config = borrow_config_mut(group_manager, group);
    if (config.bans.contains(member)) {
        *config.bans.borrow_mut(member) = until_ms;
    } else {
        config.bans.add(member, until_ms);
    };
    if (group.is_member(member)) {
        group_leaver::remove_member<Messaging>(group_leaver, group, member);
    };

    event::emit(PublicGroupMemberBanned {
        group_id: object::id(group),
        member,
        until_ms,
        by: ctx.sender(),
    });
}

public fun unban_member(
    version: &Version,
    group_manager: &GroupManager,
    group: &mut PermissionedGroup<Messaging>,
    member: address,
    ctx: &TxContext,
) {
    version.validate_version();
    assert!(is_public(group_manager, group), ENotPublic);
    assert_is_staff(group, ctx.sender());
    let config = borrow_config_mut(group_manager, group);
    if (config.bans.contains(member)) {
        config.bans.remove(member);
    };
    event::emit(PublicGroupMemberUnbanned {
        group_id: object::id(group),
        member,
        by: ctx.sender(),
    });
}

public fun set_member_muted(
    version: &Version,
    group_leaver: &GroupLeaver,
    group_manager: &GroupManager,
    group: &mut PermissionedGroup<Messaging>,
    member: address,
    muted: bool,
    ctx: &TxContext,
) {
    version.validate_version();
    assert!(!group.is_paused(), EGroupArchived);
    assert_can_moderate(group_manager, group, member, ctx);
    let config = borrow_config_mut(group_manager, group);
    if (muted && !config.muted.contains(member)) {
        config.muted.add(member, true);
    } else if (!muted && config.muted.contains(member)) {
        config.muted.remove(member);
    };
    // Non-members only have their mute recorded; it applies when they join.
    if (group.has_permission<Messaging, MessagingReader>(member)) {
        let can_send = group.has_permission<Messaging, MessagingSender>(member);
        if (muted && can_send) {
            group_leaver::revoke<Messaging, MessagingSender>(group_leaver, group, member);
        } else if (!muted && !can_send) {
            group_leaver::grant<Messaging, MessagingSender>(group_leaver, group, member);
        };
    };
    event::emit(PublicGroupMemberMuted {
        group_id: object::id(group),
        member,
        muted,
        by: ctx.sender(),
    });
}

public fun set_moderator(
    version: &Version,
    group_leaver: &GroupLeaver,
    group_manager: &GroupManager,
    group: &mut PermissionedGroup<Messaging>,
    member: address,
    is_moderator: bool,
    ctx: &TxContext,
) {
    version.validate_version();
    assert!(is_public(group_manager, group), ENotPublic);
    assert!(group.has_permission<Messaging, PermissionsAdmin>(ctx.sender()), ENotPermitted);
    assert!(group.has_permission<Messaging, MessagingReader>(member), ENotMember);
    let has_role = group.has_permission<Messaging, PublicGroupModerator>(member);
    if (is_moderator && !has_role) {
        group_leaver::grant<Messaging, PublicGroupModerator>(group_leaver, group, member);
        if (!group.has_permission<Messaging, MessagingDeleter>(member)) {
            group_leaver::grant<Messaging, MessagingDeleter>(group_leaver, group, member);
        };
    } else if (!is_moderator && has_role) {
        group_leaver::revoke<Messaging, PublicGroupModerator>(group_leaver, group, member);
        if (!group.has_permission<Messaging, PermissionsAdmin>(member)
            && group.has_permission<Messaging, MessagingDeleter>(member)) {
            group_leaver::revoke<Messaging, MessagingDeleter>(group_leaver, group, member);
        };
    };
    event::emit(PublicGroupModeratorUpdated {
        group_id: object::id(group),
        member,
        is_moderator,
        by: ctx.sender(),
    });
}

// === Settings (PermissionsAdmin) ===

public fun set_join_mode(
    version: &Version,
    group_manager: &GroupManager,
    group: &mut PermissionedGroup<Messaging>,
    join_mode: u8,
    ctx: &TxContext,
) {
    assert!(join_mode == JOIN_MODE_OPEN || join_mode == JOIN_MODE_CLOSED, EInvalidJoinMode);
    let config = borrow_config_for_admin(version, group_manager, group, ctx);
    config.join_mode = join_mode;
    emit_config_updated(group_manager, group, ctx);
}

public fun set_slow_mode(
    version: &Version,
    group_manager: &GroupManager,
    group: &mut PermissionedGroup<Messaging>,
    slow_mode_secs: u32,
    ctx: &TxContext,
) {
    assert!(slow_mode_secs <= MAX_SLOW_MODE_SECS, EInvalidSlowMode);
    let config = borrow_config_for_admin(version, group_manager, group, ctx);
    config.slow_mode_secs = slow_mode_secs;
    emit_config_updated(group_manager, group, ctx);
}

public fun set_posting_mode(
    version: &Version,
    group_manager: &GroupManager,
    group: &mut PermissionedGroup<Messaging>,
    posting_mode: u8,
    ctx: &TxContext,
) {
    assert!(
        posting_mode == POSTING_ALL_MEMBERS || posting_mode == POSTING_ADMINS_ONLY,
        EInvalidPostingMode,
    );
    let config = borrow_config_for_admin(version, group_manager, group, ctx);
    config.posting_mode = posting_mode;
    emit_config_updated(group_manager, group, ctx);
}

public fun set_member_cap(
    version: &Version,
    group_manager: &GroupManager,
    group: &mut PermissionedGroup<Messaging>,
    member_cap: u64,
    ctx: &TxContext,
) {
    let config = borrow_config_for_admin(version, group_manager, group, ctx);
    config.member_cap = member_cap;
    emit_config_updated(group_manager, group, ctx);
}

// === Creator Allowlist (MessagingAdminCap) ===

public fun allow_public_group_creator(
    _admin: &MessagingAdminCap,
    namespace: &mut MessagingNamespace,
    creator: address,
    ctx: &mut TxContext,
) {
    let allowlist = borrow_allowlist_mut(namespace, ctx);
    if (!allowlist.creators.contains(creator)) {
        allowlist.creators.add(creator, true);
    };
    event::emit(PublicGroupCreatorAllowlistUpdated { creator, allowed: true });
}

public fun disallow_public_group_creator(
    _admin: &MessagingAdminCap,
    namespace: &mut MessagingNamespace,
    creator: address,
    ctx: &mut TxContext,
) {
    let allowlist = borrow_allowlist_mut(namespace, ctx);
    if (allowlist.creators.contains(creator)) {
        allowlist.creators.remove(creator);
    };
    event::emit(PublicGroupCreatorAllowlistUpdated { creator, allowed: false });
}

public fun set_public_group_allowlist_enabled(
    _admin: &MessagingAdminCap,
    namespace: &mut MessagingNamespace,
    enabled: bool,
    ctx: &mut TxContext,
) {
    let allowlist = borrow_allowlist_mut(namespace, ctx);
    allowlist.enabled = enabled;
    event::emit(PublicGroupCreatorAllowlistToggled { enabled });
}

// === Views ===

public fun is_public(group_manager: &GroupManager, group: &PermissionedGroup<Messaging>): bool {
    group_manager::has_field<Messaging, PublicGroupConfigKey>(
        group_manager,
        group,
        PublicGroupConfigKey(),
    )
}

public fun join_mode(group_manager: &GroupManager, group: &PermissionedGroup<Messaging>): u8 {
    borrow_config(group_manager, group).join_mode
}

public fun slow_mode_secs(group_manager: &GroupManager, group: &PermissionedGroup<Messaging>): u32 {
    borrow_config(group_manager, group).slow_mode_secs
}

public fun posting_mode(group_manager: &GroupManager, group: &PermissionedGroup<Messaging>): u8 {
    borrow_config(group_manager, group).posting_mode
}

public fun member_cap(group_manager: &GroupManager, group: &PermissionedGroup<Messaging>): u64 {
    borrow_config(group_manager, group).member_cap
}

public fun is_banned(
    group_manager: &GroupManager,
    group: &PermissionedGroup<Messaging>,
    member: address,
    clock: &Clock,
): bool {
    let config = borrow_config(group_manager, group);
    if (!config.bans.contains(member)) return false;
    let until = *config.bans.borrow(member);
    until == PERMANENT_BAN || until > clock.timestamp_ms()
}

public fun is_muted(
    group_manager: &GroupManager,
    group: &PermissionedGroup<Messaging>,
    member: address,
): bool {
    borrow_config(group_manager, group).muted.contains(member)
}

/// People in the group, excluding the `GroupLeaver` and `GroupManager` actor addresses.
public fun member_count(group: &PermissionedGroup<Messaging>): u64 {
    group.member_count() - ACTOR_MEMBERS
}

public fun is_moderator(group: &PermissionedGroup<Messaging>, member: address): bool {
    group.has_permission<Messaging, PublicGroupModerator>(member)
}

public fun is_allowed_creator(namespace: &MessagingNamespace, creator: address): bool {
    let uid = msg::namespace_uid(namespace);
    if (!dynamic_field::exists_(uid, CreatorAllowlistKey())) return true;
    let allowlist: &CreatorAllowlist = dynamic_field::borrow(uid, CreatorAllowlistKey());
    !allowlist.enabled || allowlist.creators.contains(creator)
}

public fun join_mode_open(): u8 { JOIN_MODE_OPEN }
public fun join_mode_approval(): u8 { JOIN_MODE_APPROVAL }
public fun join_mode_closed(): u8 { JOIN_MODE_CLOSED }
public fun posting_all_members(): u8 { POSTING_ALL_MEMBERS }
public fun posting_admins_only(): u8 { POSTING_ADMINS_ONLY }
public fun permanent_ban(): u64 { PERMANENT_BAN }

// === Private ===

fun borrow_config(
    group_manager: &GroupManager,
    group: &PermissionedGroup<Messaging>,
): &PublicGroupConfig {
    assert!(is_public(group_manager, group), ENotPublic);
    group_manager::borrow_field<Messaging, PublicGroupConfigKey, PublicGroupConfig>(
        group_manager,
        group,
        PublicGroupConfigKey(),
    )
}

fun borrow_config_mut(
    group_manager: &GroupManager,
    group: &mut PermissionedGroup<Messaging>,
): &mut PublicGroupConfig {
    assert!(is_public(group_manager, group), ENotPublic);
    group_manager::borrow_field_mut<Messaging, PublicGroupConfigKey, PublicGroupConfig>(
        group_manager,
        group,
        PublicGroupConfigKey(),
    )
}

fun borrow_config_for_admin(
    version: &Version,
    group_manager: &GroupManager,
    group: &mut PermissionedGroup<Messaging>,
    ctx: &TxContext,
): &mut PublicGroupConfig {
    version.validate_version();
    assert!(!group.is_paused(), EGroupArchived);
    assert!(group.has_permission<Messaging, PermissionsAdmin>(ctx.sender()), ENotPermitted);
    borrow_config_mut(group_manager, group)
}

fun emit_config_updated(
    group_manager: &GroupManager,
    group: &PermissionedGroup<Messaging>,
    ctx: &TxContext,
) {
    let config = borrow_config(group_manager, group);
    event::emit(PublicGroupConfigUpdated {
        group_id: object::id(group),
        join_mode: config.join_mode,
        slow_mode_secs: config.slow_mode_secs,
        posting_mode: config.posting_mode,
        member_cap: config.member_cap,
        by: ctx.sender(),
    });
}

fun assert_is_staff(group: &PermissionedGroup<Messaging>, actor: address) {
    assert!(
        group.has_permission<Messaging, PermissionsAdmin>(actor)
            || group.has_permission<Messaging, PublicGroupModerator>(actor),
        ENotPermitted,
    );
}

fun assert_can_moderate(
    group_manager: &GroupManager,
    group: &PermissionedGroup<Messaging>,
    target: address,
    ctx: &TxContext,
) {
    assert!(is_public(group_manager, group), ENotPublic);
    let actor = ctx.sender();
    assert_is_staff(group, actor);
    assert!(!group.has_permission<Messaging, PermissionsAdmin>(target), ECannotModerateStaff);
    if (!group.has_permission<Messaging, PermissionsAdmin>(actor)) {
        assert!(!group.has_permission<Messaging, PublicGroupModerator>(target), ECannotModerateStaff);
    };
}

fun borrow_allowlist_mut(
    namespace: &mut MessagingNamespace,
    ctx: &mut TxContext,
): &mut CreatorAllowlist {
    let uid = msg::namespace_uid_mut(namespace);
    if (!dynamic_field::exists_(uid, CreatorAllowlistKey())) {
        dynamic_field::add(
            uid,
            CreatorAllowlistKey(),
            CreatorAllowlist { enabled: false, creators: table::new(ctx) },
        );
    };
    dynamic_field::borrow_mut(uid, CreatorAllowlistKey())
}
