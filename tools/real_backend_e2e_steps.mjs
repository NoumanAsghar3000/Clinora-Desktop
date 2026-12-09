// Runs tools/e2e_model_steps.mjs (the steps of the Windows e2e) in Chrome against the REAL backend with a SINGLE-model folder (start the bridge with MG_BRIDGE_ONLY=4b).
// usage: node tools/real_backend_e2e_steps.mjs <bridge-url>       env: CHROME_PATH or @sparticuz/chromium
import puppeteer from "puppeteer-core";
import { modelLifecycleSteps } from "./e2e_model_steps.mjs";
const URL0 = process.argv[2] || process.env.BRIDGE_URL; if (!URL0) { console.error("usage: real_backend_e2e_steps.mjs <bridge-url>"); process.exit(2); }
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let pass = 0, fail = 0;
const check = (n, ok, d = "") => { ok ? pass++ : fail++; console.log((ok ? "PASS  " : "FAIL  ") + n + (d ? "  - " + String(d).slice(0, 200) : "")); };
async function launch() {
  if (process.env.CHROME_PATH) return puppeteer.launch({ executablePath: process.env.CHROME_PATH, headless: true, args: ["--no-sandbox", "--disable-gpu", "--disable-dev-shm-usage"], defaultViewport: { width: 1240, height: 900 } });
  const chromium = (await import("@sparticuz/chromium")).default;
  return puppeteer.launch({ executablePath: await chromium.executablePath(), args: [...chromium.args, "--no-sandbox"], headless: "shell", defaultViewport: { width: 1240, height: 900 } });
}
const b = await launch(); const page = await b.newPage();
const ev = (expr) => page.evaluate(expr);
const waitFor = async (expr, ms, label) => { const t = Date.now(); for (;;) { try { if (await page.evaluate(expr)) return; } catch { /* retry */ } if (Date.now() - t > ms) throw new Error("timeout: " + label); await sleep(250); } };
try {
  await page.goto(URL0 + "index.html"); await sleep(800);
  const r = await modelLifecycleSteps({ ev, waitFor, check });
  check("single model family: no Model Selection control in the chat window", r.control === false, String(r.control));
  const info = await page.evaluate(() => window.__bridge.info());
  check("exactly one REAL llama-server process at the end", info.engines === 1, JSON.stringify(info));
} catch (e) { console.log("HARNESS ERROR", e.message); fail++; }
console.log(`\n${pass} passed, ${fail} failed`); await b.close(); process.exit(fail ? 1 : 0);
