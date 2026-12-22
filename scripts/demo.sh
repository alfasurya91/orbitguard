#!/usr/bin/env bash
# DrainLock testnet demo — one command, self-funding.
# Deploy -> deposit -> allowlist -> allowed spend -> blocked spends
# -> revoke (atomic sweep) -> rotate -> deposit -> spend again.
# Prereqs: Rust + wasm32v1-none target, Stellar CLI. Testnet only;
# identities are created and Friendbot-funded automatically.
set -u
cd "$(dirname "$0")/.."
RPC=${RPC:-https://soroban-testnet.stellar.org}
PASS="Test SDF Network ; September 2015"

for name in drainlock-owner drainlock-agent drainlock-vendor drainlock-agent2; do
  if ! stellar keys address "$name" >/dev/null 2>&1; then
    echo "== creating + funding identity $name (testnet) =="
    stellar keys generate "$name" --network testnet --fund >/dev/null
  fi
done
OWNER=$(stellar keys address drainlock-owner)
AGENT=$(stellar keys address drainlock-agent)
AGENT2=$(stellar keys address drainlock-agent2)
VENDOR=$(stellar keys address drainlock-vendor)
TOKEN=$(stellar contract id asset --asset native --network testnet)
echo "Owner:  $OWNER"
echo "Agent:  $AGENT"
echo "Vendor: $VENDOR"

stellar contract build
CID=$(stellar contract deploy \
  --wasm target/wasm32v1-none/release/drainlock.wasm \
  --source drainlock-owner --rpc-url "$RPC" --network-passphrase "$PASS" -- \
  --owner "$OWNER" --agent "$AGENT" --token "$TOKEN" \
  --per_tx_cap 50000000 --period_cap 120000000 --period_ledgers 17280)
echo "Contract: $CID"

invoke() { stellar contract invoke --id "$CID" --source "$1" \
  --rpc-url "$RPC" --network-passphrase "$PASS" -- "${@:2}"; }

echo "== owner deposits 20 XLM =="
invoke drainlock-owner deposit --from "$OWNER" --amount 200000000
echo "== owner allowlists vendor =="
invoke drainlock-owner set_allowlist --addr "$VENDOR" --allowed true
echo "== agent pays vendor 3 XLM (allowed; prints budget left = 9 XLM) =="
invoke drainlock-agent spend --to "$VENDOR" --amount 30000000
echo "== agent tries 6 XLM, over the 5 XLM per-tx cap (expect OverPerTxCap) =="
invoke drainlock-agent spend --to "$VENDOR" --amount 60000000 || true
echo "== agent pays a non-allowlisted address (expect NotAllowlisted) =="
invoke drainlock-agent spend --to "$OWNER" --amount 10000000 || true
echo "== owner revokes: agent blocked + vault sweeps home atomically (prints swept = 17 XLM) =="
invoke drainlock-owner revoke
echo "== revoked agent tries to spend (expect Revoked) =="
invoke drainlock-agent spend --to "$VENDOR" --amount 10000000 || true
echo "== owner rotates to a fresh agent key =="
invoke drainlock-owner rotate_agent --new_agent "$AGENT2"
echo "== owner deposits 10 XLM again =="
invoke drainlock-owner deposit --from "$OWNER" --amount 100000000
echo "== new agent pays vendor 2 XLM (allowed; budget left = 7 XLM) =="
invoke drainlock-agent2 spend --to "$VENDOR" --amount 20000000
echo "== policy / budget / vault =="
invoke drainlock-agent2 policy
invoke drainlock-agent2 budget_left
invoke drainlock-agent2 vault_balance
echo "Done. Contract: $CID"
