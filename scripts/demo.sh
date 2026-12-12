#!/usr/bin/env bash
# OrbitGuard testnet demo: deploy → deposit → allowlist → allowed spend → blocked spends.
# Prereqs: stellar CLI, identities orbit-owner / orbit-agent / orbit-vendor funded on testnet
# (stellar keys generate <name> --network testnet --fund).
set -u
cd "$(dirname "$0")/.."
RPC=${RPC:-https://soroban-testnet.stellar.org}
PASS="Test SDF Network ; September 2015"
OWNER=$(stellar keys address orbit-owner)
AGENT=$(stellar keys address orbit-agent)
VENDOR=$(stellar keys address orbit-vendor)
TOKEN=$(stellar contract id asset --asset native --network testnet)

stellar contract build
CID=$(stellar contract deploy \
  --wasm target/wasm32v1-none/release/orbitguard.wasm \
  --source orbit-owner --rpc-url "$RPC" --network-passphrase "$PASS" -- \
  --owner "$OWNER" --agent "$AGENT" --token "$TOKEN" \
  --per_tx_cap 50000000 --period_cap 120000000 --period_ledgers 17280)
echo "Contract: $CID"

invoke() { stellar contract invoke --id "$CID" --source "$1" \
  --rpc-url "$RPC" --network-passphrase "$PASS" -- "${@:2}"; }

echo "== owner deposits 20 XLM =="
invoke orbit-owner deposit --from "$OWNER" --amount 200000000
echo "== owner allowlists vendor =="
invoke orbit-owner set_allowlist --addr "$VENDOR" --allowed true
echo "== agent pays vendor 3 XLM (allowed; prints budget left) =="
invoke orbit-agent spend --to "$VENDOR" --amount 30000000
echo "== agent tries 6 XLM, over the 5 XLM per-tx cap (expect OverPerTxCap) =="
invoke orbit-agent spend --to "$VENDOR" --amount 60000000 || true
echo "== agent pays a non-allowlisted address (expect NotAllowlisted) =="
invoke orbit-agent spend --to "$OWNER" --amount 10000000 || true
echo "== policy / budget / vault =="
invoke orbit-agent policy
invoke orbit-agent budget_left
invoke orbit-agent vault_balance
