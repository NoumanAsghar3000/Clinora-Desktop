import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { decodeAvifJs, decodeHeif, decodeTiff, extOf, formatFromExt, IMAGE_EXTENSIONS, looksLikeImage, setAvifWasmLoader, sniffImage } from "./imagedecode.ts";

const dir = new URL("./testdata/", import.meta.url);
const bytes = (n: string) => new Uint8Array(readFileSync(new URL(n, dir)));
const ab = (n: string) => { const b = readFileSync(new URL(n, dir)); return b.buffer.slice(b.byteOffset, b.byteOffset + b.length) as ArrayBuffer; };
const px = (r: { data: Uint8ClampedArray; width: number }, x: number, y: number) => Array.from(r.data.slice((y * r.width + x) * 4, (y * r.width + x) * 4 + 3));
const near = (a: number[], b: number[], tol = 8) => a.every((v, i) => Math.abs(v - b[i]) <= tol);

test("every format is recognised from its first bytes, whatever the file is called", () => {
  const want: Record<string, string> = { "sample.jpg": "jpeg", "sample.png": "png", "sample.gif": "gif", "sample.bmp": "bmp", "sample.webp": "webp", "sample.tif": "tiff", "sample.ico": "ico", "sample.svg": "svg", "sample.heic": "heic", "sample.avif": "avif" };
  for (const [f, fmt] of Object.entries(want)) assert.equal(sniffImage(bytes(f)), fmt, f);
});
test("the requested extensions are all accepted as images", () => {
  for (const e of ["jpg", "jpeg", "png", "bmp", "gif", "webp", "tiff", "tif", "svg", "heic", "heif", "avif", "ico"]) { assert.ok((IMAGE_EXTENSIONS as readonly string[]).includes(e), e); assert.ok(formatFromExt("x." + e.toUpperCase()), e); }
  assert.equal(extOf("Scan.TIFF"), "tiff");
});
test("a wrong extension or MIME type does not matter; a text file that starts with 'BM' is not a BMP", () => {
  assert.equal(looksLikeImage("photo.dat", "", bytes("sample.png")), true);
  assert.equal(looksLikeImage("x.jpg", "", new TextEncoder().encode("not really")), true, "extension alone is a hint that is tried (decoding then reports a clear error)");
  assert.equal(sniffImage(new TextEncoder().encode("BMI,age,sex\n22.1,40,F\n23.0,41,M\n")), null);
  assert.equal(looksLikeImage("labs.csv", "text/csv", new TextEncoder().encode("BMI,age,sex\n22.1,40,F\n23.0,41,M\n")), false);
  assert.equal(sniffImage(new TextEncoder().encode("%PDF-1.7\n")), null);
  assert.equal(sniffImage(new Uint8Array([0, 0, 0, 0])), null); assert.equal(sniffImage(new Uint8Array([])), null);
});
test("HEIC and HEIF are decoded by the bundled libheif (no OS codec needed)", async () => {
  const r = await decodeHeif(ab("sample.heic"));
  assert.deepEqual([r.width, r.height], [16, 12]); assert.ok(near(px(r, 2, 5), [20, 20, 200]) && near(px(r, 13, 5), [200, 30, 30]), `${px(r, 2, 5)} ${px(r, 13, 5)}`);
  await assert.rejects(() => decodeHeif(new TextEncoder().encode("not a heic file at all").buffer as ArrayBuffer));
});
test("AVIF falls back to the bundled decoder when the webview cannot read it", async () => {
  (globalThis as { ImageData?: unknown }).ImageData ??= class { constructor(public data: Uint8ClampedArray, public width: number, public height: number) {} };
  setAvifWasmLoader(async () => WebAssembly.compile(readFileSync(new URL("../node_modules/@jsquash/avif/codec/dec/avif_dec.wasm", import.meta.url))));
  const r = await decodeAvifJs(ab("sample.avif"));
  assert.deepEqual([r.width, r.height], [16, 12]); assert.ok(near(px(r, 2, 5), [20, 20, 200], 12) && near(px(r, 13, 5), [200, 30, 30], 12), `${px(r, 2, 5)} ${px(r, 13, 5)}`);
});
test("TIFF is decoded (LZW compressed) and a corrupt TIFF is rejected cleanly", () => {
  const r = decodeTiff(ab("sample.tif")); assert.deepEqual([r.width, r.height], [16, 12]); assert.ok(near(px(r, 2, 5), [20, 20, 200], 2) && near(px(r, 13, 5), [200, 30, 30], 2));
  assert.throws(() => decodeTiff(new Uint8Array([0x49, 0x49, 0x2a, 0, 8, 0, 0, 0, 0, 0]).buffer as ArrayBuffer));
});
