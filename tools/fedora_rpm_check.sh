#!/usr/bin/env bash
# Runs INSIDE a Fedora container (see the linux-packages job): installs the built .rpm with the real dnf, checks the files, verifies the GPG signature
# with the published public key, removes the package and checks nothing is left. Mounted read-only at /w (the repository) and /out (the release files).
# env SIGNED=1 when the packages were signed.
set -euo pipefail
dnf install -y /out/*.rpm
test -x /usr/lib/Clinora/backend/cpu/llama-server
test -x /usr/bin/medgemma-offline
rpm -qi clinora | head -6
if [ "${SIGNED:-0}" = 1 ]; then
  rpm --import /out/clinora-linux-signing-public.asc
  out="$(rpm -K /out/*.rpm)"; echo "$out"
  # rpm 4.x prints "digests signatures OK" for a good signature and "NOKEY" / "BAD" otherwise
  echo "$out" | grep -qi "signatures OK" || { echo "the rpm signature does not verify" >&2; exit 1; }
  echo "$out" | grep -qiE "NOKEY|BAD|NOT OK" && { echo "the rpm signature is not trusted / not valid" >&2; exit 1; }
fi
dnf remove -y clinora
test ! -e /usr/lib/Clinora
test ! -e /usr/bin/medgemma-offline
echo "rpm check passed"
