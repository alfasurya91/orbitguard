# DrainLock — agent run instructions

Verify the contract (one command, no network, no secrets):

```bash
cargo test
```

Expected: 19 passed, 0 failed, zero compiler warnings.

Run the full Stellar testnet demo (one command; creates and
Friendbot-funds its own testnet identities `drainlock-owner`,
`drainlock-agent`, `drainlock-vendor`, `drainlock-agent2`, deploys a
fresh contract, and runs deposit -> allowlist -> allowed spend ->
blocked spends -> atomic revoke sweep -> rotate -> deposit -> spend):

```bash
./scripts/demo.sh
```

Prereqs: Rust with the `wasm32v1-none` target and the Stellar CLI.
Optional env var: `RPC` (default `https://soroban-testnet.stellar.org`).
Testnet only — never point this at mainnet or real funds. The contract
source is `contracts/drainlock/src/lib.rs`; tests are
`contracts/drainlock/src/test.rs`.
