// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

//! Enterprise workforce endpoints: org memory permissions, roles, spend approvals,
//! audit logs, and internal ingest for off-chain producers (oracle + memory relayer).

use axum::extract::{Extension, Path, Query, State};
use axum::http::HeaderMap;
use axum::Json;
use myso_indexer_alt_social_reader::OrganizationStatsWindow;
use myso_indexer_alt_social_schema::models::{
    AiCreditSpendApprovalRow, AuditLogRow, OrgInvitationRow, OrgMemoryPermissionRow,
    OrgRoleAssignmentRow, OrgRoleRow,
};
use serde::Deserialize;
use serde::Serialize;
use std::sync::Arc;

use crate::error::SocialError;
use crate::reader::enterprise::{
    AuditLogFilter, IngestApprovalRequest, IngestAuditLogsRequest, IngestMemoryUsageStatsRequest,
};
use crate::workflow_client::{memory_access_idempotency_key, WorkflowClient, WorkflowItemIngest};

use super::super::auth::WalletAuthContext;
use super::super::{page_params, AppState, PageParams};

fn check_sync_secret(
    headers: &HeaderMap,
    header_name: &str,
    env_var: &str,
) -> Result<(), SocialError> {
    if let Ok(secret) = std::env::var(env_var) {
        let provided = headers.get(header_name).and_then(|v| v.to_str().ok());
        if provided != Some(secret.as_str()) {
            return Err(SocialError::bad_request("invalid sync secret"));
        }
    }
    Ok(())
}

pub(crate) fn check_required_sync_secret(
    headers: &HeaderMap,
    header_name: &str,
    env_var: &str,
) -> Result<(), SocialError> {
    let secret = std::env::var(env_var)
        .map_err(|_| SocialError::bad_request("internal sync secret is not configured"))?;
    let provided = headers
        .get(header_name)
        .and_then(|value| value.to_str().ok());
    if provided != Some(secret.as_str()) {
        return Err(SocialError::bad_request("invalid sync secret"));
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
pub struct MemberQuery {
    pub member: Option<String>,
    #[serde(default = "default_active_only")]
    pub active_only: bool,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
    pub page: Option<i64>,
}

impl MemberQuery {
    fn page_params(&self) -> PageParams {
        page_params(self.limit, self.offset, self.page)
    }
}

fn default_active_only() -> bool {
    true
}

pub async fn list_org_memory_permissions(
    State(state): State<Arc<AppState>>,
    Path(organization_id): Path<String>,
    Query(query): Query<MemberQuery>,
) -> Result<Json<Vec<OrgMemoryPermissionRow>>, SocialError> {
    let rows = state
        .reader
        .list_org_memory_permissions(
            &organization_id,
            query.member.as_deref(),
            query.active_only,
            query.page_params().limit(),
            query.page_params().offset(),
        )
        .await?;
    Ok(Json(rows))
}

/// Service-to-service read of org memory grants. Callers send `x-internal-sync-secret`.
pub async fn list_org_memory_permissions_internal(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(organization_id): Path<String>,
    Query(query): Query<MemberQuery>,
) -> Result<Json<Vec<OrgMemoryPermissionRow>>, SocialError> {
    check_required_sync_secret(&headers, "x-internal-sync-secret", "INTERNAL_SYNC_SECRET")?;
    let rows = state
        .reader
        .list_org_memory_permissions(
            &organization_id,
            query.member.as_deref(),
            query.active_only,
            query.page_params().limit(),
            query.page_params().offset(),
        )
        .await?;
    Ok(Json(rows))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrgAccessQuery {
    pub member: String,
    pub permission: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrgAccessResponse {
    pub organization_id: String,
    pub member: String,
    pub permission: String,
    pub allowed: bool,
    pub evidence_source: &'static str,
}

/// Service-to-service mirror of the exact dashboard/auditor read gate used by
/// `org_role` middleware. The internal caller still has to bind this result to
/// its authenticated organization and wallet before exposing any data.
pub async fn check_org_access_internal(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(organization_id): Path<String>,
    Query(query): Query<OrgAccessQuery>,
) -> Result<Json<OrgAccessResponse>, SocialError> {
    check_required_sync_secret(&headers, "x-internal-sync-secret", "INTERNAL_SYNC_SECRET")?;
    let member = query.member.trim();
    let valid_member = member.strip_prefix("0x").unwrap_or(member);
    if valid_member.is_empty()
        || valid_member.len() > 64
        || !valid_member.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(SocialError::bad_request(
            "invalid organization member address",
        ));
    }
    let required = match query.permission.as_str() {
        "dashboard_viewer" => super::super::auth::OrgAccessRequirement::DashboardViewer,
        "auditor" => super::super::auth::OrgAccessRequirement::Auditor,
        _ => {
            return Err(SocialError::bad_request(
                "unsupported organization read permission",
            ))
        }
    };
    let allowed = super::super::auth::caller_has_org_permission(
        &state.reader,
        member,
        &organization_id,
        required,
    )
    .await?;
    Ok(Json(OrgAccessResponse {
        organization_id,
        member: member.to_string(),
        permission: query.permission,
        allowed,
        evidence_source: "same_indexed_active_permission_rows_as_org_role_middleware",
    }))
}

pub async fn list_org_roles(
    State(state): State<Arc<AppState>>,
    Path(organization_id): Path<String>,
    Query(query): Query<MemberQuery>,
) -> Result<Json<Vec<OrgRoleRow>>, SocialError> {
    let rows = state
        .reader
        .list_org_roles(
            &organization_id,
            query.page_params().limit(),
            query.page_params().offset(),
        )
        .await?;
    Ok(Json(rows))
}

pub async fn list_org_role_assignments(
    State(state): State<Arc<AppState>>,
    Path(organization_id): Path<String>,
    Query(query): Query<MemberQuery>,
) -> Result<Json<Vec<OrgRoleAssignmentRow>>, SocialError> {
    let rows = state
        .reader
        .list_org_role_assignments(
            &organization_id,
            query.member.as_deref(),
            query.active_only,
            query.page_params().limit(),
            query.page_params().offset(),
        )
        .await?;
    Ok(Json(rows))
}

#[derive(Debug, Deserialize)]
pub struct InvitationsQuery {
    pub invitee: Option<String>,
    pub status: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
    pub page: Option<i64>,
}

impl InvitationsQuery {
    fn page_params(&self) -> PageParams {
        page_params(self.limit, self.offset, self.page)
    }
}

pub async fn list_org_invitations(
    State(state): State<Arc<AppState>>,
    Path(organization_id): Path<String>,
    Query(query): Query<InvitationsQuery>,
) -> Result<Json<Vec<OrgInvitationRow>>, SocialError> {
    let rows = state
        .reader
        .list_org_invitations(
            &organization_id,
            query.invitee.as_deref(),
            query.status.as_deref(),
            query.page_params().limit(),
            query.page_params().offset(),
        )
        .await?;
    Ok(Json(rows))
}

/// Recipient inbox projection. It returns only pending invitations for the
/// addressed wallet; the indexed rows are informational and never authorize
/// acceptance without the invitee signing the matching Move action.
pub async fn list_profile_org_invitations(
    State(state): State<Arc<AppState>>,
    Path(address): Path<String>,
    Query(query): Query<PageParams>,
) -> Result<Json<Vec<OrgInvitationRow>>, SocialError> {
    let hex = address.strip_prefix("0x").unwrap_or(&address);
    if hex.is_empty() || hex.len() > 64 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(SocialError::bad_request("Invalid invitee address"));
    }
    let address = format!("0x{:0>64}", hex.to_ascii_lowercase());
    let rows = state
        .reader
        .list_org_invitations_for_invitee(
            &address,
            query.limit().clamp(1, 100),
            query.offset().max(0).min(100_000),
        )
        .await?;
    Ok(Json(rows))
}

#[derive(Debug, Deserialize)]
pub struct ApprovalsQuery {
    pub status: Option<String>,
    pub agent: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
    pub page: Option<i64>,
}

impl ApprovalsQuery {
    fn page_params(&self) -> PageParams {
        page_params(self.limit, self.offset, self.page)
    }
}

pub async fn list_profile_spend_approvals(
    State(state): State<Arc<AppState>>,
    Path(address): Path<String>,
    Query(query): Query<ApprovalsQuery>,
    auth: Option<Extension<WalletAuthContext>>,
) -> Result<Json<Vec<AiCreditSpendApprovalRow>>, SocialError> {
    if let Some(auth) = auth.as_ref() {
        if !auth
            .sender_address
            .trim_start_matches("0x")
            .eq_ignore_ascii_case(address.trim_start_matches("0x"))
        {
            return Err(SocialError::forbidden(
                "AI credit approvals are outside the authenticated wallet scope",
            ));
        }
    }
    let rows = state
        .reader
        .list_spend_approvals_by_owner(
            &address,
            query.status.as_deref(),
            query.agent.as_deref(),
            query.page_params().limit(),
            query.page_params().offset(),
        )
        .await?;
    Ok(Json(rows))
}

#[derive(Debug, Deserialize)]
pub struct SpendBreakdownQuery {
    pub window: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
    pub page: Option<i64>,
}

impl SpendBreakdownQuery {
    fn page_params(&self) -> PageParams {
        page_params(self.limit, self.offset, self.page)
    }
}

pub async fn list_org_spend_breakdown(
    State(state): State<Arc<AppState>>,
    Path(organization_id): Path<String>,
    Query(query): Query<SpendBreakdownQuery>,
) -> Result<Json<Vec<myso_indexer_alt_social_reader::AgentSpendBreakdownEntry>>, SocialError> {
    let window = query
        .window
        .as_deref()
        .and_then(OrganizationStatsWindow::parse)
        .unwrap_or(OrganizationStatsWindow::All);
    let params = query.page_params();
    let rows = state
        .reader
        .list_agent_spend_breakdown(&organization_id, window, params.limit(), params.offset())
        .await?;
    Ok(Json(rows))
}

pub async fn list_org_spend_approvals(
    State(state): State<Arc<AppState>>,
    Path(organization_id): Path<String>,
    Query(query): Query<ApprovalsQuery>,
) -> Result<Json<Vec<AiCreditSpendApprovalRow>>, SocialError> {
    let rows = state
        .reader
        .list_spend_approvals_by_org(
            &organization_id,
            query.status.as_deref(),
            query.agent.as_deref(),
            query.page_params().limit(),
            query.page_params().offset(),
        )
        .await?;
    Ok(Json(rows))
}

#[derive(Debug, Deserialize)]
pub struct AuditLogQuery {
    pub action: Option<String>,
    pub actor: Option<String>,
    pub target_type: Option<String>,
    pub source: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
    pub page: Option<i64>,
}

impl AuditLogQuery {
    fn filter(&self) -> AuditLogFilter {
        AuditLogFilter {
            action: self.action.clone(),
            actor: self.actor.clone(),
            target_type: self.target_type.clone(),
            source: self.source.clone(),
        }
    }

    fn page_params(&self) -> PageParams {
        page_params(self.limit, self.offset, self.page)
    }
}

pub async fn list_org_audit_logs(
    State(state): State<Arc<AppState>>,
    Path(organization_id): Path<String>,
    Query(query): Query<AuditLogQuery>,
) -> Result<Json<Vec<AuditLogRow>>, SocialError> {
    let rows = state
        .reader
        .list_audit_logs_for_org(
            &organization_id,
            &query.filter(),
            query.page_params().limit(),
            query.page_params().offset(),
        )
        .await?;
    Ok(Json(rows))
}

pub async fn list_profile_audit_logs(
    State(state): State<Arc<AppState>>,
    Path(address): Path<String>,
    Query(query): Query<AuditLogQuery>,
) -> Result<Json<Vec<AuditLogRow>>, SocialError> {
    let rows = state
        .reader
        .list_audit_logs_for_actor(
            &address,
            &query.filter(),
            query.page_params().limit(),
            query.page_params().offset(),
        )
        .await?;
    Ok(Json(rows))
}

// ==== Internal ingest (shared-secret gated) ====

/// Oracle upserts a `requested` approval row when preflight rejects an over-threshold spend.
pub async fn ingest_approval_internal(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<IngestApprovalRequest>,
) -> Result<Json<serde_json::Value>, SocialError> {
    check_sync_secret(
        &headers,
        "x-ai-credit-sync-secret",
        "AI_CREDIT_USAGE_SYNC_SECRET",
    )?;
    state.reader.ingest_requested_approval(req).await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

/// Stored memory totals for one account. The caller must already be authenticated;
/// this handler does not accept a different account than the path names.
pub async fn get_account_memory_usage(
    State(state): State<Arc<AppState>>,
    Path(account_id): Path<String>,
) -> Result<Json<serde_json::Value>, SocialError> {
    let hex = account_id
        .trim()
        .strip_prefix("0x")
        .unwrap_or(account_id.trim());
    if hex.is_empty() || hex.len() > 64 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(SocialError::bad_request("invalid memory account id"));
    }
    let account_id = format!("0x{:0>64}", hex.to_ascii_lowercase());
    let agents = state
        .reader
        .list_memory_usage_for_account(&account_id)
        .await?;
    Ok(Json(serde_json::json!({ "agents": agents })))
}

/// Memory relayer pushes per-agent usage aggregates.
pub async fn ingest_memory_usage_stats_internal(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<IngestMemoryUsageStatsRequest>,
) -> Result<Json<serde_json::Value>, SocialError> {
    check_sync_secret(
        &headers,
        "x-memory-usage-sync-secret",
        "MEMORY_USAGE_SYNC_SECRET",
    )?;
    let upserted = state.reader.ingest_memory_usage_stats(req).await?;
    Ok(Json(
        serde_json::json!({ "ok": true, "upserted": upserted }),
    ))
}

/// Off-chain services push audit entries (idempotent per `idempotency_key`).
pub async fn ingest_audit_logs_internal(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<IngestAuditLogsRequest>,
) -> Result<Json<serde_json::Value>, SocialError> {
    check_sync_secret(&headers, "x-audit-sync-secret", "AUDIT_SYNC_SECRET")?;
    let inserted = state.reader.ingest_audit_logs(req).await?;
    Ok(Json(
        serde_json::json!({ "ok": true, "inserted": inserted }),
    ))
}

#[derive(Debug, Clone, Deserialize)]
pub struct IngestMemoryAccessRequest {
    /// Org admin / owner inbox recipient.
    pub recipient_address: String,
    pub organization_id: String,
    pub account_id: String,
    pub org_memory_group_id: String,
    pub member_address: String,
    pub permissions_mask: i64,
    pub agent_object_id: Option<String>,
    pub title: Option<String>,
    pub body: Option<String>,
}

/// Memory relayer (or other producers) surface a memory access approval inbox item.
pub async fn ingest_memory_access_request_internal(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<IngestMemoryAccessRequest>,
) -> Result<Json<serde_json::Value>, SocialError> {
    check_sync_secret(
        &headers,
        "x-memory-access-sync-secret",
        "MEMORY_ACCESS_SYNC_SECRET",
    )?;

    if req.recipient_address.is_empty()
        || req.organization_id.is_empty()
        || req.account_id.is_empty()
        || req.org_memory_group_id.is_empty()
        || req.member_address.is_empty()
    {
        return Err(SocialError::bad_request(
            "recipient_address, organization_id, account_id, org_memory_group_id, and member_address are required",
        ));
    }

    let Some(workflow) = state.workflow.clone() else {
        return Ok(Json(
            serde_json::json!({ "ok": true, "workflow": "disabled" }),
        ));
    };

    let idempotency_key = memory_access_idempotency_key(
        &req.organization_id,
        &req.member_address,
        req.permissions_mask,
    );
    let title = req
        .title
        .clone()
        .unwrap_or_else(|| "Org memory access requested".to_string());
    let body = req.body.clone().or_else(|| {
        Some(format!(
            "Agent {} requested org memory permissions (mask {})",
            req.member_address, req.permissions_mask
        ))
    });
    let item = WorkflowItemIngest {
        idempotency_key,
        recipient_address: req.recipient_address.clone(),
        item_type: "memory_access_request".to_string(),
        title,
        body,
        payload: serde_json::json!({
            "organization_id": req.organization_id,
            "account_id": req.account_id,
            "org_memory_group_id": req.org_memory_group_id,
            "member_address": req.member_address,
            "permissions_mask": req.permissions_mask,
            "agent_object_id": req.agent_object_id,
        }),
        organization_id: Some(req.organization_id.clone()),
        account_id: Some(req.account_id.clone()),
        source_service: "social_server".to_string(),
        action_deadline_ms: None,
    };

    spawn_memory_access_workflow_ingest(workflow, item);

    Ok(Json(serde_json::json!({ "ok": true })))
}

fn spawn_memory_access_workflow_ingest(workflow: WorkflowClient, item: WorkflowItemIngest) {
    tokio::spawn(async move {
        if let Err(err) = workflow.ingest_item(&item).await {
            tracing::warn!(error = %err, "failed to ingest memory access workflow item");
        }
    });
}

/// Canonical org metadata for internal services (sidecar, memory relayer, SDK proxy).
/// social-server is the single authority for this data — other services must never
/// re-derive `org_memory_group_id` locally.
#[derive(Debug, serde::Serialize)]
pub struct OrgSummaryResponse {
    pub organization_id: String,
    pub principal_owner: String,
    pub account_id: String,
    pub org_memory_group_id: Option<String>,
}

pub async fn get_org_summary_internal(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(organization_id): Path<String>,
) -> Result<Json<OrgSummaryResponse>, SocialError> {
    check_required_sync_secret(&headers, "x-internal-sync-secret", "INTERNAL_SYNC_SECRET")?;

    let org = state
        .reader
        .get_agentic_organization(&organization_id)
        .await?
        .ok_or_else(|| SocialError::not_found("organization"))?;

    Ok(Json(OrgSummaryResponse {
        organization_id: org.organization_id,
        principal_owner: org.principal_owner,
        account_id: org.account_id,
        org_memory_group_id: org.org_memory_group_id,
    }))
}

/// Row ceiling for the internal control-plane snapshot, which deliberately returns a
/// fixed window rather than a page (it has no pagination parameters).
const INTERNAL_SNAPSHOT_LIMIT: i64 = 500;

/// Internal organization control-plane snapshot for authenticated agent gateways.
/// The gateway separately verifies that its principal owns or belongs to this org.
pub async fn get_org_control_internal(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(organization_id): Path<String>,
) -> Result<Json<serde_json::Value>, SocialError> {
    check_required_sync_secret(&headers, "x-internal-sync-secret", "INTERNAL_SYNC_SECRET")?;

    let organization = state
        .reader
        .get_agentic_organization(&organization_id)
        .await?
        .ok_or_else(|| SocialError::not_found("organization"))?;
    let agents = state
        .reader
        .list_sub_agents(&organization.principal_owner, false, 500, 0)
        .await?
        .sub_agents
        .into_iter()
        .filter(|agent| agent.organization_id.as_deref() == Some(organization_id.as_str()))
        .collect::<Vec<_>>();
    let roles = state
        .reader
        .list_org_roles(&organization_id, INTERNAL_SNAPSHOT_LIMIT, 0)
        .await?;
    let role_assignments = state
        .reader
        .list_org_role_assignments(&organization_id, None, false, INTERNAL_SNAPSHOT_LIMIT, 0)
        .await?;
    let invitations = state
        .reader
        .list_org_invitations(&organization_id, None, None, INTERNAL_SNAPSHOT_LIMIT, 0)
        .await?;
    let messaging_groups = state
        .reader
        .get_messaging_agent_groups(&organization_id, 200, 0)
        .await?;

    Ok(Json(serde_json::json!({
        "organization": organization,
        "agents": agents,
        "roles": roles,
        "roleAssignments": role_assignments,
        "invitations": invitations,
        "messagingGroups": messaging_groups,
    })))
}
