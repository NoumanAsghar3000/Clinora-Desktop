#!/usr/bin/env bash
# Runs tools/real_backend_ui_test.mjs: starts the REAL-backend bridge (cargo test ... real_backend_bridge), waits for its port, runs the Chrome test, stops the bridge.
# env: CARGO_FLAGS (extra cargo flags), MG_REAL_LLAMA_DIR (folder with llama-server + libs; required), CHROME_PATH (Chrome/Chromium) or @sparticuz/chromium; needs `npm run build` (dist/) and python3 + gguf + numpy.
set -euo pipefail
cd "$(cd "$(dirname "$0")/.." && pwd)"
: "${MG_REAL_LLAMA_DIR:?MG_REAL_LLAMA_DIR must point at the llama.cpp folder that holds llama-server}"
ROOT="$(mktemp -d)"; export MG_DIST="$PWD/dist"
BP=""
cleanup() { [[ -n "$BP" ]] && kill "$BP" 2>/dev/null || true; pkill -f "llama-server -m $ROOT" 2>/dev/null || true; }
trap cleanup EXIT
start_bridge() {   # start_bridge <name> [MG_BRIDGE_ONLY]
  cleanup; export MG_BRIDGE_ROOT="$ROOT/$1"; [[ -n "${2:-}" ]] && export MG_BRIDGE_ONLY="$2" || unset MG_BRIDGE_ONLY
  cargo test ${CARGO_FLAGS:-} -p medgemma-offline real_backend_bridge -- --ignored --nocapture > "$ROOT/$1.log" 2>&1 &
  BP=$!
  for _ in $(seq 1 900); do [[ -s "$MG_BRIDGE_ROOT/bridge.port" ]] && break; kill -0 $BP 2>/dev/null || { cat "$ROOT/$1.log"; echo "bridge exited early" >&2; exit 1; }; sleep 1; done
  [[ -s "$MG_BRIDGE_ROOT/bridge.port" ]] || { cat "$ROOT/$1.log"; echo "bridge did not start" >&2; exit 1; }
}
echo "=== A. both models in the folder: real engines, real free RAM, dual-model rules ==="
start_bridge both
node tools/real_backend_ui_test.mjs "http://127.0.0.1:$(cat "$MG_BRIDGE_ROOT/bridge.port")/"
echo "=== B. a single model family (like the Windows e2e): the SAME steps the Windows e2e runs ==="
start_bridge single 4b
node tools/real_backend_e2e_steps.mjs "http://127.0.0.1:$(cat "$MG_BRIDGE_ROOT/bridge.port")/"
echo "=== C. the dual-model steps of the Windows e2e (tools/e2e_dual_steps.mjs): real free RAM, second-model rule, two real engines, switch, unload ==="
start_bridge dual
node tools/real_backend_dual_steps.mjs "http://127.0.0.1:$(cat "$MG_BRIDGE_ROOT/bridge.port")/"
