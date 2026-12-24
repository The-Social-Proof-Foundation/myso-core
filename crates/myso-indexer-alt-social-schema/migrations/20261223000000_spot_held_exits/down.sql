ALTER TABLE insurance_policies DROP COLUMN IF EXISTS cancel_payable_at_ms;
DROP TABLE IF EXISTS spot_withdrawal_requests;
ALTER TABLE spot_bets DROP COLUMN IF EXISTS bet_index;
