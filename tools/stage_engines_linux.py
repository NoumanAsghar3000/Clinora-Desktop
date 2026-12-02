#!/usr/bin/env python3
"""Unpack a llama.cpp Linux release (.tar.gz) and keep ONLY what llama-server needs (smaller package): the llama-server executable,
every shared library (lib*.so*) next to it and the licences. Every other tool (llama-bench, llama-cli, ...) is dropped.
Archive members are validated (no absolute paths, no '..', no links that leave the folder) before anything is written.
usage: stage_engines_linux.py <tar.gz> <outdir>"""
import sys, tarfile, pathlib, re, shutil, stat
zin, out = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
KEEP = re.compile(r"^(llama-server|lib[^/]*\.so(\.[0-9]+)*|LICENSE[^/]*|.*LICENSE.*)$")
DROP = re.compile(r"^libllama-(batched-bench|bench|cli|completion|fit-params|perplexity|quantize)-impl\.so$|^libggml-rpc\.so")   # engines of the other tools / remote GPU server: not used
if out.exists(): shutil.rmtree(out)
out.mkdir(parents=True)
kept = dropped = 0
with tarfile.open(zin, "r:*") as t:
    for m in t.getmembers():
        if not (m.isfile() or m.issym()): continue
        p = pathlib.PurePosixPath(m.name)
        if p.is_absolute() or ".." in p.parts: sys.exit(f"unsafe path in archive: {m.name}")
        name = p.name
        if not KEEP.match(name) or DROP.match(name): dropped += m.size; continue
        dest = out / name
        if m.issym():                                       # lib*.so -> lib*.so.N : only plain sibling names are allowed as targets
            if "/" in m.linkname or m.linkname.startswith(".."): sys.exit(f"unsafe link in archive: {m.name} -> {m.linkname}")
            if dest.exists() or dest.is_symlink(): dest.unlink()
            dest.symlink_to(m.linkname); continue
        f = t.extractfile(m); assert f is not None
        dest.write_bytes(f.read()); kept += m.size
        dest.chmod(0o755 if name == "llama-server" or ".so" in name else 0o644)
# Packaging copies symlinks as full files, which would triple every library. Keep ONE real file per library, under its SONAME (libX.so.N, what the
# loader asks for): drop the development link (libX.so) and the fully versioned file (libX.so.N.M.K) that the SONAME link pointed to.
for l in sorted(out.iterdir()):
    if not l.is_symlink(): continue
    if re.search(r"\.so$", l.name):
        l.unlink(); continue
    if re.search(r"\.so\.[0-9]+$", l.name):
        tgt = (out / l.readlink()).resolve()
        data = tgt.read_bytes(); l.unlink(); l.write_bytes(data); l.chmod(0o755)
        if tgt.name != l.name and tgt.exists() and not tgt.is_symlink(): tgt.unlink()
for l in list(out.iterdir()):
    if l.is_symlink(): l.unlink()                        # anything left over (a chain we did not expect): never ship dangling links
need = ["llama-server"]
missing = [n for n in need if not (out / n).is_file()]
if missing: sys.exit(f"missing after staging: {missing}")
if not any(".so" in n.name for n in out.iterdir()): sys.exit("no shared libraries were found next to llama-server")
print(f"{zin.name}: kept {kept/1e6:.1f} MB, dropped {dropped/1e6:.1f} MB -> {out}")
