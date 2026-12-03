// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

use chrono::Utc;

use super::common;
use super::SocialEventRow;
use myso_indexer_alt_social_schema::models::{
    GovernanceRegistryPanelBoundaryUpdate, GovernanceRegistryUpdate, NewAnonymousVote,
    NewCommunityVote, NewDelegate, NewDelegateRating, NewDelegateVote, NewGovernanceEvent,
    NewGovernanceRegistry, NewNominatedDelegate, NewNomineeRejectionVote, NewProposal,
    NewRewardDistribution, NewVoteDecryptionFailure, ProposalUpdateSet,
};
use myso_indexer_alt_social_schema::{
    GOVERNANCE_STATUS_APPROVED, GOVERNANCE_STATUS_COMMUNITY_VOTING,
    GOVERNANCE_STATUS_DELEGATE_REVIEW, GOVERNANCE_STATUS_IMPLEMENTED,
    GOVERNANCE_STATUS_OWNER_RESCINDED, GOVERNANCE_STATUS_REJECTED, NOMINEE_STATUS_ELECTED,
    NOMINEE_STATUS_REJECTED,
};

fn de_u64<'de, D>(d: D) -> Result<u64, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::Deserialize;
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

fn de_u8<'de, D>(d: D) -> Result<u8, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::Deserialize;
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum V {
        I(u8),
        S(String),
    }
    match V::deserialize(d) {
        Ok(V::I(n)) => Ok(n),
        Ok(V::S(s)) => s.parse().map_err(serde::de::Error::custom),
        Err(e) => Err(e),
    }
}

fn deserialize_gov_ev<T: serde::de::DeserializeOwned>(
    event_type: &'static str,
    event_id: &str,
    data: &serde_json::Value,
) -> Option<T> {
    common::deserialize_social_event_json(
        "governance",
        event_type,
        event_id,
        data,
        "governance event JSON did not match handler struct",
    )
}

/// Chain position of one event. Checkpoint sequence, then transaction index, then event index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct GovernanceEventOrder {
    pub checkpoint_sequence: i64,
    pub transaction_index: i64,
    pub event_index: i64,
}

pub fn handle_governance_event(
    event_name: &str,
    data: &serde_json::Value,
    event_id: &str,
    governance_registry_id: Option<String>,
    checkpoint_timestamp_ms: u64,
    chain_order: GovernanceEventOrder,
) -> Option<Vec<SocialEventRow>> {
    let normalized = event_name.strip_suffix("Event").unwrap_or(event_name);
    match normalized {
        "GovernanceRegistryCreated" => {
            process_governance_registry_created_event(data, event_id, checkpoint_timestamp_ms)
        }
        "DelegateNominated" => process_delegate_nominated_event(
            data,
            event_id,
            governance_registry_id,
            checkpoint_timestamp_ms,
            chain_order,
        ),
        "DelegateElected" => process_delegate_elected_event(
            data,
            event_id,
            governance_registry_id,
            checkpoint_timestamp_ms,
        ),
        "DelegateVoted" => process_delegate_voted_event(
            data,
            event_id,
            governance_registry_id,
            checkpoint_timestamp_ms,
            chain_order,
        ),
        "DelegateVoteCleared" => process_delegate_vote_cleared_event(
            data,
            event_id,
            governance_registry_id,
            checkpoint_timestamp_ms,
            chain_order,
        ),
        "ProposalSubmitted" => process_proposal_submitted_event(
            data,
            event_id,
            governance_registry_id,
            checkpoint_timestamp_ms,
        ),
        "DelegateVote" => process_delegate_vote_event(
            data,
            event_id,
            governance_registry_id,
            checkpoint_timestamp_ms,
        ),
        "CommunityVote" => process_community_vote_event(data, event_id, checkpoint_timestamp_ms),
        "ProposalApprovedForVoting" => {
            process_proposal_approved_for_voting_event(data, event_id, checkpoint_timestamp_ms)
        }
        "ProposalRejected" => process_proposal_rejected_event(
            data,
            event_id,
            governance_registry_id,
            checkpoint_timestamp_ms,
        ),
        "ProposalRescinded" => {
            process_proposal_rescinded_event(data, event_id, checkpoint_timestamp_ms)
        }
        "ProposalRejectedByCommunity" => process_proposal_rejected_by_community_event(
            data,
            event_id,
            governance_registry_id,
            checkpoint_timestamp_ms,
        ),
        "ProposalApproved" => process_proposal_approved_event(
            data,
            event_id,
            governance_registry_id,
            checkpoint_timestamp_ms,
        ),
        "ProposalImplemented" => {
            process_proposal_implemented_event(data, event_id, checkpoint_timestamp_ms)
        }
        "ProposalImplementationRewardToSubmitter" => {
            process_proposal_implementation_reward_to_submitter_event(
                data,
                event_id,
                checkpoint_timestamp_ms,
            )
        }
        "ProposalRewardPoolForfeitedToTreasury" => {
            process_proposal_reward_pool_forfeited_to_treasury_event(
                data,
                event_id,
                checkpoint_timestamp_ms,
            )
        }
        "ProposalRefundedJuryUnavailable" => process_proposal_refunded_event(data, event_id),
        "VoteRefundClaimed" => process_vote_refund_claimed_event(data, event_id),
        "VoteRefundsSwept" => process_vote_refunds_swept_event(data, event_id),
        "AnonymousVote" => process_anonymous_vote_event(data, event_id, checkpoint_timestamp_ms),
        "VoteDecryptionFailed" => {
            process_vote_decryption_failed_event(data, event_id, checkpoint_timestamp_ms)
        }
        "GovernanceParametersUpdated" => process_governance_parameters_updated_event(
            data,
            event_id,
            governance_registry_id,
            checkpoint_timestamp_ms,
        ),
        "DelegatePanelRefreshed" => process_delegate_panel_refreshed_event(
            data,
            event_id,
            checkpoint_timestamp_ms,
            chain_order,
        ),
        "NomineeRejectionCast" => process_nominee_rejection_event(
            data,
            event_id,
            governance_registry_id,
            checkpoint_timestamp_ms,
            true,
            chain_order,
        ),
        "NomineeRejectionWithdrawn" => process_nominee_rejection_event(
            data,
            event_id,
            governance_registry_id,
            checkpoint_timestamp_ms,
            false,
            chain_order,
        ),
        "NomineeVoided" => process_nominee_voided_event(
            data,
            event_id,
            governance_registry_id,
            checkpoint_timestamp_ms,
        ),
        _ => None,
    }
}

fn registry_ids_match(a: &str, b: &str) -> bool {
    fn norm(s: &str) -> String {
        s.trim()
            .trim_start_matches("0x")
            .trim_start_matches("0X")
            .to_ascii_lowercase()
    }
    norm(a) == norm(b)
}

/// The event's `registry_id` is authoritative. A missing hint is ignored. A conflicting hint is logged
/// and the event is still indexed under its own id.
fn event_registry_id(
    event_registry_id: &str,
    hint: Option<String>,
    event_id: &str,
    event_name: &str,
) -> String {
    let stored = event_registry_id.to_string();
    match hint {
        None => stored,
        Some(hint) if registry_ids_match(&hint, &stored) => stored,
        Some(hint) => {
            tracing::error!(
                event_id,
                event_name,
                event_registry_id = %stored,
                hint_registry_id = %hint,
                "governance event registry_id conflicts with transaction object hint; indexing the event registry_id"
            );
            stored
        }
    }
}

fn process_nominee_rejection_event(
    data: &serde_json::Value,
    event_id: &str,
    governance_registry_id: Option<String>,
    checkpoint_timestamp_ms: u64,
    cast: bool,
    chain_order: GovernanceEventOrder,
) -> Option<Vec<SocialEventRow>> {
    #[derive(serde::Deserialize)]
    struct Ev {
        nominee_address: String,
        delegate_address: String,
        #[serde(deserialize_with = "de_u64")]
        cycle_id: u64,
        #[serde(deserialize_with = "de_u64")]
        rejection_count: u64,
        #[serde(deserialize_with = "de_u64")]
        seated_count: u64,
        #[serde(deserialize_with = "de_u8")]
        registry_type: u8,
        registry_id: String,
    }
    let event_name = if cast {
        "NomineeRejectionCastEvent"
    } else {
        "NomineeRejectionWithdrawnEvent"
    };
    let ev: Ev = deserialize_gov_ev(event_name, event_id, data)?;
    let reg_id = event_registry_id(
        &ev.registry_id,
        governance_registry_id,
        event_id,
        event_name,
    );
    let vote = NewNomineeRejectionVote {
        governance_registry_id: reg_id.clone(),
        registry_type: ev.registry_type as i16,
        nominee_address: ev.nominee_address,
        delegate_address: ev.delegate_address,
        cycle_id: ev.cycle_id as i64,
        cast,
        rejection_count: ev.rejection_count as i64,
        seated_count: ev.seated_count as i64,
        transaction_id: event_id.to_string(),
        checkpoint_sequence: chain_order.checkpoint_sequence,
        transaction_index: chain_order.transaction_index,
        event_index: chain_order.event_index,
    };
    let gov_ev = NewGovernanceEvent {
        event_type: event_name.to_string(),
        registry_type: ev.registry_type as i16,
        event_data: data.clone(),
        event_id: event_id.to_string(),
        created_at: governance_event_created_at(None, checkpoint_timestamp_ms),
        anonymous_voting_related: None,
        governance_registry_id: Some(reg_id),
        proposal_id: None,
    };
    Some(vec![
        SocialEventRow::NomineeRejectionVote(vote),
        SocialEventRow::GovernanceEvent(gov_ev),
    ])
}

fn process_nominee_voided_event(
    data: &serde_json::Value,
    event_id: &str,
    governance_registry_id: Option<String>,
    checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    #[derive(serde::Deserialize)]
    struct Ev {
        nominee_address: String,
        #[serde(deserialize_with = "de_u64")]
        cycle_id: u64,
        #[serde(deserialize_with = "de_u8")]
        registry_type: u8,
        registry_id: String,
    }
    let ev: Ev = deserialize_gov_ev("NomineeVoidedEvent", event_id, data)?;
    let reg_id = event_registry_id(
        &ev.registry_id,
        governance_registry_id,
        event_id,
        "NomineeVoidedEvent",
    );
    let gov_ev = NewGovernanceEvent {
        event_type: "NomineeVoidedEvent".to_string(),
        registry_type: ev.registry_type as i16,
        event_data: data.clone(),
        event_id: event_id.to_string(),
        created_at: governance_event_created_at(None, checkpoint_timestamp_ms),
        anonymous_voting_related: None,
        governance_registry_id: Some(reg_id.clone()),
        proposal_id: None,
    };
    Some(vec![
        SocialEventRow::NomineeVoided {
            address: ev.nominee_address,
            registry_type: ev.registry_type as i16,
            cycle_id: ev.cycle_id as i64,
            governance_registry_id: reg_id,
            status: NOMINEE_STATUS_REJECTED,
        },
        SocialEventRow::GovernanceEvent(gov_ev),
    ])
}

fn require_registry_id(
    governance_registry_id: Option<String>,
    event_id: &str,
    context: &'static str,
) -> Option<String> {
    match governance_registry_id {
        Some(id) => Some(id),
        None => {
            tracing::warn!(
                event_id = %event_id,
                context,
                "governance handler skipped row: missing governance_registry_id for DAO-scoped table"
            );
            None
        }
    }
}

fn governance_event_created_at(
    event_ms: Option<i64>,
    checkpoint_timestamp_ms: u64,
) -> chrono::DateTime<Utc> {
    common::chain_time_from_ms(common::chain_timestamp_ms(
        event_ms,
        checkpoint_timestamp_ms,
    ))
}

fn process_governance_registry_created_event(
    data: &serde_json::Value,
    event_id: &str,
    checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    #[derive(serde::Deserialize)]
    struct Ev {
        registry_id: String,
        #[serde(deserialize_with = "de_u8")]
        registry_type: u8,
        #[serde(deserialize_with = "de_u64")]
        delegate_count: u64,
        #[serde(deserialize_with = "de_u64")]
        delegate_term_epochs: u64,
        #[serde(deserialize_with = "de_u64")]
        proposal_submission_cost: u64,
        #[serde(deserialize_with = "de_u64")]
        max_votes_per_user: u64,
        #[serde(deserialize_with = "de_u64")]
        quadratic_base_cost: u64,
        #[serde(deserialize_with = "de_u64")]
        voting_period_ms: u64,
        #[serde(deserialize_with = "de_u64")]
        quorum_votes: u64,
        #[serde(deserialize_with = "de_u64")]
        updated_at: u64,
    }
    let ev: Ev = deserialize_gov_ev("GovernanceRegistryCreatedEvent", event_id, data)?;
    let reg = NewGovernanceRegistry {
        registry_type: ev.registry_type as i16,
        registry_id: ev.registry_id.clone(),
        delegate_count: ev.delegate_count as i64,
        delegate_term_epochs: ev.delegate_term_epochs as i64,
        proposal_submission_cost: ev.proposal_submission_cost as i64,
        max_votes_per_user: ev.max_votes_per_user as i64,
        quadratic_base_cost: ev.quadratic_base_cost as i64,
        voting_period_ms: ev.voting_period_ms as i64,
        quorum_votes: ev.quorum_votes as i64,
        last_delegate_panel_boundary_epoch: None,
        updated_at: ev.updated_at as i64,
        transaction_id: event_id.to_string(),
    };
    let gov_ev = NewGovernanceEvent {
        event_type: "GovernanceRegistryCreatedEvent".to_string(),
        registry_type: ev.registry_type as i16,
        event_data: data.clone(),
        event_id: event_id.to_string(),
        created_at: governance_event_created_at(
            Some(ev.updated_at as i64),
            checkpoint_timestamp_ms,
        ),
        anonymous_voting_related: None,
        governance_registry_id: Some(ev.registry_id.clone()),
        proposal_id: None,
    };
    Some(vec![
        SocialEventRow::GovernanceRegistry(reg),
        SocialEventRow::GovernanceEvent(gov_ev),
    ])
}

fn process_delegate_nominated_event(
    data: &serde_json::Value,
    event_id: &str,
    governance_registry_id: Option<String>,
    checkpoint_timestamp_ms: u64,
    chain_order: GovernanceEventOrder,
) -> Option<Vec<SocialEventRow>> {
    #[derive(serde::Deserialize)]
    struct Ev {
        nominee_address: String,
        #[serde(deserialize_with = "de_u8")]
        registry_type: u8,
        #[serde(deserialize_with = "de_u64")]
        scheduled_term_start_epoch: u64,
        #[serde(deserialize_with = "de_u64")]
        cycle_id: u64,
        registry_id: String,
    }
    let ev: Ev = deserialize_gov_ev("DelegateNominatedEvent", event_id, data)?;
    let reg_id = event_registry_id(
        &ev.registry_id,
        governance_registry_id,
        event_id,
        "DelegateNominatedEvent",
    );
    let now = common::chain_timestamp_ms(None, checkpoint_timestamp_ms);
    let nominee = NewNominatedDelegate {
        address: ev.nominee_address,
        registry_type: ev.registry_type as i16,
        upvotes: 0,
        downvotes: 0,
        scheduled_term_start_epoch: ev.scheduled_term_start_epoch as i64,
        nomination_time: now,
        status: 0,
        transaction_id: event_id.to_string(),
        governance_registry_id: reg_id.clone(),
        cycle_id: ev.cycle_id as i64,
        checkpoint_sequence: chain_order.checkpoint_sequence,
        transaction_index: chain_order.transaction_index,
        event_index: chain_order.event_index,
    };
    let gov_ev = NewGovernanceEvent {
        event_type: "DelegateNominatedEvent".to_string(),
        registry_type: ev.registry_type as i16,
        event_data: data.clone(),
        event_id: event_id.to_string(),
        created_at: governance_event_created_at(None, checkpoint_timestamp_ms),
        anonymous_voting_related: None,
        governance_registry_id: Some(nominee.governance_registry_id.clone()),
        proposal_id: None,
    };
    Some(vec![
        SocialEventRow::NominatedDelegate(nominee),
        SocialEventRow::GovernanceEvent(gov_ev),
    ])
}

fn process_delegate_elected_event(
    data: &serde_json::Value,
    event_id: &str,
    governance_registry_id: Option<String>,
    checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    #[derive(serde::Deserialize)]
    struct Ev {
        delegate_address: String,
        #[serde(deserialize_with = "de_u8")]
        registry_type: u8,
        #[serde(deserialize_with = "de_u64")]
        term_start: u64,
        #[serde(deserialize_with = "de_u64")]
        term_end: u64,
        #[serde(deserialize_with = "de_u64")]
        upvotes: u64,
        #[serde(deserialize_with = "de_u64")]
        downvotes: u64,
        #[serde(deserialize_with = "de_u64")]
        vote_generation: u64,
        registry_id: String,
    }
    let ev: Ev = deserialize_gov_ev("DelegateElectedEvent", event_id, data)?;
    let scoped_registry_id = event_registry_id(
        &ev.registry_id,
        governance_registry_id,
        event_id,
        "DelegateElectedEvent",
    );
    let now = common::chain_timestamp_ms(None, checkpoint_timestamp_ms);
    let status_update = SocialEventRow::NominatedDelegateStatusUpdate {
        address: ev.delegate_address.clone(),
        registry_type: ev.registry_type as i16,
        status: NOMINEE_STATUS_ELECTED,
        governance_registry_id: scoped_registry_id.clone(),
        cycle_id: ev.vote_generation as i64,
    };
    let delegate = NewDelegate {
        address: ev.delegate_address,
        registry_type: ev.registry_type as i16,
        governance_registry_id: scoped_registry_id.clone(),
        upvotes: ev.upvotes as i64,
        downvotes: ev.downvotes as i64,
        proposals_reviewed: 0,
        proposals_submitted: 0,
        sided_winning_proposals: 0,
        sided_losing_proposals: 0,
        term_start: ev.term_start as i64,
        term_end: ev.term_end as i64,
        is_active: true,
        created_at: now,
        updated_at: now,
        transaction_id: event_id.to_string(),
        vote_generation: ev.vote_generation as i64,
    };
    let gov_ev = NewGovernanceEvent {
        event_type: "DelegateElectedEvent".to_string(),
        registry_type: ev.registry_type as i16,
        event_data: data.clone(),
        event_id: event_id.to_string(),
        created_at: governance_event_created_at(None, checkpoint_timestamp_ms),
        anonymous_voting_related: None,
        governance_registry_id: Some(scoped_registry_id),
        proposal_id: None,
    };
    Some(vec![
        status_update,
        SocialEventRow::Delegate(delegate),
        SocialEventRow::GovernanceEvent(gov_ev),
    ])
}

fn process_delegate_voted_event(
    data: &serde_json::Value,
    event_id: &str,
    governance_registry_id: Option<String>,
    checkpoint_timestamp_ms: u64,
    chain_order: GovernanceEventOrder,
) -> Option<Vec<SocialEventRow>> {
    #[derive(serde::Deserialize)]
    struct Ev {
        target_address: String,
        voter: String,
        #[serde(deserialize_with = "de_u8")]
        registry_type: u8,
        is_active_delegate: bool,
        upvote: bool,
        #[serde(rename = "new_upvote_count", deserialize_with = "de_u64")]
        new_upvote_count: u64,
        #[serde(rename = "new_downvote_count", deserialize_with = "de_u64")]
        new_downvote_count: u64,
        #[serde(deserialize_with = "de_u64")]
        cycle_id: u64,
        registry_id: String,
    }
    let ev: Ev = deserialize_gov_ev("DelegateVotedEvent", event_id, data)?;
    let scoped = event_registry_id(
        &ev.registry_id,
        governance_registry_id,
        event_id,
        "DelegateVotedEvent",
    );
    let now = common::chain_timestamp_ms(None, checkpoint_timestamp_ms);
    let vote_counts = SocialEventRow::DelegateVoteCountsUpdate {
        target_address: ev.target_address.clone(),
        registry_type: ev.registry_type as i16,
        is_active_delegate: ev.is_active_delegate,
        upvotes: ev.new_upvote_count as i64,
        downvotes: ev.new_downvote_count as i64,
        governance_registry_id: scoped.clone(),
        cycle_id: ev.cycle_id as i64,
    };
    let rating = NewDelegateRating {
        target_address: ev.target_address,
        voter_address: ev.voter,
        registry_type: ev.registry_type as i16,
        governance_registry_id: scoped.clone(),
        is_active_delegate: ev.is_active_delegate,
        vote_kind: if ev.upvote { 1 } else { 0 },
        cycle_id: ev.cycle_id as i64,
        rated_at: now,
        transaction_id: event_id.to_string(),
        checkpoint_sequence: chain_order.checkpoint_sequence,
        transaction_index: chain_order.transaction_index,
        event_index: chain_order.event_index,
    };
    let gov_ev = NewGovernanceEvent {
        event_type: "DelegateVotedEvent".to_string(),
        registry_type: ev.registry_type as i16,
        event_data: data.clone(),
        event_id: event_id.to_string(),
        created_at: governance_event_created_at(None, checkpoint_timestamp_ms),
        anonymous_voting_related: None,
        governance_registry_id: Some(scoped.clone()),
        proposal_id: None,
    };
    Some(vec![
        SocialEventRow::DelegateRating(rating),
        vote_counts,
        SocialEventRow::GovernanceEvent(gov_ev),
    ])
}

fn process_delegate_vote_cleared_event(
    data: &serde_json::Value,
    event_id: &str,
    governance_registry_id: Option<String>,
    checkpoint_timestamp_ms: u64,
    chain_order: GovernanceEventOrder,
) -> Option<Vec<SocialEventRow>> {
    #[derive(serde::Deserialize)]
    struct Ev {
        target_address: String,
        voter: String,
        #[serde(deserialize_with = "de_u8")]
        registry_type: u8,
        is_active_delegate: bool,
        #[serde(rename = "new_upvote_count", deserialize_with = "de_u64")]
        new_upvote_count: u64,
        #[serde(rename = "new_downvote_count", deserialize_with = "de_u64")]
        new_downvote_count: u64,
        #[serde(deserialize_with = "de_u64")]
        cycle_id: u64,
        registry_id: String,
    }
    let ev: Ev = deserialize_gov_ev("DelegateVoteClearedEvent", event_id, data)?;
    let scoped = event_registry_id(
        &ev.registry_id,
        governance_registry_id,
        event_id,
        "DelegateVoteClearedEvent",
    );
    let now = common::chain_timestamp_ms(None, checkpoint_timestamp_ms);
    let vote_counts = SocialEventRow::DelegateVoteCountsUpdate {
        target_address: ev.target_address.clone(),
        registry_type: ev.registry_type as i16,
        is_active_delegate: ev.is_active_delegate,
        upvotes: ev.new_upvote_count as i64,
        downvotes: ev.new_downvote_count as i64,
        governance_registry_id: scoped.clone(),
        cycle_id: ev.cycle_id as i64,
    };
    let rating = NewDelegateRating {
        target_address: ev.target_address,
        voter_address: ev.voter,
        registry_type: ev.registry_type as i16,
        governance_registry_id: scoped.clone(),
        is_active_delegate: ev.is_active_delegate,
        vote_kind: 2,
        cycle_id: ev.cycle_id as i64,
        rated_at: now,
        transaction_id: event_id.to_string(),
        checkpoint_sequence: chain_order.checkpoint_sequence,
        transaction_index: chain_order.transaction_index,
        event_index: chain_order.event_index,
    };
    let gov_ev = NewGovernanceEvent {
        event_type: "DelegateVoteClearedEvent".to_string(),
        registry_type: ev.registry_type as i16,
        event_data: data.clone(),
        event_id: event_id.to_string(),
        created_at: governance_event_created_at(None, checkpoint_timestamp_ms),
        anonymous_voting_related: None,
        governance_registry_id: Some(scoped),
        proposal_id: None,
    };
    Some(vec![
        SocialEventRow::DelegateRating(rating),
        vote_counts,
        SocialEventRow::GovernanceEvent(gov_ev),
    ])
}

fn process_proposal_submitted_event(
    data: &serde_json::Value,
    event_id: &str,
    governance_registry_id: Option<String>,
    checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    #[derive(serde::Deserialize)]
    struct Ev {
        proposal_id: String,
        title: String,
        description: String,
        #[serde(deserialize_with = "de_u8")]
        proposal_type: u8,
        reference_id: Option<String>,
        metadata_json: Option<String>,
        submitter: String,
        #[serde(deserialize_with = "de_u64")]
        reward_amount: u64,
        #[serde(deserialize_with = "de_u64")]
        submission_time: u64,
    }
    let ev: Ev = deserialize_gov_ev("ProposalSubmittedEvent", event_id, data)?;
    let Some(proposal_scope) = require_registry_id(
        governance_registry_id.clone(),
        event_id,
        "ProposalSubmitted",
    ) else {
        return None;
    };
    let proposal = NewProposal {
        id: ev.proposal_id.clone(),
        title: ev.title,
        description: ev.description,
        proposal_type: ev.proposal_type as i16,
        reference_id: ev.reference_id,
        metadata_json: ev.metadata_json.map(|raw| {
            serde_json::from_str(&raw).unwrap_or_else(|_| serde_json::Value::String(raw))
        }),
        submitter: ev.submitter.clone(),
        submission_time: ev.submission_time as i64,
        delegate_approval_count: 0,
        delegate_rejection_count: 0,
        community_votes_for: 0,
        community_votes_against: 0,
        status: GOVERNANCE_STATUS_DELEGATE_REVIEW,
        voting_start_time: None,
        voting_end_time: None,
        reward_pool: ev.reward_amount as i64,
        transaction_id: event_id.to_string(),
        governance_registry_id: proposal_scope.clone(),
    };
    let gov_ev = NewGovernanceEvent {
        event_type: "ProposalSubmittedEvent".to_string(),
        registry_type: ev.proposal_type as i16,
        event_data: data.clone(),
        event_id: event_id.to_string(),
        created_at: governance_event_created_at(
            Some(ev.submission_time as i64),
            checkpoint_timestamp_ms,
        ),
        anonymous_voting_related: None,
        governance_registry_id: Some(proposal_scope),
        proposal_id: Some(ev.proposal_id.clone()),
    };
    Some(vec![
        SocialEventRow::Proposal(proposal),
        SocialEventRow::DelegateProposalsSubmittedIncrement {
            proposal_id: ev.proposal_id.clone(),
            submitter: ev.submitter,
        },
        SocialEventRow::GovernanceEvent(gov_ev),
    ])
}

fn process_delegate_vote_event(
    data: &serde_json::Value,
    event_id: &str,
    _governance_registry_id: Option<String>,
    _checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    #[derive(serde::Deserialize)]
    struct Ev {
        proposal_id: String,
        delegate_address: String,
        approve: bool,
        #[serde(deserialize_with = "de_u64")]
        vote_time: u64,
        reason: Option<String>,
    }
    let ev: Ev = deserialize_gov_ev("DelegateVoteEvent", event_id, data)?;
    let vote = NewDelegateVote {
        proposal_id: ev.proposal_id.clone(),
        delegate_address: ev.delegate_address.clone(),
        approve: ev.approve,
        vote_time: ev.vote_time as i64,
        reason: ev.reason,
        transaction_id: event_id.to_string(),
    };
    Some(vec![
        SocialEventRow::DelegateVote(vote),
        SocialEventRow::ProposalDelegateVoteIncrement {
            proposal_id: ev.proposal_id.clone(),
            approve: ev.approve,
        },
        SocialEventRow::DelegateProposalsReviewedIncrement {
            proposal_id: ev.proposal_id.clone(),
            delegate_address: ev.delegate_address.clone(),
        },
        SocialEventRow::GovernanceEventFromProposal {
            proposal_id: ev.proposal_id,
            event_type: "DelegateVoteEvent".to_string(),
            event_data: data.clone(),
            event_id: event_id.to_string(),
            anonymous_voting_related: None,
        },
    ])
}

fn process_community_vote_event(
    data: &serde_json::Value,
    event_id: &str,
    _checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    #[derive(serde::Deserialize)]
    struct Ev {
        proposal_id: String,
        voter: String,
        #[serde(deserialize_with = "de_u64")]
        vote_weight: u64,
        approve: bool,
        #[serde(deserialize_with = "de_u64")]
        vote_time: u64,
        #[serde(deserialize_with = "de_u64")]
        vote_cost: u64,
    }
    let ev: Ev = deserialize_gov_ev("CommunityVoteEvent", event_id, data)?;
    let (votes_for_delta, votes_against_delta) = if ev.approve {
        (ev.vote_weight as i64, 0)
    } else {
        (0, ev.vote_weight as i64)
    };
    let vote = NewCommunityVote {
        proposal_id: ev.proposal_id.clone(),
        voter_address: ev.voter,
        vote_weight: ev.vote_weight as i64,
        approve: ev.approve,
        vote_time: ev.vote_time as i64,
        vote_cost: ev.vote_cost as i64,
        transaction_id: event_id.to_string(),
    };
    Some(vec![
        SocialEventRow::CommunityVote(vote),
        SocialEventRow::ProposalCommunityVoteUpdate {
            proposal_id: ev.proposal_id.clone(),
            votes_for_delta,
            votes_against_delta,
            reward_pool_delta: ev.vote_cost as i64,
        },
        SocialEventRow::GovernanceEventFromProposal {
            proposal_id: ev.proposal_id,
            event_type: "CommunityVoteEvent".to_string(),
            event_data: data.clone(),
            event_id: event_id.to_string(),
            anonymous_voting_related: None,
        },
    ])
}

fn process_proposal_approved_for_voting_event(
    data: &serde_json::Value,
    event_id: &str,
    _checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    #[derive(serde::Deserialize)]
    struct Ev {
        proposal_id: String,
        #[serde(deserialize_with = "de_u64")]
        voting_start_time: u64,
        #[serde(deserialize_with = "de_u64")]
        voting_end_time: u64,
    }
    let ev: Ev = deserialize_gov_ev("ProposalApprovedForVotingEvent", event_id, data)?;
    let set = ProposalUpdateSet {
        status: Some(GOVERNANCE_STATUS_COMMUNITY_VOTING),
        voting_start_time: Some(ev.voting_start_time as i64),
        voting_end_time: Some(ev.voting_end_time as i64),
        reward_pool: None,
        community_votes_for: None,
        community_votes_against: None,
        rescind_time: None,
        rejection_time: None,
        implementation_time: None,
        implemented_description: None,
    };
    Some(vec![SocialEventRow::ProposalUpdate {
        proposal_id: ev.proposal_id,
        set,
        governance_event: Some((
            "ProposalApprovedForVotingEvent".to_string(),
            data.clone(),
            event_id.to_string(),
        )),
        submitter_filter: None,
    }])
}

fn process_proposal_rejected_event(
    data: &serde_json::Value,
    event_id: &str,
    _governance_registry_id: Option<String>,
    _checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    #[derive(serde::Deserialize)]
    struct Ev {
        proposal_id: String,
        #[serde(deserialize_with = "de_u64")]
        rejection_time: u64,
    }
    let ev: Ev = deserialize_gov_ev("ProposalRejectedEvent", event_id, data)?;
    let set = ProposalUpdateSet {
        status: Some(GOVERNANCE_STATUS_REJECTED),
        voting_start_time: None,
        voting_end_time: None,
        reward_pool: Some(0),
        community_votes_for: None,
        community_votes_against: None,
        rescind_time: None,
        rejection_time: Some(ev.rejection_time as i64),
        implementation_time: None,
        implemented_description: None,
    };
    Some(vec![
        SocialEventRow::ProposalUpdate {
            proposal_id: ev.proposal_id.clone(),
            set,
            governance_event: Some((
                "ProposalRejectedEvent".to_string(),
                data.clone(),
                event_id.to_string(),
            )),
            submitter_filter: None,
        },
        SocialEventRow::ProposalOutcomeApplyDelegateSidedUpdates {
            proposal_id: ev.proposal_id,
            approvers_win: false,
        },
    ])
}

fn process_proposal_rescinded_event(
    data: &serde_json::Value,
    event_id: &str,
    _checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    #[derive(serde::Deserialize)]
    struct Ev {
        proposal_id: String,
        submitter: String,
        #[serde(deserialize_with = "de_u64")]
        rescind_time: u64,
        #[serde(deserialize_with = "de_u64")]
        refund_amount: u64,
    }
    let ev: Ev = deserialize_gov_ev("ProposalRescindedEvent", event_id, data)?;
    let set = ProposalUpdateSet {
        status: Some(GOVERNANCE_STATUS_OWNER_RESCINDED),
        voting_start_time: None,
        voting_end_time: None,
        reward_pool: Some(0),
        community_votes_for: None,
        community_votes_against: None,
        rescind_time: Some(ev.rescind_time as i64),
        rejection_time: None,
        implementation_time: None,
        implemented_description: None,
    };
    let submitter = ev.submitter.clone();
    let rows = vec![
        SocialEventRow::ProposalUpdate {
            proposal_id: ev.proposal_id.clone(),
            set,
            governance_event: Some((
                "ProposalRescindedEvent".to_string(),
                data.clone(),
                event_id.to_string(),
            )),
            submitter_filter: Some(submitter.clone()),
        },
        SocialEventRow::RewardDistribution(NewRewardDistribution {
            proposal_id: ev.proposal_id,
            recipient_address: submitter,
            amount: ev.refund_amount as i64,
            distribution_time: ev.rescind_time as i64,
            distribution_type: Some("rescind_refund".to_string()),
            transaction_id: event_id.to_string(),
        }),
    ];
    Some(rows)
}

fn process_proposal_rejected_by_community_event(
    data: &serde_json::Value,
    event_id: &str,
    _governance_registry_id: Option<String>,
    _checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    #[derive(serde::Deserialize)]
    struct Ev {
        proposal_id: String,
        #[serde(deserialize_with = "de_u64")]
        votes_for: u64,
        #[serde(deserialize_with = "de_u64")]
        votes_against: u64,
    }
    let ev: Ev = deserialize_gov_ev("ProposalRejectedByCommunityEvent", event_id, data)?;
    let set = ProposalUpdateSet {
        status: Some(GOVERNANCE_STATUS_REJECTED),
        voting_start_time: None,
        voting_end_time: None,
        reward_pool: Some(0),
        community_votes_for: Some(ev.votes_for as i64),
        community_votes_against: Some(ev.votes_against as i64),
        rescind_time: None,
        rejection_time: None,
        implementation_time: None,
        implemented_description: None,
    };
    Some(vec![
        SocialEventRow::ProposalUpdate {
            proposal_id: ev.proposal_id.clone(),
            set,
            governance_event: Some((
                "ProposalRejectedByCommunityEvent".to_string(),
                data.clone(),
                event_id.to_string(),
            )),
            submitter_filter: None,
        },
        SocialEventRow::ProposalOutcomeApplyDelegateSidedUpdates {
            proposal_id: ev.proposal_id,
            approvers_win: false,
        },
    ])
}

fn process_proposal_approved_event(
    data: &serde_json::Value,
    event_id: &str,
    _governance_registry_id: Option<String>,
    _checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    #[derive(serde::Deserialize)]
    struct Ev {
        proposal_id: String,
        #[serde(deserialize_with = "de_u64")]
        votes_for: u64,
        #[serde(deserialize_with = "de_u64")]
        votes_against: u64,
    }
    let ev: Ev = deserialize_gov_ev("ProposalApprovedEvent", event_id, data)?;
    let set = ProposalUpdateSet {
        status: Some(GOVERNANCE_STATUS_APPROVED),
        voting_start_time: None,
        voting_end_time: None,
        reward_pool: None,
        community_votes_for: Some(ev.votes_for as i64),
        community_votes_against: Some(ev.votes_against as i64),
        rescind_time: None,
        rejection_time: None,
        implementation_time: None,
        implemented_description: None,
    };
    Some(vec![
        SocialEventRow::ProposalUpdate {
            proposal_id: ev.proposal_id.clone(),
            set,
            governance_event: Some((
                "ProposalApprovedEvent".to_string(),
                data.clone(),
                event_id.to_string(),
            )),
            submitter_filter: None,
        },
        SocialEventRow::ProposalOutcomeApplyDelegateSidedUpdates {
            proposal_id: ev.proposal_id,
            approvers_win: true,
        },
    ])
}

fn process_proposal_implemented_event(
    data: &serde_json::Value,
    event_id: &str,
    _checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    #[derive(serde::Deserialize)]
    struct Ev {
        proposal_id: String,
        #[serde(deserialize_with = "de_u64")]
        implementation_time: u64,
        description: Option<String>,
    }
    let ev: Ev = deserialize_gov_ev("ProposalImplementedEvent", event_id, data)?;
    let set = ProposalUpdateSet {
        status: Some(GOVERNANCE_STATUS_IMPLEMENTED),
        voting_start_time: None,
        voting_end_time: None,
        reward_pool: Some(0),
        community_votes_for: None,
        community_votes_against: None,
        rescind_time: None,
        rejection_time: None,
        implementation_time: Some(ev.implementation_time as i64),
        implemented_description: ev.description,
    };
    Some(vec![SocialEventRow::ProposalUpdate {
        proposal_id: ev.proposal_id,
        set,
        governance_event: Some((
            "ProposalImplementedEvent".to_string(),
            data.clone(),
            event_id.to_string(),
        )),
        submitter_filter: None,
    }])
}

fn process_proposal_implementation_reward_to_submitter_event(
    data: &serde_json::Value,
    event_id: &str,
    _checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    #[derive(serde::Deserialize)]
    struct Ev {
        proposal_id: String,
        submitter: String,
        #[serde(deserialize_with = "de_u64")]
        amount: u64,
        #[serde(deserialize_with = "de_u8")]
        registry_type: u8,
        #[serde(deserialize_with = "de_u64")]
        sent_time: u64,
    }
    let ev: Ev = deserialize_gov_ev(
        "ProposalImplementationRewardToSubmitterEvent",
        event_id,
        data,
    )?;
    let proposal_id = ev.proposal_id.clone();
    let dist = NewRewardDistribution {
        proposal_id: proposal_id.clone(),
        recipient_address: ev.submitter.clone(),
        amount: ev.amount as i64,
        distribution_time: ev.sent_time as i64,
        distribution_type: Some(format!(
            "implementation_reward_submitter_registry_{}",
            ev.registry_type
        )),
        transaction_id: event_id.to_string(),
    };
    let pool_zero = ProposalUpdateSet {
        status: None,
        voting_start_time: None,
        voting_end_time: None,
        reward_pool: Some(0),
        community_votes_for: None,
        community_votes_against: None,
        rescind_time: None,
        rejection_time: None,
        implementation_time: None,
        implemented_description: None,
    };
    Some(vec![
        SocialEventRow::RewardDistribution(dist),
        SocialEventRow::GovernanceEventFromProposal {
            proposal_id: proposal_id.clone(),
            event_type: "ProposalImplementationRewardToSubmitterEvent".to_string(),
            event_data: data.clone(),
            event_id: event_id.to_string(),
            anonymous_voting_related: None,
        },
        SocialEventRow::ProposalUpdate {
            proposal_id,
            set: pool_zero,
            governance_event: None,
            submitter_filter: None,
        },
    ])
}

fn process_proposal_reward_pool_forfeited_to_treasury_event(
    data: &serde_json::Value,
    event_id: &str,
    _checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    const TREASURY_ROUTE_ECOSYSTEM: u8 = 0;
    const TREASURY_ROUTE_PLATFORM: u8 = 1;

    #[derive(serde::Deserialize)]
    struct Ev {
        proposal_id: String,
        recipient: String,
        #[serde(deserialize_with = "de_u64")]
        amount: u64,
        #[serde(deserialize_with = "de_u8")]
        reason: u8,
        #[serde(deserialize_with = "de_u8")]
        treasury_route: u8,
        #[serde(deserialize_with = "de_u64")]
        forfeited_time: u64,
    }
    let ev: Ev = deserialize_gov_ev("ProposalRewardPoolForfeitedToTreasuryEvent", event_id, data)?;
    let proposal_id = ev.proposal_id.clone();
    let base: &str = match ev.reason {
        0 => "quorum_not_met",
        1 => "community_rejected",
        2 => "delegate_rejected",
        _ => "unknown",
    };
    let distribution_type = match ev.treasury_route {
        TREASURY_ROUTE_ECOSYSTEM => format!("forfeit_{}_ecosystem_treasury", base),
        TREASURY_ROUTE_PLATFORM => format!("forfeit_{}_platform_governance_treasury", base),
        _ => format!("forfeit_{}_unknown_route", base),
    };
    let dist = NewRewardDistribution {
        proposal_id: proposal_id.clone(),
        recipient_address: ev.recipient.clone(),
        amount: ev.amount as i64,
        distribution_time: ev.forfeited_time as i64,
        distribution_type: Some(distribution_type),
        transaction_id: event_id.to_string(),
    };
    let pool_zero = ProposalUpdateSet {
        status: None,
        voting_start_time: None,
        voting_end_time: None,
        reward_pool: Some(0),
        community_votes_for: None,
        community_votes_against: None,
        rescind_time: None,
        rejection_time: None,
        implementation_time: None,
        implemented_description: None,
    };
    Some(vec![
        SocialEventRow::RewardDistribution(dist),
        SocialEventRow::GovernanceEventFromProposal {
            proposal_id: proposal_id.clone(),
            event_type: "ProposalRewardPoolForfeitedToTreasuryEvent".to_string(),
            event_data: data.clone(),
            event_id: event_id.to_string(),
            anonymous_voting_related: None,
        },
        SocialEventRow::ProposalUpdate {
            proposal_id,
            set: pool_zero,
            governance_event: None,
            submitter_filter: None,
        },
    ])
}

/// No jury could form for 30 days at the community step: the proposal ends rejected, the submitter's
/// stake is returned, and what voters paid stays in the pool for them to claim.
fn process_proposal_refunded_event(
    data: &serde_json::Value,
    event_id: &str,
) -> Option<Vec<SocialEventRow>> {
    #[derive(serde::Deserialize)]
    struct Ev {
        proposal_id: String,
        submitter: String,
        #[serde(deserialize_with = "de_u64")]
        submitter_refund_mist: u64,
        #[serde(deserialize_with = "de_u64")]
        voter_refund_pool_mist: u64,
        #[serde(deserialize_with = "de_u64")]
        refunded_at_ms: u64,
    }
    let ev: Ev = deserialize_gov_ev("ProposalRefundedJuryUnavailableEvent", event_id, data)?;
    let set = ProposalUpdateSet {
        status: Some(GOVERNANCE_STATUS_REJECTED),
        voting_start_time: None,
        voting_end_time: None,
        reward_pool: Some(ev.voter_refund_pool_mist as i64),
        community_votes_for: None,
        community_votes_against: None,
        rescind_time: None,
        rejection_time: Some(ev.refunded_at_ms as i64),
        implementation_time: None,
        implemented_description: None,
    };
    let mut rows = Vec::new();
    if ev.submitter_refund_mist > 0 {
        rows.push(SocialEventRow::RewardDistribution(NewRewardDistribution {
            proposal_id: ev.proposal_id.clone(),
            recipient_address: ev.submitter.clone(),
            amount: ev.submitter_refund_mist as i64,
            distribution_time: ev.refunded_at_ms as i64,
            distribution_type: Some("refund_submitter_jury_unavailable".to_string()),
            transaction_id: event_id.to_string(),
        }));
    }
    rows.push(SocialEventRow::ProposalUpdate {
        proposal_id: ev.proposal_id,
        set,
        governance_event: Some((
            "ProposalRefundedJuryUnavailableEvent".to_string(),
            data.clone(),
            event_id.to_string(),
        )),
        submitter_filter: None,
    });
    Some(rows)
}

fn process_vote_refund_claimed_event(
    data: &serde_json::Value,
    event_id: &str,
) -> Option<Vec<SocialEventRow>> {
    #[derive(serde::Deserialize)]
    struct Ev {
        proposal_id: String,
        voter: String,
        #[serde(deserialize_with = "de_u64")]
        amount_mist: u64,
        #[serde(deserialize_with = "de_u64")]
        claimed_at_ms: u64,
    }
    let ev: Ev = deserialize_gov_ev("VoteRefundClaimedEvent", event_id, data)?;
    Some(vec![SocialEventRow::RewardDistribution(
        NewRewardDistribution {
            proposal_id: ev.proposal_id,
            recipient_address: ev.voter,
            amount: ev.amount_mist as i64,
            distribution_time: ev.claimed_at_ms as i64,
            distribution_type: Some("refund_voter_jury_unavailable".to_string()),
            transaction_id: event_id.to_string(),
        },
    )])
}

/// What voters did not claim by the deadline (or rounding dust once all have claimed).
fn process_vote_refunds_swept_event(
    data: &serde_json::Value,
    event_id: &str,
) -> Option<Vec<SocialEventRow>> {
    #[derive(serde::Deserialize)]
    struct Ev {
        proposal_id: String,
        recipient: String,
        #[serde(deserialize_with = "de_u64")]
        amount_mist: u64,
        #[serde(deserialize_with = "de_u64")]
        swept_at_ms: u64,
    }
    let ev: Ev = deserialize_gov_ev("VoteRefundsSweptEvent", event_id, data)?;
    let pool_zero = ProposalUpdateSet {
        status: None,
        voting_start_time: None,
        voting_end_time: None,
        reward_pool: Some(0),
        community_votes_for: None,
        community_votes_against: None,
        rescind_time: None,
        rejection_time: None,
        implementation_time: None,
        implemented_description: None,
    };
    let mut rows = Vec::new();
    if ev.amount_mist > 0 {
        rows.push(SocialEventRow::RewardDistribution(NewRewardDistribution {
            proposal_id: ev.proposal_id.clone(),
            recipient_address: ev.recipient,
            amount: ev.amount_mist as i64,
            distribution_time: ev.swept_at_ms as i64,
            distribution_type: Some("vote_refunds_unclaimed_swept".to_string()),
            transaction_id: event_id.to_string(),
        }));
    }
    rows.push(SocialEventRow::ProposalUpdate {
        proposal_id: ev.proposal_id,
        set: pool_zero,
        governance_event: None,
        submitter_filter: None,
    });
    Some(rows)
}

fn process_anonymous_vote_event(
    data: &serde_json::Value,
    event_id: &str,
    _checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    #[derive(serde::Deserialize)]
    struct Ev {
        proposal_id: String,
        voter: String,
        #[serde(deserialize_with = "de_u64")]
        vote_time: u64,
        encrypted_vote_data: Vec<u8>,
    }
    let ev: Ev = deserialize_gov_ev("AnonymousVoteEvent", event_id, data)?;
    let vote = NewAnonymousVote {
        proposal_id: ev.proposal_id.clone(),
        voter_address: ev.voter,
        encrypted_vote_data: ev.encrypted_vote_data,
        submitted_at: ev.vote_time as i64,
        decryption_status: 0,
        transaction_id: event_id.to_string(),
        processing_success: true,
        processing_error: None,
    };
    Some(vec![
        SocialEventRow::AnonymousVote(vote),
        SocialEventRow::ProposalAnonymousVotersIncrement {
            proposal_id: ev.proposal_id.clone(),
        },
        SocialEventRow::GovernanceEventFromProposal {
            proposal_id: ev.proposal_id,
            event_type: "AnonymousVoteEvent".to_string(),
            event_data: data.clone(),
            event_id: event_id.to_string(),
            anonymous_voting_related: Some(true),
        },
    ])
}

fn process_vote_decryption_failed_event(
    data: &serde_json::Value,
    event_id: &str,
    _checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    #[derive(serde::Deserialize)]
    struct Ev {
        proposal_id: String,
        voter: String,
        failure_reason: String,
        #[serde(deserialize_with = "de_u64")]
        timestamp: u64,
    }
    let ev: Ev = deserialize_gov_ev("VoteDecryptionFailedEvent", event_id, data)?;
    let failure = NewVoteDecryptionFailure {
        proposal_id: ev.proposal_id.clone(),
        voter_address: ev.voter,
        failure_reason: ev.failure_reason,
        attempted_at: ev.timestamp as i64,
        encrypted_vote_length: None,
        transaction_id: event_id.to_string(),
    };
    Some(vec![
        SocialEventRow::VoteDecryptionFailure(failure),
        SocialEventRow::GovernanceEventFromProposal {
            proposal_id: ev.proposal_id,
            event_type: "VoteDecryptionFailedEvent".to_string(),
            event_data: data.clone(),
            event_id: event_id.to_string(),
            anonymous_voting_related: Some(true),
        },
    ])
}

fn process_delegate_panel_refreshed_event(
    data: &serde_json::Value,
    event_id: &str,
    checkpoint_timestamp_ms: u64,
    chain_order: GovernanceEventOrder,
) -> Option<Vec<SocialEventRow>> {
    #[derive(serde::Deserialize)]
    struct Ev {
        registry_id: String,
        #[serde(deserialize_with = "de_u64")]
        boundary_epoch: u64,
        #[serde(deserialize_with = "de_u8")]
        registry_type: u8,
    }
    let ev: Ev = deserialize_gov_ev("DelegatePanelRefreshedEvent", event_id, data)?;
    let boundary = ev.boundary_epoch as i64;
    let now_ms = common::chain_timestamp_ms(None, checkpoint_timestamp_ms);
    let up = GovernanceRegistryPanelBoundaryUpdate {
        registry_id: ev.registry_id.clone(),
        last_delegate_panel_boundary_epoch: boundary,
        updated_at: now_ms,
        transaction_id: event_id.to_string(),
        checkpoint_sequence: chain_order.checkpoint_sequence,
        transaction_index: chain_order.transaction_index,
        event_index: chain_order.event_index,
    };
    let gov_ev = NewGovernanceEvent {
        event_type: "DelegatePanelRefreshedEvent".to_string(),
        registry_type: ev.registry_type as i16,
        event_data: data.clone(),
        event_id: event_id.to_string(),
        created_at: governance_event_created_at(None, checkpoint_timestamp_ms),
        anonymous_voting_related: None,
        governance_registry_id: Some(ev.registry_id),
        proposal_id: None,
    };
    Some(vec![
        SocialEventRow::GovernanceRegistryPanelBoundary(up),
        SocialEventRow::GovernanceEvent(gov_ev),
    ])
}

fn process_governance_parameters_updated_event(
    data: &serde_json::Value,
    event_id: &str,
    governance_registry_id: Option<String>,
    checkpoint_timestamp_ms: u64,
) -> Option<Vec<SocialEventRow>> {
    #[derive(serde::Deserialize)]
    struct Ev {
        #[serde(deserialize_with = "de_u8")]
        registry_type: u8,
        #[serde(deserialize_with = "de_u64")]
        delegate_count: u64,
        #[serde(deserialize_with = "de_u64")]
        delegate_term_epochs: u64,
        #[serde(deserialize_with = "de_u64")]
        proposal_submission_cost: u64,
        #[serde(deserialize_with = "de_u64")]
        max_votes_per_user: u64,
        #[serde(deserialize_with = "de_u64")]
        quadratic_base_cost: u64,
        #[serde(deserialize_with = "de_u64")]
        voting_period_ms: u64,
        #[serde(deserialize_with = "de_u64")]
        quorum_votes: u64,
        #[serde(deserialize_with = "de_u64")]
        timestamp: u64,
    }
    let ev: Ev = deserialize_gov_ev("GovernanceParametersUpdatedEvent", event_id, data)?;
    let registry_type_i16 = ev.registry_type as i16;
    let Some(registry_id) = require_registry_id(
        governance_registry_id,
        event_id,
        "GovernanceParametersUpdated",
    ) else {
        return None;
    };
    let update = GovernanceRegistryUpdate {
        registry_type: registry_type_i16,
        registry_id: Some(registry_id.clone()),
        delegate_count: ev.delegate_count as i64,
        delegate_term_epochs: ev.delegate_term_epochs as i64,
        proposal_submission_cost: ev.proposal_submission_cost as i64,
        max_votes_per_user: ev.max_votes_per_user as i64,
        quadratic_base_cost: ev.quadratic_base_cost as i64,
        voting_period_ms: ev.voting_period_ms as i64,
        quorum_votes: ev.quorum_votes as i64,
        updated_at: ev.timestamp as i64,
        transaction_id: event_id.to_string(),
    };
    let gov_ev = NewGovernanceEvent {
        event_type: "GovernanceParametersUpdatedEvent".to_string(),
        registry_type: ev.registry_type as i16,
        event_data: data.clone(),
        event_id: event_id.to_string(),
        created_at: governance_event_created_at(Some(ev.timestamp as i64), checkpoint_timestamp_ms),
        anonymous_voting_related: None,
        governance_registry_id: Some(registry_id.clone()),
        proposal_id: None,
    };
    Some(vec![
        SocialEventRow::GovernanceRegistryUpdate(update),
        SocialEventRow::GovernanceEvent(gov_ev),
    ])
}

#[cfg(test)]
mod registry_cycle_isolation_tests {
    use super::{handle_governance_event, GovernanceEventOrder};
    use crate::handlers::SocialEventRow;

    fn order(
        checkpoint_sequence: i64,
        transaction_index: i64,
        event_index: i64,
    ) -> GovernanceEventOrder {
        GovernanceEventOrder {
            checkpoint_sequence,
            transaction_index,
            event_index,
        }
    }

    fn nomination(registry_id: &str) -> serde_json::Value {
        serde_json::json!({
            "nominee_address": "0xabc",
            "registry_type": 0,
            "scheduled_term_start_epoch": 90,
            "cycle_id": 1,
            "registry_id": registry_id,
        })
    }

    #[test]
    fn void_on_one_dao_does_not_target_the_other_cycle() {
        let rows_a = handle_governance_event(
            "DelegateNominatedEvent",
            &nomination("0xaaa"),
            "nom-a",
            None,
            1,
            order(1, 0, 0),
        )
        .expect("nomination A");
        let rows_b = handle_governance_event(
            "DelegateNominatedEvent",
            &nomination("0xbbb"),
            "nom-b",
            None,
            1,
            order(1, 0, 1),
        )
        .expect("nomination B");
        match &rows_a[0] {
            SocialEventRow::NominatedDelegate(row) => {
                assert_eq!(row.governance_registry_id, "0xaaa");
                assert_eq!(row.cycle_id, 1);
            }
            other => panic!("expected nominee row, got {other:?}"),
        }
        match &rows_b[0] {
            SocialEventRow::NominatedDelegate(row) => {
                assert_eq!(row.governance_registry_id, "0xbbb");
                assert_eq!(row.cycle_id, 1);
            }
            other => panic!("expected nominee row, got {other:?}"),
        }

        let voted = serde_json::json!({
            "target_address": "0xabc",
            "voter": "0xdef",
            "registry_type": 0,
            "is_active_delegate": false,
            "upvote": true,
            "new_upvote_count": 1,
            "new_downvote_count": 0,
            "cycle_id": 1,
            "registry_id": "0xaaa",
        });
        let vote_rows = handle_governance_event(
            "DelegateVotedEvent",
            &voted,
            "vote-a",
            Some("0xbbb".to_string()),
            2,
            order(1, 1, 0),
        )
        .expect("vote");
        match &vote_rows[0] {
            SocialEventRow::DelegateRating(row) => {
                assert_eq!(row.governance_registry_id, "0xaaa");
                assert_eq!(row.cycle_id, 1);
                assert_eq!(row.checkpoint_sequence, 1);
                assert_eq!(row.transaction_index, 1);
                assert_eq!(row.event_index, 0);
            }
            other => panic!("expected rating, got {other:?}"),
        }

        let voided = serde_json::json!({
            "nominee_address": "0xabc",
            "cycle_id": 1,
            "registry_type": 0,
            "registry_id": "0xaaa",
            "cleared_upvotes": 1,
            "cleared_downvotes": 0,
        });
        let void_rows = handle_governance_event(
            "NomineeVoidedEvent",
            &voided,
            "void-a",
            None,
            3,
            order(2, 0, 0),
        )
        .expect("void");
        match &void_rows[0] {
            SocialEventRow::NomineeVoided {
                governance_registry_id,
                cycle_id,
                status,
                ..
            } => {
                assert_eq!(governance_registry_id, "0xaaa");
                assert_eq!(*cycle_id, 1);
                assert_eq!(*status, 2);
            }
            other => panic!("expected void, got {other:?}"),
        }
    }

    fn rejection(
        cast_name: &str,
        registry_id: &str,
        chain: GovernanceEventOrder,
    ) -> GovernanceEventOrder {
        let data = serde_json::json!({
            "nominee_address": "0xnom",
            "delegate_address": "0xdel",
            "cycle_id": 4,
            "rejection_count": 1,
            "seated_count": 2,
            "registry_type": 3,
            "registry_id": registry_id,
        });
        let rows = handle_governance_event(cast_name, &data, "rej", None, 9_000, chain)
            .expect("rejection");
        match &rows[0] {
            SocialEventRow::NomineeRejectionVote(row) => GovernanceEventOrder {
                checkpoint_sequence: row.checkpoint_sequence,
                transaction_index: row.transaction_index,
                event_index: row.event_index,
            },
            other => panic!("expected rejection row, got {other:?}"),
        }
    }

    #[test]
    fn rejection_chain_order_breaks_timestamp_ties_inside_a_transaction_and_checkpoint() {
        let first = rejection("NomineeRejectionCastEvent", "0xdao", order(40, 2, 0));
        let later_in_same_tx =
            rejection("NomineeRejectionWithdrawnEvent", "0xdao", order(40, 2, 1));
        let later_tx_same_checkpoint =
            rejection("NomineeRejectionCastEvent", "0xdao", order(40, 3, 0));
        let next_checkpoint = rejection("NomineeRejectionCastEvent", "0xdao", order(41, 0, 0));

        assert!(later_in_same_tx > first);
        assert!(later_tx_same_checkpoint > later_in_same_tx);
        assert!(next_checkpoint > later_tx_same_checkpoint);
        assert_eq!(first.checkpoint_sequence, 40);
        assert_eq!(later_in_same_tx.event_index, 1);
        assert_eq!(later_tx_same_checkpoint.transaction_index, 3);
    }

    #[test]
    fn conflicting_registry_hint_keeps_the_event_registry_id() {
        let data = serde_json::json!({
            "nominee_address": "0xnom",
            "delegate_address": "0xdel",
            "cycle_id": 1,
            "rejection_count": 1,
            "seated_count": 1,
            "registry_type": 0,
            "registry_id": "0xevent",
        });
        let rows = handle_governance_event(
            "NomineeRejectionCastEvent",
            &data,
            "hint",
            Some("0xother".to_string()),
            1,
            order(1, 0, 0),
        )
        .expect("kept");
        match &rows[0] {
            SocialEventRow::NomineeRejectionVote(row) => {
                assert_eq!(row.governance_registry_id, "0xevent");
            }
            other => panic!("expected rejection row, got {other:?}"),
        }
    }
}
