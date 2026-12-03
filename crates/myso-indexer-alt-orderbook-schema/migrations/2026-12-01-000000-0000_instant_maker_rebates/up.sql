-- Makers are now credited their share of the taker fee on each fill, in the same transaction.
-- Pool staking, voting and rebate claims no longer exist on chain.
DROP TABLE IF EXISTS stakes;
DROP TABLE IF EXISTS proposals;
DROP TABLE IF EXISTS votes;
DROP TABLE IF EXISTS rebates;

ALTER TABLE trade_params_update DROP COLUMN IF EXISTS stake_required;
ALTER TABLE order_fills ADD COLUMN IF NOT EXISTS maker_rebate BIGINT NOT NULL DEFAULT 0;
-- 700000000 = 70%, the protocol default every pool starts with.
ALTER TABLE pool_created ADD COLUMN IF NOT EXISTS maker_rebate_share BIGINT NOT NULL DEFAULT 700000000;
