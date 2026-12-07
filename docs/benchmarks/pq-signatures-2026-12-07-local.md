# Post-quantum signatures: local benchmark (2026-12-07)

First Phase 11 run, on a developer laptop. It shows the relative cost of ML-DSA-65 against Ed25519. It does **not** decide the launch gates: those need validator-class hardware and a multi-validator cluster (bandwidth, consensus, storage).

- Machine: Apple M4 Pro, 14 cores, 48 GB, macOS
- Code: myso-core `0fc3906423` plus the uncommitted ML-DSA-65 work; rustc 1.94.1, release profile

## Transactions per second, single validator

`myso-single-node-benchmark`, 100,000 transactions, each moving one object with a native transfer. The figures are the mean of 3 runs.
"Verify" adds each transaction's user-signature check, the one a validator runs on submission (`verify_transaction_with_current_aliases`), inside the timed run. Without it the benchmark only measures execution.

| Signer | No verification | With verification | vs Ed25519 (verified) |
|---|---|---|---|
| Ed25519 | 55,211 | 43,789 | baseline |
| ML-DSA-65 | 54,734 | 39,766 | −9% |
| Social account (zkLogin + ML-DSA-65, signed by ML-DSA-65) | 54,456 | 39,677 | −9% |

Individual runs (verified): Ed25519 43,630 / 43,840 / 43,898; ML-DSA-65 42,229 / 39,032 / 38,037; social account 37,565 / 39,077 / 42,390. The runs vary by a few percent, so treat −9% as roughly −5% to −12%.

```
cargo build --release --bin myso-single-node-benchmark
target/release/myso-single-node-benchmark --tx-count 100000 \
  --signature-scheme {ed25519|mldsa65|social-mldsa65} --verify-signatures \
  ptb --num-transfers 1 --use-native-transfer
```

## Per-transaction cost

`cargo bench -p myso-types --bench signature_verification_bench`: one core, a signed transfer, median.

| Signer | Verify (flag off) | Verify (PQ-only flag on) | Sign (client) | Signature | Signed transfer |
|---|---|---|---|---|---|
| Ed25519 | 28.2 µs | refused | 9.9 µs | 97 B | 379 B |
| ML-DSA-65 | 31.0 µs | 30.9 µs | 58.0 µs | 5,262 B | 5,545 B |
| Social account (ML-DSA-65 member) | 27.2 µs | 27.3 µs | 95.6 µs | 5,334 B | 5,617 B |

The verify column includes the whole user-signature check (intent hashing, address derivation, signature), not just the primitive.

## What it means

- **CPU is not the problem.** Verifying ML-DSA-65 costs about the same as Ed25519, well under the 1 ms p99 gate. The PQ-only check adds nothing measurable.
- **The 80% TPS gate holds on one node:** ML-DSA social accounts reach about 91% of Ed25519. The remaining loss is the larger transactions moving through execution and storage.
- **Size is the real cost:** a signed transfer is **~15× larger** (5.6 KB vs 0.4 KB). Bandwidth, consensus block size, checkpoint size and storage per transaction grow with it, and this benchmark does not measure those. A sponsored transaction carries two ML-DSA signatures (~10.9 KB).
- Signing is slower on the client (58–96 µs), which no user will notice.

## Still to measure (validator-class hardware)

1. A 4-validator cluster (`myso-benchmark`) for end-to-end TPS and p50/p99 finality. That tool still signs only with Ed25519 and needs the same signer option.
2. Network bytes per transaction, consensus block bytes, checkpoint bytes, fullnode sync rate.
3. Bytes per transaction in the validator DB, indexer, analytics store and checkpoint archive after N million transactions, and the 12-month projection.
4. The same runs with `require_pq_authorization` on and an ML-DSA sponsor on every transaction.
