#!/usr/bin/env bash
# Smoke test of an INSTALLED Linux build (deb / rpm / AppImage): starts the real app under a virtual display with the tiny test model and checks
#   1. the bundled engine is found and the model reaches "ready"                    (resource-folder resolution, GGUF detection, llama-server start)
#   2. the engine got its session key through a private FILE: --api-key-file on its command line, the key itself never on it, and the file removed once up
#   3. with too little memory (MG_TEST_MEMORY_GB=8) the app does NOT start the engine and reports the memory requirement ("blocked")
#   4. with the GPU chosen but no GPU engine/hardware, the exact red message is reported
# usage: tools/linux_smoke.sh <command-that-starts-the-app> ; needs xvfb-run and $MG_TINY_GGUF (tools/make_tiny_gemma3.py)
set -uo pipefail
EXE=("$@"); [[ ${#EXE[@]} -gt 0 ]] || { echo "usage: linux_smoke.sh <app command>" >&2; exit 2; }
TINY="${MG_TINY_GGUF:?MG_TINY_GGUF must point at the tiny test model}"
FAILS=0; fail() { echo "FAIL: $*"; FAILS=$((FAILS+1)); }; ok() { echo "PASS: $*"; }
run() {  # run <memory-GB> <compute> <seconds-to-wait> <regex-to-wait-for> ; leaves the app running, sets HOME_DIR / PID
  HOME_DIR="$(mktemp -d)"; local data="$HOME_DIR/.local/share/com.nouman.medgemma.offline"; mkdir -p "$data" "$HOME_DIR/models/4b"
  cp "$TINY" "$HOME_DIR/models/4b/medgemma-4b-it-F32.gguf"      # tiny model: counts as 4B 16-bit
  printf '{"compute":"%s","model_dir":"%s","model":"4b","quant":"16bit","idle_minutes":9999,"check_updates":false}' "$2" "$HOME_DIR/models" > "$data/config.json"
  HOME="$HOME_DIR" XDG_DATA_HOME="$HOME_DIR/.local/share" MG_TEST_MEMORY_GB="$1" xvfb-run -a "${EXE[@]}" >"$HOME_DIR/stdout.log" 2>&1 &
  PID=$!; LOG="$data/logs/diagnostics.log"
  for _ in $(seq 1 "$3"); do grep -Eq "$4" "$LOG" 2>/dev/null && return 0; sleep 1; done; return 1
}
stop() { pkill -P "$PID" >/dev/null 2>&1 || true; kill "$PID" >/dev/null 2>&1 || true; pkill -f "llama-server -m $HOME_DIR" >/dev/null 2>&1 || true; sleep 1; }

if run 64 cpu 90 "status #[0-9]+ ready"; then ok "app started and the model reached 'ready' (engine found in the package)"; else fail "the model never reached 'ready'"; tail -20 "$LOG" 2>/dev/null; tail -20 "$HOME_DIR/stdout.log"; fi
CMD="$(ps -eo args | grep "[l]lama-server -m $HOME_DIR" | head -1)"
[[ "$CMD" == *"--api-key-file"* ]] && ok "engine started with --api-key-file" || fail "engine command line has no --api-key-file: $CMD"
[[ " $CMD " != *" --api-key "* ]] && ok "the key itself is not on the command line" || fail "the key is on the command line"
[[ ! -e "$HOME_DIR/.local/share/com.nouman.medgemma.offline/logs/session.key" ]] && ok "session key file removed after start-up" || fail "session.key still on disk"
stop

if run 8 cpu 40 "status #[0-9]+ blocked"; then ok "8 GB: blocked with a memory warning"; else fail "no 'blocked' state with 8 GB"; tail -5 "$LOG" 2>/dev/null; fi
grep -q "needs at least 12 GB\|needs at least 24 GB" "$LOG" 2>/dev/null && ok "the warning names the requirement" || fail "requirement text missing from the log"
ps -eo args | grep -q "[l]lama-server -m $HOME_DIR" && fail "the engine was started although the memory requirement is not met" || ok "no engine process was started"
stop

if run 64 gpu 40 "status #[0-9]+ blocked"; then ok "GPU chosen without a GPU: blocked"; else fail "GPU without hardware did not block"; fi
grep -q "GPU is not available in Current System" "$LOG" 2>/dev/null && ok "exact red message: GPU is not available in Current System" || fail "GPU message missing"
stop
(( FAILS == 0 )) && echo "linux smoke test passed" || { echo "$FAILS check(s) failed"; exit 1; }
