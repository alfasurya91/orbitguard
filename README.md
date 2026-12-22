# DrainLock — spending guardrails for AI agents on Stellar

DrainLock is deliberately small: one 340-line Soroban contract, 19 unit
tests, no off-chain components — so an owner can audit in one sitting what
their agent's money can and cannot do. Its distinguishing operation is
atomic revocation: one owner transaction simultaneously blocks the agent
and sweeps the entire vault balance home, and rotation installs a fresh
agent key — no two-step window where funds sit exposed. Everything else
(per-transaction cap, exact sliding-window period cap, recipient
allowlist, pause) is enforced on-chain before any transfer.

**Who it's for:** builders giving AI agents wallets — agent-payment and
API-spending operators who need a hard budget an agent cannot exceed,
even if the agent is buggy, prompt-injected, or compromised. Works with
any SEP-41 token, so it can sit behind agent payment flows; the demo
uses native XLM.

> Renamed from OrbitGuard on 2026-12-22 to avoid a name collision with
> another hackathon entry. The repository URL keeps the original name.

## Policy enforced on-chain

| Guard | Meaning |
|---|---|
| Per-transaction cap | No single payment above the cap |
| Sliding-window period cap | Total spend over every trailing window (e.g. 17,280 ledgers ≈ 1 day at the network's 5s target ledger close). Exact spend history, pruned as entries age out — no fixed-window boundary burst |
| Recipient allowlist | Agent can only pay addresses the owner approved |
| Pause | Owner freezes all spending instantly |
| Revoke | Kill switch: agent blocked until the owner explicitly rotates to a new key, **and** the whole vault sweeps back to the owner in the same transaction |
| Rotate | Owner installs a fresh agent key after a revoke (or proactively) |
| Key separation | Agent key ≠ owner key. The agent can spend inside the policy; only the owner can change the policy |

Every `spend` checks all guards before any transfer and emits a typed
`Spend` event with the remaining budget. Blocked spends are rejected by
the contract before any funds move (typed error `OverPerTxCap` /
`NotAllowlisted` / `Revoked`; see the unit tests).

## Live on Stellar testnet (upgraded + redeployed 2026-12-22)

Built and upgraded during the hackathon; the current deployment and all
transaction hashes below are from 2026-12-22. The first prototype
(2026-12-12, fixed window) is recorded in `CHANGELOG.md`.

- Contract: `CCD2XKOZTJBTQ7IVXJTHMPPKB7VB5GXAPWF5GAK5TX7CUNCY45ZGV2B7`
  ([lab.stellar.org](https://lab.stellar.org/r/testnet/contract/CCD2XKOZTJBTQ7IVXJTHMPPKB7VB5GXAPWF5GAK5TX7CUNCY45ZGV2B7))
- Wasm hash: `13178bd4ed61d9ba729dea2f7e63cf36202a5d2e29e7b16564a1a02bb3bd995a`
- Policy: per-tx cap 5 XLM, sliding period cap 12 XLM / 17,280 ledgers, native XLM vault
- Owner `GCA6VIJNN5MRQAE2663F4E46YJ637CSDAO4NWXGLLBVVKALUNJGCTQC6` ·
  Agent `GB72V5UBRBG2F54INVLZTBWKJ3GMHWJGDXAOBJO76HWZTFWEVGM54QME` ·
  Rotated agent `GBLJKZD7ZBUZUXC34VNURXUGF33X4SITAWSFP7UYGLB4T5T4JXLNGEX7` ·
  Allowlisted vendor `GBAPTZI3SP3CUCMUQIZDI2VJNVCVDZNNZSJ65EI3UHCTD74JYF62LTYM`

| Step | Result | Tx |
|---|---|---|
| Upload wasm | ✅ | [`d31d0b8c…`](https://stellar.expert/explorer/testnet/tx/d31d0b8c1c78a6c937ab664f002a2105c9a86636d5c1e63c3ef8a0303d8f626a) |
| Deploy | ✅ | [`d66139af…`](https://stellar.expert/explorer/testnet/tx/d66139af00503b1605292e452c284041033c0651d3ac586f4979264f082c76e1) |
| Owner deposits 20 XLM | ✅ vault = 20 | [`5fe2ea70…`](https://stellar.expert/explorer/testnet/tx/5fe2ea70f09aa48635afb6359c5e7de1f1facb4e8e622a8a290b0d02324edc75) |
| Owner allowlists vendor | ✅ | [`d9d86ecc…`](https://stellar.expert/explorer/testnet/tx/d9d86eccbea249247c1ccaec9a52bc31d6ff84457a0e5148576b741c443440fe) |
| Agent pays vendor 3 XLM | ✅ budget left 9 XLM, vault 17 | [`b75b58fa…`](https://stellar.expert/explorer/testnet/tx/b75b58fa93f6e2c24da5c311c837069845fdfa773bc6e6629323e2f19351b58d) |
| Agent tries 6 XLM (> per-tx cap) | ⛔ `Error(Contract, #6)` OverPerTxCap | — (rejected before transfer; unit test `over_per_tx_cap_blocked`) |
| Agent pays non-allowlisted address | ⛔ `Error(Contract, #5)` NotAllowlisted | — (unit test `non_allowlisted_blocked`) |
| Owner revokes | ✅ swept 17 XLM home atomically, vault = 0 | [`c73a834a…`](https://stellar.expert/explorer/testnet/tx/c73a834a698a5fa2d163d6f849d3b48bf208512af3d2407367fa213cc297450d) |
| Revoked agent tries to spend | ⛔ `Error(Contract, #4)` Revoked | — (unit test `revoke_blocks_agent_and_sweeps_vault`) |
| Owner rotates agent key | ✅ | [`a0cfcac3…`](https://stellar.expert/explorer/testnet/tx/a0cfcac33182f0d42a509ab1b5c71cd4851b5ce7a63d4526fa5fec9aa1f19447) |
| Owner deposits 10 XLM | ✅ vault = 10 | [`8a3a6ef3…`](https://stellar.expert/explorer/testnet/tx/8a3a6ef3b87bd174abaf0b86b62acace75d898da73533960a68686918e9a789a) |
| New agent pays vendor 2 XLM | ✅ budget left 7 XLM, vault 8 | [`3877a4ee…`](https://stellar.expert/explorer/testnet/tx/3877a4eecdf5e23b9687e36e0617844a2e342fce116437164b0ea55fec232b56) |

## How to run

Prereqs: Rust + `wasm32v1-none` target, [Stellar CLI](https://developers.stellar.org/docs/tools/cli).
No secrets or env vars required; testnet only. Optional env:
`RPC` (default `https://soroban-testnet.stellar.org`).

Verify in one command:

```bash
cargo test   # 19 unit tests, zero warnings
```

Full testnet lifecycle in one command (creates and Friendbot-funds its
own testnet identities, deploys fresh, runs the table above):

```bash
./scripts/demo.sh
```

## Architecture

One contract (`contracts/drainlock/src/lib.rs`, 340 lines), instance
storage, typed `#[contractevent]` events, typed errors
(`InvalidAmount=1, InvalidCap=2, Paused=3, Revoked=4, NotAllowlisted=5,
OverPerTxCap=6, OverPeriodCap=7, InsufficientVault=8`). The sliding
window stores exact `(ledger, amount)` spend history, merges
same-ledger spends, and prunes entries once they are `period_ledgers`
old. Works with any SEP-41 token; the demo uses native XLM's Stellar
Asset Contract. 19/19 unit tests pass, including sliding-window
boundary-burst and partial-expiry tests.

## Honest limitations

- **Sliding-window storage:** exact history costs one storage entry per
  ledger with a spend inside the window (merged per ledger, pruned on
  the next spend). Fine for agent-payment rates; not designed for
  high-frequency trading.
- One agent and one token per vault instance; deploy one per agent.
- Allowlist is address-exact — no per-recipient amount tiers.
- Testnet only; not audited. Do not custody real funds yet.
- Revocation blocks the agent until the owner rotates to a new key;
  there is no un-rotate shortcut.

Built for Stellar Hacks: Full Orbit (Dec 2026) by zkera.
