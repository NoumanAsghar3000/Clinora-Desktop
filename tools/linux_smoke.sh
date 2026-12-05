#!/usr/bin/env bash
# Smoke test of an INSTALLED Linux build (deb / rpm / AppImage): starts the real app under a virtual display with the tiny test model and checks
#   1. the bundled engine is found and the model reaches "ready"                    (resource-folder resolution, GGUF detection, llama-server start)
#   2. the engine got its session key through a private FILE: --api-key-file on its command line, the key itself never on it, and the file removed once up
#   3. with too little memory (MG_TEST_MEMORY_GB=8) the app does NOT start the engine and reports the memory requirement ("blocked")
#   4. with the GPU chosen but no GPU engine/hardware, the exact red message is reported
#   5. BOTH models in the folder and nothing remembered: no engine is started and the app asks (state need_model_selection)
#   6. BOTH models in the folder, the 4B remembered as loaded: only the 4B is started
#   7. a folder with another AI model (a llama GGUF): nothing is loaded and the EXACT red warning is reported
# usage: tools/linux_smoke.sh <command-that-starts-the-app> ; needs xvfb-run and $MG_TINY_GGUF (tools/make_tiny_gemma3.py)
set -uo pipefail
EXE=("$@"); [[ ${#EXE[@]} -gt 0 ]] || { echo "usage: linux_smoke.sh <app command>" >&2; exit 2; }
TINY="${MG_TINY_GGUF:?MG_TINY_GGUF must point at the tiny test model}"
DATA="$(cd "$(dirname "$0")/.." && pwd)/crates/mg-core/tests/data"
FAILS=0; fail() { echo "FAIL: $*"; FAILS=$((FAILS+1)); }; ok() { echo "PASS: $*"; }
run() {  # run <memory-GB> <compute> <seconds-to-wait> <regex-to-wait-for> [mode: tiny | dual | dual-4b | foreign]; leaves the app running, sets HOME_DIR / PID / LOG
  local mode="${5:-tiny}"
  HOME_DIR="$(mktemp -d)"; local data="$HOME_DIR/.local/share/com.nouman.medgemma.offline"; mkdir -p "$data" "$HOME_DIR/models/4b"
  local loaded='[]' pick='"model":"4b","quant":"16bit"'
  case "$mode" in
    foreign) rm -rf "$HOME_DIR/models/4b"; cp "$DATA/foreign-llama.gguf" "$HOME_DIR/models/llama-3-8b-Q8_0.gguf"; pick='"model":"","quant":""' ;;
    *) cp "$TINY" "$HOME_DIR/models/4b/medgemma-4b-it-F32.gguf" ;;      # tiny model: counts as 4B 16-bit
  esac
  if [[ "$mode" == dual || "$mode" == dual-4b ]]; then      # a real-looking 27B next to it: genuine headers, sparse multi-GB files (nothing is read beyond the header)
    mkdir -p "$HOME_DIR/models/27b"
    cp "$DATA/hdr-27b-q8.gguf" "$HOME_DIR/models/27b/medgemma-27b-it-Q8_0.gguf"; truncate -s 29G "$HOME_DIR/models/27b/medgemma-27b-it-Q8_0.gguf"
    cp "$DATA/hdr-clip-5376.gguf" "$HOME_DIR/models/27b/mmproj-F16.gguf"; truncate -s 1G "$HOME_DIR/models/27b/mmproj-F16.gguf"
    pick='"model":"","quant":""'
  fi
  [[ "$mode" == dual-4b ]] && { loaded='["4b:16bit"]'; pick='"model":"4b","quant":"16bit"'; }
  printf '{"compute":"%s","model_dir":"%s",%s,"loaded":%s,"idle_minutes":9999,"check_updates":false}' "$2" "$HOME_DIR/models" "$pick" "$loaded" > "$data/config.json"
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
if run 128 cpu 40 "status #[0-9]+ need_model_selection" dual; then ok "both models present, nothing remembered: the app asks which one to load (need_model_selection)"; else fail "no need_model_selection state"; tail -5 "$LOG" 2>/dev/null; fi
ps -eo args | grep -q "[l]lama-server -m $HOME_DIR" && fail "an engine was started without a selection" || ok "no engine started before the user selects"
stop

if run 128 cpu 60 "status #[0-9]+ ready" dual-4b; then ok "both models present, the 4B remembered: only the 4B is loaded"; else fail "the remembered 4B did not load"; tail -5 "$LOG" 2>/dev/null; fi
grep -q "loaded=\[4b:16bit:ready\]" "$LOG" 2>/dev/null && ok "status lists exactly one loaded model: 4b 16-bit" || fail "unexpected loaded list"
[[ "$(ps -eo args | grep -c "[l]lama-server -m $HOME_DIR")" == 1 ]] && ok "exactly one engine process" || fail "engine process count is not 1"
stop

if run 128 cpu 40 "status #[0-9]+ need_model_folder" foreign; then ok "a folder with another AI model is not accepted"; else fail "foreign model folder was not rejected"; tail -5 "$LOG" 2>/dev/null; fi
grep -q "Only medgemma 27 or 4 Billion multimodal in 8 or 16 bit loaded or connected to this app, not other model." "$LOG" 2>/dev/null && ok "the exact red warning is reported" || fail "exact MedGemma-only warning missing from the log"
ps -eo args | grep -q "[l]lama-server -m $HOME_DIR" && fail "an engine was started for another AI model" || ok "no engine started for another AI model"
stop
(( FAILS == 0 )) && echo "linux smoke test passed" || { echo "$FAILS check(s) failed"; exit 1; }
