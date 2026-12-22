# Changelog

## 0.2.0 — 2026-12-22 (during Stellar Hacks: Full Orbit)
- Renamed OrbitGuard -> DrainLock (name collision with another entry;
  repository URL unchanged).
- Genuine upgrade: fixed ledger window replaced with an exact
  sliding window (spend history pruned as entries age out), closing
  the 2x boundary-burst. New tests: boundary burst blocked, partial
  expiry frees only aged spends, same-ledger merge. 19 tests total.
- Migrated deprecated `events.publish` to typed `#[contractevent]`
  events; zero compiler warnings on soroban-sdk 30.
- Redeployed to Stellar testnet 2026-12-22:
  `CCD2XKOZTJBTQ7IVXJTHMPPKB7VB5GXAPWF5GAK5TX7CUNCY45ZGV2B7`,
  full lifecycle including atomic revoke sweep and agent rotation
  (tx hashes in README).
- One-command self-funding demo (`./scripts/demo.sh`) + `AGENTS.md`.

## 0.1.0 — 2026-12-12 (first prototype)
- Fixed-window caps, allowlist, pause, revoke-with-sweep, rotation.
  16 tests. Testnet contract
  `CDTLSCMV3C72CEOBA5WI2A3EUU6D5TVEFKJOOQ5CK2DZVL5JP3ZY7XWU`.
