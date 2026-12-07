-- Who authorized each user transaction, and whether that authorization would still be accepted
-- once the network requires post-quantum signatures (`require_pq_authorization`). One row per
-- required signer (the sender, and the gas owner when it differs). Feeds the PQ-readiness metric.
CREATE TABLE IF NOT EXISTS tx_signers
(
    -- The required signer (the address being authorized).
    signer                      BYTEA       NOT NULL,
    tx_sequence_number          BIGINT      NOT NULL,
    -- The address the signature derives: `signer` itself, or an address alias of it.
    authorizer                  BYTEA       NOT NULL,
    -- Signature scheme flag: 0 Ed25519, 1 Secp256k1, 2 Secp256r1, 3 multisig, 5 zkLogin,
    -- 6 passkey, 7 ML-DSA-65.
    scheme                      SMALLINT    NOT NULL,
    -- The signature passes the post-quantum-only rule (ML-DSA-65, or a multisig whose ML-DSA-65
    -- member signatures alone meet its threshold).
    pq_ready                    BOOLEAN     NOT NULL,
    PRIMARY KEY (signer, tx_sequence_number)
);

CREATE INDEX IF NOT EXISTS tx_signers_tx_sequence_number
ON tx_signers (tx_sequence_number);
