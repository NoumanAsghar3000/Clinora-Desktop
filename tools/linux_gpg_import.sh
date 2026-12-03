#!/usr/bin/env bash
# CI helper (run BEFORE building the packages): imports the signing key from the repository secrets into a private GnuPG home and exports what the
# AppImage bundler needs to EMBED a signature in the AppImage itself (SIGN=1, SIGN_KEY, APPIMAGETOOL_SIGN_PASSPHRASE) through $GITHUB_ENV.
# Needs env LINUX_GPG_PRIVATE_KEY (base64 of the armored SECRET key) and LINUX_GPG_PASSPHRASE. Exit 2 when no key is configured.
set -euo pipefail
if [[ -z "${LINUX_GPG_PRIVATE_KEY//[[:space:]]/}" ]]; then echo "linux_gpg_import: LINUX_GPG_PRIVATE_KEY is missing or empty" >&2; exit 2; fi
OUTENV="${GITHUB_ENV:-/dev/stdout}"
umask 077
H="$(mktemp -d)/gnupg"; mkdir -p "$H"; chmod 700 "$H"
printf '%s' "${LINUX_GPG_PASSPHRASE:-}" > "$H/../pass"
printf '%s' "$LINUX_GPG_PRIVATE_KEY" | tr -d '[:space:]' | base64 -d > "$H/../key.asc" || { echo "linux_gpg_import: LINUX_GPG_PRIVATE_KEY is not valid base64" >&2; exit 1; }
# loopback pinentry + passphrase file: gpg (also when called by appimagetool) never asks anything
printf 'batch\npinentry-mode loopback\npassphrase-file %s\n' "$H/../pass" > "$H/gpg.conf"
echo "allow-loopback-pinentry" > "$H/gpg-agent.conf"
GNUPGHOME="$H" gpg --batch --quiet --import "$H/../key.asc" 2>/dev/null || { echo "linux_gpg_import: the key could not be imported (is it an armored SECRET key?)" >&2; exit 1; }
FPR="$(GNUPGHOME="$H" gpg --batch --list-secret-keys --with-colons | awk -F: '/^fpr:/ {print $10; exit}')"
[[ -n "$FPR" ]] || { echo "linux_gpg_import: no secret key found" >&2; exit 1; }
echo test | GNUPGHOME="$H" gpg --batch --clearsign -u "$FPR" >/dev/null 2>&1 || { echo "linux_gpg_import: the passphrase does not unlock the key (LINUX_GPG_PASSPHRASE)" >&2; exit 1; }
shred -u "$H/../key.asc" 2>/dev/null || rm -f "$H/../key.asc"
[[ -n "${LINUX_GPG_PASSPHRASE:-}" ]] && echo "::add-mask::${LINUX_GPG_PASSPHRASE}"
{ echo "GNUPGHOME=$H"; echo "SIGN=1"; echo "SIGN_KEY=$FPR"; echo "APPIMAGETOOL_SIGN_PASSPHRASE=${LINUX_GPG_PASSPHRASE:-}"; } >> "$OUTENV"
echo "linux_gpg_import: key $FPR ready"
