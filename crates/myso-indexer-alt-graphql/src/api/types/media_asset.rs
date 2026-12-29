// Copyright (c) The Social Proof Foundation, LLC.
// SPDX-License-Identifier: Apache-2.0

use async_graphql::Context;
use async_graphql::Object;
use myso_indexer_alt_social_reader::{
    AncestrySnapshotRow, CompositionAnalysisRow, DerivativeEdgeRow, LicenseOfferDisableRow,
    MediaAssetRightsUpdateRow, MediaAssetRow, MediaAssetUsageRow, ResolvedObligationRow,
    ResolvedPolicyRow, RevenueManifestRow,
};

use crate::api::scalars::date_time::DateTime;
use crate::api::types::governance::Proposal;
use crate::api::types::media_asset_enums::{
    DerivativeRelationshipType, MediaAssetKind, MediaAssetMediaType, MediaAssetOriginalityStatus,
    MediaAssetProvenanceStatus, PostCompositionStatus, PostMonetizationStatus,
};

use crate::api::scalars::json::Json;

/// Mirrors `social_contracts::media_asset::public_domain_owner()`: the keyless owner of
/// public-domain works, which no revenue split may pay.
const PUBLIC_DOMAIN_OWNER: &str = "cc";

fn is_public_domain_owner(address: &str) -> bool {
    let hex = address.trim().trim_start_matches("0x").trim_start_matches('0');
    hex.eq_ignore_ascii_case(PUBLIC_DOMAIN_OWNER)
}

#[derive(Clone)]
pub(crate) struct MediaAsset {
    inner: MediaAssetRow,
}

impl MediaAsset {
    pub(crate) fn from_row(inner: MediaAssetRow) -> Self {
        Self { inner }
    }

    fn split_beneficiaries(&self) -> Vec<&str> {
        self.inner
            .beneficiary_splits
            .as_ref()
            .and_then(|v| v.as_array())
            .map(|splits| {
                splits
                    .iter()
                    .filter_map(|s| s.get("beneficiary").and_then(|b| b.as_str()))
                    .collect()
            })
            .unwrap_or_default()
    }
}

#[Object]
impl MediaAsset {
    async fn media_asset_id(&self) -> &str {
        &self.inner.media_asset_id
    }

    async fn media_type(&self) -> MediaAssetMediaType {
        MediaAssetMediaType::from(self.inner.media_type)
    }

    async fn asset_kind(&self) -> MediaAssetKind {
        MediaAssetKind::from(self.inner.asset_kind)
    }

    async fn originality_status(&self) -> MediaAssetOriginalityStatus {
        MediaAssetOriginalityStatus::from(self.inner.originality_status)
    }

    async fn provenance_status(&self) -> MediaAssetProvenanceStatus {
        MediaAssetProvenanceStatus::from(self.inner.provenance_status)
    }

    async fn lineage_parent_id(&self) -> Option<&str> {
        self.inner.lineage_parent_id.as_deref()
    }

    async fn rights_version(&self) -> i64 {
        self.inner.rights_version
    }

    async fn economics_version(&self) -> i64 {
        self.inner.economics_version
    }

    async fn authorization_version(&self) -> i64 {
        self.inner.authorization_version
    }

    async fn future_usage_paused(&self) -> bool {
        self.inner.future_usage_paused
    }

    async fn registered_by(&self) -> &str {
        &self.inner.registered_by
    }

    /// Owned by the public-domain address: nobody is paid when a post uses it.
    async fn is_public_domain(&self) -> bool {
        let beneficiaries = self.split_beneficiaries();
        if beneficiaries.is_empty() {
            return is_public_domain_owner(&self.inner.registered_by);
        }
        beneficiaries.into_iter().all(is_public_domain_owner)
    }

    async fn registered_at(&self) -> i64 {
        self.inner.registered_at
    }

    async fn verified_at(&self) -> Option<i64> {
        self.inner.verified_at
    }

    async fn usages(
        &self,
        ctx: &Context<'_>,
        limit: Option<u64>,
        offset: Option<u64>,
    ) -> Option<Vec<MediaAssetUsage>> {
        let reader_opt = ctx
            .data_opt::<std::sync::Arc<Option<myso_indexer_alt_social_reader::SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        let limit = limit.unwrap_or(20).min(100) as i64;
        let offset = offset.unwrap_or(0) as i64;
        reader
            .list_media_asset_usages(&self.inner.media_asset_id, limit, offset)
            .await
            .ok()
            .map(|rows| rows.into_iter().map(MediaAssetUsage::from_row).collect())
    }

    async fn license_terms(
        &self,
        ctx: &Context<'_>,
        limit: Option<u64>,
        offset: Option<u64>,
    ) -> Option<Vec<LicenseTemplateTerms>> {
        let reader_opt = ctx
            .data_opt::<std::sync::Arc<Option<myso_indexer_alt_social_reader::SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        let limit = limit.unwrap_or(20).min(100) as i64;
        let offset = offset.unwrap_or(0) as i64;
        reader
            .list_license_templates_for_asset(&self.inner.media_asset_id, limit, offset)
            .await
            .ok()
            .map(|rows| {
                rows.into_iter()
                    .map(LicenseTemplateTerms::from_row)
                    .collect()
            })
    }

    async fn license_instances(
        &self,
        ctx: &Context<'_>,
        limit: Option<u64>,
        offset: Option<u64>,
    ) -> Option<Vec<MediaAssetLicenseInstance>> {
        let reader_opt = ctx
            .data_opt::<std::sync::Arc<Option<myso_indexer_alt_social_reader::SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        let limit = limit.unwrap_or(20).min(100) as i64;
        let offset = offset.unwrap_or(0) as i64;
        reader
            .list_license_instances_for_asset(&self.inner.media_asset_id, limit, offset)
            .await
            .ok()
            .map(|rows| {
                rows.into_iter()
                    .map(MediaAssetLicenseInstance::from_row)
                    .collect()
            })
    }

    async fn derivative_graph(
        &self,
        ctx: &Context<'_>,
        limit: Option<u64>,
        offset: Option<u64>,
    ) -> Option<DerivativeGraph> {
        let reader_opt = ctx
            .data_opt::<std::sync::Arc<Option<myso_indexer_alt_social_reader::SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        let limit = limit.unwrap_or(50).min(200) as i64;
        let offset = offset.unwrap_or(0) as i64;
        let parent_edges = reader
            .list_derivative_edges_for_child(&self.inner.media_asset_id, limit, offset)
            .await
            .ok()?;
        let child_edges = reader
            .list_derivative_edges_for_parent(&self.inner.media_asset_id, limit, offset)
            .await
            .ok()?;
        Some(DerivativeGraph {
            asset_id: self.inner.media_asset_id.clone(),
            parent_edges,
            child_edges,
        })
    }

    async fn ancestry(&self, ctx: &Context<'_>) -> Option<AncestrySnapshot> {
        let reader_opt = ctx
            .data_opt::<std::sync::Arc<Option<myso_indexer_alt_social_reader::SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        reader
            .get_ancestry_snapshot(&self.inner.media_asset_id)
            .await
            .ok()
            .flatten()
            .map(AncestrySnapshot::from_row)
    }

    /// License offers the licensor has disabled; any offer not listed is still available.
    async fn disabled_license_offers(
        &self,
        ctx: &Context<'_>,
    ) -> Option<Vec<DisabledLicenseOffer>> {
        let reader_opt = ctx
            .data_opt::<std::sync::Arc<Option<myso_indexer_alt_social_reader::SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        reader
            .list_disabled_license_offers(&self.inner.media_asset_id)
            .await
            .ok()
            .map(|rows| {
                rows.into_iter()
                    .map(|inner| DisabledLicenseOffer { inner })
                    .collect()
            })
    }

    async fn resolved_policy(&self, ctx: &Context<'_>) -> Option<ResolvedPolicy> {
        let reader_opt = ctx
            .data_opt::<std::sync::Arc<Option<myso_indexer_alt_social_reader::SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        reader
            .get_resolved_policy(&self.inner.media_asset_id)
            .await
            .ok()
            .flatten()
            .map(ResolvedPolicy::from_row)
    }

    async fn rights_disputes_submitted(&self, ctx: &Context<'_>) -> Option<i64> {
        let reader_opt = ctx
            .data_opt::<std::sync::Arc<Option<myso_indexer_alt_social_reader::SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        reader
            .count_media_asset_rights_disputes_submitted(&self.inner.media_asset_id)
            .await
            .ok()
    }

    async fn active_rights_proposal(&self, ctx: &Context<'_>) -> Option<Proposal> {
        let reader_opt = ctx
            .data_opt::<std::sync::Arc<Option<myso_indexer_alt_social_reader::SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        let proposal_id = reader
            .get_active_rights_proposal_for_asset(&self.inner.media_asset_id)
            .await
            .ok()??;
        reader
            .get_proposal_by_id(&proposal_id)
            .await
            .ok()
            .flatten()
            .map(Proposal::from_row)
    }

    async fn rights_proposals(
        &self,
        ctx: &Context<'_>,
        limit: Option<u64>,
        offset: Option<u64>,
    ) -> Option<Vec<Proposal>> {
        let reader_opt = ctx
            .data_opt::<std::sync::Arc<Option<myso_indexer_alt_social_reader::SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        let limit = limit.unwrap_or(20).min(100) as i64;
        let offset = offset.unwrap_or(0) as i64;
        let links = reader
            .list_media_asset_rights_proposals(&self.inner.media_asset_id, limit, offset)
            .await
            .ok()?;
        let mut proposals = Vec::with_capacity(links.len());
        for link in links {
            if let Ok(Some(row)) = reader.get_proposal_by_id(&link.proposal_id).await {
                proposals.push(Proposal::from_row(row));
            }
        }
        Some(proposals)
    }

    async fn rights_updates(
        &self,
        ctx: &Context<'_>,
        limit: Option<u64>,
        offset: Option<u64>,
    ) -> Option<Vec<MediaAssetRightsUpdate>> {
        let reader_opt = ctx
            .data_opt::<std::sync::Arc<Option<myso_indexer_alt_social_reader::SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        let limit = limit.unwrap_or(20).min(100) as i64;
        let offset = offset.unwrap_or(0) as i64;
        reader
            .list_media_asset_rights_updates(&self.inner.media_asset_id, limit, offset)
            .await
            .ok()
            .map(|rows| {
                rows.into_iter()
                    .map(MediaAssetRightsUpdate::from_row)
                    .collect()
            })
    }

    /// Active rights dispute including the committed beneficiary target.
    async fn active_rights_proposal_link(
        &self,
        ctx: &Context<'_>,
    ) -> Option<MediaAssetRightsProposalLink> {
        let reader_opt = ctx
            .data_opt::<std::sync::Arc<Option<myso_indexer_alt_social_reader::SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        let proposal_id = reader
            .get_active_rights_proposal_for_asset(&self.inner.media_asset_id)
            .await
            .ok()??;
        MediaAssetRightsProposalLink::load(reader, &proposal_id).await
    }

    /// Rights disputes for this asset, including the committed beneficiary target.
    async fn rights_proposal_links(
        &self,
        ctx: &Context<'_>,
        limit: Option<u64>,
        offset: Option<u64>,
    ) -> Option<Vec<MediaAssetRightsProposalLink>> {
        let reader_opt = ctx
            .data_opt::<std::sync::Arc<Option<myso_indexer_alt_social_reader::SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        let limit = limit.unwrap_or(20).min(100) as i64;
        let offset = offset.unwrap_or(0) as i64;
        let links = reader
            .list_media_asset_rights_proposals(&self.inner.media_asset_id, limit, offset)
            .await
            .ok()?;
        let mut out = Vec::with_capacity(links.len());
        for link in links {
            if let Some(item) = MediaAssetRightsProposalLink::from_row(reader, link).await {
                out.push(item);
            }
        }
        Some(out)
    }
}

fn bytes_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(2 + bytes.len() * 2);
    out.push_str("0x");
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// Beneficiary a rights dispute committed at submit. Not a field on generic `Proposal`.
#[derive(Clone)]
pub(crate) struct MediaAssetRightsTarget {
    kind: i16,
    beneficiary_address: String,
    vault_id: Option<String>,
    username: Option<String>,
    identity_hash: Option<String>,
    identity_source: Option<i16>,
}

#[Object]
impl MediaAssetRightsTarget {
    async fn kind(&self) -> i32 {
        self.kind as i32
    }

    async fn beneficiary_address(&self) -> &str {
        &self.beneficiary_address
    }

    async fn vault_id(&self) -> Option<&str> {
        self.vault_id.as_deref()
    }

    async fn username(&self) -> Option<&str> {
        self.username.as_deref()
    }

    async fn identity_hash(&self) -> Option<&str> {
        self.identity_hash.as_deref()
    }

    async fn identity_source(&self) -> Option<i32> {
        self.identity_source.map(|value| value as i32)
    }
}

/// Governance proposal plus the beneficiary target stored on the media-asset link.
#[derive(Clone)]
pub(crate) struct MediaAssetRightsProposalLink {
    media_asset_id: String,
    proposal: Proposal,
    target: MediaAssetRightsTarget,
    status: i16,
    claims_commitment: String,
}

impl MediaAssetRightsProposalLink {
    pub(crate) async fn load(
        reader: &myso_indexer_alt_social_reader::SocialPgReader,
        proposal_id: &str,
    ) -> Option<Self> {
        let link = reader
            .get_latest_governance_link_for_proposal(proposal_id)
            .await
            .ok()??;
        Self::from_row(reader, link).await
    }

    pub(crate) async fn from_row(
        reader: &myso_indexer_alt_social_reader::SocialPgReader,
        link: myso_indexer_alt_social_schema::models::MediaAssetGovernanceLinkRow,
    ) -> Option<Self> {
        let row = reader.get_proposal_by_id(&link.proposal_id).await.ok()??;
        Some(Self {
            media_asset_id: link.media_asset_id,
            proposal: Proposal::from_row(row),
            target: MediaAssetRightsTarget {
                kind: link.target_kind,
                beneficiary_address: link.beneficiary_address,
                vault_id: link.target_vault_id,
                username: link.target_username,
                identity_hash: link.identity_hash,
                identity_source: link.identity_source,
            },
            status: link.status,
            claims_commitment: bytes_hex(&link.claims_commitment),
        })
    }
}

#[Object]
impl MediaAssetRightsProposalLink {
    /// The disputed media asset.
    async fn media_asset_id(&self) -> &str {
        &self.media_asset_id
    }

    async fn media_asset(&self, ctx: &Context<'_>) -> Option<MediaAsset> {
        let reader_opt = ctx
            .data_opt::<std::sync::Arc<Option<myso_indexer_alt_social_reader::SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        reader
            .get_media_asset_by_id(&self.media_asset_id)
            .await
            .ok()
            .flatten()
            .map(MediaAsset::from_row)
    }

    async fn proposal(&self) -> &Proposal {
        &self.proposal
    }

    async fn target(&self) -> &MediaAssetRightsTarget {
        &self.target
    }

    async fn status(&self) -> i32 {
        self.status as i32
    }

    async fn claims_commitment(&self) -> &str {
        &self.claims_commitment
    }
}

#[derive(Clone)]
pub(crate) struct DerivativeGraph {
    asset_id: String,
    parent_edges: Vec<DerivativeEdgeRow>,
    child_edges: Vec<DerivativeEdgeRow>,
}

#[Object]
impl DerivativeGraph {
    async fn asset_id(&self) -> &str {
        &self.asset_id
    }

    async fn parent_edges(&self) -> Vec<DerivativeEdge> {
        self.parent_edges
            .iter()
            .cloned()
            .map(DerivativeEdge::from_row)
            .collect()
    }

    async fn child_edges(&self) -> Vec<DerivativeEdge> {
        self.child_edges
            .iter()
            .cloned()
            .map(DerivativeEdge::from_row)
            .collect()
    }
}

#[derive(Clone)]
pub(crate) struct DerivativeEdge {
    inner: DerivativeEdgeRow,
}

impl DerivativeEdge {
    pub(crate) fn from_row(inner: DerivativeEdgeRow) -> Self {
        Self { inner }
    }
}

#[Object]
impl DerivativeEdge {
    async fn child_asset_id(&self) -> &str {
        &self.inner.child_asset_id
    }

    async fn parent_asset_id(&self) -> &str {
        &self.inner.parent_asset_id
    }

    async fn relationship_id(&self) -> i64 {
        self.inner.relationship_id
    }

    async fn relationship_type(&self) -> DerivativeRelationshipType {
        DerivativeRelationshipType::from(self.inner.relationship_type)
    }

    async fn license_instance_id(&self) -> &str {
        &self.inner.license_instance_id
    }

    async fn template_version_id(&self) -> &str {
        &self.inner.template_version_id
    }

    async fn parent_share_bps(&self) -> i64 {
        self.inner.parent_share_bps
    }

    async fn ancestry_version(&self) -> i64 {
        self.inner.ancestry_version
    }
}

#[derive(Clone)]
pub(crate) struct AncestrySnapshot {
    inner: AncestrySnapshotRow,
}

impl AncestrySnapshot {
    pub(crate) fn from_row(inner: AncestrySnapshotRow) -> Self {
        Self { inner }
    }
}

#[Object]
impl AncestrySnapshot {
    async fn media_asset_id(&self) -> &str {
        &self.inner.media_asset_id
    }

    async fn ancestry_version(&self) -> i64 {
        self.inner.ancestry_version
    }

    async fn ancestor_ids(&self) -> Option<Json> {
        Json::try_from(self.inner.ancestor_ids.clone()).ok()
    }

    async fn ancestry_hash(&self) -> Option<&str> {
        self.inner.ancestry_hash.as_deref()
    }
}

#[derive(Clone)]
pub(crate) struct ResolvedPolicy {
    inner: ResolvedPolicyRow,
}

impl ResolvedPolicy {
    pub(crate) fn from_row(inner: ResolvedPolicyRow) -> Self {
        Self { inner }
    }
}

#[Object]
impl ResolvedPolicy {
    async fn media_asset_id(&self) -> &str {
        &self.inner.media_asset_id
    }

    async fn policy_version(&self) -> i64 {
        self.inner.policy_version
    }

    async fn effective_rights(&self) -> i64 {
        self.inner.effective_rights
    }

    async fn derivatives_allowed(&self) -> bool {
        self.inner.derivatives_allowed
    }

    async fn attribution_required(&self) -> bool {
        self.inner.attribution_required
    }

    async fn commercial_allowed(&self) -> bool {
        self.inner.commercial_allowed
    }

    async fn lineage_json(&self) -> Option<Json> {
        Json::try_from(self.inner.lineage_json.clone()).ok()
    }

    async fn lineage_hash(&self) -> &str {
        &self.inner.lineage_hash
    }

    async fn obligations(&self, ctx: &Context<'_>) -> Option<Vec<ResolvedObligation>> {
        let reader_opt = ctx
            .data_opt::<std::sync::Arc<Option<myso_indexer_alt_social_reader::SocialPgReader>>>()?;
        let reader = reader_opt.as_ref().as_ref()?;
        reader
            .list_resolved_obligations(&self.inner.media_asset_id, self.inner.policy_version)
            .await
            .ok()
            .map(|rows| rows.into_iter().map(ResolvedObligation::from_row).collect())
    }
}

#[derive(Clone)]
pub(crate) struct ResolvedObligation {
    inner: ResolvedObligationRow,
}

impl ResolvedObligation {
    pub(crate) fn from_row(inner: ResolvedObligationRow) -> Self {
        Self { inner }
    }
}

#[Object]
impl ResolvedObligation {
    async fn obligation_index(&self) -> i32 {
        self.inner.obligation_index
    }

    async fn beneficiary_asset_id(&self) -> Option<&str> {
        self.inner.beneficiary_asset_id.as_deref()
    }

    async fn beneficiary_address(&self) -> &str {
        &self.inner.beneficiary_address
    }

    async fn share_bps(&self) -> i64 {
        self.inner.share_bps
    }

    async fn source_relationship_id(&self) -> Option<i64> {
        self.inner.source_relationship_id
    }

    async fn source_license_instance_id(&self) -> Option<&str> {
        self.inner.source_license_instance_id.as_deref()
    }

    async fn obligation_kind(&self) -> i16 {
        self.inner.obligation_kind
    }
}

#[derive(Clone)]
pub(crate) struct DisabledLicenseOffer {
    inner: LicenseOfferDisableRow,
}

#[Object]
impl DisabledLicenseOffer {
    async fn template_version_id(&self) -> &str {
        &self.inner.template_version_id
    }

    async fn usage_class(&self) -> i16 {
        self.inner.usage_class
    }

    async fn disabled_by(&self) -> &str {
        &self.inner.disabled_by
    }

    async fn disabled_at_ms(&self) -> i64 {
        self.inner.disabled_at_ms
    }
}

#[derive(Clone)]
pub(crate) struct MediaAssetUsage {
    inner: MediaAssetUsageRow,
}

impl MediaAssetUsage {
    pub(crate) fn from_row(inner: MediaAssetUsageRow) -> Self {
        Self { inner }
    }
}

#[Object]
impl MediaAssetUsage {
    async fn container_id(&self) -> &str {
        &self.inner.container_id
    }

    async fn container_type(&self) -> i16 {
        self.inner.container_type
    }

    async fn asset_id(&self) -> &str {
        &self.inner.asset_id
    }

    async fn usage_class(&self) -> i16 {
        self.inner.usage_class
    }

    async fn position(&self) -> i16 {
        self.inner.position
    }
}

#[derive(Clone)]
pub(crate) struct LicenseTemplateTerms {
    inner: myso_indexer_alt_social_schema::models::LicenseTemplateVersionRow,
}

impl LicenseTemplateTerms {
    fn from_row(inner: myso_indexer_alt_social_schema::models::LicenseTemplateVersionRow) -> Self {
        Self { inner }
    }
}

#[Object]
impl LicenseTemplateTerms {
    async fn template_version_id(&self) -> &str {
        &self.inner.template_version_id
    }

    async fn version(&self) -> i64 {
        self.inner.version
    }

    async fn legal_terms_uri(&self) -> Option<&str> {
        self.inner.legal_terms_uri.as_deref()
    }

    async fn legal_terms_hash(&self) -> Option<String> {
        self.inner.legal_terms_hash.as_ref().map(|b| {
            b.iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        })
    }

    async fn governing_law(&self) -> Option<String> {
        self.inner
            .governing_law
            .as_ref()
            .and_then(|b| String::from_utf8(b.clone()).ok())
    }

    async fn license_schema_version(&self) -> i64 {
        self.inner.license_schema_version
    }

    async fn instance_revocable(&self) -> bool {
        self.inner.instance_revocable
    }
}

#[derive(Clone)]
pub(crate) struct MediaAssetLicenseInstance {
    inner: myso_indexer_alt_social_schema::models::LicenseInstanceRow,
}

impl MediaAssetLicenseInstance {
    fn from_row(inner: myso_indexer_alt_social_schema::models::LicenseInstanceRow) -> Self {
        Self { inner }
    }
}

#[Object]
impl MediaAssetLicenseInstance {
    async fn license_instance_id(&self) -> &str {
        &self.inner.license_instance_id
    }

    async fn template_version_id(&self) -> &str {
        &self.inner.template_version_id
    }

    async fn licensee(&self) -> &str {
        &self.inner.licensee
    }

    async fn status(&self) -> i16 {
        self.inner.status
    }

    async fn accepted_at(&self) -> i64 {
        self.inner.accepted_at
    }
}

#[derive(Clone)]
pub(crate) struct CompositionAnalysis {
    inner: CompositionAnalysisRow,
}

impl CompositionAnalysis {
    pub(crate) fn from_row(inner: CompositionAnalysisRow) -> Self {
        Self { inner }
    }
}

#[Object]
impl CompositionAnalysis {
    async fn post_id(&self) -> &str {
        &self.inner.post_id
    }

    async fn analyzed_at(&self) -> i64 {
        self.inner.analyzed_at
    }

    async fn usage_context(&self) -> i16 {
        self.inner.usage_context
    }

    async fn composition_status(&self) -> PostCompositionStatus {
        PostCompositionStatus::from(self.inner.composition_status)
    }

    async fn monetization_status(&self) -> PostMonetizationStatus {
        PostMonetizationStatus::from(self.inner.monetization_status)
    }

    async fn analysis_json(&self) -> Option<Json> {
        Json::try_from(self.inner.analysis_json.clone()).ok()
    }

    /// At least one asset in the composition is a registered derivative.
    async fn contains_derivatives(&self) -> bool {
        self.inner.contains_derivatives
    }

    /// Some of the post's media is still waiting on registration; composition will run again.
    async fn contains_unresolved_assets(&self) -> bool {
        self.inner.contains_unresolved_assets
    }
}

#[derive(Clone)]
pub(crate) struct RevenueManifest {
    inner: RevenueManifestRow,
}

impl RevenueManifest {
    pub(crate) fn from_row(inner: RevenueManifestRow) -> Self {
        Self { inner }
    }
}

#[Object]
impl RevenueManifest {
    async fn post_id(&self) -> &str {
        &self.inner.post_id
    }

    async fn manifest_version(&self) -> i64 {
        self.inner.manifest_version
    }

    async fn entries_json(&self) -> Option<Json> {
        Json::try_from(self.inner.entries_json.clone()).ok()
    }

    /// True when any manifest entry routes through escrow with a non-zero share.
    async fn uses_escrow_redirect(&self) -> bool {
        myso_indexer_alt_social_schema::models::manifest_uses_escrow_redirect(
            &self.inner.entries_json,
        )
    }

    /// Beneficiaries on escrow entries with a non-zero share.
    async fn escrow_beneficiaries(&self) -> Vec<String> {
        myso_indexer_alt_social_schema::models::manifest_escrow_beneficiaries(
            &self.inner.entries_json,
        )
    }
}

#[derive(Clone)]
pub(crate) struct MediaAssetRightsUpdate {
    inner: MediaAssetRightsUpdateRow,
}

impl MediaAssetRightsUpdate {
    pub(crate) fn from_row(inner: MediaAssetRightsUpdateRow) -> Self {
        Self { inner }
    }
}

#[Object]
impl MediaAssetRightsUpdate {
    async fn media_asset_id(&self) -> &str {
        &self.inner.media_asset_id
    }

    async fn rights_version(&self) -> i64 {
        self.inner.rights_version
    }

    async fn proposal_id(&self) -> Option<&str> {
        self.inner.proposal_id.as_deref()
    }

    async fn transaction_id(&self) -> &str {
        &self.inner.transaction_id
    }

    async fn time(&self) -> DateTime {
        DateTime::from_chrono(self.inner.time)
    }
}
