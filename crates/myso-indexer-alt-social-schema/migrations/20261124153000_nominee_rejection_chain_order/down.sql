DROP INDEX IF EXISTS nominee_rejection_votes_chain_order;

ALTER TABLE nominee_rejection_votes DROP COLUMN IF EXISTS event_index;
ALTER TABLE nominee_rejection_votes DROP COLUMN IF EXISTS transaction_index;
ALTER TABLE nominee_rejection_votes DROP COLUMN IF EXISTS checkpoint_sequence;
