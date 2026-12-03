ALTER TABLE nominee_rejection_votes
    ADD COLUMN IF NOT EXISTS checkpoint_sequence BIGINT NOT NULL DEFAULT 0;

ALTER TABLE nominee_rejection_votes
    ADD COLUMN IF NOT EXISTS transaction_index BIGINT NOT NULL DEFAULT 0;

ALTER TABLE nominee_rejection_votes
    ADD COLUMN IF NOT EXISTS event_index BIGINT NOT NULL DEFAULT 0;

DROP INDEX IF EXISTS nominee_rejection_votes_lookup;

CREATE INDEX IF NOT EXISTS nominee_rejection_votes_chain_order
    ON nominee_rejection_votes (
        governance_registry_id,
        nominee_address,
        cycle_id,
        checkpoint_sequence DESC,
        transaction_index DESC,
        event_index DESC
    );
