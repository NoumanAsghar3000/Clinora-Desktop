// Runs tools/e2e_dual_steps.mjs (the dual-model steps of the Windows e2e) in Chrome against the REAL Rust backend with BOTH model families
// (start the bridge without MG_BRIDGE_ONLY). Part 1 uses the machine's real free RAM, part 2 pretends 64 GB are free (the bridge's /test/env knob).
// usage: node tools/real_backend_dual_steps.mjs <bridge-url>       env: CHROME_PATH or @sparticuz/chromium
import puppeteer from "puppeteer-core";
import { readFileSync } from "node:fs";
import { realFreeRamSteps, dualEngineSteps } from "./e2e_dual_steps.mjs";
const URL0 = process.argv[2] || process.env.BRIDGE_URL; if (!URL0) { console.error("usage: real_backend_dual_steps.mjs <bridge-url>"); process.exit(2); }
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let pass = 0, fail = 0;
const check = (n, ok, d = "") => { ok ? pass++ : fail++; console.log((ok ? "PASS  " : "FAIL  ") + n + (d ? "  - " + String(d).slice(0, 220) : "")); };
async function launch() {
  if (process.env.CHROME_PATH) return puppeteer.launch({ executablePath: process.env.CHROME_PATH, headless: true, args: ["--no-sandbox", "--disable-gpu", "--disable-dev-shm-usage"], defaultViewport: { width: 1240, height: 900 } });
  const chromium = (await import("@sparticuz/chromium")).default;
  return puppeteer.launch({ executablePath: await chromium.executablePath(), args: [...chromium.args, "--no-sandbox"], headless: "shell", defaultViewport: { width: 1240, height: 900 } });
}
const b = await launch(); const page = await b.newPage();
const ev = (expr) => page.evaluate(expr);
const waitFor = async (expr, ms, label) => { const t = Date.now(); for (;;) { try { if (await page.evaluate(expr)) return; } catch { /* retry */ } if (Date.now() - t > ms) throw new Error("timeout: " + label); await sleep(250); } };
// what the OS says is available, read here (not by the app): /proc/meminfo MemAvailable
const osFreeGb = async () => { const m = /MemAvailable:\s+(\d+) kB/.exec(readFileSync("/proc/meminfo", "utf8")); return m ? Number(m[1]) / 1024 / 1024 : null; };
const engines = async () => (await page.evaluate(() => window.__bridge.info())).engines;
const h = { ev, waitFor, check, engines, osFreeGb };
try {
  await page.goto(URL0 + "index.html"); await sleep(800);
  await realFreeRamSteps(h);
  await page.evaluate(() => window.__bridge.env("free=64")); await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("refresh_status")); await sleep(600);
  await dualEngineSteps(h);
} catch (e) { console.log("HARNESS ERROR", e.stack || e.message); fail++; }
console.log(`\n${pass} passed, ${fail} failed`); await b.close(); process.exit(fail ? 1 : 0);
