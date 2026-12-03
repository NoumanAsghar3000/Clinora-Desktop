#!/usr/bin/env bash
# Signs the Linux release files in DIR with the key from the repository secrets (the Linux counterpart of tools/sign.ps1):
#   *.rpm        embedded RPM signature (rpm -K / rpm --checksig verifies it after importing the public key) + detached .asc
#   *.deb        embedded debsigs "origin" signature (_gpgorigin, verified here by hand; debsig-verify checks it on a PC that has a policy) + detached .asc.
#                debsigs only understands gzip members, which is what the Tauri bundler writes; a .deb with other compression gets the detached signature only
#   *.AppImage   detached .asc, PLUS the signature the AppImage bundler embedded in the file itself (SIGN=1, see tools/linux_gpg_import.sh); with
#                REQUIRE_APPIMAGE_EMBEDDED=1 an AppImage without an embedded signature made by THIS key is an error
#   SHA256SUMS + SHA256SUMS.asc, clinora-linux-signing-public.asc, FINGERPRINT.txt
# Needs env: LINUX_GPG_PRIVATE_KEY (base64 of the armored secret key), LINUX_GPG_PASSPHRASE (may be empty for a key without passphrase).
# Exit codes: 0 signed and verified, 2 = no key in the environment (the caller decides whether that is acceptable), 1 = failure.
# usage: tools/sign_linux.sh DIR
set -euo pipefail
DIR="${1:?usage: sign_linux.sh DIR}"
[[ -d "$DIR" ]] || { echo "sign_linux: $DIR is not a folder" >&2; exit 1; }
DIR="$(cd "$DIR" && pwd)"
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
printf 'batch\npinentry-mode loopback\npassphrase-file %s\n' "$WORK/pass" > "$GNUPGHOME/gpg.conf"; echo allow-loopback-pinentry > "$GNUPGHOME/gpg-agent.conf"   # gpg called by debsigs never asks anything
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
      # rpm's OWN default signing command is used (no %__gpg_sign_cmd override: its argument layout differs between rpm versions, and a wrong one makes gpg
      # treat its options as file names). It picks up the key by name and gpg reads batch / loopback / passphrase-file from $GNUPGHOME/gpg.conf (written above).
      rpmsign --addsign --define "_gpg_path $GNUPGHOME" --define "_gpg_name $FPR" "$f" >/dev/null 2>"$WORK/rpmsign.err" || {
        # last resort for an rpm that cannot find its default command: spell it out WITHOUT a repeated program name (rpm runs the macro as the full command line)
        rpmsign --addsign --define "_gpg_path $GNUPGHOME" --define "_gpg_name $FPR" \
          --define "__gpg_sign_cmd %{__gpg} --batch --no-verbose --no-armor --pinentry-mode loopback --passphrase-file $WORK/pass --no-secmem-warning -u \"%{_gpg_name}\" -sbo %{__signature_filename} --digest-algo sha256 %{__plaintext_filename}" \
          "$f" >/dev/null || { cat "$WORK/rpmsign.err" >&2; echo "sign_linux: rpmsign failed for $(basename "$f")" >&2; exit 1; }; } ;;
    *.deb)
      if ! command -v debsigs >/dev/null; then echo "sign_linux: debsigs is not installed (package 'debsigs'): $(basename "$f") gets only the detached signature" >&2
      elif ar t "$f" | grep -qE '^(control|data)\.tar\.(zst|xz|bz2)$'; then echo "sign_linux: $(basename "$f") is not gzip-compressed: detached signature only" >&2
      else debsigs --sign=origin -k "$FPR" "$f" 2>&1 | grep -v "^gpg: using" || true; ar t "$f" | grep -q '^_gpgorigin$' || { echo "sign_linux: debsigs did not embed a signature in $(basename "$f")" >&2; exit 1; }; fi ;;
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
for f in "${files[@]}"; do
  case "$f" in *.deb)
    if ar t "$f" | grep -q '^_gpgorigin$'; then
      D="$WORK/debx"; rm -rf "$D"; mkdir -p "$D"; ( cd "$D" && ar x "$f" && cat debian-binary control.tar.gz data.tar.gz > payload )
      GNUPGHOME="$V" gpg --batch --verify "$D/_gpgorigin" "$D/payload" 2>&1 | grep -q "Good signature" || { echo "sign_linux: the embedded signature of $(basename "$f") does not verify" >&2; exit 1; }
      echo "sign_linux: $(basename "$f") carries a verified embedded signature"
    fi ;;
  esac
  case "$f" in *.AppImage|*.appimage)
    if command -v objcopy >/dev/null && objcopy --dump-section .sha256_sig="$WORK/appimage.sig" "$f" "$WORK/appimage.tmp" 2>/dev/null && grep -q "BEGIN PGP SIGNATURE" "$WORK/appimage.sig"; then
      GNUPGHOME="$V" gpg --batch --list-packets "$WORK/appimage.sig" 2>/dev/null | grep -qi "${FPR: -16}" || { echo "sign_linux: the signature embedded in $(basename "$f") was not made by this key" >&2; exit 1; }
      echo "sign_linux: $(basename "$f") carries an embedded signature by key ${FPR: -16}"
    elif [[ "${REQUIRE_APPIMAGE_EMBEDDED:-0}" == 1 ]]; then echo "sign_linux: $(basename "$f") has NO embedded signature (the bundler must run with SIGN=1)" >&2; exit 1
    else echo "sign_linux: note - $(basename "$f") has only the detached signature" >&2; fi ;;
  esac
done
echo "sign_linux: signed and verified ${#files[@]} file(s) with key $FPR"
