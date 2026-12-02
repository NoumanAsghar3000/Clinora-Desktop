// Turns any attachment into model-ready pieces: images (as JPEG data URLs) and/or extracted text.
// 100% in-browser (pdf.js, mammoth, UTIF are bundled) - no network, no native helpers.
import * as pdfjs from "pdfjs-dist/legacy/build/pdf.mjs";
import workerUrl from "pdfjs-dist/legacy/build/pdf.worker.min.mjs?url";
import mammoth from "mammoth/mammoth.browser";
import { summarizeCsv } from "./csv";
import { declaredZipBytes } from "./zipguard";
import { classifyRgba } from "./radiology";
export { answerMode } from "./mode";
import { decodeToDrawable, extOf, looksLikeImage, MAX_PIXELS, sniffImage, type ImageFormat } from "./imagedecode";

pdfjs.GlobalWorkerOptions.workerSrc = workerUrl;

/** kind: "image" = a picture file / camera photo, "document" = pages of a PDF, "text" = DOCX / CSV / TXT ...  `radiology` is only ever true for kind "image". */
export interface Att { id: string; name: string; label: string; kind: "image" | "document" | "text"; radiology: boolean; thumb: string; images: string[]; text: string; warn: string }

const MAX_IMG = 1024;          // longest side sent to the vision encoder (Gemma 3 uses 896 px)
const MAX_PDF_IMG_PAGES = 6;   // scanned pages rendered as images (each costs ~256 tokens)
const MAX_PDF_PAGES = 60;
const MAX_FILE_BYTES = 120 * 1024 * 1024;
// Attachments are untrusted input. These caps keep a hostile file from freezing or crashing the window (memory / CPU exhaustion).
const MAX_DOCX_INFLATED = 200 * 1024 * 1024;     // total uncompressed size a .docx may declare
const MAX_TEXT_BYTES = 4 * 1024 * 1024;           // plain text beyond this is cut (the prompt only has room for a few tens of KB anyway)

function canvasToJpeg(c: HTMLCanvasElement): string { return c.toDataURL("image/jpeg", 0.88); }
function fit(w: number, h: number): [number, number] { const k = Math.min(1, MAX_IMG / Math.max(w, h)); return [Math.max(1, Math.round(w * k)), Math.max(1, Math.round(h * k))]; }

/** Any supported image -> JPEG data URL (longest side 1024 px, white background for transparency) + the radiology guess. */
async function imageToJpeg(file: File, fmt: ImageFormat | null): Promise<{ jpeg: string; radiology: boolean }> {
  const d = await decodeToDrawable(file, fmt);
  try {
    if (d.width * d.height > MAX_PIXELS) throw new Error("image dimensions are too large");
    const [w, h] = fit(d.width, d.height);
    const c = document.createElement("canvas"); c.width = w; c.height = h;
    const g = c.getContext("2d", { willReadFrequently: true })!; g.fillStyle = "#fff"; g.fillRect(0, 0, w, h); g.drawImage(d.source, 0, 0, w, h);
    // the radiology guess is made on a small copy (fast, and independent of the image size)
    const [sw, sh] = fit(w, h).map((v) => Math.max(1, Math.round(v * Math.min(1, 160 / Math.max(w, h))))) as [number, number];
    const sm = document.createElement("canvas"); sm.width = sw; sm.height = sh; const sg = sm.getContext("2d", { willReadFrequently: true })!; sg.drawImage(c, 0, 0, sw, sh);
    const radiology = classifyRgba(sg.getImageData(0, 0, sw, sh).data, sw, sh); sm.width = sm.height = 0;
    const jpeg = canvasToJpeg(c); c.width = c.height = 0;   // release the backing bitmap right away
    return { jpeg, radiology };
  } finally { d.close(); }
}

const isPdfMagic = (b: Uint8Array) => { const s = String.fromCharCode(...b.subarray(0, Math.min(b.length, 1024))); return s.includes("%PDF-"); };

/** Reads a PDF from ANY producer (LaTeX, Word, CamScanner, scanners, browsers, printers ...): damaged cross-reference tables are rebuilt by pdf.js, a broken page
 *  does not lose the others, scanned pages become images, text pages become text. Password-protected files get a clear message. */
async function readPdf(file: File): Promise<{ text: string; images: string[]; warn: string }> {
  let doc;
  try {
    doc = await pdfjs.getDocument({ data: new Uint8Array(await file.arrayBuffer()), isEvalSupported: false, stopAtErrors: false, verbosity: 0 }).promise;   // no eval()/Function for fonts: a hostile PDF cannot reach it
  } catch (e) {
    const n = (e as { name?: string }).name ?? "";
    if (n === "PasswordException") throw new Error("this PDF is password-protected: remove the password and attach it again");
    if (n === "InvalidPDFException") throw new Error("this file is not a valid PDF or is damaged beyond repair (try printing it to a new PDF)");
    throw e;
  }
  const total = doc.numPages;
  try {
    const n = Math.min(total, MAX_PDF_PAGES);
    let text = ""; const images: string[] = []; let skipped = 0, failed = 0;
    for (let p = 1; p <= n; p++) {
      try {
        const page = await doc.getPage(p);
        const tc = await page.getTextContent();
        const t = tc.items.map((i) => ("str" in i ? i.str : "")).join(" ").replace(/\s+/g, " ").trim();
        if (t.length >= 60) text += `\n[Page ${p}]\n${t}\n`;
        else if (images.length < MAX_PDF_IMG_PAGES) {           // scanned / CamScanner / image-only page (its few words of text, if any, are kept too)
          if (t) text += `\n[Page ${p}]\n${t}\n`;
          const v0 = page.getViewport({ scale: 1 });
          const [w] = fit(v0.width, v0.height);
          const vp = page.getViewport({ scale: w / v0.width });
          const c = document.createElement("canvas"); c.width = Math.round(vp.width); c.height = Math.round(vp.height);
          const ctx = c.getContext("2d")!; ctx.fillStyle = "#fff"; ctx.fillRect(0, 0, c.width, c.height);
          await page.render({ canvasContext: ctx, viewport: vp }).promise;
          images.push(canvasToJpeg(c)); c.width = c.height = 0;
        } else if (t) text += `\n[Page ${p}]\n${t}\n`;         // image budget used up: a short text-only page must not be lost
        else skipped++;
        page.cleanup();
      } catch { failed++; }                                        // one unreadable page must not lose the rest of the document
    }
    const warn = [total > n ? `only the first ${n} of ${total} pages were read` : "", skipped ? `${skipped} scanned page(s) skipped (limit ${MAX_PDF_IMG_PAGES} page images)` : "",
      failed ? `${failed} page(s) could not be read` : ""].filter(Boolean).join("; ");
    return { text, images, warn };
  } finally {
    await doc.destroy();                                     // frees pdf.js worker memory, also when a page failed to render
  }
}

const TEXT_EXT = new Set(["txt", "csv", "tsv", "md", "json", "log"]);

export async function processFile(file: File): Promise<Att> {
  const ext = extOf(file.name);
  const a: Att = { id: crypto.randomUUID(), name: file.name, label: ext.toUpperCase(), kind: "text", radiology: false, thumb: "", images: [], text: "", warn: "" };
  try {
    if (file.size > MAX_FILE_BYTES) { a.warn = "file too large (limit 120 MB)"; return a; }
    const head = new Uint8Array(await file.slice(0, 1100).arrayBuffer());
    if (isPdfMagic(head) || ext === "pdf" || file.type === "application/pdf") {
      const r = await readPdf(file); a.kind = "document"; a.text = r.text; a.images = r.images; a.warn = r.warn; a.thumb = r.images[0] ?? ""; a.label = "PDF";
      if (!a.text && !a.images.length) a.warn = "no readable content found";
    } else if (looksLikeImage(file.name, file.type, head)) {
      const fmt = sniffImage(head) ?? undefined;
      if (!fmt && ext === "svgz") throw new Error("compressed SVG (.svgz) is not supported: save it as .svg or PNG");
      const r = await imageToJpeg(file, fmt ?? null); a.kind = "image"; a.images = [r.jpeg]; a.thumb = r.jpeg; a.radiology = r.radiology; a.label = "Image";
    } else if (ext === "docx") {
      const buf = await file.arrayBuffer();
      if (declaredZipBytes(buf) > MAX_DOCX_INFLATED) { a.warn = "this .docx is not safe to open (it would expand to an unreasonable size)"; a.label = "DOCX"; return a; }
      a.text = (await mammoth.extractRawText({ arrayBuffer: buf })).value; a.label = "DOCX"; a.kind = "document";
    } else if (TEXT_EXT.has(ext) || file.type.startsWith("text/")) {
      a.label = ext.toUpperCase() || "TXT"; a.kind = "document";
      const isCsv = ext === "csv" || ext === "tsv";
      const cut = !isCsv && file.size > MAX_TEXT_BYTES;
      a.text = await (cut ? file.slice(0, MAX_TEXT_BYTES) : file).text();
      if (cut) a.warn = `only the first ${MAX_TEXT_BYTES / 1048576} MB of this text file were read`;
      if (isCsv) a.text = summarizeCsv(a.text);
    } else if (ext === "doc") {
      a.warn = "old .doc files are not supported - save as .docx or PDF";
    } else {
      a.warn = "unsupported file type";
    }
  } catch (e) { a.warn = `could not read file (${(e as Error).message})`; }
  // An empty .txt/.csv/.docx used to end up with neither text nor warning: sending was then refused with "see the red notes" and there was none.
  if (!a.text.trim()) a.text = "";
  if (!a.warn && !a.text && !a.images.length) a.warn = "no readable content found";
  return a;
}
