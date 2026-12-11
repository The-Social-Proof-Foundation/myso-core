// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

//! Platform pipeline: indexes platform module events.

use std::sync::Arc;

use anyhow::Result;
use async_trait::async_trait;
use diesel::sql_types::{BigInt, Nullable, Text};
use diesel::{sql_query, ExpressionMethods};
use diesel_async::RunQueryDsl;
use myso_indexer_alt_framework::pipeline::Processor;
use myso_indexer_alt_framework::postgres::handler::Handler;
use myso_indexer_alt_framework::postgres::Connection;
use myso_indexer_alt_framework::types::full_checkpoint_content::Checkpoint;
use myso_indexer_alt_framework::FieldCount;
use myso_indexer_alt_social_schema::models::{
    NewPlatform, NewPlatformBlockedProfile, NewPlatformConfig, NewPlatformEvent,
    NewPlatformMembership, NewPlatformModerator, NewPlatformModeratorPermission,
    NewPlatformTreasuryCoinBalance, NewPlatformTreasuryWithdrawal, NewProfileBadge,
    NewWalletBadgeSelection,
};
use myso_indexer_alt_social_schema::schema::{
    platform_blocked_profiles, platform_config, platform_events, platform_memberships,
    platform_moderator_permissions, platform_moderators, platform_treasury_coin_balances,
    platform_treasury_withdrawals, platforms, profile_badges, profiles,
};

use super::common;
use super::events;
use super::platform;

const PLATFORM_MODULES: &[&str] = &["platform"];

#[derive(Debug, Clone)]
pub enum PlatformRow {
    Platform(Box<NewPlatform>),
    PlatformConfig(NewPlatformConfig),
    PlatformUpdate {
        platform_id: String,
        name: String,
        tagline: String,
        description: Option<String>,
        logo: Option<String>,
        terms_of_service: Option<String>,
        privacy_policy: Option<String>,
        platform_names: Option<serde_json::Value>,
        links: Option<serde_json::Value>,
        cover_photo: Option<String>,
        media_previews: Option<serde_json::Value>,
        redirect_uri: Option<String>,
        status: i16,
        release_date: Option<String>,
        shutdown_date: Option<String>,
        updated_at: chrono::NaiveDateTime,
        primary_category: String,
        secondary_category: Option<String>,
    },
    PlatformApprovalChange {
        platform_id: String,
        is_approved: bool,
        approved_by: String,
        changed_at: chrono::NaiveDateTime,
    },
    PlatformDeveloperChange {
        platform_id: String,
        new_developer: String,
        changed_at: chrono::NaiveDateTime,
    },
    PlatformModerator(NewPlatformModerator),
    PlatformModeratorRemove {
        platform_id: String,
        moderator_address: String,
    },
    PlatformModeratorPermissionGrant(NewPlatformModeratorPermission),
    PlatformModeratorPermissionRevoke {
        platform_id: String,
        moderator_address: String,
        permission_type: String,
        revoked_at: chrono::NaiveDateTime,
    },
    PlatformModeratorPermissionRevokeAll {
        platform_id: String,
        moderator_address: String,
        revoked_at: chrono::NaiveDateTime,
    },
    PlatformBlockedProfile(NewPlatformBlockedProfile),
    PlatformBlockedProfileRemove {
        platform_id: String,
        wallet_address: String,
    },
    PlatformMembership(NewPlatformMembership),
    PlatformMembershipLeave {
        platform_id: String,
        wallet_address: String,
        left_at: chrono::NaiveDateTime,
    },
    PlatformTreasuryWithdrawal(NewPlatformTreasuryWithdrawal),
    PlatformTreasuryBalanceUpsert {
        platform_id: String,
        coin_type: String,
        balance: i64,
        funded_at: i64,
        updated_at: chrono::NaiveDateTime,
    },
    PlatformTreasuryBalanceDecrement {
        platform_id: String,
        coin_type: String,
        amount: i64,
        withdrawn_at: i64,
        updated_at: chrono::NaiveDateTime,
    },
    PlatformEvent(NewPlatformEvent),
    PlatformDeleted {
        platform_id: String,
        deleted_at: chrono::NaiveDateTime,
    },
    ProfileBadge(NewProfileBadge),
    ProfileBadgeWalletRevoke {
        wallet_address: String,
        badge_id: String,
        revoked_at: i64,
        revoked_by: String,
    },
    PlatformBadgeExtend {
        wallet_address: String,
        badge_id: String,
        expires_at: Option<i64>,
    },
    WalletBadgeSelection(NewWalletBadgeSelection),
    WalletEcosystemBadgeSelection {
        wallet_address: String,
        ecosystem_badge_id: Option<String>,
        ecosystem_selected_at: i64,
    },
    EcosystemBadgeBurn {
        badge_object_id: String,
        burned_at: i64,
        owner_address: String,
    },
    WalletXUsernameUpdate {
        owner_address: String,
        x_username: Option<String>,
    },
}

impl PlatformRow {
    fn from_social(row: crate::handlers::SocialEventRow) -> Option<Self> {
        match row {
            crate::handlers::SocialEventRow::Platform(p) => Some(PlatformRow::Platform(p)),
            crate::handlers::SocialEventRow::PlatformConfig(c) => {
                Some(PlatformRow::PlatformConfig(c))
            }
            crate::handlers::SocialEventRow::PlatformUpdate {
                platform_id,
                name,
                tagline,
                description,
                logo,
                terms_of_service,
                privacy_policy,
                platform_names,
                links,
                cover_photo,
                media_previews,
                redirect_uri,
                status,
                release_date,
                shutdown_date,
                updated_at,
                primary_category,
                secondary_category,
            } => Some(PlatformRow::PlatformUpdate {
                platform_id,
                name,
                tagline,
                description,
                logo,
                terms_of_service,
                privacy_policy,
                platform_names,
                links,
                cover_photo,
                media_previews,
                redirect_uri,
                status,
                release_date,
                shutdown_date,
                updated_at,
                primary_category,
                secondary_category,
            }),
            crate::handlers::SocialEventRow::PlatformApprovalChange {
                platform_id,
                is_approved,
                approved_by,
                changed_at,
            } => Some(PlatformRow::PlatformApprovalChange {
                platform_id,
                is_approved,
                approved_by,
                changed_at,
            }),
            crate::handlers::SocialEventRow::PlatformDeveloperChange {
                platform_id,
                new_developer,
                changed_at,
            } => Some(PlatformRow::PlatformDeveloperChange {
                platform_id,
                new_developer,
                changed_at,
            }),
            crate::handlers::SocialEventRow::PlatformModerator(m) => {
                Some(PlatformRow::PlatformModerator(m))
            }
            crate::handlers::SocialEventRow::PlatformModeratorRemove {
                platform_id,
                moderator_address,
            } => Some(PlatformRow::PlatformModeratorRemove {
                platform_id,
                moderator_address,
            }),
            crate::handlers::SocialEventRow::PlatformModeratorPermissionGrant(p) => {
                Some(PlatformRow::PlatformModeratorPermissionGrant(p))
            }
            crate::handlers::SocialEventRow::PlatformModeratorPermissionRevoke {
                platform_id,
                moderator_address,
                permission_type,
                revoked_at,
            } => Some(PlatformRow::PlatformModeratorPermissionRevoke {
                platform_id,
                moderator_address,
                permission_type,
                revoked_at,
            }),
            crate::handlers::SocialEventRow::PlatformModeratorPermissionRevokeAll {
                platform_id,
                moderator_address,
                revoked_at,
            } => Some(PlatformRow::PlatformModeratorPermissionRevokeAll {
                platform_id,
                moderator_address,
                revoked_at,
            }),
            crate::handlers::SocialEventRow::PlatformBlockedProfile(b) => {
                Some(PlatformRow::PlatformBlockedProfile(b))
            }
            crate::handlers::SocialEventRow::PlatformBlockedProfileRemove {
                platform_id,
                wallet_address,
            } => Some(PlatformRow::PlatformBlockedProfileRemove {
                platform_id,
                wallet_address,
            }),
            crate::handlers::SocialEventRow::PlatformMembership(m) => {
                Some(PlatformRow::PlatformMembership(m))
            }
            crate::handlers::SocialEventRow::PlatformMembershipLeave {
                platform_id,
                wallet_address,
                left_at,
            } => Some(PlatformRow::PlatformMembershipLeave {
                platform_id,
                wallet_address,
                left_at,
            }),
            crate::handlers::SocialEventRow::PlatformTreasuryWithdrawal(a) => {
                Some(PlatformRow::PlatformTreasuryWithdrawal(a))
            }
            crate::handlers::SocialEventRow::PlatformTreasuryBalanceUpsert {
                platform_id,
                coin_type,
                balance,
                funded_at,
                updated_at,
            } => Some(PlatformRow::PlatformTreasuryBalanceUpsert {
                platform_id,
                coin_type,
                balance,
                funded_at,
                updated_at,
            }),
            crate::handlers::SocialEventRow::PlatformTreasuryBalanceDecrement {
                platform_id,
                coin_type,
                amount,
                withdrawn_at,
                updated_at,
            } => Some(PlatformRow::PlatformTreasuryBalanceDecrement {
                platform_id,
                coin_type,
                amount,
                withdrawn_at,
                updated_at,
            }),
            crate::handlers::SocialEventRow::PlatformEvent(e) => {
                Some(PlatformRow::PlatformEvent(e))
            }
            crate::handlers::SocialEventRow::PlatformDeleted {
                platform_id,
                deleted_at,
            } => Some(PlatformRow::PlatformDeleted {
                platform_id,
                deleted_at,
            }),
            crate::handlers::SocialEventRow::ProfileBadge(b) => Some(PlatformRow::ProfileBadge(b)),
            crate::handlers::SocialEventRow::EcosystemBadgeBurn {
                badge_object_id,
                burned_at,
                owner_address,
            } => Some(PlatformRow::EcosystemBadgeBurn {
                badge_object_id,
                burned_at,
                owner_address,
            }),
            crate::handlers::SocialEventRow::WalletXUsernameUpdate {
                owner_address,
                x_username,
            } => Some(PlatformRow::WalletXUsernameUpdate {
                owner_address,
                x_username,
            }),
            crate::handlers::SocialEventRow::ProfileBadgeWalletRevoke {
                wallet_address,
                badge_id,
                revoked_at,
                revoked_by,
            } => Some(PlatformRow::ProfileBadgeWalletRevoke {
                wallet_address,
                badge_id,
                revoked_at,
                revoked_by,
            }),
            crate::handlers::SocialEventRow::PlatformBadgeExtend {
                wallet_address,
                badge_id,
                expires_at,
            } => Some(PlatformRow::PlatformBadgeExtend {
                wallet_address,
                badge_id,
                expires_at,
            }),
            crate::handlers::SocialEventRow::WalletBadgeSelection(s) => {
                Some(PlatformRow::WalletBadgeSelection(s))
            }
            crate::handlers::SocialEventRow::WalletEcosystemBadgeSelection {
                wallet_address,
                ecosystem_badge_id,
                ecosystem_selected_at,
            } => Some(PlatformRow::WalletEcosystemBadgeSelection {
                wallet_address,
                ecosystem_badge_id,
                ecosystem_selected_at,
            }),
            _ => None,
        }
    }
}

impl FieldCount for PlatformRow {
    const FIELD_COUNT: usize = 28;
}

pub struct PlatformHandler;

#[async_trait]
impl Processor for PlatformHandler {
    const NAME: &'static str = "platform";

    type Value = PlatformRow;

    async fn process(&self, checkpoint: &Arc<Checkpoint>) -> Result<Vec<Self::Value>> {
        let checkpoint_timestamp_ms = checkpoint.summary.timestamp_ms;
        let mut values = Vec::new();
        for tx in &checkpoint.transactions {
            let tx_digest = tx.transaction.digest().to_string();
            let Some(events) = &tx.events else {
                continue;
            };
            for (event_seq, ev) in events.data.iter().enumerate() {
                if !common::is_social_package_event(&ev.package_id, &ev.type_.address) {
                    continue;
                }
                let module = ev.type_.module.as_str();
                if !PLATFORM_MODULES.contains(&module) {
                    continue;
                }
                let event_name = ev.type_.name.as_str();
                let event_id = format!("{}:{}", tx_digest, event_seq);
                let event_data =
                    match events::parse_event_contents(module, event_name, &ev.contents) {
                        Ok(v) => v,
                        Err(e) => {
                            tracing::warn!(
                                %event_id,
                                %module,
                                %event_name,
                                error = %e,
                                "platform handler skipped event due to parse failure"
                            );
                            continue;
                        }
                    };
                if let Some(rows) = platform::handle_platform_event(
                    event_name,
                    &event_data,
                    &event_id,
                    checkpoint_timestamp_ms,
                ) {
                    for row in rows {
                        if let Some(r) = PlatformRow::from_social(row) {
                            values.push(r);
                        }
                    }
                }
            }
        }
        Ok(values)
    }
}

#[async_trait]
impl Handler for PlatformHandler {
    async fn commit<'a>(values: &[Self::Value], conn: &mut Connection<'a>) -> Result<usize> {
        let mut total = 0;
        for row in values {
            match row {
                PlatformRow::PlatformConfig(c) => {
                    total += diesel::insert_into(platform_config::table)
                        .values(c)
                        .execute(conn)
                        .await?;
                }
                PlatformRow::Platform(p) => {
                    total += diesel::insert_into(platforms::table)
                        .values(&**p)
                        .on_conflict(platforms::platform_id)
                        .do_nothing()
                        .execute(conn)
                        .await?;
                }
                PlatformRow::PlatformUpdate {
                    platform_id,
                    name,
                    tagline,
                    description,
                    logo,
                    terms_of_service,
                    privacy_policy,
                    platform_names,
                    links,
                    cover_photo,
                    media_previews,
                    redirect_uri,
                    status,
                    release_date,
                    shutdown_date,
                    updated_at,
                    primary_category,
                    secondary_category,
                } => {
                    total += diesel::update(platforms::table)
                        .filter(platforms::platform_id.eq(platform_id))
                        .set((
                            platforms::name.eq(name),
                            platforms::tagline.eq(tagline),
                            platforms::description.eq(description),
                            platforms::logo.eq(logo),
                            platforms::terms_of_service.eq(terms_of_service),
                            platforms::privacy_policy.eq(privacy_policy),
                            platforms::platform_names.eq(platform_names),
                            platforms::links.eq(links),
                            platforms::cover_photo.eq(cover_photo),
                            platforms::media_previews.eq(media_previews),
                            platforms::redirect_uri.eq(redirect_uri),
                            platforms::status.eq(status),
                            platforms::release_date.eq(release_date),
                            platforms::shutdown_date.eq(shutdown_date),
                            platforms::updated_at.eq(updated_at),
                            platforms::primary_category.eq(primary_category),
                            platforms::secondary_category.eq(secondary_category),
                        ))
                        .execute(conn)
                        .await?;
                }
                PlatformRow::PlatformApprovalChange {
                    platform_id,
                    is_approved,
                    approved_by,
                    changed_at,
                } => {
                    total += diesel::update(platforms::table)
                        .filter(platforms::platform_id.eq(platform_id))
                        .set((
                            platforms::is_approved.eq(is_approved),
                            platforms::approval_changed_at.eq(Some(changed_at)),
                            platforms::approved_by.eq(Some(approved_by)),
                            platforms::updated_at.eq(changed_at),
                        ))
                        .execute(conn)
                        .await?;
                }
                PlatformRow::PlatformDeveloperChange {
                    platform_id,
                    new_developer,
                    changed_at,
                } => {
                    total += diesel::update(platforms::table)
                        .filter(platforms::platform_id.eq(platform_id))
                        .set((
                            platforms::developer_address.eq(new_developer),
                            platforms::updated_at.eq(changed_at),
                        ))
                        .execute(conn)
                        .await?;
                }
                PlatformRow::PlatformModerator(m) => {
                    total += diesel::insert_into(platform_moderators::table)
                        .values(m)
                        .on_conflict((
                            platform_moderators::platform_id,
                            platform_moderators::moderator_address,
                        ))
                        .do_nothing()
                        .execute(conn)
                        .await?;
                }
                PlatformRow::PlatformModeratorRemove {
                    platform_id,
                    moderator_address,
                } => {
                    let affected = diesel::delete(platform_moderators::table)
                        .filter(platform_moderators::platform_id.eq(platform_id))
                        .filter(platform_moderators::moderator_address.eq(moderator_address))
                        .execute(conn)
                        .await?;
                    if affected == 0 {
                        tracing::warn!(
                            platform_id = %platform_id,
                            moderator_address = %moderator_address,
                            "ModeratorRemoved indexed but no platform_moderators row matched (already removed or id mismatch)"
                        );
                    }
                    total += affected;
                }
                PlatformRow::PlatformModeratorPermissionGrant(p) => {
                    total += diesel::insert_into(platform_moderator_permissions::table)
                        .values(p)
                        .on_conflict((
                            platform_moderator_permissions::platform_id,
                            platform_moderator_permissions::moderator_address,
                            platform_moderator_permissions::permission_type,
                        ))
                        .do_update()
                        .set((
                            platform_moderator_permissions::revoked_at
                                .eq(None::<chrono::NaiveDateTime>),
                            platform_moderator_permissions::granted_by.eq(
                                diesel::upsert::excluded(
                                    platform_moderator_permissions::granted_by,
                                ),
                            ),
                            platform_moderator_permissions::granted_at.eq(
                                diesel::upsert::excluded(
                                    platform_moderator_permissions::granted_at,
                                ),
                            ),
                        ))
                        .execute(conn)
                        .await?;
                }
                PlatformRow::PlatformModeratorPermissionRevoke {
                    platform_id,
                    moderator_address,
                    permission_type,
                    revoked_at,
                } => {
                    let affected = diesel::update(platform_moderator_permissions::table)
                        .filter(platform_moderator_permissions::platform_id.eq(platform_id))
                        .filter(
                            platform_moderator_permissions::moderator_address.eq(moderator_address),
                        )
                        .filter(platform_moderator_permissions::permission_type.eq(permission_type))
                        .filter(platform_moderator_permissions::revoked_at.is_null())
                        .set(platform_moderator_permissions::revoked_at.eq(revoked_at))
                        .execute(conn)
                        .await?;
                    if affected == 0 {
                        tracing::warn!(
                            platform_id = %platform_id,
                            moderator_address = %moderator_address,
                            permission_type = %permission_type,
                            "ModeratorPermissionsRevoked indexed but no active permission row matched (already revoked or id mismatch)"
                        );
                    }
                    total += affected;
                }
                PlatformRow::PlatformModeratorPermissionRevokeAll {
                    platform_id,
                    moderator_address,
                    revoked_at,
                } => {
                    let affected = diesel::update(platform_moderator_permissions::table)
                        .filter(platform_moderator_permissions::platform_id.eq(platform_id))
                        .filter(
                            platform_moderator_permissions::moderator_address.eq(moderator_address),
                        )
                        .filter(platform_moderator_permissions::revoked_at.is_null())
                        .set(platform_moderator_permissions::revoked_at.eq(revoked_at))
                        .execute(conn)
                        .await?;
                    if affected == 0 {
                        tracing::warn!(
                            platform_id = %platform_id,
                            moderator_address = %moderator_address,
                            "ModeratorRemoved permission revoke-all indexed but no active permission rows matched (already revoked or id mismatch)"
                        );
                    }
                    total += affected;
                }
                PlatformRow::PlatformBlockedProfile(b) => {
                    total += diesel::insert_into(platform_blocked_profiles::table)
                        .values(b)
                        .on_conflict((
                            platform_blocked_profiles::platform_id,
                            platform_blocked_profiles::wallet_address,
                        ))
                        .do_nothing()
                        .execute(conn)
                        .await?;
                }
                PlatformRow::PlatformBlockedProfileRemove {
                    platform_id,
                    wallet_address,
                } => {
                    let _ = diesel::delete(platform_blocked_profiles::table)
                        .filter(platform_blocked_profiles::platform_id.eq(platform_id))
                        .filter(platform_blocked_profiles::wallet_address.eq(wallet_address))
                        .execute(conn)
                        .await;
                }
                PlatformRow::PlatformMembership(m) => {
                    // Rejoin refreshes joined_at; prior left_at is kept so joined_at > left_at.
                    total += diesel::insert_into(platform_memberships::table)
                        .values(m)
                        .on_conflict((
                            platform_memberships::platform_id,
                            platform_memberships::wallet_address,
                        ))
                        .do_update()
                        .set((
                            platform_memberships::first_joined_at.eq(diesel::dsl::sql::<
                                diesel::sql_types::Nullable<diesel::sql_types::Timestamp>,
                            >(
                                "COALESCE(platform_memberships.first_joined_at, platform_memberships.joined_at)",
                            )),
                            platform_memberships::joined_at
                                .eq(diesel::upsert::excluded(platform_memberships::joined_at)),
                        ))
                        .execute(conn)
                        .await?;
                }
                PlatformRow::PlatformMembershipLeave {
                    platform_id,
                    wallet_address,
                    left_at,
                } => {
                    let affected = diesel::update(platform_memberships::table)
                        .filter(platform_memberships::platform_id.eq(platform_id))
                        .filter(platform_memberships::wallet_address.eq(wallet_address))
                        .set(platform_memberships::left_at.eq(Some(*left_at)))
                        .execute(conn)
                        .await?;
                    if affected == 0 {
                        crate::metrics::SocialMetrics::record_platform_membership_leave_unmatched();
                        tracing::warn!(
                            platform_id = %platform_id,
                            wallet_address = %wallet_address,
                            left_at = %left_at,
                            "UserLeftPlatform indexed but no platform_memberships row matched (never joined or id mismatch)"
                        );
                    }
                    total += affected;
                }
                PlatformRow::PlatformTreasuryWithdrawal(a) => {
                    total += diesel::insert_into(platform_treasury_withdrawals::table)
                        .values(a)
                        .execute(conn)
                        .await?;
                }
                PlatformRow::PlatformTreasuryBalanceUpsert {
                    platform_id,
                    coin_type,
                    balance,
                    funded_at,
                    updated_at,
                } => {
                    let updated_at_utc = updated_at.and_utc();
                    let row = NewPlatformTreasuryCoinBalance {
                        platform_id: platform_id.clone(),
                        coin_type: coin_type.clone(),
                        balance: *balance,
                        last_funded_at: Some(*funded_at),
                        last_withdrawn_at: None,
                        updated_at: updated_at_utc,
                    };
                    total += diesel::insert_into(platform_treasury_coin_balances::table)
                        .values(&row)
                        .on_conflict((
                            platform_treasury_coin_balances::platform_id,
                            platform_treasury_coin_balances::coin_type,
                        ))
                        .do_update()
                        .set((
                            platform_treasury_coin_balances::balance.eq(*balance),
                            platform_treasury_coin_balances::last_funded_at.eq(Some(*funded_at)),
                            platform_treasury_coin_balances::updated_at.eq(updated_at_utc),
                        ))
                        .execute(conn)
                        .await?;
                }
                PlatformRow::PlatformTreasuryBalanceDecrement {
                    platform_id,
                    coin_type,
                    amount,
                    withdrawn_at,
                    updated_at,
                } => {
                    let updated_at_utc = updated_at.and_utc();
                    total += diesel::insert_into(platform_treasury_coin_balances::table)
                        .values(NewPlatformTreasuryCoinBalance {
                            platform_id: platform_id.clone(),
                            coin_type: coin_type.clone(),
                            balance: -amount,
                            last_funded_at: None,
                            last_withdrawn_at: Some(*withdrawn_at),
                            updated_at: updated_at_utc,
                        })
                        .on_conflict((
                            platform_treasury_coin_balances::platform_id,
                            platform_treasury_coin_balances::coin_type,
                        ))
                        .do_update()
                        .set((
                            platform_treasury_coin_balances::balance
                                .eq(platform_treasury_coin_balances::balance - amount),
                            platform_treasury_coin_balances::last_withdrawn_at
                                .eq(Some(*withdrawn_at)),
                            platform_treasury_coin_balances::updated_at.eq(updated_at_utc),
                        ))
                        .execute(conn)
                        .await?;
                }
                PlatformRow::PlatformEvent(e) => {
                    total += diesel::insert_into(platform_events::table)
                        .values(e)
                        .execute(conn)
                        .await?;
                }
                PlatformRow::PlatformDeleted {
                    platform_id,
                    deleted_at,
                } => {
                    let affected = diesel::update(platforms::table)
                        .filter(platforms::platform_id.eq(platform_id))
                        .set((
                            platforms::deleted_at.eq(Some(*deleted_at)),
                            platforms::updated_at.eq(*deleted_at),
                        ))
                        .execute(conn)
                        .await?;
                    if affected == 0 {
                        tracing::warn!(
                            platform_id = %platform_id,
                            "PlatformDeleted indexed but no platforms row matched (missing platform or platform_id mismatch)"
                        );
                    }
                    total += affected;
                }
                PlatformRow::ProfileBadge(badge) => {
                    let _ = sql_query(
                        "UPDATE profile_badges SET revoked = true \
                         WHERE wallet_address = $1 AND badge_id = $2 \
                           AND badge_kind = 'platform' AND revoked = false",
                    )
                    .bind::<Nullable<Text>, _>(badge.wallet_address.as_deref())
                    .bind::<Text, _>(&badge.badge_id)
                    .execute(conn)
                    .await?;
                    total += diesel::insert_into(profile_badges::table)
                        .values(badge)
                        .execute(conn)
                        .await?;
                }
                PlatformRow::ProfileBadgeWalletRevoke {
                    wallet_address,
                    badge_id,
                    revoked_at,
                    revoked_by,
                } => {
                    total += diesel::update(profile_badges::table)
                        .filter(profile_badges::wallet_address.eq(wallet_address))
                        .filter(profile_badges::badge_id.eq(badge_id))
                        .filter(profile_badges::badge_kind.eq("platform"))
                        .filter(profile_badges::revoked.eq(false))
                        .set((
                            profile_badges::revoked.eq(true),
                            profile_badges::revoked_at.eq(Some(*revoked_at)),
                            profile_badges::revoked_by.eq(Some(revoked_by.clone())),
                        ))
                        .execute(conn)
                        .await?;
                }
                PlatformRow::PlatformBadgeExtend {
                    wallet_address,
                    badge_id,
                    expires_at,
                } => {
                    total += diesel::update(profile_badges::table)
                        .filter(profile_badges::wallet_address.eq(wallet_address))
                        .filter(profile_badges::badge_id.eq(badge_id))
                        .filter(profile_badges::badge_kind.eq("platform"))
                        .set((
                            profile_badges::revoked.eq(false),
                            profile_badges::expires_at.eq(*expires_at),
                        ))
                        .execute(conn)
                        .await?;
                }
                PlatformRow::WalletBadgeSelection(sel) => {
                    total += sql_query(
                        "INSERT INTO wallet_badge_selections \
                         (wallet_address, badge_id, selected_at) \
                         VALUES ($1, $2, $3) \
                         ON CONFLICT (wallet_address) DO UPDATE SET \
                           badge_id = EXCLUDED.badge_id, \
                           selected_at = EXCLUDED.selected_at",
                    )
                    .bind::<Text, _>(&sel.wallet_address)
                    .bind::<Nullable<Text>, _>(sel.badge_id.as_deref())
                    .bind::<BigInt, _>(sel.selected_at)
                    .execute(conn)
                    .await?;
                }
                PlatformRow::EcosystemBadgeBurn {
                    badge_object_id,
                    burned_at,
                    owner_address,
                } => {
                    total += diesel::update(profile_badges::table)
                        .filter(profile_badges::badge_object_id.eq(badge_object_id))
                        .filter(profile_badges::badge_kind.eq("ecosystem"))
                        .set((
                            profile_badges::revoked.eq(true),
                            profile_badges::revoked_at.eq(Some(*burned_at)),
                            profile_badges::revoked_by.eq(Some(owner_address.clone())),
                        ))
                        .execute(conn)
                        .await?;
                }
                PlatformRow::WalletXUsernameUpdate {
                    owner_address,
                    x_username,
                } => {
                    total += diesel::update(profiles::table)
                        .filter(profiles::owner_address.eq(owner_address))
                        .set((
                            profiles::x_username.eq(x_username),
                            profiles::updated_at.eq(chrono::Utc::now().naive_utc()),
                        ))
                        .execute(conn)
                        .await?;
                }
                PlatformRow::WalletEcosystemBadgeSelection {
                    wallet_address,
                    ecosystem_badge_id,
                    ecosystem_selected_at,
                } => {
                    total += sql_query(
                        "INSERT INTO wallet_badge_selections \
                         (wallet_address, ecosystem_badge_id, selected_at, ecosystem_selected_at) \
                         VALUES ($1, $2, $3, $3) \
                         ON CONFLICT (wallet_address) DO UPDATE SET \
                           ecosystem_badge_id = EXCLUDED.ecosystem_badge_id, \
                           ecosystem_selected_at = EXCLUDED.ecosystem_selected_at",
                    )
                    .bind::<Text, _>(wallet_address)
                    .bind::<Nullable<Text>, _>(ecosystem_badge_id.as_deref())
                    .bind::<BigInt, _>(*ecosystem_selected_at)
                    .execute(conn)
                    .await?;
                }
            }
        }
        Ok(total)
    }
}
