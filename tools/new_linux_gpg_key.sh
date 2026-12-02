#!/usr/bin/env bash
# Creates a SELF-MADE GPG signing key for Clinora's Linux packages and writes the values the build workflow expects as GitHub repository secrets:
#     LINUX_GPG_PRIVATE_KEY   base64 text of the ASCII-armored SECRET key   (-> OUT/LINUX_GPG_PRIVATE_KEY.txt)
#     LINUX_GPG_PASSPHRASE    the passphrase protecting it                  (-> OUT/LINUX_GPG_PASSPHRASE.txt)
# Run it ONCE on a trusted Linux/macOS computer, copy the two values into  Settings -> Secrets and variables -> Actions, then DELETE the output
# folder (whoever has the secret key can sign as you). Never commit it. The PUBLIC key (OUT/clinora-linux-signing-public.asc) is safe to publish:
# the release workflow attaches it to every release so users can verify downloads.
#
# usage:  tools/new_linux_gpg_key.sh [OUT_DIR=./gpg-key] [NAME="Clinora Release Signing"] [EMAIL=clinora-release@users.noreply.github.com] [YEARS=5]
#
# A self-made key proves that a package was not changed after it was built and that it comes from the holder of this key; it is not a certificate
# issued by a trusted authority. Users should compare the fingerprint (printed here and in each release) with one they got from you.
set -euo pipefail
OUT="${1:-./gpg-key}"; NAME="${2:-Clinora Release Signing}"; EMAIL="${3:-clinora-release@users.noreply.github.com}"; YEARS="${4:-5}"
command -v gpg >/dev/null || { echo "gpg is not installed" >&2; exit 1; }
[[ "$YEARS" =~ ^[0-9]+$ ]] && (( YEARS >= 1 && YEARS <= 20 )) || { echo "YEARS must be 1..20" >&2; exit 1; }
umask 077
mkdir -p "$OUT"; chmod 700 "$OUT"
PASS="${GPG_PASSPHRASE:-$(head -c 18 /dev/urandom | base64)}"
HOME_TMP="$(mktemp -d)"; chmod 700 "$HOME_TMP"; trap 'GNUPGHOME="$HOME_TMP" gpgconf --kill gpg-agent >/dev/null 2>&1 || true; rm -rf "$HOME_TMP"' EXIT
export GNUPGHOME="$HOME_TMP"
gpg --batch --quiet --pinentry-mode loopback --passphrase "$PASS" --quick-generate-key "$NAME <$EMAIL>" rsa4096 sign "${YEARS}y"
FPR="$(gpg --batch --list-secret-keys --with-colons | awk -F: '/^fpr:/ {print $10; exit}')"
gpg --batch --pinentry-mode loopback --passphrase "$PASS" --armor --export-secret-keys "$FPR" | base64 -w0 > "$OUT/LINUX_GPG_PRIVATE_KEY.txt"
printf '%s' "$PASS" > "$OUT/LINUX_GPG_PASSPHRASE.txt"
gpg --batch --armor --export "$FPR" > "$OUT/clinora-linux-signing-public.asc"
echo "$FPR" > "$OUT/FINGERPRINT.txt"
echo "Created key $NAME <$EMAIL>"
echo "Fingerprint: $FPR"
echo "Add these two repository secrets (Settings -> Secrets and variables -> Actions), then delete $OUT:"
echo "  LINUX_GPG_PRIVATE_KEY  <- contents of $OUT/LINUX_GPG_PRIVATE_KEY.txt"
echo "  LINUX_GPG_PASSPHRASE   <- contents of $OUT/LINUX_GPG_PASSPHRASE.txt"
