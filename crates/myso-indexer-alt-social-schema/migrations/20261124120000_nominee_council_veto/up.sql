ALTER TABLE nominated_delegates
    ADD COLUMN IF NOT EXISTS cycle_id BIGINT NOT NULL DEFAULT 0;

ALTER TABLE delegate_ratings
    ADD COLUMN IF NOT EXISTS cycle_id BIGINT NOT NULL DEFAULT 0;

ALTER TABLE delegates
    ADD COLUMN IF NOT EXISTS vote_generation BIGINT NOT NULL DEFAULT 0;

CREATE TABLE IF NOT EXISTS nominee_rejection_votes (
    id SERIAL,
    governance_registry_id TEXT NOT NULL,
    registry_type SMALLINT NOT NULL,
    nominee_address TEXT NOT NULL,
    delegate_address TEXT NOT NULL,
    cycle_id BIGINT NOT NULL,
    "cast" BOOLEAN NOT NULL,
    rejection_count BIGINT NOT NULL,
    seated_count BIGINT NOT NULL,
    transaction_id TEXT NOT NULL,
    checkpoint_sequence BIGINT NOT NULL,
    transaction_index BIGINT NOT NULL,
    event_index BIGINT NOT NULL,
    time TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (id, time)
);

CREATE INDEX IF NOT EXISTS nominee_rejection_votes_chain_order
    ON nominee_rejection_votes (
        governance_registry_id,
        nominee_address,
        cycle_id,
        checkpoint_sequence DESC,
        transaction_index DESC,
        event_index DESC
    );
