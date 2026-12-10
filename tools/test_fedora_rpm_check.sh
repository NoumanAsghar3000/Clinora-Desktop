#!/usr/bin/env bash
# Tests the LOGIC of tools/fedora_rpm_check.sh against stub dnf/rpm commands (no Fedora needed): a package that leaves only empty directories passes,
# anything with content left behind fails, and every signature outcome (good / unsigned / unknown key / damaged / rpm -K error) is judged right.
set -uo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"; T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
mkdir -p "$T/bin" "$T/out"; : > "$T/out/clinora-1.0-1.x86_64.rpm"; : > "$T/out/clinora-linux-signing-public.asc"
cat > "$T/bin/dnf" <<'S'
#!/usr/bin/env bash
case "$1 $2" in
  "install -y") mkdir -p "$CLINORA_LIB/backend/cpu"; printf '#!/bin/sh\n' > "$CLINORA_LIB/backend/cpu/llama-server"; chmod +x "$CLINORA_LIB/backend/cpu/llama-server"
                printf '#!/bin/sh\n' > "$CLINORA_BIN"; chmod +x "$CLINORA_BIN"; : > "$STATE" ;;
  "remove -y")  rm -f "$CLINORA_BIN" "$CLINORA_LIB/backend/cpu/llama-server"
                case "$SCENARIO" in
                  dirs_only) ;;                                                     # the bundler's rpm does not own its directories
                  clean) rm -rf "$CLINORA_LIB" ;;
                  stray_file) echo x > "$CLINORA_LIB/backend/stray.dll" ;;
                  binary_left) printf '#!/bin/sh\n' > "$CLINORA_BIN" ;;
                  desktop_left) echo "Exec=medgemma-offline" > "$CLINORA_APPS/Clinora.desktop" ;;
                esac
                [ "$SCENARIO" = still_installed ] || rm -f "$STATE" ;;
esac
S
cat > "$T/bin/rpm" <<'S'
#!/usr/bin/env bash
case "$1" in
  -q)  [ -e "$STATE" ] ;;
  -qi) [ -e "$STATE" ] && { for i in $(seq 1 14); do echo "Field$i : value"; done; } ;;
  --import) exit 0 ;;
  -K)  echo "/out/clinora.rpm: $K_TEXT"; exit "${K_RC:-0}" ;;
  -Kv) echo "verbose rpm -K output"; exit "${K_RC:-0}" ;;
esac
S
chmod +x "$T/bin/dnf" "$T/bin/rpm"
fails=0
run() {   # name expected(0|1) [env...]
  local name="$1" want="$2"; shift 2
  rm -rf "$T/lib" "$T/apps" "$T/state"; mkdir -p "$T/apps" "$T/binroot"
  env PATH="$T/bin:$PATH" STATE="$T/state" CLINORA_OUT="$T/out" CLINORA_LIB="$T/lib" CLINORA_BIN="$T/binroot/medgemma-offline" CLINORA_APPS="$T/apps" "$@" \
    bash "$HERE/fedora_rpm_check.sh" > "$T/log" 2>&1; local got=$?
  if { [ "$want" = 0 ] && [ "$got" = 0 ]; } || { [ "$want" = 1 ] && [ "$got" != 0 ]; }; then echo "PASS  $name"; else echo "FAIL  $name (exit $got, wanted $want)"; sed 's/^/      /' "$T/log" | tail -8; fails=$((fails+1)); fi
}
run "unsigned build, empty directories left by the bundler's rpm: passes"  0 SCENARIO=dirs_only
run "unsigned build, everything removed: passes"                           0 SCENARIO=clean
run "a stray file left in the install directory: fails"                    1 SCENARIO=stray_file
run "the program left in /usr/bin: fails"                                  1 SCENARIO=binary_left
run "a desktop entry left behind: fails"                                   1 SCENARIO=desktop_left
run "package still in the rpm database after removal: fails"               1 SCENARIO=still_installed
run "signed build, good signature: passes"                                 0 SCENARIO=dirs_only SIGNED=1 "K_TEXT=digests signatures OK"
run "signed build, but the rpm is unsigned ('digests OK'): fails"          1 SCENARIO=dirs_only SIGNED=1 "K_TEXT=digests OK"
run "signed build, unknown key: fails"                                     1 SCENARIO=dirs_only SIGNED=1 "K_TEXT=digests SIGNATURES NOT OK (MISSING KEYS: NOKEY)"
run "signed build, damaged package: fails"                                 1 SCENARIO=dirs_only SIGNED=1 "K_TEXT=DIGESTS BAD" K_RC=1
run "signed build, rpm -K itself errors out: fails with a message"         1 SCENARIO=dirs_only SIGNED=1 "K_TEXT=error" K_RC=2
[ "$fails" = 0 ] && echo "fedora_rpm_check logic: all scenarios behave" || { echo "$fails scenario(s) wrong"; exit 1; }
