ALTER TABLE nominated_delegates
    ADD COLUMN IF NOT EXISTS checkpoint_sequence BIGINT NOT NULL DEFAULT 0;
ALTER TABLE nominated_delegates
    ADD COLUMN IF NOT EXISTS transaction_index BIGINT NOT NULL DEFAULT 0;
ALTER TABLE nominated_delegates
    ADD COLUMN IF NOT EXISTS event_index BIGINT NOT NULL DEFAULT 0;

ALTER TABLE delegate_ratings
    ADD COLUMN IF NOT EXISTS checkpoint_sequence BIGINT NOT NULL DEFAULT 0;
ALTER TABLE delegate_ratings
    ADD COLUMN IF NOT EXISTS transaction_index BIGINT NOT NULL DEFAULT 0;
ALTER TABLE delegate_ratings
    ADD COLUMN IF NOT EXISTS event_index BIGINT NOT NULL DEFAULT 0;

ALTER TABLE governance_registries
    ADD COLUMN IF NOT EXISTS panel_refresh_checkpoint_sequence BIGINT;
ALTER TABLE governance_registries
    ADD COLUMN IF NOT EXISTS panel_refresh_transaction_index BIGINT;
ALTER TABLE governance_registries
    ADD COLUMN IF NOT EXISTS panel_refresh_event_index BIGINT;
