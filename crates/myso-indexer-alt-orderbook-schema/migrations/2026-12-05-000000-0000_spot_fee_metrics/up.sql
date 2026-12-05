-- One row per taker order whose fee was raised by the EWMA volatility penalty.
-- Fee values are rates scaled by 1e9, like `trade_params_update.taker_fee`.
CREATE TABLE IF NOT EXISTS taker_fee_penalty_applied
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
    order_id                    TEXT         NOT NULL,
    taker_fee_without_penalty   BIGINT       NOT NULL,
    taker_fee                   BIGINT       NOT NULL
);

-- Served by the orderbook server's 24h spot fee metrics poller.
CREATE INDEX IF NOT EXISTS idx_taker_fee_penalty_applied_checkpoint_timestamp_ms
    ON taker_fee_penalty_applied (checkpoint_timestamp_ms);

CREATE INDEX IF NOT EXISTS idx_unrebated_fees_accrued_checkpoint_timestamp_ms
    ON unrebated_fees_accrued (checkpoint_timestamp_ms);
