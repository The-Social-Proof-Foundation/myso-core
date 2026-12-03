ALTER TABLE governance_registries DROP COLUMN IF EXISTS panel_refresh_event_index;
ALTER TABLE governance_registries DROP COLUMN IF EXISTS panel_refresh_transaction_index;
ALTER TABLE governance_registries DROP COLUMN IF EXISTS panel_refresh_checkpoint_sequence;

ALTER TABLE delegate_ratings DROP COLUMN IF EXISTS event_index;
ALTER TABLE delegate_ratings DROP COLUMN IF EXISTS transaction_index;
ALTER TABLE delegate_ratings DROP COLUMN IF EXISTS checkpoint_sequence;

ALTER TABLE nominated_delegates DROP COLUMN IF EXISTS event_index;
ALTER TABLE nominated_delegates DROP COLUMN IF EXISTS transaction_index;
ALTER TABLE nominated_delegates DROP COLUMN IF EXISTS checkpoint_sequence;
