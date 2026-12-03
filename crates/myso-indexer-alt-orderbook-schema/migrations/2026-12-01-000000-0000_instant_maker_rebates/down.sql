ALTER TABLE pool_created DROP COLUMN IF EXISTS maker_rebate_share;
ALTER TABLE order_fills DROP COLUMN IF EXISTS maker_rebate;
ALTER TABLE trade_params_update ADD COLUMN IF NOT EXISTS stake_required BIGINT NOT NULL DEFAULT 0;

CREATE TABLE IF NOT EXISTS stakes
(
    event_digest                TEXT         PRIMARY KEY,
    digest                      TEXT         NOT NULL,
    sender                      TEXT         NOT NULL,
    checkpoint                  BIGINT       NOT NULL,
    timestamp                   TIMESTAMP    DEFAULT CURRENT_TIMESTAMP NOT NULL,
    checkpoint_timestamp_ms     BIGINT       NOT NULL,
    package                     TEXT         NOT NULL,
    pool_id                     TEXT         NOT NULL,
    balance_manager_id          TEXT         NOT NULL,
    epoch                       BIGINT       NOT NULL,
    amount                      BIGINT       NOT NULL,
    stake                       BOOLEAN      NOT NULL
);

CREATE TABLE IF NOT EXISTS proposals
(
    event_digest                TEXT         PRIMARY KEY,
    digest                      TEXT         NOT NULL,
    sender                      TEXT         NOT NULL,
    checkpoint                  BIGINT       NOT NULL,
    timestamp                   TIMESTAMP    DEFAULT CURRENT_TIMESTAMP NOT NULL,
    checkpoint_timestamp_ms     BIGINT       NOT NULL,
    package                     TEXT         NOT NULL,
    pool_id                     TEXT         NOT NULL,
    balance_manager_id          TEXT         NOT NULL,
    epoch                       BIGINT       NOT NULL,
    taker_fee                   BIGINT       NOT NULL,
    maker_fee                   BIGINT       NOT NULL,
    stake_required              BIGINT       NOT NULL,
    maker_rebate_share          BIGINT       NOT NULL CHECK (maker_rebate_share BETWEEN 0 AND 1000000000)
);

CREATE TABLE IF NOT EXISTS votes
(
    event_digest                TEXT         PRIMARY KEY,
    digest                      TEXT         NOT NULL,
    sender                      TEXT         NOT NULL,
    checkpoint                  BIGINT       NOT NULL,
    timestamp                   TIMESTAMP    DEFAULT CURRENT_TIMESTAMP NOT NULL,
    checkpoint_timestamp_ms     BIGINT       NOT NULL,
    package                     TEXT         NOT NULL,
    pool_id                     TEXT         NOT NULL,
    balance_manager_id          TEXT         NOT NULL,
    epoch                       BIGINT       NOT NULL,
    from_proposal_id            TEXT,
    to_proposal_id              TEXT         NOT NULL,
    stake                       BIGINT       NOT NULL
);

CREATE TABLE IF NOT EXISTS rebates
(
    event_digest                TEXT         PRIMARY KEY,
    digest                      TEXT         NOT NULL,
    sender                      TEXT         NOT NULL,
    checkpoint                  BIGINT       NOT NULL,
    timestamp                   TIMESTAMP    DEFAULT CURRENT_TIMESTAMP NOT NULL,
    checkpoint_timestamp_ms     BIGINT       NOT NULL,
    package                     TEXT         NOT NULL,
    pool_id                     TEXT         NOT NULL,
    balance_manager_id          TEXT         NOT NULL,
    epoch                       BIGINT       NOT NULL,
    -- NUMERIC: claims are full u64 amounts per asset
    base_amount                 NUMERIC      NOT NULL,
    quote_amount                NUMERIC      NOT NULL,
    myso_amount                 NUMERIC      NOT NULL
);
