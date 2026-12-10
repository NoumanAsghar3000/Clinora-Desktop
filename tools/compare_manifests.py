#!/usr/bin/env python3
"""Compares two install manifests written by tools/installed_manifest.ps1 (slim installer vs WebView2-bundled installer).
Both installers must put exactly the same FILES into the install folder: the bundled one only ADDS the WebView2 runtime setup, which runs
from a temporary folder and is deleted afterwards. Every file under backend/ (the pinned llama.cpp engines, downloaded identically by both
builds) must also match byte for byte (size + SHA-256). The application's own executables are built and signed separately by each build
(PE and signature timestamps differ), so for them only presence is compared.
usage: compare_manifests.py <slim-manifest> <bundled-manifest> [--allow-missing]      (--allow-missing: a missing manifest is a warning, not an error)
       compare_manifests.py --selftest"""
import sys, pathlib, tempfile

# files a complete installation must contain whatever the variant (a manifest without them is wrong even if both agree)
REQUIRED = ["medgemma-offline.exe", "tools/mg-probe.exe", "backend/cpu/llama-server.exe"]

def load(p):
    out = {}
    for n, line in enumerate(pathlib.Path(p).read_text(encoding="utf-8").splitlines(), 1):
        if not line.strip(): continue
        parts = line.split("|")
        if len(parts) != 3 or not parts[1].isdigit() or len(parts[2]) != 64: raise SystemExit(f"{p}:{n}: not a manifest line: {line[:80]!r}")
        if parts[0] in out: raise SystemExit(f"{p}:{n}: duplicate entry {parts[0]}")
        out[parts[0]] = (int(parts[1]), parts[2])
    return out

def exact(path):
    return path.startswith("backend/")

def compare(a, b, na="slim", nb="bundled"):
    problems = []
    for need in REQUIRED:
        for name, m in ((na, a), (nb, b)):
            if need not in m: problems.append(f"{name} installation is missing the required file {need}")
    for k in sorted(set(a) - set(b)): problems.append(f"only in {na}: {k}")
    for k in sorted(set(b) - set(a)): problems.append(f"only in {nb}: {k}")
    for k in sorted(set(a) & set(b)):
        if exact(k) and a[k] != b[k]: problems.append(f"differs: {k}  {na}={a[k][0]} bytes {a[k][1][:12]}..  {nb}={b[k][0]} bytes {b[k][1][:12]}..")
    return problems

def selftest():
    h = lambda c: c * 64
    base = {"medgemma-offline.exe": (10, h("a")), "tools/mg-probe.exe": (5, h("b")), "backend/cpu/llama-server.exe": (7, h("c")), "backend/cpu/ggml.dll": (3, h("d"))}
    assert compare(base, dict(base)) == [], "identical manifests must pass"
    more = dict(base); more["backend/vulkan/llama-server.exe"] = (9, h("e"))
    assert any("only in bundled" in p for p in compare(base, more)), "an extra file must be reported"
    assert any("only in slim" in p for p in compare(more, base)), "a missing file must be reported"
    diff = dict(base); diff["backend/cpu/ggml.dll"] = (3, h("f"))
    assert any(p.startswith("differs: backend/cpu/ggml.dll") for p in compare(base, diff)), "a different engine byte must be reported"
    own = dict(base); own["medgemma-offline.exe"] = (11, h("f"))
    assert compare(base, own) == [], "the separately built and signed application exe may differ in bytes"
    empty = {k: v for k, v in base.items() if k != "tools/mg-probe.exe"}
    assert len(compare(empty, empty)) == 2, "two equal but incomplete manifests are still wrong"
    d = pathlib.Path(tempfile.mkdtemp()); f = d / "m.txt"
    f.write_text("a.exe|3|" + h("1") + "\n\nb.dll|4|" + h("2") + "\n", encoding="utf-8")
    assert load(f) == {"a.exe": (3, h("1")), "b.dll": (4, h("2"))}
    for bad in ("a.exe|x|" + h("1"), "a.exe|3|short", "only-one-field", "a|1|" + h("1") + "\na|1|" + h("1")):
        f.write_text(bad + "\n", encoding="utf-8")
        try: load(f); raise AssertionError(f"accepted a bad manifest: {bad!r}")
        except SystemExit: pass
    print("compare_manifests selftest OK")

def main(argv):
    if argv[:1] == ["--selftest"]: return selftest()
    allow = "--allow-missing" in argv; paths = [a for a in argv if not a.startswith("--")]
    if len(paths) != 2: raise SystemExit(__doc__)
    missing = [p for p in paths if not pathlib.Path(p).is_file()]
    if missing:
        msg = f"manifest not found: {', '.join(missing)} (that installer could not be installed on the runner)"
        if allow: print("::warning::" + msg + " - parity NOT proven"); return
        raise SystemExit(msg)
    a, b = load(paths[0]), load(paths[1]); problems = compare(a, b)
    if problems:
        print(f"slim vs bundled installation: {len(problems)} difference(s)"); [print("  " + p) for p in problems]; raise SystemExit(1)
    print(f"slim and WebView2-bundled installations contain the SAME {len(a)} files; the {sum(1 for k in a if exact(k))} engine files match byte for byte")

if __name__ == "__main__": main(sys.argv[1:])
