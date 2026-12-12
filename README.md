# OrbitGuard — spending guardrails for AI agents on Stellar

AI agents are getting wallets (x402 / MPP-style payments). OrbitGuard is the
other half: a Soroban contract that lets an **owner** give an **agent** a hard
spending budget it cannot exceed — so a buggy, prompt-injected, or compromised
agent can pay its invoices but can never drain the wallet.

## Policy enforced on-chain

| Guard | Meaning |
|---|---|
| Per-transaction cap | No single payment above the cap |
| Per-period cap | Total spend per fixed ledger window (e.g. 17,280 ledgers ≈ 1 day) |
| Recipient allowlist | Agent can only pay addresses the owner approved |
| Pause | Owner freezes all spending instantly |
| Revoke | Kill switch: agent blocked forever (until rotated) **and** the whole vault sweeps back to the owner in the same transaction |
| Key separation | Agent key ≠ owner key. The agent can spend inside the policy; only the owner can change the policy |

Every `spend` checks all guards before any transfer and emits an event with
the remaining period budget. Blocked spends fail in simulation with a typed
contract error — no fee burned, no partial state.

## Live on Stellar testnet (deployed 2026-12-12)

- Contract: `CDTLSCMV3C72CEOBA5WI2A3EUU6D5TVEFKJOOQ5CK2DZVL5JP3ZY7XWU`
  ([lab.stellar.org](https://lab.stellar.org/r/testnet/contract/CDTLSCMV3C72CEOBA5WI2A3EUU6D5TVEFKJOOQ5CK2DZVL5JP3ZY7XWU))
- Policy: per-tx cap 5 XLM, period cap 12 XLM / 17,280 ledgers, native XLM vault
- Owner `GCA6VIJNN5MRQAE2663F4E46YJ637CSDAO4NWXGLLBVVKALUNJGCTQC6` ·
  Agent `GB72V5UBRBG2F54INVLZTBWKJ3GMHWJGDXAOBJO76HWZTFWEVGM54QME` ·
  Allowlisted vendor `GBAPTZI3SP3CUCMUQIZDI2VJNVCVDZNNZSJ65EI3UHCTD74JYF62LTYM`

| Step | Result | Tx |
|---|---|---|
| Deploy | ✅ | [`61ada6d6…`](https://stellar.expert/explorer/testnet/tx/61ada6d65012118015770ace67b57befcc8a9639d53bafff7dbf0feb890ab2ee) |
| Owner deposits 20 XLM | ✅ vault = 20 | [`13a57345…`](https://stellar.expert/explorer/testnet/tx/13a57345bb8662713b4f8cbd4272643498f24b57d1751175d8f9d472d42248eb) |
| Owner allowlists vendor | ✅ | [`0e35caaa…`](https://stellar.expert/explorer/testnet/tx/0e35caaada82daa6d02321916ddacc066637c6e6bd8158cdc1e510d4416709e0) |
| Agent pays vendor 3 XLM | ✅ budget left 9 XLM, vault 17 | [`16c20691…`](https://stellar.expert/explorer/testnet/tx/16c2069166f9a973fc2b417c21a408b7d34fc3cb95310001a5e6432eb17b523c) |
| Agent tries 6 XLM (> per-tx cap) | ⛔ `Error(Contract, #6)` OverPerTxCap, rejected in simulation | — |
| Agent pays non-allowlisted address | ⛔ `Error(Contract, #5)` NotAllowlisted, rejected in simulation | — |

## Run it

Prereqs: Rust + `wasm32v1-none` target, [Stellar CLI](https://developers.stellar.org/docs/tools/cli).

```bash
cargo test                 # 16 unit tests: caps × window × allowlist × pause × revoke × auth
stellar contract build     # → target/wasm32v1-none/release/orbitguard.wasm
./scripts/demo.sh          # full testnet lifecycle with your own funded identities
```

## Architecture

One contract (`contracts/orbitguard/src/lib.rs`, ~250 lines), instance storage,
typed errors (`Paused=3, Revoked=4, NotAllowlisted=5, OverPerTxCap=6,
OverPeriodCap=7, InsufficientVault=8`). Works with any SEP-41 token; the demo
uses native XLM's Stellar Asset Contract.

## Honest limitations

- **Fixed window, not sliding:** the period budget resets all at once when the
  window elapses, so an agent could spend a full period cap at the end of one
  window and another at the start of the next (2× burst across the boundary).
  A sliding window costs more storage; documented, not hidden.
- Single agent / single token per vault instance (deploy one per agent).
- Allowlist is address-exact; no amount-tiered recipients yet.
- Testnet only so far; not audited. Do not custody real funds with it yet.

Built for Stellar Hacks: Full Orbit (Dec 2026) by zkera.
