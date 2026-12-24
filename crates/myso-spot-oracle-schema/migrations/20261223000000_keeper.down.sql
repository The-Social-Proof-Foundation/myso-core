DROP TABLE IF EXISTS coverage_policies;
DROP INDEX IF EXISTS idx_markets_keeper;
ALTER TABLE markets DROP COLUMN IF EXISTS keeper_checked_at;
ALTER TABLE markets DROP COLUMN IF EXISTS chain_settled_at;
