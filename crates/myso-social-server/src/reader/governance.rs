// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

use diesel::sql_types::{BigInt, Bool, Nullable, SmallInt, Text};
use diesel::OptionalExtension;
use diesel::QueryableByName;
use diesel_async::RunQueryDsl;
use myso_pg_db::Db;

use crate::error::SocialError;
use crate::reader::types::*;

pub(crate) async fn list_proposals(
    db: &Db,
    limit: i64,
    offset: i64,
    status: Option<i16>,
    proposal_type: Option<i16>,
    platform_id: Option<&str>,
    submitter: Option<&str>,
) -> Result<Vec<ProposalRow>, SocialError> {
    let mut conn = db.connect().await?;

    let (effective_proposal_type, platform_registry_scope) = if let Some(pid) = platform_id {
        resolve_platform_proposal_list_scope(&mut conn, pid).await?
    } else {
        (proposal_type, None)
    };

    let query = "
        SELECT id, title, description, proposal_type, reference_id, metadata_json, submitter,
               submission_time, delegate_approval_count, delegate_rejection_count,
               community_votes_for, community_votes_against, status, voting_start_time,
               voting_end_time, reward_pool, implemented_description, implementation_time,
               rescind_time, rejection_time, anonymous_voters_count, governance_registry_id
        FROM (SELECT DISTINCT ON (id) * FROM proposals ORDER BY id, time DESC) p
        WHERE ($1::smallint IS NULL OR status = $1)
          AND ($2::smallint IS NULL OR proposal_type = $2)
          AND ($3::text IS NULL OR submitter = $3)
          AND ($6::text IS NULL OR governance_registry_id IS NOT DISTINCT FROM $6)
        ORDER BY submission_time DESC, id ASC
        LIMIT $4 OFFSET $5
    ";
    let results = diesel::sql_query(query)
        .bind::<Nullable<SmallInt>, _>(status)
        .bind::<Nullable<SmallInt>, _>(effective_proposal_type)
        .bind::<Nullable<Text>, _>(submitter)
        .bind::<BigInt, _>(limit)
        .bind::<BigInt, _>(offset)
        .bind::<Nullable<Text>, _>(platform_registry_scope.as_deref())
        .load::<ProposalRow>(&mut conn)
        .await?;
    Ok(results)
}

async fn resolve_platform_proposal_list_scope<C>(
    conn: &mut C,
    platform_id: &str,
) -> Result<(Option<i16>, Option<String>), SocialError>
where
    C: diesel_async::AsyncConnection<Backend = diesel::pg::Pg> + Send,
{
    #[derive(QueryableByName)]
    struct PlatformRegistry {
        #[diesel(sql_type = Nullable<Text>)]
        governance_registry_id: Option<String>,
    }

    use diesel::OptionalExtension;
    let platform = diesel::sql_query(
        "SELECT governance_registry_id FROM platforms WHERE platform_id = $1 AND deleted_at IS NULL LIMIT 1",
    )
    .bind::<Text, _>(platform_id)
    .get_result::<PlatformRegistry>(conn)
    .await
    .optional()?;

    let Some(reg_id) = platform.and_then(|p| p.governance_registry_id) else {
        return Ok((Some(-1), None));
    };

    #[derive(QueryableByName)]
    struct RegistryType {
        #[diesel(sql_type = SmallInt)]
        registry_type: i16,
    }

    let reg = diesel::sql_query(
        "SELECT registry_type FROM governance_registries WHERE registry_id = $1 LIMIT 1",
    )
    .bind::<Text, _>(&reg_id)
    .get_result::<RegistryType>(conn)
    .await
    .optional()?;

    let Some(r) = reg else {
        return Ok((Some(-1), None));
    };

    Ok((Some(r.registry_type), Some(reg_id)))
}

pub(crate) async fn get_proposal_by_id(
    db: &Db,
    id: &str,
) -> Result<Option<ProposalRow>, SocialError> {
    let mut conn = db.connect().await?;
    let query = "
        SELECT id, title, description, proposal_type, reference_id, metadata_json, submitter,
               submission_time, delegate_approval_count, delegate_rejection_count,
               community_votes_for, community_votes_against, status, voting_start_time,
               voting_end_time, reward_pool, implemented_description, implementation_time,
               rescind_time, rejection_time, anonymous_voters_count, governance_registry_id
        FROM proposals
        WHERE id = $1 AND time = (SELECT max(time) FROM proposals WHERE id = $1)
    ";
    let result = diesel::sql_query(query)
        .bind::<Text, _>(id)
        .get_result::<ProposalRow>(&mut conn)
        .await
        .optional()?;
    Ok(result)
}

pub(crate) async fn get_proposal_delegate_votes(
    db: &Db,
    proposal_id: &str,
) -> Result<Vec<DelegateVoteRow>, SocialError> {
    let mut conn = db.connect().await?;
    let query = "
        SELECT proposal_id, delegate_address, approve, vote_time, reason
        FROM delegate_votes
        WHERE proposal_id = $1
        ORDER BY vote_time DESC
    ";
    let results = diesel::sql_query(query)
        .bind::<Text, _>(proposal_id)
        .load::<DelegateVoteRow>(&mut conn)
        .await?;
    Ok(results)
}

pub(crate) async fn get_proposal_community_votes_count(
    db: &Db,
    proposal_id: &str,
) -> Result<i64, SocialError> {
    let mut conn = db.connect().await?;
    let query = "
        SELECT COUNT(*)::bigint FROM community_votes WHERE proposal_id = $1
    ";
    #[derive(QueryableByName)]
    struct CountRow {
        #[diesel(sql_type = BigInt)]
        count: i64,
    }
    let row = diesel::sql_query(query)
        .bind::<Text, _>(proposal_id)
        .get_result::<CountRow>(&mut conn)
        .await?;
    Ok(row.count)
}

pub(crate) async fn get_proposal_community_votes(
    db: &Db,
    proposal_id: &str,
    limit: i64,
    offset: i64,
) -> Result<Vec<CommunityVoteRow>, SocialError> {
    let mut conn = db.connect().await?;
    let query = "
        SELECT proposal_id, voter_address, vote_weight, approve, vote_time, vote_cost
        FROM community_votes
        WHERE proposal_id = $1
        ORDER BY vote_time DESC
        LIMIT $2 OFFSET $3
    ";
    let results = diesel::sql_query(query)
        .bind::<Text, _>(proposal_id)
        .bind::<BigInt, _>(limit)
        .bind::<BigInt, _>(offset)
        .load::<CommunityVoteRow>(&mut conn)
        .await?;
    Ok(results)
}

pub(crate) async fn get_proposal_reward_distributions(
    db: &Db,
    proposal_id: &str,
) -> Result<Vec<RewardDistributionRow>, SocialError> {
    let mut conn = db.connect().await?;
    let query = "
        SELECT proposal_id, recipient_address, amount, distribution_time, distribution_type
        FROM reward_distributions
        WHERE proposal_id = $1
        ORDER BY distribution_time DESC
    ";
    let results = diesel::sql_query(query)
        .bind::<Text, _>(proposal_id)
        .load::<RewardDistributionRow>(&mut conn)
        .await?;
    Ok(results)
}

pub(crate) async fn list_delegates(
    db: &Db,
    limit: i64,
    offset: i64,
    registry_type: Option<i16>,
    is_active: Option<bool>,
) -> Result<Vec<DelegateRow>, SocialError> {
    let mut conn = db.connect().await?;
    let query = "
        SELECT address, registry_type, governance_registry_id, upvotes, downvotes, proposals_reviewed, proposals_submitted,
               sided_winning_proposals, sided_losing_proposals, term_start, term_end, is_active, vote_generation
        FROM (SELECT DISTINCT ON (address, registry_type, governance_registry_id) * FROM delegates ORDER BY address, registry_type, governance_registry_id, time DESC) d
        WHERE ($1::smallint IS NULL OR registry_type = $1)
          AND ($2::bool IS NULL OR is_active = $2)
        ORDER BY upvotes DESC
        LIMIT $3 OFFSET $4
    ";
    let results = diesel::sql_query(query)
        .bind::<Nullable<SmallInt>, _>(registry_type)
        .bind::<Nullable<Bool>, _>(is_active)
        .bind::<BigInt, _>(limit)
        .bind::<BigInt, _>(offset)
        .load::<DelegateRow>(&mut conn)
        .await?;
    Ok(results)
}

pub(crate) async fn get_delegate_by_address(
    db: &Db,
    address: &str,
    registry_type: Option<i16>,
    governance_registry_id: Option<&str>,
) -> Result<Option<DelegateRow>, SocialError> {
    let mut conn = db.connect().await?;
    let query = "
        SELECT address, registry_type, governance_registry_id, upvotes, downvotes, proposals_reviewed, proposals_submitted,
               sided_winning_proposals, sided_losing_proposals, term_start, term_end, is_active, vote_generation
        FROM (SELECT DISTINCT ON (address, registry_type, governance_registry_id) * FROM delegates ORDER BY address, registry_type, governance_registry_id, time DESC) d
        WHERE address = $1
          AND ($2::smallint IS NULL OR registry_type = $2)
          AND ($3::text IS NULL OR governance_registry_id IS NOT DISTINCT FROM $3)
        ORDER BY registry_type, governance_registry_id
        LIMIT 1
    ";
    let result = diesel::sql_query(query)
        .bind::<Text, _>(address)
        .bind::<Nullable<SmallInt>, _>(registry_type)
        .bind::<Nullable<Text>, _>(governance_registry_id)
        .get_result::<DelegateRow>(&mut conn)
        .await
        .optional()?;
    Ok(result)
}

pub(crate) async fn get_delegate_proposals(
    db: &Db,
    address: &str,
) -> Result<Vec<ProposalRow>, SocialError> {
    let mut conn = db.connect().await?;
    let query = "
        SELECT id, title, description, proposal_type, reference_id, metadata_json, submitter,
               submission_time, delegate_approval_count, delegate_rejection_count,
               community_votes_for, community_votes_against, status, voting_start_time,
               voting_end_time, reward_pool, implemented_description, implementation_time,
               rescind_time, rejection_time, anonymous_voters_count, governance_registry_id
        FROM proposals
        WHERE id IN (SELECT proposal_id FROM delegate_votes WHERE delegate_address = $1)
          AND time = (SELECT max(time) FROM proposals p2 WHERE p2.id = proposals.id)
        ORDER BY submission_time DESC
    ";
    let results = diesel::sql_query(query)
        .bind::<Text, _>(address)
        .load::<ProposalRow>(&mut conn)
        .await?;
    Ok(results)
}

pub(crate) async fn get_delegate_ratings(
    db: &Db,
    address: &str,
    governance_registry_id: &str,
    vote_generation: i64,
) -> Result<Vec<DelegateRatingRow>, SocialError> {
    let mut conn = db.connect().await?;
    let query = "
        SELECT target_address, voter_address, registry_type, governance_registry_id, is_active_delegate, vote_kind, rated_at, cycle_id
        FROM (
            SELECT DISTINCT ON (voter_address)
                   target_address, voter_address, registry_type, governance_registry_id, is_active_delegate, vote_kind, rated_at, cycle_id
            FROM delegate_ratings
            WHERE target_address = $1
              AND governance_registry_id = $2
              AND cycle_id = $3
            ORDER BY voter_address, checkpoint_sequence DESC, transaction_index DESC, event_index DESC
        ) latest
        ORDER BY rated_at DESC
    ";
    let results = diesel::sql_query(query)
        .bind::<Text, _>(address)
        .bind::<Text, _>(governance_registry_id)
        .bind::<BigInt, _>(vote_generation)
        .load::<DelegateRatingRow>(&mut conn)
        .await?;
    Ok(results)
}

async fn governance_registry_row_for_platform<C>(
    conn: &mut C,
    platform_id: &str,
) -> Result<Option<(i16, String)>, SocialError>
where
    C: diesel_async::AsyncConnection<Backend = diesel::pg::Pg> + Send,
{
    #[derive(QueryableByName)]
    struct PlatformRegistry {
        #[diesel(sql_type = Nullable<Text>)]
        governance_registry_id: Option<String>,
    }

    let platform = diesel::sql_query(
        "SELECT governance_registry_id FROM platforms WHERE platform_id = $1 AND deleted_at IS NULL LIMIT 1",
    )
    .bind::<Text, _>(platform_id)
    .get_result::<PlatformRegistry>(conn)
    .await
    .optional()?;

    let Some(reg_id) = platform.and_then(|p| p.governance_registry_id) else {
        return Ok(None);
    };

    #[derive(QueryableByName)]
    struct RegRow {
        #[diesel(sql_type = SmallInt)]
        registry_type: i16,
        #[diesel(sql_type = Text)]
        registry_id: String,
    }

    let reg = diesel::sql_query(
        "SELECT registry_type, registry_id FROM governance_registries WHERE registry_id = $1 LIMIT 1",
    )
    .bind::<Text, _>(&reg_id)
    .get_result::<RegRow>(conn)
    .await
    .optional()?;

    Ok(reg.map(|r| (r.registry_type, r.registry_id)))
}

const LIVE_NOMINEE_REJECTIONS_SQL: &str = "
        WITH latest_nomination AS (
            SELECT n.cycle_id, n.status,
                   n.checkpoint_sequence, n.transaction_index, n.event_index,
                   g.panel_refresh_checkpoint_sequence, g.panel_refresh_transaction_index,
                   g.panel_refresh_event_index
            FROM nominated_delegates n
            LEFT JOIN governance_registries g ON g.registry_id = n.governance_registry_id
            WHERE n.address = $1 AND n.governance_registry_id = $2
            ORDER BY n.checkpoint_sequence DESC, n.transaction_index DESC, n.event_index DESC
            LIMIT 1
        )
        SELECT delegate_address, cycle_id, cast, rejection_count, seated_count, transaction_id
        FROM (
            SELECT DISTINCT ON (v.delegate_address)
                v.delegate_address, v.cycle_id, v.cast, v.rejection_count, v.seated_count, v.transaction_id
            FROM nominee_rejection_votes v
            JOIN latest_nomination c
              ON c.cycle_id = v.cycle_id
             AND c.status = 0
             AND (
                c.panel_refresh_checkpoint_sequence IS NULL
                OR c.checkpoint_sequence > c.panel_refresh_checkpoint_sequence
                OR (
                    c.checkpoint_sequence = c.panel_refresh_checkpoint_sequence
                    AND c.transaction_index > c.panel_refresh_transaction_index
                )
                OR (
                    c.checkpoint_sequence = c.panel_refresh_checkpoint_sequence
                    AND c.transaction_index = c.panel_refresh_transaction_index
                    AND c.event_index > c.panel_refresh_event_index
                )
             )
            WHERE v.governance_registry_id = $2 AND v.nominee_address = $1
            ORDER BY v.delegate_address, v.checkpoint_sequence DESC, v.transaction_index DESC, v.event_index DESC
        ) latest
        WHERE cast = true
        ORDER BY delegate_address
    ";

pub(crate) async fn list_live_nominee_rejections(
    db: &Db,
    governance_registry_id: &str,
    nominee_address: &str,
) -> Result<Vec<NomineeRejectionVoteRow>, SocialError> {
    let mut conn = db.connect().await?;
    let query = LIVE_NOMINEE_REJECTIONS_SQL;
    let rows = diesel::sql_query(query)
        .bind::<Text, _>(nominee_address)
        .bind::<Text, _>(governance_registry_id)
        .load::<NomineeRejectionVoteRow>(&mut conn)
        .await?;
    Ok(rows)
}

pub(crate) async fn list_nominees(
    db: &Db,
    limit: i64,
    offset: i64,
    platform_id: Option<&str>,
    registry_type: Option<i16>,
    status: Option<i16>,
) -> Result<Vec<NominatedDelegateRow>, SocialError> {
    if platform_id.is_none() && registry_type == Some(2) {
        return Ok(vec![]);
    }
    let mut conn = db.connect().await?;
    let results = if let Some(pid) = platform_id {
        let Some((reg_type, reg_id)) = governance_registry_row_for_platform(&mut conn, pid).await?
        else {
            return Ok(vec![]);
        };
        let query = "
        SELECT address, registry_type, governance_registry_id, upvotes, downvotes, scheduled_term_start_epoch, cycle_id,
               nomination_time, status
        FROM (
            SELECT DISTINCT ON (address, registry_type, governance_registry_id) *
            FROM nominated_delegates
            ORDER BY address, registry_type, governance_registry_id, checkpoint_sequence DESC, transaction_index DESC, event_index DESC
        ) n
        WHERE registry_type = $1
          AND ($2::smallint IS NULL OR status = $2)
          AND governance_registry_id = $3
        ORDER BY upvotes DESC
        LIMIT $4 OFFSET $5
    ";
        diesel::sql_query(query)
            .bind::<SmallInt, _>(reg_type)
            .bind::<Nullable<SmallInt>, _>(status)
            .bind::<Text, _>(&reg_id)
            .bind::<BigInt, _>(limit)
            .bind::<BigInt, _>(offset)
            .load::<NominatedDelegateRow>(&mut conn)
            .await?
    } else {
        let omnibus = registry_type.is_none();
        let effective_registry_type = registry_type;
        let query = "
        SELECT address, registry_type, governance_registry_id, upvotes, downvotes, scheduled_term_start_epoch, cycle_id,
               nomination_time, status
        FROM (
            SELECT DISTINCT ON (address, registry_type, governance_registry_id) *
            FROM nominated_delegates
            ORDER BY address, registry_type, governance_registry_id, checkpoint_sequence DESC, transaction_index DESC, event_index DESC
        ) n
        WHERE ($1::smallint IS NULL OR registry_type = $1)
          AND ($2::smallint IS NULL OR status = $2)
          AND ($3::bool = false OR registry_type <> 3)
        ORDER BY upvotes DESC
        LIMIT $4 OFFSET $5
    ";
        diesel::sql_query(query)
            .bind::<Nullable<SmallInt>, _>(effective_registry_type)
            .bind::<Nullable<SmallInt>, _>(status)
            .bind::<Bool, _>(omnibus)
            .bind::<BigInt, _>(limit)
            .bind::<BigInt, _>(offset)
            .load::<NominatedDelegateRow>(&mut conn)
            .await?
    };
    Ok(results)
}

pub(crate) async fn list_governance_registries(
    db: &Db,
) -> Result<Vec<GovernanceRegistryRow>, SocialError> {
    let mut conn = db.connect().await?;
    let query = "
        SELECT registry_type, registry_id, delegate_count, delegate_term_epochs,
               proposal_submission_cost, max_votes_per_user,
               quadratic_base_cost, voting_period_ms, quorum_votes
        FROM governance_registries
    ";
    let results = diesel::sql_query(query)
        .load::<GovernanceRegistryRow>(&mut conn)
        .await?;
    Ok(results)
}

pub(crate) async fn get_governance_registry_by_type(
    db: &Db,
    registry_type: i16,
) -> Result<Option<GovernanceRegistryRow>, SocialError> {
    let mut conn = db.connect().await?;
    let query = "
        SELECT registry_type, registry_id, delegate_count, delegate_term_epochs,
               proposal_submission_cost, max_votes_per_user,
               quadratic_base_cost, voting_period_ms, quorum_votes
        FROM governance_registries
        WHERE registry_type = $1
        ORDER BY registry_id ASC
        LIMIT 1
    ";
    let result = diesel::sql_query(query)
        .bind::<SmallInt, _>(registry_type)
        .get_result::<GovernanceRegistryRow>(&mut conn)
        .await
        .optional()?;
    Ok(result)
}

pub(crate) async fn get_governance_registry_by_platform_id(
    db: &Db,
    platform_id: &str,
) -> Result<Option<GovernanceRegistryRow>, SocialError> {
    let mut conn = db.connect().await?;

    #[derive(QueryableByName)]
    struct PlatformRegistry {
        #[diesel(sql_type = Nullable<Text>)]
        governance_registry_id: Option<String>,
    }

    let platform = diesel::sql_query(
        "SELECT governance_registry_id FROM platforms WHERE platform_id = $1 AND deleted_at IS NULL LIMIT 1",
    )
    .bind::<Text, _>(platform_id)
    .get_result::<PlatformRegistry>(&mut conn)
    .await
    .optional()?;

    let Some(reg_id) = platform.and_then(|p| p.governance_registry_id) else {
        return Ok(None);
    };

    let query = "
        SELECT registry_type, registry_id, delegate_count, delegate_term_epochs,
               proposal_submission_cost, max_votes_per_user,
               quadratic_base_cost, voting_period_ms, quorum_votes
        FROM governance_registries
        WHERE registry_id = $1
    ";
    let result = diesel::sql_query(query)
        .bind::<Text, _>(reg_id)
        .get_result::<GovernanceRegistryRow>(&mut conn)
        .await
        .optional()?;
    Ok(result)
}

pub(crate) async fn list_governance_events(
    db: &Db,
    limit: i64,
    offset: i64,
) -> Result<Vec<GovernanceEventRow>, SocialError> {
    let mut conn = db.connect().await?;
    let query = "
        SELECT id, event_type, registry_type, event_data, event_id, created_at,
               governance_registry_id, proposal_id
        FROM governance_events
        ORDER BY created_at DESC
        LIMIT $1 OFFSET $2
    ";
    let results = diesel::sql_query(query)
        .bind::<BigInt, _>(limit)
        .bind::<BigInt, _>(offset)
        .load::<GovernanceEventRow>(&mut conn)
        .await?;
    Ok(results)
}

pub(crate) async fn get_proposal_anonymous_stats(
    db: &Db,
    proposal_id: &str,
) -> Result<Option<AnonymousVotingStatsRow>, SocialError> {
    let mut conn = db.connect().await?;
    let query = "
        SELECT
            COUNT(*)::bigint as total_anonymous_votes,
            COUNT(*) FILTER (WHERE decryption_status = 1)::bigint as successfully_decrypted,
            COUNT(*) FILTER (WHERE decryption_status = 2)::bigint as failed_decryptions,
            COUNT(*) FILTER (WHERE decrypted_vote = 1)::bigint as anonymous_votes_for,
            COUNT(*) FILTER (WHERE decrypted_vote = 0)::bigint as anonymous_votes_against,
            COUNT(*) FILTER (WHERE decryption_status = 0)::bigint as pending_decryption
        FROM anonymous_votes
        WHERE proposal_id = $1
    ";
    let result = diesel::sql_query(query)
        .bind::<Text, _>(proposal_id)
        .get_result::<AnonymousVotingStatsRow>(&mut conn)
        .await
        .optional()?;
    Ok(result)
}

pub(crate) async fn get_proposal_anonymous_votes(
    db: &Db,
    proposal_id: &str,
    limit: i64,
    offset: i64,
) -> Result<Vec<AnonymousVoteRow>, SocialError> {
    let mut conn = db.connect().await?;
    let query = "
        SELECT proposal_id, voter_address, submitted_at, decryption_status, processing_success
        FROM anonymous_votes
        WHERE proposal_id = $1
        ORDER BY submitted_at DESC
        LIMIT $2 OFFSET $3
    ";
    let results = diesel::sql_query(query)
        .bind::<Text, _>(proposal_id)
        .bind::<BigInt, _>(limit)
        .bind::<BigInt, _>(offset)
        .load::<AnonymousVoteRow>(&mut conn)
        .await?;
    Ok(results)
}

pub(crate) async fn get_proposal_decryption_failures(
    db: &Db,
    proposal_id: &str,
) -> Result<Vec<VoteDecryptionFailureRow>, SocialError> {
    let mut conn = db.connect().await?;
    let query = "
        SELECT proposal_id, voter_address, failure_reason, attempted_at
        FROM vote_decryption_failures
        WHERE proposal_id = $1
        ORDER BY attempted_at DESC
    ";
    let results = diesel::sql_query(query)
        .bind::<Text, _>(proposal_id)
        .load::<VoteDecryptionFailureRow>(&mut conn)
        .await?;
    Ok(results)
}

pub(crate) async fn get_anonymous_voting_trends(
    db: &Db,
    limit: i64,
) -> Result<Vec<AnonymousVotingTrendRow>, SocialError> {
    let mut conn = db.connect().await?;
    let query = "
        SELECT day::date as day, SUM(total_anonymous_votes)::bigint as total_votes,
               SUM(successfully_decrypted)::bigint as successful_decryptions,
               SUM(failed_decryptions)::bigint as failed_decryptions
        FROM anonymous_voting_daily_stats
        GROUP BY day
        ORDER BY day DESC
        LIMIT $1
    ";
    let results = diesel::sql_query(query)
        .bind::<BigInt, _>(limit)
        .load::<AnonymousVotingTrendRow>(&mut conn)
        .await?;
    Ok(results)
}

#[cfg(test)]
mod live_ballot_sql_tests {
    use super::LIVE_NOMINEE_REJECTIONS_SQL;

    #[test]
    fn rest_ballot_query_is_pending_before_refresh_and_chain_ordered() {
        assert!(LIVE_NOMINEE_REJECTIONS_SQL.contains("c.status = 0"));
        assert!(LIVE_NOMINEE_REJECTIONS_SQL.contains("c.event_index > c.panel_refresh_event_index"));
        assert!(!LIVE_NOMINEE_REJECTIONS_SQL.contains("scheduled_term_start_epoch >"));
        assert!(LIVE_NOMINEE_REJECTIONS_SQL.contains(
            "ORDER BY n.checkpoint_sequence DESC, n.transaction_index DESC, n.event_index DESC"
        ));
        assert!(!LIVE_NOMINEE_REJECTIONS_SQL.contains("nomination_time DESC"));
        assert!(LIVE_NOMINEE_REJECTIONS_SQL
            .contains("v.checkpoint_sequence DESC, v.transaction_index DESC, v.event_index DESC"));
        assert!(!LIVE_NOMINEE_REJECTIONS_SQL.contains("v.time DESC"));
        assert!(!LIVE_NOMINEE_REJECTIONS_SQL.contains("status <> 2"));
    }
}
