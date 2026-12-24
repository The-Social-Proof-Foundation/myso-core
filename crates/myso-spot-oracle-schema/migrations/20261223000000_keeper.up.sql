-- State for the clean-up job: which markets still owe work on chain, and which policies to follow.
ALTER TABLE markets ADD COLUMN IF NOT EXISTS chain_settled_at TIMESTAMPTZ;
ALTER TABLE markets ADD COLUMN IF NOT EXISTS keeper_checked_at TIMESTAMPTZ;

CREATE INDEX IF NOT EXISTS idx_markets_keeper
    ON markets (keeper_checked_at NULLS FIRST)
    WHERE spot_market_object_id IS NOT NULL AND chain_settled_at IS NULL;

CREATE TABLE IF NOT EXISTS coverage_policies (
    policy_id TEXT PRIMARY KEY,
    vault_id TEXT NOT NULL,
    market_object_id TEXT NOT NULL,
    closed BOOLEAN NOT NULL DEFAULT FALSE,
    checked_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_coverage_policies_open
    ON coverage_policies (checked_at NULLS FIRST)
    WHERE NOT closed;
