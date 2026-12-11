// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

use serde::Deserialize;

use super::common;
use super::SocialEventRow;
use myso_indexer_alt_social_schema::models::{
    NewPlatform, NewPlatformBlockedProfile, NewPlatformConfig, NewPlatformEvent,
    NewPlatformMembership, NewPlatformModerator, NewPlatformModeratorPermission,
    NewPlatformTreasuryWithdrawal, NewProfileBadge, NewWalletBadgeSelection,
};
use myso_indexer_alt_social_schema::platform_permissions::ALL_MODERATOR_EXTENSION_PERMISSIONS;

fn normalize_platform_permission(name: &str) -> Option<&'static str> {
    myso_indexer_alt_social_schema::platform_permissions::normalize_platform_permission(name)
}

fn permission_grant_row(
    platform_id: &str,
    moderator_address: &str,
    permission_type: &str,
    granted_by: &str,
    granted_at: chrono::NaiveDateTime,
) -> NewPlatformModeratorPermission {
    NewPlatformModeratorPermission {
        platform_id: platform_id.to_string(),
        moderator_address: moderator_address.to_string(),
        permission_type: permission_type.to_string(),
        granted_by: granted_by.to_string(),
        granted_at,
        revoked_at: None,
    }
}

fn de_u64<'de, D>(d: D) -> Result<u64, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum V {
        I(u64),
        S(String),
    }
    match V::deserialize(d) {
        Ok(V::I(n)) => Ok(n),
        Ok(V::S(s)) => s.parse().map_err(serde::de::Error::custom),
        Err(e) => Err(e),
    }
}

fn de_opt_u64<'de, D>(d: D) -> Result<Option<u64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::deserialize(d)
}

fn normalize_date_format(date_str: &str) -> String {
    if date_str.is_empty() {
        return date_str.to_string();
    }
    if date_str.matches('-').count() == 2 {
        let parts: Vec<&str> = date_str.split('-').collect();
        if parts.len() == 3 && parts[0].len() == 4 {
            return date_str.to_string();
        }
    }
    let parts: Vec<&str> = date_str.split('/').collect();
    if parts.len() == 3 {
        if let (Ok(month), Ok(day), year_str) =
            (parts[0].parse::<u32>(), parts[1].parse::<u32>(), parts[2])
        {
            let year = if year_str.len() == 2 {
                year_str
                    .parse::<u32>()
                    .map(|yy| if yy < 50 { 2000 + yy } else { 1900 + yy })
                    .unwrap_or(0)
            } else if year_str.len() == 4 {
                year_str.parse::<u32>().unwrap_or(0)
            } else {
                0
            };
            if (1..=12).contains(&month) && (1..=31).contains(&day) && year > 0 {
                return format!("{:04}-{:02}-{:02}", year, month, day);
            }
        }
    }
    date_str.to_string()
}

fn ms_to_naive(ms: u64, checkpoint_timestamp_ms: u64) -> chrono::NaiveDateTime {
    common::chain_time_from_ms(common::chain_timestamp_ms(
        if ms > 0 { Some(ms as i64) } else { None },
        checkpoint_timestamp_ms,
    ))
    .naive_utc()
}

#[derive(Debug, Deserialize)]
struct PlatformStatus {
    status: u8,
}

#[derive(Debug, Deserialize)]
struct PlatformCreatedEvent {
    platform_id: String,
    name: String,
    tagline: String,
    description: String,
    developer: String,
    logo: String,
    terms_of_service: String,
    privacy_policy: String,
    platforms: Vec<String>,
    links: Vec<String>,
    #[serde(default)]
    cover_photo: Option<String>,
    #[serde(default)]
    media_previews: Option<Vec<String>>,
    #[serde(default)]
    redirect_uri: Option<String>,
    primary_category: String,
    #[serde(default)]
    secondary_category: Option<String>,
    status: PlatformStatus,
    release_date: String,
    #[serde(default)]
    wants_dao_governance: Option<bool>,
    #[serde(default)]
    governance_registry_id: Option<String>,
    #[serde(default, deserialize_with = "de_opt_u64")]
    delegate_count: Option<u64>,
    #[serde(default, deserialize_with = "de_opt_u64")]
    delegate_term_epochs: Option<u64>,
    #[serde(default, deserialize_with = "de_opt_u64")]
    proposal_submission_cost: Option<u64>,
    #[serde(default, deserialize_with = "de_opt_u64")]
    max_votes_per_user: Option<u64>,
    #[serde(default, deserialize_with = "de_opt_u64")]
    quadratic_base_cost: Option<u64>,
    #[serde(default, deserialize_with = "de_opt_u64")]
    voting_period_epochs: Option<u64>,
    #[serde(default, deserialize_with = "de_opt_u64")]
    quorum_votes: Option<u64>,
    #[serde(default)]
    moderators_group_id: Option<String>,
    #[serde(default)]
    badge_ledger_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PlatformUpdatedEvent {
    platform_id: String,
    name: String,
    tagline: String,
    description: String,
    #[serde(default)]
    logo: String,
    terms_of_service: String,
    privacy_policy: String,
    platforms: Vec<String>,
    links: Vec<String>,
    #[serde(default)]
    cover_photo: Option<String>,
    #[serde(default)]
    media_previews: Option<Vec<String>>,
    #[serde(default)]
    redirect_uri: Option<String>,
    primary_category: String,
    #[serde(default)]
    secondary_category: Option<String>,
    status: PlatformStatus,
    release_date: String,
    #[serde(default)]
    shutdown_date: Option<String>,
    #[serde(deserialize_with = "de_u64")]
    updated_at: u64,
}

#[derive(Debug, Deserialize)]
struct PlatformApprovalChangedEvent {
    platform_id: String,
    #[serde(alias = "approved")]
    is_approved: bool,
    #[serde(alias = "changed_by")]
    approved_by: String,
    #[serde(default, deserialize_with = "de_u64")]
    changed_at: u64,
    #[serde(default)]
    reasoning: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ModeratorPermissionsGrantedEvent {
    platform_id: String,
    #[serde(default, rename = "moderators_group_id")]
    _moderators_group_id: Option<String>,
    member: String,
    permissions: Vec<String>,
    granted_by: String,
}

#[derive(Debug, Deserialize)]
struct ModeratorPermissionsRevokedEvent {
    platform_id: String,
    #[serde(default, rename = "moderators_group_id")]
    _moderators_group_id: Option<String>,
    member: String,
    permissions: Vec<String>,
    #[serde(rename = "revoked_by")]
    _revoked_by: String,
}

#[derive(Debug, Deserialize)]
struct ModeratorRemovedEvent {
    platform_id: String,
    #[serde(default, rename = "moderators_group_id")]
    _moderators_group_id: Option<String>,
    member: String,
    #[serde(rename = "removed_by")]
    _removed_by: String,
}

#[derive(Debug, Deserialize)]
struct PlatformBlockedProfileEvent {
    platform_id: String,
    profile_id: String,
    blocked_by: String,
}

#[derive(Debug, Deserialize)]
struct PlatformUnblockedProfileEvent {
    platform_id: String,
    profile_id: String,
    #[serde(rename = "unblocked_by")]
    _unblocked_by: String,
}

#[derive(Debug, Deserialize)]
struct UserJoinedPlatformEvent {
    wallet_address: String,
    platform_id: String,
    #[serde(deserialize_with = "de_u64")]
    timestamp: u64,
}

#[derive(Debug, Deserialize)]
struct UserLeftPlatformEvent {
    wallet_address: String,
    platform_id: String,
    #[serde(deserialize_with = "de_u64")]
    timestamp: u64,
}

#[derive(Debug, Deserialize)]
struct PlatformTreasuryWithdrawalEvent {
    platform_id: String,
    recipient: String,
    #[serde(deserialize_with = "de_u64")]
    amount: u64,
    reason_code: u8,
    executed_by: String,
    coin_type: String,
    #[serde(deserialize_with = "de_u64")]
    timestamp: u64,
}

#[derive(Debug, Deserialize)]
struct PlatformDeletedEvent {
    platform_id: String,
    name: String,
    developer: String,
    deleted_by: String,
    #[serde(deserialize_with = "de_u64")]
    timestamp: u64,
    #[serde(default)]
    reasoning: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PlatformDeveloperChangedEvent {
    platform_id: String,
    new_developer: String,
    #[serde(deserialize_with = "de_u64")]
    changed_at: u64,
}

#[derive(Debug, Deserialize)]
struct PlatformTreasuryFundedEvent {
    platform_id: String,
    #[serde(deserialize_with = "de_u64")]
    new_balance: u64,
    coin_type: String,
    #[serde(deserialize_with = "de_u64")]
    timestamp: u64,
}

pub fn handle_platform_event(
    event_name: &str,
    data: &serde_json::Value,
    event_id: &str,
    checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    match event_name {
        "PlatformCreatedEvent" => {
            process_platform_created_event(data, event_id, checkpoint_timestamp_ms)
        }
        "PlatformUpdatedEvent" => {
            process_platform_updated_event(data, event_id, checkpoint_timestamp_ms)
        }
        "PlatformApprovalChangedEvent" | "ApprovalChangedEvent" => {
            process_platform_approval_changed_event(data, event_id, checkpoint_timestamp_ms)
        }
        "PlatformDeveloperChangedEvent" => {
            process_platform_developer_changed_event(data, event_id, checkpoint_timestamp_ms)
        }
        "ModeratorPermissionsGrantedEvent" => {
            process_moderator_permissions_granted_event(data, event_id, checkpoint_timestamp_ms)
        }
        "ModeratorPermissionsRevokedEvent" => {
            process_moderator_permissions_revoked_event(data, event_id, checkpoint_timestamp_ms)
        }
        "ModeratorRemovedEvent" => {
            process_moderator_removed_event(data, event_id, checkpoint_timestamp_ms)
        }
        "PlatformBlockedProfileEvent" => {
            process_platform_blocked_profile_event(data, event_id, checkpoint_timestamp_ms)
        }
        "PlatformUnblockedProfileEvent" => {
            process_platform_unblocked_profile_event(data, event_id, checkpoint_timestamp_ms)
        }
        "UserJoinedPlatformEvent" => {
            process_user_joined_platform_event(data, event_id, checkpoint_timestamp_ms)
        }
        "UserLeftPlatformEvent" => {
            process_user_left_platform_event(data, event_id, checkpoint_timestamp_ms)
        }
        "PlatformTreasuryWithdrawalEvent" => {
            process_platform_treasury_withdrawal_event(data, event_id, checkpoint_timestamp_ms)
        }
        "PlatformDeletedEvent" => {
            process_platform_deleted_event(data, event_id, checkpoint_timestamp_ms)
        }
        "PlatformTreasuryFundedEvent" => {
            process_platform_treasury_funded_event(data, event_id, checkpoint_timestamp_ms)
        }
        "PlatformConfigUpdatedEvent" => {
            process_platform_config_updated_event(data, event_id, checkpoint_timestamp_ms)
        }
        "SharedBadgeAssignedEvent" => {
            process_shared_badge_assigned_event(data, event_id, checkpoint_timestamp_ms)
        }
        "SharedBadgeRevokedEvent" => {
            process_shared_badge_revoked_event(data, event_id, checkpoint_timestamp_ms)
        }
        "SharedBadgeExtendedEvent" => process_shared_badge_extended_event(data, event_id),
        "SharedBadgeSelectedEvent" => process_shared_badge_selected_event(data),
        "EcosystemBadgeLedgerSelectedEvent" => process_ecosystem_badge_ledger_selected_event(data),
        "EcosystemBadgeMintedEvent" => {
            process_ecosystem_badge_minted_event(data, event_id, checkpoint_timestamp_ms)
        }
        "EcosystemBadgeBurnedEvent" => process_ecosystem_badge_burned_event(data),
        _ => None,
    }
}

fn process_platform_config_updated_event(
    data: &serde_json::Value,
    event_id: &str,
    checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    let updated_by = data.get("updated_by")?.as_str()?.to_string();
    let max_reasoning_length =
        common::json_field_as_i64(data.get("max_reasoning_length")).unwrap_or(0);
    let max_cover_photo_url_length =
        common::json_field_as_i64(data.get("max_cover_photo_url_length")).unwrap_or(0);
    let max_media_previews = common::json_field_as_i64(data.get("max_media_previews")).unwrap_or(0);
    let max_badge_name_length =
        common::json_field_as_i64(data.get("max_badge_name_length")).unwrap_or(0);
    let max_badge_description_length =
        common::json_field_as_i64(data.get("max_badge_description_length")).unwrap_or(0);
    let event_ms = common::json_field_as_i64(data.get("timestamp"));
    let timestamp_ms = common::chain_timestamp_ms(event_ms, checkpoint_timestamp_ms);
    let now = common::chain_time_from_ms(timestamp_ms);
    let row = NewPlatformConfig {
        updated_by,
        max_reasoning_length,
        max_cover_photo_url_length,
        max_media_previews,
        max_badge_name_length,
        max_badge_description_length,
        version: 0,
        updated_at: timestamp_ms,
        time: now,
        transaction_id: event_id.to_string(),
    };
    Some(vec![SocialEventRow::PlatformConfig(row)])
}

fn process_shared_badge_assigned_event(
    data: &serde_json::Value,
    event_id: &str,
    checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    let owner = data.get("owner")?.as_str()?.to_string();
    let badge_id = data.get("badge_id")?.as_str()?.to_string();
    let assigned_at = common::json_field_as_i64(data.get("assigned_at")).unwrap_or(0);
    let expires_at = common::json_field_as_i64(data.get("expires_at")).unwrap_or(0);
    let ms = common::chain_timestamp_ms(Some(assigned_at), checkpoint_timestamp_ms);
    let now = common::chain_time_from_ms(ms);
    let badge = NewProfileBadge {
        profile_id: None,
        wallet_address: Some(owner),
        badge_kind: "platform".to_string(),
        expires_at: if expires_at == 0 {
            None
        } else {
            Some(expires_at)
        },
        badge_id,
        badge_name: data
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        badge_description: data
            .get("description")
            .and_then(|v| v.as_str())
            .map(str::to_string),
        badge_media_url: data
            .get("media_url")
            .and_then(|v| v.as_str())
            .map(str::to_string),
        badge_icon_url: data
            .get("icon_url")
            .and_then(|v| v.as_str())
            .map(str::to_string),
        platform_id: data
            .get("platform_id")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        assigned_by: data
            .get("assigned_by")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        assigned_at,
        revoked: false,
        revoked_at: None,
        revoked_by: None,
        badge_type: common::json_field_as_i64(data.get("badge_type")).unwrap_or(0) as i16,
        transaction_id: event_id.to_string(),
        time: now,
        badge_object_id: None,
        badge_subject: None,
    };
    Some(vec![SocialEventRow::ProfileBadge(badge)])
}

/// `EcosystemBadgeMintedEvent`: soulbound badge minted into `owner`'s wallet. A Verified X badge
/// carries the canonical handle in `subject`, which becomes the wallet's `x_username`.
fn process_ecosystem_badge_minted_event(
    data: &serde_json::Value,
    event_id: &str,
    checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    let owner = data.get("owner")?.as_str()?.to_string();
    let badge_object_id = data.get("badge_object_id")?.as_str()?.to_string();
    let badge_id = data.get("badge_id")?.as_str()?.to_string();
    let issued_at = common::json_field_as_i64(data.get("issued_at")).unwrap_or(0);
    let issued_by = data
        .get("issued_by")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let ms = common::chain_timestamp_ms(Some(issued_at), checkpoint_timestamp_ms);
    let subject = data
        .get("subject")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let badge = NewProfileBadge {
        profile_id: None,
        wallet_address: Some(owner.clone()),
        badge_kind: "ecosystem".to_string(),
        expires_at: None,
        badge_id,
        badge_name: data
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        badge_description: data
            .get("description")
            .and_then(|v| v.as_str())
            .map(str::to_string),
        badge_media_url: data
            .get("media_url")
            .and_then(|v| v.as_str())
            .map(str::to_string),
        badge_icon_url: data
            .get("icon_url")
            .and_then(|v| v.as_str())
            .map(str::to_string),
        platform_id: issued_by.clone(),
        assigned_by: issued_by,
        assigned_at: issued_at,
        revoked: false,
        revoked_at: None,
        revoked_by: None,
        badge_type: common::json_field_as_i64(data.get("badge_type")).unwrap_or(0) as i16,
        transaction_id: event_id.to_string(),
        time: common::chain_time_from_ms(ms),
        badge_object_id: Some(badge_object_id),
        badge_subject: subject.clone(),
    };
    let mut rows = vec![SocialEventRow::ProfileBadge(badge)];
    if let Some(handle) = subject {
        rows.push(SocialEventRow::WalletXUsernameUpdate {
            owner_address: owner,
            x_username: Some(handle),
        });
    }
    Some(rows)
}

/// `EcosystemBadgeBurnedEvent`: the holder destroyed the badge object.
fn process_ecosystem_badge_burned_event(data: &serde_json::Value) -> Option<Vec<SocialEventRow>> {
    let owner = data.get("owner")?.as_str()?.to_string();
    let mut rows = vec![SocialEventRow::EcosystemBadgeBurn {
        badge_object_id: data.get("badge_object_id")?.as_str()?.to_string(),
        burned_at: common::json_field_as_i64(data.get("burned_at")).unwrap_or(0),
        owner_address: owner.clone(),
    }];
    if data.get("subject").and_then(|v| v.as_str()).is_some() {
        rows.push(SocialEventRow::WalletXUsernameUpdate {
            owner_address: owner,
            x_username: None,
        });
    }
    Some(rows)
}

fn process_shared_badge_revoked_event(
    data: &serde_json::Value,
    _event_id: &str,
    _checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    Some(vec![SocialEventRow::ProfileBadgeWalletRevoke {
        wallet_address: data.get("owner")?.as_str()?.to_string(),
        badge_id: data.get("badge_id")?.as_str()?.to_string(),
        revoked_at: common::json_field_as_i64(data.get("revoked_at")).unwrap_or(0),
        revoked_by: data
            .get("revoked_by")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
    }])
}

fn process_shared_badge_extended_event(
    data: &serde_json::Value,
    _event_id: &str,
) -> Option<Vec<SocialEventRow>> {
    let expires_at = common::json_field_as_i64(data.get("expires_at")).unwrap_or(0);
    Some(vec![SocialEventRow::PlatformBadgeExtend {
        wallet_address: data.get("owner")?.as_str()?.to_string(),
        badge_id: data.get("badge_id")?.as_str()?.to_string(),
        expires_at: if expires_at == 0 {
            None
        } else {
            Some(expires_at)
        },
    }])
}

fn process_shared_badge_selected_event(data: &serde_json::Value) -> Option<Vec<SocialEventRow>> {
    let badge_id = data.get("badge_id")?.as_str()?.to_string();
    let selected_at = common::json_field_as_i64(data.get("selected_at")).unwrap_or(0);
    Some(vec![SocialEventRow::WalletBadgeSelection(
        NewWalletBadgeSelection {
            wallet_address: data.get("owner")?.as_str()?.to_string(),
            badge_id: if badge_id.is_empty() {
                None
            } else {
                Some(badge_id)
            },
            ecosystem_badge_id: None,
            selected_at,
            ecosystem_selected_at: None,
        },
    )])
}

fn process_ecosystem_badge_ledger_selected_event(
    data: &serde_json::Value,
) -> Option<Vec<SocialEventRow>> {
    let badge_id = data.get("badge_id")?.as_str()?.to_string();
    Some(vec![SocialEventRow::WalletEcosystemBadgeSelection {
        wallet_address: data.get("owner")?.as_str()?.to_string(),
        ecosystem_badge_id: if badge_id.is_empty() {
            None
        } else {
            Some(badge_id)
        },
        ecosystem_selected_at: common::json_field_as_i64(data.get("selected_at")).unwrap_or(0),
    }])
}

/// (wants_dao_governance, governance_registry_id, delegate_count, delegate_term_epochs,
/// max_votes_per_user, proposal_submission_cost, quadratic_base_cost, quorum_votes,
/// voting_period_epochs)
type DaoFields = (
    bool,
    Option<String>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
);

fn normalize_dao_fields(ev: &PlatformCreatedEvent) -> DaoFields {
    let explicit_dao = ev.wants_dao_governance.unwrap_or(false);
    let has_governance_registry = ev.governance_registry_id.is_some();
    let has_dao_fields = ev.delegate_count.is_some()
        || ev.delegate_term_epochs.is_some()
        || ev.max_votes_per_user.is_some()
        || ev.proposal_submission_cost.is_some()
        || ev.quadratic_base_cost.is_some()
        || ev.quorum_votes.is_some()
        || ev.voting_period_epochs.is_some();
    let is_dao = explicit_dao || has_governance_registry || has_dao_fields;
    let wants_dao = is_dao;
    (
        wants_dao,
        ev.governance_registry_id.clone(),
        ev.delegate_count.map(|v| v as i64),
        ev.delegate_term_epochs.map(|v| v as i64),
        ev.max_votes_per_user.map(|v| v as i64),
        ev.proposal_submission_cost.map(|v| v as i64),
        ev.quadratic_base_cost.map(|v| v as i64),
        ev.quorum_votes.map(|v| v as i64),
        ev.voting_period_epochs.map(|v| v as i64),
    )
}

fn process_platform_created_event(
    data: &serde_json::Value,
    event_id: &str,
    checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    let ev: PlatformCreatedEvent = common::deserialize_social_event_json(
        "platform",
        "PlatformCreatedEvent",
        event_id,
        data,
        "platform PlatformCreatedEvent JSON did not match PlatformCreatedEvent",
    )?;
    let event_ms = common::json_field_as_i64(data.get("created_at"));
    let now = common::chain_time_from_ms(common::chain_timestamp_ms(
        event_ms,
        checkpoint_timestamp_ms,
    ))
    .naive_utc();
    let (
        wants_dao,
        governance_registry_id,
        delegate_count,
        delegate_term_epochs,
        max_votes_per_user,
        proposal_submission_cost,
        quadratic_base_cost,
        quorum_votes,
        voting_period_epochs,
    ) = normalize_dao_fields(&ev);
    let release_date = normalize_date_format(&ev.release_date);

    let developer = ev.developer;
    let moderator = NewPlatformModerator {
        platform_id: ev.platform_id.clone(),
        moderator_address: developer.clone(),
        added_by: developer.clone(),
        created_at: now,
    };

    let platform = NewPlatform {
        platform_id: ev.platform_id.clone(),
        name: ev.name,
        tagline: ev.tagline,
        description: Some(ev.description).filter(|s| !s.is_empty()),
        logo: Some(ev.logo).filter(|s| !s.is_empty()),
        cover_photo: ev.cover_photo.filter(|s| !s.is_empty()),
        media_previews: ev
            .media_previews
            .map(|v| serde_json::to_value(&v).unwrap_or_default()),
        redirect_uri: ev.redirect_uri.filter(|s| !s.is_empty()),
        developer_address: developer.clone(),
        moderators_group_id: ev.moderators_group_id.clone(),
        badge_ledger_id: ev.badge_ledger_id.clone(),
        terms_of_service: Some(ev.terms_of_service),
        privacy_policy: Some(ev.privacy_policy),
        platform_names: Some(serde_json::to_value(&ev.platforms).unwrap_or_default()),
        links: Some(serde_json::to_value(&ev.links).unwrap_or_default()),
        status: ev.status.status as i16,
        release_date: Some(release_date),
        shutdown_date: None,
        created_at: now,
        updated_at: now,
        is_approved: false,
        approval_changed_at: None,
        approved_by: None,
        wants_dao_governance: Some(wants_dao),
        governance_registry_id,
        delegate_count,
        delegate_term_epochs,
        max_votes_per_user,
        proposal_submission_cost,
        quadratic_base_cost,
        quorum_votes,
        voting_period_epochs,
        version: Some(0),
        primary_category: ev.primary_category,
        secondary_category: ev.secondary_category,
        deleted_at: None,
    };

    let platform_event = NewPlatformEvent {
        event_type: "PlatformCreated".to_string(),
        platform_id: ev.platform_id.clone(),
        event_data: data.clone(),
        event_id: Some(event_id.to_string()),
        created_at: now,
        reasoning: None,
    };

    let mut rows = vec![
        SocialEventRow::Platform(Box::new(platform)),
        SocialEventRow::PlatformModerator(moderator),
    ];
    for permission_type in ALL_MODERATOR_EXTENSION_PERMISSIONS {
        rows.push(SocialEventRow::PlatformModeratorPermissionGrant(
            permission_grant_row(
                &ev.platform_id,
                &developer,
                permission_type,
                &developer,
                now,
            ),
        ));
    }
    rows.push(SocialEventRow::PlatformEvent(platform_event));
    Some(rows)
}

fn process_platform_updated_event(
    data: &serde_json::Value,
    event_id: &str,
    checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    let ev: PlatformUpdatedEvent = common::deserialize_social_event_json(
        "platform",
        "PlatformUpdatedEvent",
        event_id,
        data,
        "platform PlatformUpdatedEvent JSON did not match PlatformUpdatedEvent",
    )?;
    let updated_at = ms_to_naive(ev.updated_at, checkpoint_timestamp_ms);

    let now = common::chain_time_from_ms(common::chain_timestamp_ms(
        Some(ev.updated_at as i64),
        checkpoint_timestamp_ms,
    ))
    .naive_utc();
    let platform_event = NewPlatformEvent {
        event_type: "PlatformUpdated".to_string(),
        platform_id: ev.platform_id.clone(),
        event_data: data.clone(),
        event_id: Some(event_id.to_string()),
        created_at: now,
        reasoning: None,
    };

    let release_date = normalize_date_format(&ev.release_date);
    Some(vec![
        SocialEventRow::PlatformUpdate {
            platform_id: ev.platform_id,
            name: ev.name,
            tagline: ev.tagline,
            description: Some(ev.description),
            logo: Some(ev.logo).filter(|s| !s.is_empty()),
            terms_of_service: Some(ev.terms_of_service),
            privacy_policy: Some(ev.privacy_policy),
            platform_names: Some(serde_json::to_value(&ev.platforms).unwrap_or_default()),
            links: Some(serde_json::to_value(&ev.links).unwrap_or_default()),
            cover_photo: ev.cover_photo.filter(|s| !s.is_empty()),
            media_previews: ev
                .media_previews
                .map(|v| serde_json::to_value(&v).unwrap_or_default()),
            redirect_uri: ev.redirect_uri.filter(|s| !s.is_empty()),
            status: ev.status.status as i16,
            release_date: Some(release_date),
            shutdown_date: ev.shutdown_date,
            updated_at,
            primary_category: ev.primary_category,
            secondary_category: ev.secondary_category,
        },
        SocialEventRow::PlatformEvent(platform_event),
    ])
}

fn process_platform_approval_changed_event(
    data: &serde_json::Value,
    event_id: &str,
    checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    let ev: PlatformApprovalChangedEvent = common::deserialize_social_event_json(
        "platform",
        "PlatformApprovalChangedEvent",
        event_id,
        data,
        "platform PlatformApprovalChangedEvent JSON did not match PlatformApprovalChangedEvent",
    )?;
    let changed_at = ms_to_naive(ev.changed_at, checkpoint_timestamp_ms);

    let now = common::chain_time_from_ms(common::chain_timestamp_ms(
        Some(ev.changed_at as i64),
        checkpoint_timestamp_ms,
    ))
    .naive_utc();
    let platform_event = NewPlatformEvent {
        event_type: "ApprovalChanged".to_string(),
        platform_id: ev.platform_id.clone(),
        event_data: data.clone(),
        event_id: Some(event_id.to_string()),
        created_at: now,
        reasoning: ev.reasoning,
    };

    Some(vec![
        SocialEventRow::PlatformApprovalChange {
            platform_id: ev.platform_id,
            is_approved: ev.is_approved,
            approved_by: ev.approved_by,
            changed_at,
        },
        SocialEventRow::PlatformEvent(platform_event),
    ])
}

fn process_platform_developer_changed_event(
    data: &serde_json::Value,
    event_id: &str,
    checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    let ev: PlatformDeveloperChangedEvent = common::deserialize_social_event_json(
        "platform",
        "PlatformDeveloperChangedEvent",
        event_id,
        data,
        "platform PlatformDeveloperChangedEvent JSON did not match PlatformDeveloperChangedEvent",
    )?;
    let changed_at = ms_to_naive(ev.changed_at, checkpoint_timestamp_ms);
    Some(vec![
        SocialEventRow::PlatformDeveloperChange {
            platform_id: ev.platform_id.clone(),
            new_developer: ev.new_developer,
            changed_at,
        },
        SocialEventRow::PlatformEvent(NewPlatformEvent {
            event_type: "DeveloperChanged".to_string(),
            platform_id: ev.platform_id,
            event_data: data.clone(),
            event_id: Some(event_id.to_string()),
            created_at: changed_at,
            reasoning: None,
        }),
    ])
}

fn process_moderator_permissions_granted_event(
    data: &serde_json::Value,
    event_id: &str,
    checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    let ev: ModeratorPermissionsGrantedEvent = common::deserialize_social_event_json(
        "platform",
        "ModeratorPermissionsGrantedEvent",
        event_id,
        data,
        "platform ModeratorPermissionsGrantedEvent JSON did not match ModeratorPermissionsGrantedEvent",
    )?;
    let now = common::chain_time_from_ms(common::chain_timestamp_ms(
        common::json_field_as_i64(data.get("timestamp")),
        checkpoint_timestamp_ms,
    ))
    .naive_utc();
    let mut rows = vec![SocialEventRow::PlatformModerator(NewPlatformModerator {
        platform_id: ev.platform_id.clone(),
        moderator_address: ev.member.clone(),
        added_by: ev.granted_by.clone(),
        created_at: now,
    })];
    let mut valid_permissions = Vec::new();
    for permission in &ev.permissions {
        if let Some(permission_type) = normalize_platform_permission(permission) {
            valid_permissions.push(permission_type.to_string());
            rows.push(SocialEventRow::PlatformModeratorPermissionGrant(
                permission_grant_row(
                    &ev.platform_id,
                    &ev.member,
                    permission_type,
                    &ev.granted_by,
                    now,
                ),
            ));
        } else {
            tracing::warn!(
                event_id,
                permission,
                "skipping unknown platform moderator permission"
            );
        }
    }
    if !valid_permissions.is_empty() {
        rows.push(SocialEventRow::PlatformEvent(NewPlatformEvent {
            event_type: "ModeratorPermissionsGranted".to_string(),
            platform_id: ev.platform_id,
            event_data: data.clone(),
            event_id: Some(event_id.to_string()),
            created_at: now,
            reasoning: None,
        }));
    }
    Some(rows)
}

fn process_moderator_permissions_revoked_event(
    data: &serde_json::Value,
    event_id: &str,
    checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    let ev: ModeratorPermissionsRevokedEvent = common::deserialize_social_event_json(
        "platform",
        "ModeratorPermissionsRevokedEvent",
        event_id,
        data,
        "platform ModeratorPermissionsRevokedEvent JSON did not match ModeratorPermissionsRevokedEvent",
    )?;
    let now = common::chain_time_from_ms(common::chain_timestamp_ms(
        common::json_field_as_i64(data.get("timestamp")),
        checkpoint_timestamp_ms,
    ))
    .naive_utc();
    let mut rows = Vec::new();
    for permission in &ev.permissions {
        if let Some(permission_type) = normalize_platform_permission(permission) {
            rows.push(SocialEventRow::PlatformModeratorPermissionRevoke {
                platform_id: ev.platform_id.clone(),
                moderator_address: ev.member.clone(),
                permission_type: permission_type.to_string(),
                revoked_at: now,
            });
        } else {
            tracing::warn!(
                event_id,
                permission,
                "skipping unknown platform moderator permission revoke"
            );
        }
    }
    if !rows.is_empty() {
        rows.push(SocialEventRow::PlatformEvent(NewPlatformEvent {
            event_type: "ModeratorPermissionsRevoked".to_string(),
            platform_id: ev.platform_id,
            event_data: data.clone(),
            event_id: Some(event_id.to_string()),
            created_at: now,
            reasoning: None,
        }));
    }
    Some(rows)
}

fn process_moderator_removed_event(
    data: &serde_json::Value,
    event_id: &str,
    checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    let ev: ModeratorRemovedEvent = common::deserialize_social_event_json(
        "platform",
        "ModeratorRemovedEvent",
        event_id,
        data,
        "platform ModeratorRemovedEvent JSON did not match ModeratorRemovedEvent",
    )?;
    let now = common::chain_time_from_ms(common::chain_timestamp_ms(
        common::json_field_as_i64(data.get("timestamp")),
        checkpoint_timestamp_ms,
    ))
    .naive_utc();
    let platform_event = NewPlatformEvent {
        event_type: "ModeratorRemoved".to_string(),
        platform_id: ev.platform_id.clone(),
        event_data: data.clone(),
        event_id: Some(event_id.to_string()),
        created_at: now,
        reasoning: None,
    };
    Some(vec![
        SocialEventRow::PlatformModeratorPermissionRevokeAll {
            platform_id: ev.platform_id.clone(),
            moderator_address: ev.member.clone(),
            revoked_at: now,
        },
        SocialEventRow::PlatformModeratorRemove {
            platform_id: ev.platform_id,
            moderator_address: ev.member,
        },
        SocialEventRow::PlatformEvent(platform_event),
    ])
}

fn process_platform_blocked_profile_event(
    data: &serde_json::Value,
    event_id: &str,
    checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    let ev: PlatformBlockedProfileEvent = common::deserialize_social_event_json(
        "platform",
        "PlatformBlockedProfileEvent",
        event_id,
        data,
        "platform PlatformBlockedProfileEvent JSON did not match PlatformBlockedProfileEvent",
    )?;
    let now = common::chain_time_from_ms(common::chain_timestamp_ms(
        common::json_field_as_i64(data.get("timestamp")),
        checkpoint_timestamp_ms,
    ))
    .naive_utc();

    let blocked = NewPlatformBlockedProfile {
        platform_id: ev.platform_id.clone(),
        wallet_address: ev.profile_id,
        blocked_by: ev.blocked_by,
        created_at: now,
    };

    let platform_event = NewPlatformEvent {
        event_type: "PlatformBlockedProfile".to_string(),
        platform_id: ev.platform_id,
        event_data: data.clone(),
        event_id: Some(event_id.to_string()),
        created_at: now,
        reasoning: None,
    };

    Some(vec![
        SocialEventRow::PlatformBlockedProfile(blocked),
        SocialEventRow::PlatformEvent(platform_event),
    ])
}

fn process_platform_unblocked_profile_event(
    data: &serde_json::Value,
    event_id: &str,
    checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    let ev: PlatformUnblockedProfileEvent = common::deserialize_social_event_json(
        "platform",
        "PlatformUnblockedProfileEvent",
        event_id,
        data,
        "platform PlatformUnblockedProfileEvent JSON did not match PlatformUnblockedProfileEvent",
    )?;
    let now = common::chain_time_from_ms(common::chain_timestamp_ms(
        common::json_field_as_i64(data.get("timestamp")),
        checkpoint_timestamp_ms,
    ))
    .naive_utc();
    let platform_event = NewPlatformEvent {
        event_type: "PlatformUnblockedProfile".to_string(),
        platform_id: ev.platform_id.clone(),
        event_data: data.clone(),
        event_id: Some(event_id.to_string()),
        created_at: now,
        reasoning: None,
    };
    Some(vec![
        SocialEventRow::PlatformEvent(platform_event),
        SocialEventRow::PlatformBlockedProfileRemove {
            platform_id: ev.platform_id,
            wallet_address: ev.profile_id,
        },
    ])
}

fn process_user_joined_platform_event(
    data: &serde_json::Value,
    event_id: &str,
    checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    let ev: UserJoinedPlatformEvent = common::deserialize_social_event_json(
        "platform",
        "UserJoinedPlatformEvent",
        event_id,
        data,
        "platform UserJoinedPlatformEvent JSON did not match UserJoinedPlatformEvent",
    )?;
    let joined_at = ms_to_naive(ev.timestamp, checkpoint_timestamp_ms);
    let platform_id = common::normalize_hex_address(&ev.platform_id);
    let wallet_address = common::normalize_hex_address(&ev.wallet_address);

    let membership = NewPlatformMembership {
        platform_id: platform_id.clone(),
        wallet_address,
        joined_at,
        left_at: None,
        first_joined_at: Some(joined_at),
    };

    let now = common::chain_time_from_ms(common::chain_timestamp_ms(
        Some(ev.timestamp as i64),
        checkpoint_timestamp_ms,
    ))
    .naive_utc();
    let platform_event = NewPlatformEvent {
        event_type: "UserJoinedPlatform".to_string(),
        platform_id,
        event_data: data.clone(),
        event_id: Some(event_id.to_string()),
        created_at: now,
        reasoning: None,
    };

    Some(vec![
        SocialEventRow::PlatformMembership(membership),
        SocialEventRow::PlatformEvent(platform_event),
    ])
}

fn process_user_left_platform_event(
    data: &serde_json::Value,
    event_id: &str,
    checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    let ev: UserLeftPlatformEvent = common::deserialize_social_event_json(
        "platform",
        "UserLeftPlatformEvent",
        event_id,
        data,
        "platform UserLeftPlatformEvent JSON did not match UserLeftPlatformEvent",
    )?;
    let platform_id = common::normalize_hex_address(&ev.platform_id);
    let wallet_address = common::normalize_hex_address(&ev.wallet_address);
    let left_at = ms_to_naive(ev.timestamp, checkpoint_timestamp_ms);
    let now = common::chain_time_from_ms(common::chain_timestamp_ms(
        Some(ev.timestamp as i64),
        checkpoint_timestamp_ms,
    ))
    .naive_utc();
    let platform_event = NewPlatformEvent {
        event_type: "UserLeftPlatform".to_string(),
        platform_id: platform_id.clone(),
        event_data: data.clone(),
        event_id: Some(event_id.to_string()),
        created_at: now,
        reasoning: None,
    };
    // Stamp left_at before audit event so leave persists even if a later statement
    // in the non-transactional commit batch is flaky.
    Some(vec![
        SocialEventRow::PlatformMembershipLeave {
            platform_id,
            wallet_address,
            left_at,
        },
        SocialEventRow::PlatformEvent(platform_event),
    ])
}

fn process_platform_treasury_withdrawal_event(
    data: &serde_json::Value,
    event_id: &str,
    checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    let ev: PlatformTreasuryWithdrawalEvent = common::deserialize_social_event_json(
        "platform",
        "PlatformTreasuryWithdrawalEvent",
        event_id,
        data,
        "platform treasury withdrawal JSON did not match PlatformTreasuryWithdrawalEvent",
    )?;
    let now = common::chain_time_from_ms(common::chain_timestamp_ms(
        Some(ev.timestamp as i64),
        checkpoint_timestamp_ms,
    ))
    .naive_utc();

    let withdrawal = NewPlatformTreasuryWithdrawal {
        platform_id: ev.platform_id.clone(),
        recipient: ev.recipient,
        amount: ev.amount as i64,
        reason_code: ev.reason_code as i16,
        executed_by: ev.executed_by,
        timestamp: ev.timestamp as i64,
        created_at: now,
        event_id: Some(event_id.to_string()),
        coin_type: ev.coin_type.clone(),
    };

    let platform_event = NewPlatformEvent {
        event_type: "PlatformTreasuryWithdrawal".to_string(),
        platform_id: ev.platform_id.clone(),
        event_data: data.clone(),
        event_id: Some(event_id.to_string()),
        created_at: now,
        reasoning: None,
    };

    Some(vec![
        SocialEventRow::PlatformTreasuryWithdrawal(withdrawal),
        SocialEventRow::PlatformTreasuryBalanceDecrement {
            platform_id: ev.platform_id,
            coin_type: ev.coin_type,
            amount: ev.amount as i64,
            withdrawn_at: ev.timestamp as i64,
            updated_at: now,
        },
        SocialEventRow::PlatformEvent(platform_event),
    ])
}

fn process_platform_treasury_funded_event(
    data: &serde_json::Value,
    event_id: &str,
    checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    let ev: PlatformTreasuryFundedEvent = common::deserialize_social_event_json(
        "platform",
        "PlatformTreasuryFundedEvent",
        event_id,
        data,
        "platform treasury funded JSON did not match PlatformTreasuryFundedEvent",
    )?;
    let now = common::chain_time_from_ms(common::chain_timestamp_ms(
        Some(ev.timestamp as i64),
        checkpoint_timestamp_ms,
    ))
    .naive_utc();
    let platform_event = NewPlatformEvent {
        event_type: "PlatformTreasuryFunded".to_string(),
        platform_id: ev.platform_id.clone(),
        event_data: data.clone(),
        event_id: Some(event_id.to_string()),
        created_at: now,
        reasoning: None,
    };
    Some(vec![
        SocialEventRow::PlatformTreasuryBalanceUpsert {
            platform_id: ev.platform_id,
            coin_type: ev.coin_type,
            balance: ev.new_balance as i64,
            funded_at: ev.timestamp as i64,
            updated_at: now,
        },
        SocialEventRow::PlatformEvent(platform_event),
    ])
}

fn process_platform_deleted_event(
    data: &serde_json::Value,
    event_id: &str,
    checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    let ev: PlatformDeletedEvent = common::deserialize_social_event_json(
        "platform",
        "PlatformDeletedEvent",
        event_id,
        data,
        "platform PlatformDeletedEvent JSON did not match PlatformDeletedEvent",
    )?;
    let PlatformDeletedEvent {
        platform_id,
        name,
        developer,
        deleted_by,
        timestamp,
        reasoning,
    } = ev;
    std::mem::drop((name, developer, deleted_by));
    let deleted_at = ms_to_naive(timestamp, checkpoint_timestamp_ms);

    let now = common::chain_time_from_ms(common::chain_timestamp_ms(
        Some(timestamp as i64),
        checkpoint_timestamp_ms,
    ))
    .naive_utc();
    let platform_event = NewPlatformEvent {
        event_type: "PlatformDeleted".to_string(),
        platform_id: platform_id.clone(),
        event_data: data.clone(),
        event_id: Some(event_id.to_string()),
        created_at: now,
        reasoning,
    };

    Some(vec![
        SocialEventRow::PlatformDeleted {
            platform_id,
            deleted_at,
        },
        SocialEventRow::PlatformEvent(platform_event),
    ])
}

#[cfg(test)]
mod platform_deleted_tests {
    use super::handle_platform_event;
    use crate::handlers::common;
    use crate::handlers::SocialEventRow;

    const CK_MS: u64 = 1_700_000_000_000;

    fn naive_from_chain_ms(ms: u64) -> chrono::NaiveDateTime {
        common::chain_time_from_ms(common::chain_timestamp_ms(
            if ms > 0 { Some(ms as i64) } else { None },
            CK_MS,
        ))
        .naive_utc()
    }

    #[test]
    fn platform_deleted_event_json_through_handler() {
        let ts_ms = 1_735_891_200_000u64;
        let json = serde_json::json!({
            "platform_id": "0xabcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789",
            "name": "Removed",
            "developer": "0xbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
            "deleted_by": "0xcccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc",
            "timestamp": ts_ms,
            "reasoning": "cleanup",
        });
        let event_id = "digest:42";
        let rows = handle_platform_event("PlatformDeletedEvent", &json, event_id, CK_MS)
            .expect("handler should recognize PlatformDeletedEvent");
        assert_eq!(rows.len(), 2);

        let SocialEventRow::PlatformDeleted {
            platform_id,
            deleted_at,
        } = &rows[0]
        else {
            panic!("expected PlatformDeleted row first, got {:?}", rows[0]);
        };
        assert_eq!(
            platform_id.as_str(),
            "0xabcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789"
        );
        assert_eq!(deleted_at, &naive_from_chain_ms(ts_ms));

        let SocialEventRow::PlatformEvent(ev) = &rows[1] else {
            panic!("expected PlatformEvent row second, got {:?}", rows[1]);
        };
        assert_eq!(ev.event_type, "PlatformDeleted");
        assert_eq!(ev.event_id.as_deref(), Some(event_id));
        assert_eq!(ev.platform_id.as_str(), platform_id.as_str());
        assert_eq!(ev.reasoning.as_deref(), Some("cleanup"));
        assert_eq!(&ev.event_data, &json);
    }

    #[test]
    fn platform_treasury_funded_event_json_through_handler() {
        let ts_ms = 1_735_891_200_000u64;
        let platform_id = "0xabcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";
        let json = serde_json::json!({
            "platform_id": platform_id,
            "amount": 5_000_000_000u64,
            "funded_by": "0xbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
            "new_balance": 5_000_000_000u64,
            "coin_type": "0x2::myso::MYSO",
            "timestamp": ts_ms,
        });
        let event_id = "digest:funded";
        let rows = handle_platform_event("PlatformTreasuryFundedEvent", &json, event_id, CK_MS)
            .expect("handler should recognize PlatformTreasuryFundedEvent");
        assert_eq!(rows.len(), 2);

        let SocialEventRow::PlatformTreasuryBalanceUpsert {
            platform_id: upsert_id,
            coin_type,
            balance,
            funded_at,
            ..
        } = &rows[0]
        else {
            panic!(
                "expected PlatformTreasuryBalanceUpsert row first, got {:?}",
                rows[0]
            );
        };
        assert_eq!(upsert_id.as_str(), platform_id);
        assert_eq!(coin_type.as_str(), "0x2::myso::MYSO");
        assert_eq!(*balance, 5_000_000_000);
        assert_eq!(*funded_at, ts_ms as i64);

        let SocialEventRow::PlatformEvent(ev) = &rows[1] else {
            panic!("expected PlatformEvent row second, got {:?}", rows[1]);
        };
        assert_eq!(ev.event_type, "PlatformTreasuryFunded");
        assert_eq!(ev.event_id.as_deref(), Some(event_id));
        assert_eq!(ev.platform_id.as_str(), platform_id);
    }

    #[test]
    fn platform_treasury_withdrawal_event_json_through_handler() {
        let ts_ms = 1_735_891_200_000u64;
        let platform_id = "0xabcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";
        let json = serde_json::json!({
            "platform_id": platform_id,
            "recipient": "0xdddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd",
            "amount": 1_000_000_000u64,
            "reason_code": 1u8,
            "executed_by": "0xcccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc",
            "coin_type": "0x2::myso::MYSO",
            "timestamp": ts_ms,
        });
        let event_id = "digest:withdraw";
        let rows = handle_platform_event("PlatformTreasuryWithdrawalEvent", &json, event_id, CK_MS)
            .expect("handler should recognize PlatformTreasuryWithdrawalEvent");
        assert_eq!(rows.len(), 3);

        let SocialEventRow::PlatformTreasuryWithdrawal(w) = &rows[0] else {
            panic!(
                "expected PlatformTreasuryWithdrawal row first, got {:?}",
                rows[0]
            );
        };
        assert_eq!(w.platform_id.as_str(), platform_id);
        assert_eq!(w.amount, 1_000_000_000);
        assert_eq!(w.reason_code, 1);

        let SocialEventRow::PlatformTreasuryBalanceDecrement {
            platform_id: dec_id,
            amount,
            withdrawn_at,
            ..
        } = &rows[1]
        else {
            panic!(
                "expected PlatformTreasuryBalanceDecrement row second, got {:?}",
                rows[1]
            );
        };
        assert_eq!(dec_id.as_str(), platform_id);
        assert_eq!(*amount, 1_000_000_000);
        assert_eq!(*withdrawn_at, ts_ms as i64);

        let SocialEventRow::PlatformEvent(ev) = &rows[2] else {
            panic!("expected PlatformEvent row third, got {:?}", rows[2]);
        };
        assert_eq!(ev.event_type, "PlatformTreasuryWithdrawal");
        assert_eq!(ev.event_id.as_deref(), Some(event_id));
    }

    #[test]
    fn user_left_platform_event_json_through_handler() {
        let ts_ms = 1_735_891_200_000u64;
        let platform_id = "0xabcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";
        let wallet_address = "0xbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        // Shape matches BCS → JSON in events.rs (`timestamp`, not `_timestamp`).
        let json = serde_json::json!({
            "wallet_address": wallet_address,
            "platform_id": platform_id,
            "timestamp": ts_ms,
        });
        let event_id = "digest:leave";
        let rows = handle_platform_event("UserLeftPlatformEvent", &json, event_id, CK_MS)
            .expect("handler should recognize UserLeftPlatformEvent");
        assert_eq!(rows.len(), 2);

        let SocialEventRow::PlatformMembershipLeave {
            platform_id: leave_platform_id,
            wallet_address: leave_wallet,
            left_at,
        } = &rows[0]
        else {
            panic!(
                "expected PlatformMembershipLeave row first, got {:?}",
                rows[0]
            );
        };
        assert_eq!(leave_platform_id.as_str(), platform_id);
        assert_eq!(leave_wallet.as_str(), wallet_address);
        assert_eq!(*left_at, naive_from_chain_ms(ts_ms));

        let SocialEventRow::PlatformEvent(ev) = &rows[1] else {
            panic!("expected PlatformEvent row second, got {:?}", rows[1]);
        };
        assert_eq!(ev.event_type, "UserLeftPlatform");
        assert_eq!(ev.event_id.as_deref(), Some(event_id));
        assert_eq!(ev.platform_id.as_str(), platform_id);
        assert_eq!(&ev.event_data, &json);
    }

    #[test]
    fn user_joined_platform_event_json_through_handler() {
        let ts_ms = 1_735_891_200_000u64;
        let platform_id = "0xabcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";
        let wallet_address = "0xbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        let json = serde_json::json!({
            "wallet_address": wallet_address,
            "platform_id": platform_id,
            "timestamp": ts_ms,
        });
        let event_id = "digest:join";
        let rows = handle_platform_event("UserJoinedPlatformEvent", &json, event_id, CK_MS)
            .expect("handler should recognize UserJoinedPlatformEvent");
        assert_eq!(rows.len(), 2);

        let SocialEventRow::PlatformMembership(m) = &rows[0] else {
            panic!("expected PlatformMembership row first, got {:?}", rows[0]);
        };
        assert_eq!(m.platform_id.as_str(), platform_id);
        assert_eq!(m.wallet_address.as_str(), wallet_address);
        assert_eq!(m.joined_at, naive_from_chain_ms(ts_ms));
        assert!(m.left_at.is_none());

        let SocialEventRow::PlatformEvent(ev) = &rows[1] else {
            panic!("expected PlatformEvent row second, got {:?}", rows[1]);
        };
        assert_eq!(ev.event_type, "UserJoinedPlatform");
        assert_eq!(ev.event_id.as_deref(), Some(event_id));
    }

    #[test]
    fn moderator_permissions_revoked_event_json_through_handler() {
        let platform_id = "0xabcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";
        let member = "0xcccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
        let revoked_by = "0xdddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";
        let permission = "PlatformBlockAdmin";
        // Shape matches BCS → JSON in events.rs (`revoked_by`, not `_revoked_by`).
        let json = serde_json::json!({
            "platform_id": platform_id,
            "moderators_group_id": "0x1111111111111111111111111111111111111111111111111111111111111111",
            "member": member,
            "permissions": [permission],
            "revoked_by": revoked_by,
        });
        let event_id = "digest:mod-revoke";
        let rows =
            handle_platform_event("ModeratorPermissionsRevokedEvent", &json, event_id, CK_MS)
                .expect("handler should recognize ModeratorPermissionsRevokedEvent");
        assert_eq!(rows.len(), 2);

        let SocialEventRow::PlatformModeratorPermissionRevoke {
            platform_id: revoke_platform_id,
            moderator_address,
            permission_type,
            ..
        } = &rows[0]
        else {
            panic!(
                "expected PlatformModeratorPermissionRevoke row first, got {:?}",
                rows[0]
            );
        };
        assert_eq!(revoke_platform_id.as_str(), platform_id);
        assert_eq!(moderator_address.as_str(), member);
        assert_eq!(permission_type.as_str(), permission);

        let SocialEventRow::PlatformEvent(ev) = &rows[1] else {
            panic!("expected PlatformEvent row second, got {:?}", rows[1]);
        };
        assert_eq!(ev.event_type, "ModeratorPermissionsRevoked");
        assert_eq!(ev.event_id.as_deref(), Some(event_id));
        assert_eq!(ev.platform_id.as_str(), platform_id);
    }

    #[test]
    fn moderator_removed_event_json_through_handler() {
        let platform_id = "0xabcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";
        let member = "0xcccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
        let removed_by = "0xdddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";
        // Shape matches BCS → JSON in events.rs (`removed_by`, not `_removed_by`).
        let json = serde_json::json!({
            "platform_id": platform_id,
            "moderators_group_id": "0x1111111111111111111111111111111111111111111111111111111111111111",
            "member": member,
            "removed_by": removed_by,
        });
        let event_id = "digest:mod-remove";
        let rows = handle_platform_event("ModeratorRemovedEvent", &json, event_id, CK_MS)
            .expect("handler should recognize ModeratorRemovedEvent");
        assert_eq!(rows.len(), 3);

        let SocialEventRow::PlatformModeratorPermissionRevokeAll {
            platform_id: revoke_platform_id,
            moderator_address: revoke_mod,
            ..
        } = &rows[0]
        else {
            panic!(
                "expected PlatformModeratorPermissionRevokeAll row first, got {:?}",
                rows[0]
            );
        };
        assert_eq!(revoke_platform_id.as_str(), platform_id);
        assert_eq!(revoke_mod.as_str(), member);

        let SocialEventRow::PlatformModeratorRemove {
            platform_id: remove_platform_id,
            moderator_address: remove_mod,
        } = &rows[1]
        else {
            panic!(
                "expected PlatformModeratorRemove row second, got {:?}",
                rows[1]
            );
        };
        assert_eq!(remove_platform_id.as_str(), platform_id);
        assert_eq!(remove_mod.as_str(), member);

        let SocialEventRow::PlatformEvent(ev) = &rows[2] else {
            panic!("expected PlatformEvent row third, got {:?}", rows[2]);
        };
        assert_eq!(ev.event_type, "ModeratorRemoved");
        assert_eq!(ev.event_id.as_deref(), Some(event_id));
        assert_eq!(ev.platform_id.as_str(), platform_id);
    }

    #[test]
    fn platform_unblocked_profile_event_json_through_handler() {
        let platform_id = "0xabcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";
        let profile_id = "0xeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
        let unblocked_by = "0xdddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";
        // Shape uses `unblocked_by` (not `_unblocked_by`) so the orphaned path cannot regress.
        let json = serde_json::json!({
            "platform_id": platform_id,
            "profile_id": profile_id,
            "unblocked_by": unblocked_by,
        });
        let event_id = "digest:platform-unblock";
        let rows = handle_platform_event("PlatformUnblockedProfileEvent", &json, event_id, CK_MS)
            .expect("handler should recognize PlatformUnblockedProfileEvent");
        assert_eq!(rows.len(), 2);

        let SocialEventRow::PlatformEvent(ev) = &rows[0] else {
            panic!("expected PlatformEvent row first, got {:?}", rows[0]);
        };
        assert_eq!(ev.event_type, "PlatformUnblockedProfile");
        assert_eq!(ev.event_id.as_deref(), Some(event_id));
        assert_eq!(ev.platform_id.as_str(), platform_id);

        let SocialEventRow::PlatformBlockedProfileRemove {
            platform_id: remove_platform_id,
            wallet_address,
        } = &rows[1]
        else {
            panic!(
                "expected PlatformBlockedProfileRemove row second, got {:?}",
                rows[1]
            );
        };
        assert_eq!(remove_platform_id.as_str(), platform_id);
        assert_eq!(wallet_address.as_str(), profile_id);
    }
}

#[cfg(test)]
mod ecosystem_badge_tests {
    use super::handle_platform_event;
    use crate::handlers::events::{
        parse_event_contents, BcsEcosystemBadgeBurnedEvent, BcsEcosystemBadgeMintedEvent,
        BcsMoveObjectId,
    };
    use crate::handlers::SocialEventRow;
    use move_core_types::account_address::AccountAddress;

    const CK_MS: u64 = 1_700_000_000_000;

    fn addr(hex: &str) -> AccountAddress {
        AccountAddress::from_hex_literal(hex).unwrap()
    }

    #[test]
    fn minted_verified_x_bcs_to_wallet_badge_and_x_username() {
        let ev = BcsEcosystemBadgeMintedEvent {
            badge_object_id: BcsMoveObjectId::from_address(addr("0xb1")),
            owner: addr("0xa1"),
            badge_id: "ecosystem_badge_verified_x_account".to_string(),
            name: "verified_x_account".to_string(),
            description: "Verified X".to_string(),
            media_url: "https://m".to_string(),
            icon_url: "https://i".to_string(),
            badge_type: 1,
            subject: Some("alice".to_string()),
            issued_by: addr("0xad"),
            issued_at: 42,
        };
        let json = parse_event_contents(
            "platform",
            "EcosystemBadgeMintedEvent",
            &bcs::to_bytes(&ev).unwrap(),
        )
        .expect("parse");
        let rows =
            handle_platform_event("EcosystemBadgeMintedEvent", &json, "tx:1", CK_MS).expect("rows");
        assert_eq!(rows.len(), 2);
        match &rows[0] {
            SocialEventRow::ProfileBadge(b) => {
                assert_eq!(b.badge_kind, "ecosystem");
                assert!(b.profile_id.is_none());
                assert!(b.wallet_address.as_deref().unwrap().ends_with("a1"));
                assert!(b.badge_object_id.as_deref().unwrap().ends_with("b1"));
                assert_eq!(b.badge_subject.as_deref(), Some("alice"));
                assert_eq!(b.badge_id, "ecosystem_badge_verified_x_account");
            }
            _ => panic!("expected ProfileBadge"),
        }
        match &rows[1] {
            SocialEventRow::WalletXUsernameUpdate { x_username, .. } => {
                assert_eq!(x_username.as_deref(), Some("alice"));
            }
            _ => panic!("expected WalletXUsernameUpdate"),
        }
    }

    #[test]
    fn minted_plain_badge_has_no_x_username_row() {
        let ev = BcsEcosystemBadgeMintedEvent {
            badge_object_id: BcsMoveObjectId::from_address(addr("0xb2")),
            owner: addr("0xa1"),
            badge_id: "ecosystem_badge_early_adopter".to_string(),
            name: "early_adopter".to_string(),
            description: String::new(),
            media_url: "https://m".to_string(),
            icon_url: "https://i".to_string(),
            badge_type: 2,
            subject: None,
            issued_by: addr("0xad"),
            issued_at: 42,
        };
        let json = parse_event_contents(
            "platform",
            "EcosystemBadgeMintedEvent",
            &bcs::to_bytes(&ev).unwrap(),
        )
        .expect("parse");
        let rows =
            handle_platform_event("EcosystemBadgeMintedEvent", &json, "tx:2", CK_MS).expect("rows");
        assert_eq!(rows.len(), 1);
    }

    #[test]
    fn burned_verified_x_revokes_by_object_and_clears_x_username() {
        let ev = BcsEcosystemBadgeBurnedEvent {
            badge_object_id: BcsMoveObjectId::from_address(addr("0xb1")),
            owner: addr("0xa1"),
            badge_id: "ecosystem_badge_verified_x_account".to_string(),
            subject: Some("alice".to_string()),
            burned_at: 99,
        };
        let json = parse_event_contents(
            "platform",
            "EcosystemBadgeBurnedEvent",
            &bcs::to_bytes(&ev).unwrap(),
        )
        .expect("parse");
        let rows =
            handle_platform_event("EcosystemBadgeBurnedEvent", &json, "tx:3", CK_MS).expect("rows");
        assert_eq!(rows.len(), 2);
        match &rows[0] {
            SocialEventRow::EcosystemBadgeBurn {
                badge_object_id,
                burned_at,
                ..
            } => {
                assert!(badge_object_id.ends_with("b1"));
                assert_eq!(*burned_at, 99);
            }
            _ => panic!("expected EcosystemBadgeBurn"),
        }
        assert!(matches!(
            &rows[1],
            SocialEventRow::WalletXUsernameUpdate {
                x_username: None,
                ..
            }
        ));
    }
}
