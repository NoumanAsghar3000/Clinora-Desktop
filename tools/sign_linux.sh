#!/usr/bin/env bash
# Signs the Linux release files in DIR with the key from the repository secrets (the Linux counterpart of tools/sign.ps1):
#   *.rpm        embedded RPM signature (rpm -K / rpm --checksig verifies it after importing the public key) + detached .asc
#   *.deb        detached .asc (the .deb format has no portable embedded signature: debsig-verify would need a policy installed on every user PC)
#   *.AppImage   detached .asc  (the AppImage format has no portable embedded signature)
#   SHA256SUMS + SHA256SUMS.asc, clinora-linux-signing-public.asc, FINGERPRINT.txt
# Needs env: LINUX_GPG_PRIVATE_KEY (base64 of the armored secret key), LINUX_GPG_PASSPHRASE (may be empty for a key without passphrase).
# Exit codes: 0 signed and verified, 2 = no key in the environment (the caller decides whether that is acceptable), 1 = failure.
# usage: tools/sign_linux.sh DIR
set -euo pipefail
DIR="${1:?usage: sign_linux.sh DIR}"
[[ -d "$DIR" ]] || { echo "sign_linux: $DIR is not a folder" >&2; exit 1; }
if [[ -z "${LINUX_GPG_PRIVATE_KEY//[[:space:]]/}" ]]; then echo "sign_linux: LINUX_GPG_PRIVATE_KEY is missing or empty" >&2; exit 2; fi
shopt -s nullglob
files=("$DIR"/*.rpm "$DIR"/*.deb "$DIR"/*.AppImage "$DIR"/*.appimage)
(( ${#files[@]} )) || { echo "sign_linux: nothing to sign in $DIR" >&2; exit 1; }

umask 077
WORK="$(mktemp -d)"; chmod 700 "$WORK"
cleanup() { for h in "$WORK/gnupg" "$WORK/verify"; do GNUPGHOME="$h" gpgconf --kill gpg-agent >/dev/null 2>&1 || true; done; rm -rf "$WORK"; }   # the secret key and the passphrase file never outlive this script
trap cleanup EXIT
export GNUPGHOME="$WORK/gnupg"; mkdir -m 700 "$GNUPGHOME"
printf '%s' "${LINUX_GPG_PASSPHRASE:-}" > "$WORK/pass"
printf '%s' "${LINUX_GPG_PRIVATE_KEY}" | tr -d '[:space:]' | base64 -d > "$WORK/key.asc" || { echo "sign_linux: LINUX_GPG_PRIVATE_KEY is not valid base64" >&2; exit 1; }
GPG=(gpg --batch --yes --pinentry-mode loopback --passphrase-file "$WORK/pass")
"${GPG[@]}" --quiet --import "$WORK/key.asc" 2>/dev/null || { echo "sign_linux: the key could not be imported (is it an armored SECRET key?)" >&2; exit 1; }
FPR="$(gpg --batch --list-secret-keys --with-colons | awk -F: '/^fpr:/ {print $10; exit}')"
[[ -n "$FPR" ]] || { echo "sign_linux: no secret key found in LINUX_GPG_PRIVATE_KEY" >&2; exit 1; }
# a wrong passphrase must fail NOW with a clear message, not three steps later
echo test | "${GPG[@]}" -u "$FPR" --clearsign >/dev/null 2>&1 || { echo "sign_linux: the passphrase does not unlock the key (LINUX_GPG_PASSPHRASE)" >&2; exit 1; }

gpg --batch --armor --export "$FPR" > "$DIR/clinora-linux-signing-public.asc"
echo "$FPR" > "$DIR/FINGERPRINT.txt"

for f in "${files[@]}"; do
  case "$f" in
    *.rpm)
      command -v rpmsign >/dev/null || { echo "sign_linux: rpmsign is not installed (package 'rpm')" >&2; exit 1; }
      rpmsign --addsign \
        --define "_gpg_path $GNUPGHOME" --define "_gpg_name $FPR" \
        --define "__gpg_sign_cmd %{__gpg} gpg --batch --no-verbose --no-armor --pinentry-mode loopback --passphrase-file $WORK/pass --no-secmem-warning -u \"%{_gpg_name}\" -sbo %{__signature_filename} --digest-algo sha256 %{__plaintext_filename}" \
        "$f" >/dev/null ;;
  esac
  "${GPG[@]}" --armor --detach-sign -u "$FPR" -o "$f.asc" "$f"
done

( cd "$DIR" && : > SHA256SUMS && for f in *.rpm *.deb *.AppImage *.appimage; do [[ -f "$f" ]] && sha256sum "$f" >> SHA256SUMS; done; true )
"${GPG[@]}" --armor --detach-sign -u "$FPR" -o "$DIR/SHA256SUMS.asc" "$DIR/SHA256SUMS"

# ---- verify what was just produced, with a FRESH keyring that only has the public key (what a user does) ----
V="$WORK/verify"; mkdir -m 700 "$V"
GNUPGHOME="$V" gpg --batch --quiet --import "$DIR/clinora-linux-signing-public.asc" 2>/dev/null
for f in "${files[@]}" "$DIR/SHA256SUMS"; do
  GNUPGHOME="$V" gpg --batch --verify "$f.asc" "$f" 2>&1 | grep -q "Good signature" || { echo "sign_linux: verification FAILED for $(basename "$f")" >&2; exit 1; }
done
( cd "$DIR" && sha256sum -c SHA256SUMS >/dev/null ) || { echo "sign_linux: checksum verification failed" >&2; exit 1; }
for f in "${files[@]}"; do
  if [[ "$f" == *.rpm ]]; then
    RPMDB="$WORK/rpmdb"; mkdir -p "$RPMDB"
    rpm --dbpath "$RPMDB" --import "$DIR/clinora-linux-signing-public.asc"
    rpm --dbpath "$RPMDB" -K "$f" 2>&1 | grep -qiE "signatures OK|pgp.*OK|digests signatures OK" || { echo "sign_linux: the embedded RPM signature does not verify" >&2; rpm --dbpath "$RPMDB" -Kv "$f" >&2 || true; exit 1; }
  fi
done
echo "sign_linux: signed and verified ${#files[@]} file(s) with key $FPR"
