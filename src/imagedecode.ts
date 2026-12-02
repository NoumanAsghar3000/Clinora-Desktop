// Image decoding that does not depend on the file extension or the (often wrong) MIME type: the first bytes decide the format.
// Browser engines decode JPEG / PNG / GIF / BMP / WEBP / ICO (and, depending on the OS, AVIF); the formats a webview cannot read on every
// system are decoded here with bundled code: TIFF (UTIF), HEIC / HEIF (libheif, WebAssembly), AVIF fallback (libaom, WebAssembly),
// SVG (drawn by the engine as an <img>, which never runs scripts or loads anything). Everything is offline and in-memory.
import UTIF from "utif";

export type ImageFormat = "jpeg" | "png" | "gif" | "bmp" | "webp" | "tiff" | "ico" | "svg" | "heic" | "avif";

/** Every extension the file picker offers and the drop / paste handlers accept as an image. */
export const IMAGE_EXTENSIONS = [
  "jpg", "jpeg", "jpe", "jfif", "pjpeg", "pjp", "png", "apng", "bmp", "dib", "gif", "webp", "tif", "tiff", "svg", "svgz",
  "heic", "heif", "heics", "heifs", "hif", "avif", "avifs", "ico", "cur",
] as const;
const EXT_FORMAT: Record<string, ImageFormat> = {
  jpg: "jpeg", jpeg: "jpeg", jpe: "jpeg", jfif: "jpeg", pjpeg: "jpeg", pjp: "jpeg", png: "png", apng: "png", bmp: "bmp", dib: "bmp", gif: "gif", webp: "webp",
  tif: "tiff", tiff: "tiff", svg: "svg", heic: "heic", heif: "heic", heics: "heic", heifs: "heic", hif: "heic", avif: "avif", avifs: "avif", ico: "ico", cur: "ico",
};
export const extOf = (name: string) => (name.toLowerCase().split(".").pop() ?? "");
/** The format an extension suggests (only a hint: sniffing wins). */
export const formatFromExt = (name: string): ImageFormat | undefined => EXT_FORMAT[extOf(name)];

const ascii = (b: Uint8Array, at: number, n: number) => { let s = ""; for (let i = at; i < Math.min(b.length, at + n); i++) s += String.fromCharCode(b[i]); return s; };

/** Format from the leading bytes, or null. `svgz` (gzip) is not detected here; it is handled by the caller through its extension. */
export function sniffImage(b: Uint8Array): ImageFormat | null {
  if (b.length >= 3 && b[0] === 0xff && b[1] === 0xd8 && b[2] === 0xff) return "jpeg";
  if (b.length >= 8 && b[0] === 0x89 && ascii(b, 1, 3) === "PNG") return "png";
  if (ascii(b, 0, 4) === "GIF8") return "gif";
  // "BM" alone would also match a CSV that starts with "BMI,...": require the reserved field (0) and a known DIB header size too
  if (b.length >= 26 && b[0] === 0x42 && b[1] === 0x4d && b[6] === 0 && b[7] === 0 && b[8] === 0 && b[9] === 0 && [12, 40, 52, 56, 64, 108, 124].includes(b[14] | (b[15] << 8)) && b[16] === 0 && b[17] === 0) return "bmp";
  if (ascii(b, 0, 4) === "RIFF" && ascii(b, 8, 4) === "WEBP") return "webp";
  if (b.length >= 8 && ((b[0] === 0x49 && b[1] === 0x49 && b[2] === 0x2a && b[3] === 0) || (b[0] === 0x4d && b[1] === 0x4d && b[2] === 0 && b[3] === 0x2a))) return "tiff";
  if (b.length >= 6 && b[0] === 0 && b[1] === 0 && (b[2] === 1 || b[2] === 2) && b[3] === 0 && (b[4] | (b[5] << 8)) > 0) return "ico";
  if (b.length >= 12 && ascii(b, 4, 4) === "ftyp") {                       // ISO base media: HEIC / HEIF / AVIF are told apart by their brands
    const size = Math.min(((b[0] << 24) | (b[1] << 16) | (b[2] << 8) | b[3]) >>> 0, 64, b.length);
    const brands = [ascii(b, 8, 4)]; for (let i = 16; i + 4 <= size; i += 4) brands.push(ascii(b, i, 4));
    if (brands.some((x) => x === "avif" || x === "avis")) return "avif";
    if (brands.some((x) => ["heic", "heix", "hevc", "hevx", "heim", "heis", "hevm", "hevs", "mif1", "msf1", "heif"].includes(x))) return "heic";
  }
  const head = ascii(b, 0, 600).replace(/^\uFEFF/, "").trimStart().toLowerCase();
  if (head.startsWith("<svg") || (head.startsWith("<?xml") && head.includes("<svg")) || (head.startsWith("<!doctype svg"))) return "svg";
  return null;
}

/** True when a file should be handled as an image (content first, then MIME type, then extension). */
export function looksLikeImage(name: string, mime: string, head: Uint8Array): boolean {
  return sniffImage(head) !== null || mime.startsWith("image/") || formatFromExt(name) !== undefined || extOf(name) === "svgz";
}

export const MAX_PIXELS = 100_000_000;                 // ~10 000 x 10 000: a decoded RGBA canvas of this size is already 400 MB
export interface Rgba { data: Uint8ClampedArray; width: number; height: number }
const tooBig = (w: number, h: number) => !(w > 0 && h > 0) || w * h > MAX_PIXELS;

/* ---------- TIFF ---------- */
export function decodeTiff(buf: ArrayBuffer): Rgba {
  const ifds = UTIF.decode(buf);
  if (!ifds.length) throw new Error("not a readable TIFF image");
  const tw = Number(ifds[0].t256?.[0] ?? 0), th = Number(ifds[0].t257?.[0] ?? 0);      // width / height tags, read before anything is allocated
  if (tooBig(tw, th)) throw new Error("image dimensions are too large");
  UTIF.decodeImage(buf, ifds[0]);
  const rgba = UTIF.toRGBA8(ifds[0]);
  return { data: new Uint8ClampedArray(rgba), width: ifds[0].width, height: ifds[0].height };
}

/* ---------- HEIC / HEIF (libheif, WebAssembly bundle, no network) ---------- */
type HeifImage = { get_width(): number; get_height(): number; display(o: { data: Uint8ClampedArray; width: number; height: number }, cb: (r: unknown) => void): void };
let heifLib: Promise<{ HeifDecoder: new () => { decode(b: ArrayBuffer | Uint8Array): HeifImage[] } }> | null = null;
export async function decodeHeif(buf: ArrayBuffer): Promise<Rgba> {
  heifLib ??= import("libheif-js/wasm-bundle").then((m: any) => m.default ?? m);
  const lib = await heifLib;
  const images = new lib.HeifDecoder().decode(buf);
  if (!images?.length) throw new Error("not a readable HEIC/HEIF image");
  const im = images[0]; const width = im.get_width(), height = im.get_height();
  if (tooBig(width, height)) throw new Error("image dimensions are too large");
  const out = { data: new Uint8ClampedArray(width * height * 4), width, height };
  await new Promise<void>((res, rej) => im.display(out, (r) => (r ? res() : rej(new Error("could not decode the HEIC/HEIF image")))));
  return out;
}

/* ---------- AVIF fallback (the webview normally decodes AVIF itself; older WebKitGTK / WebView2 without the AV1 codec cannot) ---------- */
let avifLoader: () => Promise<WebAssembly.Module> = async () => {
  const url = (await import("@jsquash/avif/codec/dec/avif_dec.wasm?url")).default;
  return WebAssembly.compile(await (await fetch(url)).arrayBuffer());
};
/** Tests (Node) supply the module from the file system. */
export function setAvifWasmLoader(f: () => Promise<WebAssembly.Module>) { avifLoader = f; avifReady = null; }
let avifReady: Promise<typeof import("@jsquash/avif/decode")> | null = null;
export async function decodeAvifJs(buf: ArrayBuffer): Promise<Rgba> {
  avifReady ??= (async () => { const m = await import("@jsquash/avif/decode"); await m.init(await avifLoader()); return m; })();
  const m = await avifReady;
  const r = await m.default(buf);
  if (!r) throw new Error("could not decode the AVIF image");
  if (tooBig(r.width, r.height)) throw new Error("image dimensions are too large");
  return { data: new Uint8ClampedArray(r.data.buffer, r.data.byteOffset, r.data.byteLength), width: r.width, height: r.height };
}

/* ---------- browser-native decoders (need a DOM) ---------- */
export interface Drawable { source: CanvasImageSource; width: number; height: number; close(): void }

function loadImgElement(blob: Blob, w?: number, h?: number): Promise<Drawable> {
  return new Promise((res, rej) => {
    const url = URL.createObjectURL(blob); const img = new Image();
    const done = (fn: () => void) => { clearTimeout(t); fn(); };
    const t = setTimeout(() => { URL.revokeObjectURL(url); rej(new Error("the image took too long to decode")); }, 30000);
    img.onload = () => done(() => {
      // an SVG without width/height has no intrinsic size: give it a sensible one instead of 0 x 0 / 300 x 150
      const iw = img.naturalWidth || w || 1024, ih = img.naturalHeight || h || 1024;
      res({ source: img, width: iw, height: ih, close: () => URL.revokeObjectURL(url) });
    });
    img.onerror = () => done(() => { URL.revokeObjectURL(url); rej(new Error("this image format cannot be decoded by this system")); });
    img.decoding = "async"; img.src = url;
  });
}

/** Decode any supported image into something drawable. `fmt` comes from sniffing; a failing native decode falls back to the bundled decoders. */
export async function decodeToDrawable(file: File, fmt: ImageFormat | null): Promise<Drawable> {
  const bytes = new Uint8Array(await file.arrayBuffer());
  const fromRgba = (r: Rgba): Drawable => {
    const c = document.createElement("canvas"); c.width = r.width; c.height = r.height;
    c.getContext("2d")!.putImageData(new ImageData(r.data as Uint8ClampedArray<ArrayBuffer>, r.width, r.height), 0, 0);
    return { source: c, width: r.width, height: r.height, close: () => { c.width = c.height = 0; } };
  };
  const ab = bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) as ArrayBuffer;
  if (fmt === "tiff") return fromRgba(decodeTiff(ab));
  if (fmt === "heic") return fromRgba(await decodeHeif(ab));
  if (fmt === "svg") {
    const text = new TextDecoder().decode(bytes.subarray(0, Math.min(bytes.length, 2_000_000)));
    return loadImgElement(new Blob([text], { type: "image/svg+xml" }));      // as an <img>: scripts, external files and links are never executed / fetched
  }
  const blob = new Blob([ab], { type: fmt ? `image/${fmt === "ico" ? "x-icon" : fmt}` : (file.type || "application/octet-stream") });
  try {
    const bmp = await createImageBitmap(blob);
    return { source: bmp, width: bmp.width, height: bmp.height, close: () => bmp.close() };
  } catch (first) {
    try { return await loadImgElement(blob); } catch { /* fall through to the bundled AVIF decoder */ }
    if (fmt === "avif") return fromRgba(await decodeAvifJs(ab));
    throw first;
  }
}
