-- PQ readiness: the go/no-go input for activating `require_pq_authorization`.
--
-- Population: addresses that signed a transaction since epoch $1, plus addresses that own objects.
-- Buckets:
-- - ready:     authorized at least once by a signature that passes the post-quantum-only rule
--              (its own ML-DSA-65 key, a multisig whose ML-DSA-65 weight meets its threshold, or a
--              PQ-ready address alias).
-- - not_ready: has signed, never with a PQ-ready signature (classical key, zkLogin alone, passkey,
--              legacy multisig, or a multisig short on ML-DSA-65 weight).
-- - unknown:   owns objects but never signed, so its authorizer isn't known yet.
--
-- Limits: an address that added a PQ alias but hasn't used it yet counts as not_ready, and one that
-- later removed its only PQ alias still counts as ready. Requires the `tx_signers` pipeline indexed
-- from genesis (or from the start of the window you care about).
WITH window_start AS (
    SELECT COALESCE(MIN(tx_lo), 0) AS tx_lo
    FROM cp_sequence_numbers
    WHERE epoch >= $1
),
signers AS (
    SELECT signer, bool_or(pq_ready) AS pq_ready
    FROM tx_signers
    GROUP BY signer
),
active AS (
    SELECT DISTINCT t.signer AS address
    FROM tx_signers t, window_start w
    WHERE t.tx_sequence_number >= w.tx_lo
),
holders AS (
    SELECT DISTINCT latest.owner_id AS address
    FROM (
        SELECT DISTINCT ON (object_id) owner_kind, owner_id
        FROM obj_info
        ORDER BY object_id, cp_sequence_number DESC
    ) latest
    -- 1: address-owned
    WHERE latest.owner_kind = 1 AND latest.owner_id IS NOT NULL
),
population AS (
    SELECT address FROM active
    UNION
    SELECT address FROM holders
)
SELECT
    CASE
        WHEN s.signer IS NULL THEN 'unknown'
        WHEN s.pq_ready THEN 'ready'
        ELSE 'not_ready'
    END AS bucket,
    COUNT(*) AS addresses
FROM population p
LEFT JOIN signers s ON s.signer = p.address
GROUP BY 1
ORDER BY 1;
