# Operator keys: inventory and rotation

Every key a MySocial service uses to sign MySo transactions, where it lives, and how to rotate it.
Plan rule (Phase 5d): every operator account launches on **ML-DSA-65**, so turning on
`require_pq_authorization` later needs no key work. Fill in **Owner** for each row before mainnet.

Generate an ML-DSA-65 key with:

```
myso keytool generate mldsa65          # prints the address and writes <address>.key
myso keytool export --key-identity <address>   # mysoprivkey1… for env vars
```

Never commit a key, paste one into a chat or ticket, or reuse one across networks.

## Inventory

| # | Service (repo) | Key / where it's read | Stored in | Scheme today → target | Signs for | Caps held | Owner |
|---|---|---|---|---|---|---|---|
| 1 | Gas pool sponsor (`myso-gas-pool`) | `SPONSOR_KEYPAIR` → `gas-station-config.yaml` `signer-config.local.keypair` | Railway env | **ML-DSA-65 enforced** (`LocalTxSigner` refuses others) | Sponsor signature on every sponsored tx | — | |
| 2 | Faucet (`myso-core/crates/myso-faucet`) | `WALLET_PRIVATE_KEY`, else `WALLET_MNEMONIC`, else `client.yaml` + `myso.keystore` | Railway env | Any → **ML-DSA-65** (set `WALLET_PRIVATE_KEY`; the mnemonic path is Ed25519-only) | Faucet payouts | — | |
| 3 | Bridge client key ×3 (`myso-core/crates/myso-bridge`) | `myso.bridge_client_key_path` / `BRIDGE_CLIENT_KEY_PATH` (defaults to the authority key) | Railway volume, one service per validator | secp256k1 → **ML-DSA-65**, set explicitly | Gas for bridge txs on MySo; on validator 1 also the root secret of every deposit address | — | |
| 4 | Bridge authority key ×3 (same) | `bridge_authority_key_path` / `BRIDGE_AUTHORITY_KEY(_PATH)` | Railway volume | secp256k1 (stays; committee key, not account auth) | Bridge committee approvals | — | |
| 5 | Price oracle (`myso-core/crates/myso-price-oracle`) | `bridge_client_key_path` | Railway | Any → **ML-DSA-65** | Token price updates to the bridge | — | |
| 6 | Spot oracle (`myso-core/crates/myso-spot-oracle`) | `SPOT_ORACLE_PRIVATE_KEY_HEX` | Docker / compose | Any → **ML-DSA-65** | Create / settle / finalize / refund markets | `SpotOracleAdminCap` (`SPOT_ORACLE_ADMIN_CAP_OBJECT_ID`) | |
| 7 | AI credit settlement (`myso-core/crates/myso-ai-credit-oracle`) | `AI_CREDIT_SETTLEMENT_KEY_HEX` | Railway | Ed25519 → **ML-DSA-65** | Settle balances, capture reservations | AI credit oracle admin cap (`AI_CREDIT_ORACLE_ADMIN_CAP_ID`) | |
| 8 | Identity verification relayer (`myso-identity-verification`) | `RELAYER_PRIVATE_KEY` | Railway | Any → **ML-DSA-65** | Verified-X / TikTok / share badges | `EcosystemBadgeAdminCap` | |
| 9 | DripDrop moderation (`dripdrop-backend`) | `MODERATOR_SIGNER_PRIVATE_KEY` | Railway | Any `mysoprivkey1…` → **ML-DSA-65** | Block wallets, remove posts | Moderator cap (`MODERATOR_CAP_OBJECT_ID`) | |
| 10 | DripDrop premium badges (`dripdrop-backend`) | `PREMIUM_BADGE_SIGNER_PRIVATE_KEY` (falls back to #9) | Railway | Any `mysoprivkey1…` → **ML-DSA-65** | Assign / revoke shared platform badges | — | |
| 11 | DripDrop badge program (`dripdrop-backend`) | `DRIPDROP_BADGE_PRIVATE_KEY` | Railway | Any `mysoprivkey1…` → **ML-DSA-65** | Badge program assignments | — | |
| 12 | Jury crank / automation (`myso-memory/services/automation-sidecar`) | `JURY_CRANK_SIGNER_KEY`, `AUTOMATION_AGENT_KEYS_JSON` / `_FILE`, `AUTOMATION_MYDATA_PRIVATE_KEYS` | Docker / Railway | **ML-DSA-65** sub-agent seed (32-byte hex) | Jury cranks; agent actions | `JuryAdminCap` holder undocumented | |
| 13 | myso-memory server (`myso-memory/services/server`) | `SERVER_MYSO_PRIVATE_KEY(S)` | Railway | **ML-DSA-65** only (`mysoprivkey1…`) | MyData decrypt sessions; localnet sponsorship | — | |
| 14 | Deployer / admin keystore (operator laptop, `myso client`) | `~/.myso/myso_config/myso.keystore` (active address) | Local, offline backup | → **ML-DSA-65** (`myso client new-address mldsa65`) | Publishing, bootstrap, every admin script | UpgradeCaps, `CoinCreationAdminCap` and every `*_ADMIN_CAP_ID` used by the bootstrap scripts | |
| 15 | myso-groups publisher (`myso-groups/publish`) | `ADMIN_SECRET_KEY` / `ADMIN_ADDRESS` (local `.env`) | Local | → **ML-DSA-65** | One-off publish; likely holds the groups UpgradeCap | UpgradeCap (unconfirmed) | |

Not MySo transaction keys, listed so nobody rotates them by mistake: bridge EVM relayer keys
(`BRIDGE_RELAYER_PRIVATE_KEY`, `DEPOSIT_RELAYER_ETH_PRIVATE_KEY`), onramp ownership proof
(`BRIDGE_SIGNER_PRIVATE_KEY`, EVM), MyData key-server `MASTER_KEY` (IBE master secret), the AI
credit receipt key `AI_CREDIT_ORACLE_PRIVATE_KEY_HEX` (attestations), and the salt service's
`JWT_SIGNING_KEY`. The messaging relayer, salt service, video encoder and frontend backend hold no
MySo signing key.

## Fix before launch

1. **Gas pool KMS sidecar can't sign.** `myso-gas-pool/kms-sidecar` builds a secp256r1 key from
   GCP KMS, and the pool accepts only ML-DSA-65 sponsors. Run the pool in local-key mode
   (`SPONSOR_KEYPAIR`) and don't deploy the sidecar. GCP KMS has no ML-DSA-65 signing key to
   replace it with.
2. **Hard-coded test oracle key.** `myso-core/scripts/ai-credit-runnable.sh` contains a default
   oracle private key (`DEFAULT_ORACLE_PRIVATE_KEY_HEX`). Localnet only: never let it reach a
   testnet or mainnet deployment, and treat its address as public.
3. **Sub-agent keys are ML-DSA-65 (#12).** `memory.move` requires a 1952-byte ML-DSA-65 key bound
   to the agent's address, and the memory server verifies ML-DSA-65 request signatures. Generate new
   agent seeds; an old Ed25519 seed can no longer register or sign.
4. **Bridge deposits.** Deposit addresses are derived from the bridge client key's secret (any
   scheme), and every MySo deposit address is an ML-DSA-65 account, so set an ML-DSA-65 client key
   on validator 1 before genesis. EVM deposit addresses are unchanged.
5. **Cap holders are undocumented.** Record which address holds each UpgradeCap, admin cap and
   `CoinCreationAdminCap` in the table above after genesis and bootstrap.

## Rotating a key

Do it on testnet first. Each step is a normal transaction signed by the **old** key, so the old
key must still work until the last step.

1. **Generate** the new ML-DSA-65 key on an offline or trusted machine. Record its address.
2. **Move caps.** For each cap the old address holds, transfer it to the new address
   (`myso client transfer --object-id <cap> --to <new>`). Shared caps need nothing.
3. **Move funds.** Send the old address's MYSO, minus gas for the remaining steps, to the new
   address. For the gas pool, fund the new sponsor and let the initializer split fresh gas coins;
   the old pool's coins stay with the old address until swept.
4. **Swap the secret** in the store from the table (Railway variable, volume file, local
   keystore). Keep the old value until verification passes.
5. **Redeploy** the service and **verify**: its logs show the new address, and one real action
   (a sponsored tx, a faucet payout, a badge mint, a market settle) succeeds.
6. **Retire** the old key: sweep any remaining MYSO, delete it from the store, and record the
   rotation (date, old and new address, who did it) in the table's **Owner** row history.

Service-specific notes:

- **Gas pool:** the old pool's gas coins are owned by the old sponsor address. After cutting over,
  sweep them with the old key or they stay locked there.
- **Bridge client keys:** rotate one validator at a time so the committee keeps quorum.
- **Bridge client key on validator 1:** don't rotate it in place. Every deposit address is derived
  from it and would stop matching. Rotating it means sweeping every registered deposit first.
- **Spot oracle / AI credit / identity relayer:** the cap's object ID in the env var doesn't change
  when the cap is transferred; only the signer key changes.
- **Deployer keystore:** move UpgradeCaps and every admin cap (step 2) before anything else; losing
  the old key with caps still on it loses them permanently.

## If a key leaks

1. Generate a new key and **immediately** transfer every cap and all funds from the leaked address
   (steps 2–3), using the leaked key itself, before an attacker does.
2. Swap the secret and redeploy (steps 4–5).
3. For admin caps that were already taken, the affected package needs a recovery path (an upgrade
   or a governance action); there's no on-chain revocation of a stolen cap.
