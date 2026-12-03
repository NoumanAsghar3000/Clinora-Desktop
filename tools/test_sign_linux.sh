#!/usr/bin/env bash
# Self-test of tools/new_linux_gpg_key.sh + tools/sign_linux.sh with a throw-away key and tiny real .deb / .rpm / AppImage-like files:
# signs, verifies (gpg + rpm -K), and proves that a wrong passphrase, a missing key and a tampered file are all rejected.
# Needs: gnupg, rpm (rpmbuild, rpmsign), dpkg-deb, debsigs, binutils.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"; T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT; cd "$T"
fail() { echo "FAIL: $*" >&2; exit 1; }
GPG_PASSPHRASE='self test pass 123' bash "$HERE/new_linux_gpg_key.sh" "$T/key" >/dev/null
mkdir -p art d/DEBIAN d/usr/bin rb/SPECS rb/BUILD rb/RPMS rb/SOURCES
printf 'Package: clinora-selftest\nVersion: 1.0\nArchitecture: all\nMaintainer: t <t@example.com>\nDescription: self test\n' > d/DEBIAN/control; echo hi > d/usr/bin/x
dpkg-deb -Zgzip --build d art/clinora_1.0_all.deb >/dev/null     # gzip members, like the Tauri bundler writes
printf 'Name: clinora-selftest\nVersion: 1.0\nRelease: 1\nSummary: t\nLicense: MIT\nBuildArch: noarch\n%%description\nt\n%%files\n' > rb/SPECS/t.spec
rpmbuild --define "_topdir $T/rb" -bb rb/SPECS/t.spec >/dev/null 2>&1; cp rb/RPMS/noarch/*.rpm art/
echo appimage-bytes > art/Clinora_1.0_amd64.AppImage
export LINUX_GPG_PRIVATE_KEY="$(cat key/LINUX_GPG_PRIVATE_KEY.txt)" LINUX_GPG_PASSPHRASE="$(cat key/LINUX_GPG_PASSPHRASE.txt)"
bash "$HERE/sign_linux.sh" art || fail "signing failed"
for f in art/*.rpm art/*.deb art/*.AppImage; do [[ -s "$f.asc" ]] || fail "no signature for $f"; done
[[ -s art/SHA256SUMS.asc && -s art/clinora-linux-signing-public.asc && -s art/FINGERPRINT.txt ]] || fail "missing SHA256SUMS.asc / public key / fingerprint"
# a user's view: fresh keyring, only the public key
export GNUPGHOME="$T/user"; mkdir -m 700 "$GNUPGHOME"; gpg --batch --quiet --import art/clinora-linux-signing-public.asc
for f in art/*.rpm art/*.deb art/*.AppImage art/SHA256SUMS; do gpg --batch --verify "$f.asc" "$f" 2>&1 | grep -q "Good signature" || fail "verify $f"; done
rpm --dbpath "$T/rpmdb" --import art/clinora-linux-signing-public.asc; rpm --dbpath "$T/rpmdb" -K art/*.rpm | grep -qi "OK" || fail "rpm -K"
# tampering is detected
cp art/Clinora_1.0_amd64.AppImage "$T/orig"; echo x >> art/Clinora_1.0_amd64.AppImage
if gpg --batch --verify art/Clinora_1.0_amd64.AppImage.asc art/Clinora_1.0_amd64.AppImage >/dev/null 2>&1; then fail "a modified file still verified"; fi
if ( cd art && sha256sum -c SHA256SUMS >/dev/null 2>&1 ); then fail "a modified file still matched SHA256SUMS"; fi
cp "$T/orig" art/Clinora_1.0_amd64.AppImage
unset GNUPGHOME
# wrong passphrase / missing key / garbage key
LINUX_GPG_PASSPHRASE=wrong bash "$HERE/sign_linux.sh" art >/dev/null 2>&1 && fail "a wrong passphrase was accepted"
LINUX_GPG_PRIVATE_KEY="" bash "$HERE/sign_linux.sh" art >/dev/null 2>&1 && fail "an empty key was accepted"; [[ $? -ne 0 ]] || true
rc=0; LINUX_GPG_PRIVATE_KEY="" bash "$HERE/sign_linux.sh" art >/dev/null 2>&1 || rc=$?; [[ $rc -eq 2 ]] || fail "missing key must exit with code 2 (got $rc)"
rc=0; LINUX_GPG_PRIVATE_KEY="bm90IGEga2V5" bash "$HERE/sign_linux.sh" art >/dev/null 2>&1 || rc=$?; [[ $rc -eq 1 ]] || fail "garbage key must exit with code 1 (got $rc)"
ar t art/clinora_1.0_all.deb | grep -q '^_gpgorigin$' || fail "the .deb has no embedded signature"
# the bundler must have embedded a signature in the AppImage when the workflow demands it: a plain file is refused
rc=0; REQUIRE_APPIMAGE_EMBEDDED=1 bash "$HERE/sign_linux.sh" art >/dev/null 2>&1 || rc=$?; [[ $rc -eq 1 ]] || fail "an AppImage without an embedded signature must be refused when required (got $rc)"
echo "sign_linux self-test passed"
