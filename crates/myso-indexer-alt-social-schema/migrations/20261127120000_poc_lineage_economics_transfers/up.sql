-- A licensor disabled a license offer for (asset, template version, usage class).
CREATE TABLE IF NOT EXISTS media_asset_license_offer_disables (
    licensor_asset_id TEXT NOT NULL,
    template_version_id TEXT NOT NULL,
    usage_class SMALLINT NOT NULL,
    disabled_by TEXT NOT NULL,
    disabled_at_ms BIGINT NOT NULL,
    transaction_id TEXT NOT NULL,
    time TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (licensor_asset_id, template_version_id, usage_class)
);

-- Pending (status 1) and accepted (status 2) username-beneficiary transfers.
CREATE TABLE IF NOT EXISTS poc_username_beneficiary_transfers (
    beneficiary_id TEXT PRIMARY KEY,
    recipient TEXT NOT NULL,
    status SMALLINT NOT NULL,
    evidence_hash TEXT NULL,
    proposed_by TEXT NULL,
    proposed_at_ms BIGINT NULL,
    accepted_at_ms BIGINT NULL,
    transaction_id TEXT NOT NULL,
    time TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
