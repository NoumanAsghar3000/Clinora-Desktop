#!/usr/bin/env bash
# Runs INSIDE a Fedora container (see the linux-packages job): installs the built .rpm with the real dnf, checks the files, verifies the GPG signature
# with the published public key, removes the package and checks nothing is left. Mounted read-only at /w (the repository) and /out (the release files).
# env SIGNED=1 when the packages were signed.
#
# What "nothing is left" means: no FILE, no symlink, no program, no desktop entry, and the package is gone from the rpm database. The bundler's .rpm lists its
# files but does not OWN the directories above them, so rpm keeps the (empty) directories /usr/lib/Clinora/... after a removal: that is reported as a note, it is
# not a leftover of the product. Anything with content in there IS a failure and is printed.
# CLINORA_OUT / CLINORA_LIB / CLINORA_BIN / CLINORA_APPS only exist so tools/test_fedora_rpm_check.sh can run this logic against stubs; the defaults are the real paths.
set -euo pipefail
OUT="${CLINORA_OUT:-/out}"; LIB="${CLINORA_LIB:-/usr/lib/Clinora}"; BIN="${CLINORA_BIN:-/usr/bin/medgemma-offline}"; APPS="${CLINORA_APPS:-/usr/share/applications}"
fail() { echo "::error::rpm check: $*" >&2; exit 1; }

dnf install -y "$OUT"/*.rpm
test -x "$LIB/backend/cpu/llama-server" || fail "the engine is not installed at $LIB/backend/cpu/llama-server"
test -x "$BIN" || fail "the program is not installed at $BIN"
rpm -q clinora >/dev/null || fail "dnf install finished but 'rpm -q clinora' does not know the package"
# (captured first: `rpm -qi | head` under pipefail dies of SIGPIPE when head closes the pipe early)
info="$(rpm -qi clinora)"; printf '%s\n' "$info" | head -6

if [ "${SIGNED:-0}" = 1 ]; then
  rpm --import "$OUT/clinora-linux-signing-public.asc" || fail "the public signing key cannot be imported"
  rc=0; out="$(rpm -K "$OUT"/*.rpm 2>&1)" || rc=$?; echo "$out"
  # rpm 4.x and 6.x print "digests signatures OK" for a good signature; unsigned: "digests OK"; unknown key: "NOKEY"; damaged: "BAD" / "NOT OK"
  [ "$rc" = 0 ] || { rpm -Kv "$OUT"/*.rpm || true; fail "rpm -K exited with $rc: the signature does not verify"; }
  if printf '%s\n' "$out" | grep -qiE "NOKEY|BAD|NOT OK"; then fail "the rpm signature is not trusted / not valid"; fi
  printf '%s\n' "$out" | grep -qiE "signatures? OK|pgp.*OK" || fail "the rpm carries no verifiable signature (rpm -K said: $out)"
fi

dnf remove -y clinora
if rpm -q clinora >/dev/null 2>&1; then fail "the package is still in the rpm database after 'dnf remove'"; fi
test ! -e "$BIN" || fail "$BIN is still there after removal"
left="$(find "$LIB" ! -type d 2>/dev/null || true)"
if [ -n "$left" ]; then echo "files left behind in $LIB:" >&2; printf '%s\n' "$left" >&2; fail "removal left files behind"; fi
desk="$(grep -rIl "medgemma-offline" "$APPS" 2>/dev/null || true)"
if [ -n "$desk" ]; then printf '%s\n' "$desk" >&2; fail "a desktop entry is left behind"; fi
if [ -d "$LIB" ]; then
  echo "note: $(find "$LIB" -type d | wc -l) empty director(ies) remain under $LIB (the bundler's rpm does not own its directories); no files, nothing runnable:"
  find "$LIB" -type d | sort
fi
echo "rpm check passed"
