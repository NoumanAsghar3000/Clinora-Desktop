import { test } from "node:test";
import assert from "node:assert/strict";
import { classifyRgba } from "./radiology.ts";
import { answerMode } from "./mode.ts";

function img(w: number, h: number, f: (x: number, y: number) => [number, number, number, number?]) {
  const d = new Uint8ClampedArray(w * h * 4);
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) { const [r, g, b, a = 255] = f(x, y); const i = (y * w + x) * 4; d[i] = r; d[i + 1] = g; d[i + 2] = b; d[i + 3] = a; }
  return { d, w, h };
}
const gray = (v: number): [number, number, number] => [v, v, v];
const check = (i: ReturnType<typeof img>) => classifyRgba(i.d, i.w, i.h);

test("a chest X-ray / mammogram like image (grayscale, dark background, brighter anatomy) is radiology", () => {
  const xr = img(200, 200, (x, y) => { const r = Math.hypot(x - 100, y - 100); return gray(r < 60 ? 150 + ((x * 7 + y * 3) % 60) : 15 + ((x + y) % 20)); });
  assert.equal(check(xr), true);
});
test("a bright but not white CT / MRI slice (mid gray) is radiology", () => {
  assert.equal(check(img(100, 100, (x, y) => gray(60 + ((x * 3 + y * 5) % 90)))), true);
});
test("a scanned or photographed document (white paper, dark text) is NOT radiology", () => {
  assert.equal(check(img(200, 280, (x, y) => (y % 14 < 2 && x > 20 && x < 180 ? gray(30) : gray(245)))), false);
});
test("a colour photo (skin lesion, endoscopy, microscopy) or a coloured screenshot is NOT radiology", () => {
  assert.equal(check(img(100, 100, (x, y) => [180 + (x % 40), 90 + (y % 30), 80])), false);
  assert.equal(check(img(100, 100, (x) => (x < 50 ? [10, 40, 160] : [240, 240, 240]))), false);
});
test("a transparent image counts as white paper", () => { assert.equal(check(img(50, 50, () => [0, 0, 0, 0])), false); });
test("an empty image does not crash", () => { assert.equal(classifyRgba(new Uint8ClampedArray(0), 0, 0), false); });

const a = (kind: "image" | "document" | "text", radiology = false, n = 1) => ({ kind, radiology, images: Array(n).fill("data:image/jpeg;base64,AA") });
test("OUTPUT RULES 1-4: only a radiology image switches the answer to the structured report", () => {
  assert.equal(answerMode([]), "plain");                                                       // 1. text only
  assert.equal(answerMode([{ kind: "document", radiology: false, images: [] }]), "plain");     // 2. documents only (CSV / DOCX / text PDF)
  assert.equal(answerMode([a("document", false, 3)]), "plain");                                // 2. scanned PDF pages are documents, not radiology
  assert.equal(answerMode([a("document", false, 2), { kind: "document", radiology: false, images: [] }]), "plain");   // 3. text + documents
  assert.equal(answerMode([a("image", false)]), "plain");                                      // a photo that is not radiology
  assert.equal(answerMode([a("image", true)]), "report");                                      // 4. radiology image
  assert.equal(answerMode([a("document", false, 2), a("image", true)]), "report");             // 4. radiology + documents
  assert.equal(answerMode([{ kind: "image", radiology: true, images: [] }]), "plain");         // nothing actually attached to send
});
