-- Exits are held for the payout delay before they are paid, and can be reversed until then.
ALTER TABLE spot_bets ADD COLUMN IF NOT EXISTS bet_index BIGINT;

CREATE TABLE IF NOT EXISTS spot_withdrawal_requests (
    market_object_id TEXT NOT NULL,
    withdrawal_id BIGINT NOT NULL,
    bet_index BIGINT NOT NULL,
    user_address TEXT NOT NULL,
    option_id SMALLINT NOT NULL,
    amount BIGINT NOT NULL,
    fee BIGINT NOT NULL,
    payable_at_ms BIGINT NOT NULL,
    -- pending, completed or reverted
    status TEXT NOT NULL,
    requested_at_ms BIGINT NOT NULL,
    updated_at_ms BIGINT NOT NULL,
    transaction_id TEXT NOT NULL,
    PRIMARY KEY (market_object_id, withdrawal_id)
);

CREATE INDEX IF NOT EXISTS idx_spot_withdrawal_requests_user
    ON spot_withdrawal_requests (user_address, status);

ALTER TABLE insurance_policies ADD COLUMN IF NOT EXISTS cancel_payable_at_ms BIGINT;
