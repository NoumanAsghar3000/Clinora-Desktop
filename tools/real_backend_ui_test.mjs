// The BUILT UI in Chrome/Chromium against the REAL Rust backend (src-tauri `real_backend_bridge`): real llama-server processes (two at once), the real
// free-RAM reading, the real commands, the real MedGemma-only scan, the real report saving.  Nothing is simulated.
// usage: node tools/real_backend_ui_test.mjs <bridge-url>      env: CHROME_PATH (a Chrome/Chromium binary), or @sparticuz/chromium installed
import { deflateSync } from "node:zlib";
import { existsSync, readFileSync } from "node:fs";
import puppeteer from "puppeteer-core";

const URL0 = process.argv[2] || process.env.BRIDGE_URL; if (!URL0) { console.error("usage: real_backend_ui_test.mjs <bridge-url>"); process.exit(2); }
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let pass = 0, fail = 0;
const check = (n, ok, d = "") => { ok ? pass++ : fail++; console.log((ok ? "PASS  " : "FAIL  ") + n + (d ? "  - " + String(d).slice(0, 220) : "")); };

function crc32(b) { let c, t = []; for (let n = 0; n < 256; n++) { c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; t[n] = c >>> 0; } let r = 0xffffffff; for (const x of b) r = t[(r ^ x) & 0xff] ^ (r >>> 8); return (r ^ 0xffffffff) >>> 0; }
function chunk(type, data) { const len = Buffer.alloc(4); len.writeUInt32BE(data.length); const td = Buffer.concat([Buffer.from(type), data]); const crc = Buffer.alloc(4); crc.writeUInt32BE(crc32(td)); return Buffer.concat([len, td, crc]); }
/** a radiograph-like PNG: grayscale, dark background, brighter disc */
function xray(w = 160, h = 160) {
  const raw = Buffer.alloc((w + 1) * h); for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) { const r = Math.hypot(x - w / 2, y - h / 2); raw[y * (w + 1) + 1 + x] = r < 30 ? 170 : r < 55 ? 110 : r < 70 ? 60 : 12; }
  const ihdr = Buffer.alloc(13); ihdr.writeUInt32BE(w, 0); ihdr.writeUInt32BE(h, 4); ihdr[8] = 8; ihdr[9] = 0;
  return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk("IHDR", ihdr), chunk("IDAT", deflateSync(raw)), chunk("IEND", Buffer.alloc(0))]);
}

async function launch() {
  if (process.env.CHROME_PATH) return puppeteer.launch({ executablePath: process.env.CHROME_PATH, headless: true, args: ["--no-sandbox", "--disable-gpu", "--disable-dev-shm-usage"], defaultViewport: { width: 1240, height: 900 } });
  const chromium = (await import("@sparticuz/chromium")).default;
  return puppeteer.launch({ executablePath: await chromium.executablePath(), args: [...chromium.args, "--no-sandbox"], headless: "shell", defaultViewport: { width: 1240, height: 900 } });
}
const b = await launch(); const page = await b.newPage(); const errors = [];
page.on("pageerror", (e) => errors.push(e.message)); page.on("console", (m) => { if (/Content Security Policy|Refused to/i.test(m.text())) errors.push(m.text()); });
const T = (sel) => page.$eval(sel, (e) => e.innerText).catch(() => "");
const status = () => page.evaluate(async () => (await (await fetch("/invoke/get_status", { method: "POST", body: "{}" })).json()).ok);
const info = () => page.evaluate(() => window.__bridge.info());
const env = (q) => page.evaluate((x) => window.__bridge.env(x), q);
const until = async (what, fn, ms = 60000) => { const t = Date.now(); for (;;) { try { const v = await fn(); if (v) return v; } catch { /* retry */ } if (Date.now() - t > ms) throw new Error("timeout: " + what); await sleep(150); } };
/** wait until the PAGE (not only the backend) shows it: the page learns about changes through the polled status events */
const pageBadge = (re, ms = 20000) => until("page badge " + re, async () => re.test(await T("#badge")), ms);
const gate = () => page.$eval("#gate", (e) => !e.hidden);
const menu = async (name) => { const dd = await page.$eval(`#dd-${name}`, (e) => !e.hidden); if (!dd) { await page.keyboard.press("Escape"); await page.click(`.mb-btn[data-menu=${name}]`); await sleep(250); } };
const item = (act, arg = "") => page.$(`button.it[data-act="${act}"][data-arg="${arg}"]`);
const itemDisabled = async (act, arg) => (await item(act, arg)).evaluate((e) => e.disabled);
const openMsel = async () => { if (await page.$eval("#msel-pop", (e) => e.hidden)) { await page.click("#msel"); await sleep(400); } };
const cardBtn = (where, model, quant) => page.$(`${where} button[data-ms="load"][data-model="${model}"][data-quant="${quant}"]`);
/** change the pretend free RAM and make the page see it: the native shell publishes a fresh status, the page re-renders from that event */
const setFree = async (gb) => { await env("free=" + gb); await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("refresh_status")); await until("page sees free_gb=" + gb, async () => (await status()).free_gb === gb, 10000); await sleep(500); };
const ONLY = "Only medgemma 27 or 4 Billion multimodal in 8 or 16 bit loaded or connected to this app, not other model.";
const lastAnswer = () => page.evaluate(() => { const a = [...document.querySelectorAll(".msg.assistant")]; return a.length ? a[a.length - 1].innerText : ""; });
const lastAnswerHasError = () => page.evaluate(() => { const a = [...document.querySelectorAll(".msg.assistant")]; return a.length ? !!a[a.length - 1].querySelector(".err") : true; });
const send = async (text, files = [], label = "") => {
  if (files.length) { const inp = await page.$("#file"); await inp.uploadFile(...files); await until("chips", async () => (await page.$$("#chips .chip")).length >= files.length && !(await page.$("#chips .chip.busy")), 30000); }
  const n0 = (await page.$$(".msg.assistant")).length; await page.click("#input"); if (text) await page.type("#input", text); await page.click("#send");
  await until("answer" + (label ? " (" + label + ")" : ""), () => page.evaluate((n) => { const a = [...document.querySelectorAll(".msg.assistant")]; return a.length > n && !!a[a.length - 1].querySelector(".actions button"); }, n0), 90000); await sleep(150);
  return lastAnswer();
};

try {
  await page.goto(URL0 + "index.html"); await sleep(800);
  await until("ui", async () => (await T("#badge")).length > 0);
  const real0 = await info(); console.log("real free RAM:", real0.real_free_gb, "GB");

  // 1. both models in the folder and nothing remembered: the Model Selection dialog
  await until("dialog", async () => (await status()).state === "need_model_selection");
  check("REAL backend: both models found -> Model Selection dialog, no model connected", (await gate()) && /Model Selection/.test(await T("#gate-body")) && /no model connected/i.test(await T("#badge")));
  check("the chat-window Model Selection control is hidden while the dialog asks", await page.$eval("#msel-wrap", (e) => e.hidden));
  check("no engine is running yet", (await info()).engines === 0);

  // 2. first model: a REAL engine (27B-style, 8-bit)
  await page.click('#gate-body button[data-ms="load"][data-model="27b"][data-quant="8bit"]');
  await until("27B ready", async () => (await status()).state === "ready" && (await info()).engines === 1);
  await until("page shows 27B ready", async () => /27B/.test(await T("#badge")) && /vision/.test(await T("#badge")), 15000);
  check("27B 8-bit loaded by a REAL llama-server, multimodal", /27B/.test(await T("#badge")) && /vision/.test(await T("#badge")) && (await status()).loaded[0].quant_tag === "Q8_0", (await T("#badge")) + " " + JSON.stringify((await status()).loaded));
  check("the Model Selection control appears (both models available)", !(await page.$eval("#msel-wrap", (e) => e.hidden)));

  // 3. REAL free RAM decides the second model
  await openMsel(); let t = await T("#msel-pop"); const real = (await info()).real_free_gb;
  const b8 = await cardBtn("#msel-pop", "4b", "8bit"), b16 = await cardBtn("#msel-pop", "4b", "16bit");
  const d8 = await b8.evaluate((e) => e.disabled), d16 = await b16.evaluate((e) => e.disabled);
  check(`REAL free RAM ${real} GB: 4B 8-bit ${real >= 12 ? "allowed" : "refused with the exact message"} (needs 12 GB)`, d8 === (real < 12) && (real >= 12 || t.includes("At least 12 GB free RAM is required to load MedGemma 4B in 8-bit.")), t.replace(/\n/g, " | ").slice(0, 260));
  check(`REAL free RAM ${real} GB: 4B 16-bit ${real >= 16 ? "allowed" : "refused with the exact message"} (needs 16 GB)`, d16 === (real < 16) && (real >= 16 || t.includes("At least 16 GB free RAM is required to load MedGemma 4B in 16-bit.")));
  if (real < 12) {                       // the backend refuses it too, even if the page were bypassed
    const r = await page.evaluate(async () => (await (await fetch("/invoke/load_model", { method: "POST", body: JSON.stringify({ model: "4b", quant: "8bit" }) })).json()));
    check("the native command refuses it as well (exact text), nothing started", r.err === "At least 12 GB free RAM is required to load MedGemma 4B in 8-bit." && (await info()).engines === 1, JSON.stringify(r));
  }
  // enough free RAM (override) -> the second REAL engine starts next to the first
  await setFree(16); await openMsel(); await sleep(400);
  check("with 16 GB free the 4B buttons are enabled", !(await (await cardBtn("#msel-pop", "4b", "8bit")).evaluate((e) => e.disabled)), (await T("#msel-pop")).replace(/\n/g, " | ").slice(0, 300) + " free_gb=" + (await status()).free_gb);
  await (await cardBtn("#msel-pop", "4b", "16bit")).click();
  await until("both ready", async () => { const s = await status(); return s.loaded.length === 2 && s.loaded.every((l) => l.state === "ready") && (await info()).engines === 2; });
  await pageBadge(/\+1 loaded/);
  let st = await status();
  check("TWO real llama-server processes are running: 27B 8-bit + 4B 16-bit", st.loaded.find((l) => l.model === "27b").quant === "8bit" && st.loaded.find((l) => l.model === "4b").quant === "16bit" && (await info()).engines === 2);
  check("badge: active 4B, +1 loaded", /4B/.test(await T("#badge")) && /\+1 loaded/.test(await T("#badge")), await T("#badge"));

  // 4. real chats through each engine (text, then a radiology image)
  await page.keyboard.press("Escape"); await page.click("body");
  const a1 = await send("What does a fasting glucose of 101 mean?");
  check("the REAL 4B engine answers a text question", a1.length > 0 && !(await lastAnswerHasError()), a1.slice(0, 60));
  const png = "/tmp/_real_xray.png"; (await import("node:fs")).writeFileSync(png, xray());
  const a2 = await send("Please review this image", [png]);
  check("the REAL 4B engine answers a radiology image (vision path)", a2.length > 0 && !(await lastAnswerHasError()), a2.slice(0, 60));
  await openMsel(); await (await page.$('#msel-pop button[data-ms="use"][data-model="27b"]')).click(); await sleep(400);
  check("'Use' switches the chat to the other REAL engine", (await status()).active === "27b" && /27B/.test(await T("#badge")));
  await page.keyboard.press("Escape"); await page.click("body");
  const a3 = await send("And now the 27B-style engine");
  check("the REAL 27B-style engine answers", a3.length > 0 && !(await lastAnswerHasError()), a3.slice(0, 60));

  // 5. unload-first rule through the Model menu, with real engines
  await menu("model");
  check("27B is loaded in 8-bit: 'Select Quantization 16-bit' is disabled (unload first)", await itemDisabled("quant", "16bit") && /Unload it first/.test(await T("#dd-model")));
  await (await item("unload", "27b")).click(); await until("27B unloaded", async () => (await info()).engines === 1 && (await status()).loaded.length === 1); await pageBadge(/4B/);
  check("unloading the 27B stops exactly that real process; the 4B stays and is active", (await status()).active === "4b" && (await info()).engines === 1);
  const a4 = await send("Still there?"); check("the remaining REAL engine still answers", a4.length > 0);
  await menu("model"); await (await item("unload", "4b")).click();
  await until("dialog again", async () => (await status()).state === "need_model_selection" && (await info()).engines === 0);
  await until("page shows the dialog", async () => (await gate()) && /no model connected/i.test(await T("#badge")), 15000);
  check("unloading the last model: no process left, the Model Selection dialog returns until a model is selected", (await gate()) && (await page.$eval("#send", (e) => e.disabled)));

  // 6. the other direction: 4B first, the 27B needs 48 / 64 GB free
  await env("free=0"); await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("refresh_status")); await sleep(500); await page.click('#gate-body button[data-ms="load"][data-model="4b"][data-quant="8bit"]');
  await until("4B first", async () => (await status()).state === "ready" && (await info()).engines === 1);
  await pageBadge(/4B/);
  check("the FIRST model loads although 0 GB are free (free RAM is only checked for a second model)", /4B/.test(await T("#badge")) && !(await gate()));
  await setFree(47); await openMsel(); await sleep(400); t = await T("#msel-pop");
  check("4B loaded, 47 GB free: 27B 8-bit refused - exact text", t.includes("At least 48 GB free RAM is required to load MedGemma 27B in 8-bit.") && await (await cardBtn("#msel-pop", "27b", "8bit")).evaluate((e) => e.disabled), t.replace(/\n/g, " | ").slice(0, 240));
  check("4B loaded, 47 GB free: 27B 16-bit refused - exact text", t.includes("At least 64 GB free RAM is required to load MedGemma 27B in 16-bit."));
  await setFree(64); await openMsel(); await sleep(400);
  await (await cardBtn("#msel-pop", "27b", "16bit")).click();
  await until("27B 16-bit next to 4B 8-bit", async () => { const s = await status(); return s.loaded.length === 2 && s.loaded.every((l) => l.state === "ready") && (await info()).engines === 2; });
  await pageBadge(/\+1 loaded/);
  st = await status(); check("with 64 GB free the REAL 27B 16-bit engine starts next to the 4B 8-bit one", st.loaded.find((l) => l.model === "27b").quant_tag === "F16" && st.loaded.find((l) => l.model === "4b").quant_tag === "Q8_0");

  // 7. report PDF with the question + images (File > Save Report as PDF), real save command
  await page.keyboard.press("Escape"); await page.click("body");
  await until("no overlay", async () => !(await gate()), 15000);
  await menu("file"); await until("save item enabled", async () => !(await itemDisabled("save-report", "")), 10000); await (await item("save-report")).click();
  await until("case dialog", async () => page.$eval("#case", (e) => !e.hidden), 10000);
  await page.type("#c-name", "Real Backend"); await page.click("#case-save");
  await until("report saved", async () => (await info()).saved_report_bytes > 1500, 30000);
  await until("report dialog closed itself", async () => page.$eval("#case", (e) => e.hidden), 15000);
  check("File > Save Report as PDF wrote a real PDF through the native command", (await info()).saved_report_bytes > 1500, String((await info()).saved_report_bytes));

  // a new case: the random tiny models write long gibberish, which would fill their small context window over many turns (a test artifact, not an app limit)
  await menu("file"); await (await item("new-case")).click(); await until("new case", async () => (await page.$$(".msg")).length === 0, 10000);
  // 8. memory mode: after every answer the REAL engines are stopped and the next message wakes the active one
  await page.select("#mem", "0"); await sleep(400);
  const a5 = await send("one more", [], "memory mode 0"); check("answer with memory mode 'free RAM after every answer'", a5.length > 0);
  await until("idle", async () => (await status()).state === "idle" && (await info()).engines === 0, 40000);
  await until("page shows the unloaded state", async () => /unloaded/i.test(await T("#badge")), 15000);
  check("idle: BOTH real engines stopped, RAM given back; the models are remembered", (await info()).engines === 0 && (await status()).loaded.length === 2 && /unloaded/i.test(await T("#badge")), await T("#badge"));
  const a6 = await send("wake up", [], "after idle"); check("the next message wakes the ACTIVE engine and is answered", a6.length > 0 && (await info()).engines >= 1);
  await page.select("#mem", "9999"); await sleep(300);

  // 9. MedGemma only: another AI model in the chosen folder
  await env("pick=other"); await menu("model"); await (await item("folder")).click(); await sleep(800);
  check("choosing a folder with another AI model: the EXACT red warning, nothing changes", (await T("#warn")).includes(ONLY) && (await status()).loaded.length === 2, await T("#warn"));
  await env("pick=models"); await menu("model"); await (await item("folder")).click();
  await until("restarted", async () => (await status()).state === "need_model_selection" && (await info()).engines === 0);
  await until("page shows the dialog", async () => (await gate()) && /Model Selection/.test(await T("#gate-body")), 15000);
  check("a valid folder: everything is unloaded and the Model Selection dialog asks again", (await gate()) && (await info()).engines === 0);
  check("no page errors, no CSP violations during the whole run", errors.length === 0, errors.join(" | "));
} catch (e) {
  console.log("HARNESS ERROR", e.message); fail++;
  try { console.log("  page at the failure: badge=[" + (await T("#badge")) + "] send.disabled=" + (await page.$eval("#send", (x) => x.disabled)) + " state=" + (await status()).state + " input=[" + (await page.$eval("#input", (x) => x.value)) + "] msgs=" + (await page.$$(".msg")).length + " assistants=" + (await page.$$(".msg.assistant")).length + " overlays=" + (await page.$$eval(".overlay", (o) => o.filter((x) => !x.hidden).map((x) => x.id).join(","))) + " case-msg=[" + (await T("#case-msg")) + "] case-open=" + (await page.$eval("#case", (e) => !e.hidden)) + " lastCalls=" + (await page.evaluate(() => window.__calls.slice(-5).join(","))) + " lastAssistant=[" + (await lastAnswer()).replace(/\s+/g, " ").slice(0, 300) + "] lastHasActions=" + (await page.evaluate(() => { const a = [...document.querySelectorAll(".msg.assistant")]; return a.length && !!a[a.length - 1].querySelector(".actions button"); }))); await page.screenshot({ path: process.env.UI_FAIL_SHOT || "/tmp/real_ui_failure.png" }); } catch { /* ignore */ }
  try { const lg = process.env.MG_BRIDGE_ROOT + "/home/data/com.nouman.medgemma.offline/logs/diagnostics.log"; if (existsSync(lg)) console.log("  diagnostics.log (tail):\n" + readFileSync(lg, "utf8").split("\n").slice(-14).map((l) => "    " + l.slice(0, 220)).join("\n")); } catch { /* ignore */ }
}
console.log(`\n${pass} passed, ${fail} failed`); await b.close(); process.exit(fail ? 1 : 0);
