// Windows end-to-end test of the INSTALLED app in the REAL WebView2 for the TWO-MODEL features:
//   phase A  the machine's REAL free RAM (GlobalMemoryStatusEx) is read by the app and compared with the OS's own figure; the first model loads without a
//            free-RAM rule; the second model is refused with the exact red text (or allowed when this runner really has the RAM);
//   phase B  the app is started again with 64 GB "free": TWO real llama-server.exe processes run together, switch, per-model unload, the unload-first rule,
//            the Model Selection dialog after the last unload, no process left.
// The steps themselves are tools/e2e_dual_steps.mjs - the very same file also runs on Linux against the real backend in Chrome.
// Required env:  APP_EXE (installed medgemma-offline.exe)   DUAL_MODELS (folder with BOTH families: 4b\ and 27b\)   WORK_DIR (scratch + logs)
// The same installer variants (slim and WebView2-bundled) are tested by the same script: it only needs the installed exe.
import { spawn, execSync } from "node:child_process";
import { mkdirSync, writeFileSync, readFileSync, existsSync, openSync, rmSync } from "node:fs";
import path from "node:path";
import { createCdp, sleep, waitForEndpoint } from "./cdp.mjs";
import { analyzeBrowserArgs, buildBrowserArgs, finalVerdict, parseDevToolsActivePort, pickFreePort } from "./e2e_support.mjs";
import { realFreeRamSteps, dualEngineSteps } from "./e2e_dual_steps.mjs";

const { APP_EXE, DUAL_MODELS, WORK_DIR } = process.env;
if (!APP_EXE || !DUAL_MODELS || !WORK_DIR) { console.error("APP_EXE, DUAL_MODELS, WORK_DIR required"); process.exit(2); }
mkdirSync(WORK_DIR, { recursive: true });
const results = [];
const check = (name, ok, detail = "") => { results.push({ name, ok: !!ok, detail: String(detail).slice(0, 300) }); console.log(`${ok ? "PASS" : "FAIL"}  ${name}${detail ? "  - " + String(detail).slice(0, 220) : ""}`); };
const run = (c, timeout = 30000) => { try { return execSync(c, { encoding: "utf8", timeout }); } catch (e) { return String(e.stdout || e.message); } };

// ---- independent ground truth, read by this script and not by the app
/** RAM that Windows says is available, in GB (Win32_PerfFormattedData_PerfOS_Memory.AvailableMBytes: a class name that is not localised), or null. */
function osFreeGb() {
  const out = run(`powershell -NoProfile -Command "(Get-CimInstance Win32_PerfFormattedData_PerfOS_Memory).AvailableMBytes"`).trim();
  const mb = Number(out.split(/\r?\n/).pop());
  return Number.isFinite(mb) && mb > 0 ? mb / 1024 : null;
}
/** how many llama-server.exe processes are running (tasklist's image name filter is not localised either) */
function engines() { return run(`tasklist /FI "IMAGENAME eq llama-server.exe" /NH`).split(/\r?\n/).filter((l) => /llama-server\.exe/i.test(l)).length; }

let PORT = await pickFreePort(9433);
const APP_LOG = (n) => path.join(WORK_DIR, `app-dual-${n}.log`);
let app = null, appExited = false, appExitCode = null;
const killApp = () => { try { app?.kill(); } catch {} try { if (app?.pid) execSync(`taskkill /F /T /PID ${app.pid}`, { stdio: "ignore" }); } catch {} try { execSync("taskkill /F /T /IM llama-server.exe", { stdio: "ignore" }); } catch {} app = null; };
const cdp = createCdp();

/** Starts the app with its own WebView2 user-data folder (a leftover instance with other arguments would refuse the window) and returns the page's DevTools url. */
async function start(phase, extraEnv) {
  PORT = await pickFreePort(PORT);
  const args = buildBrowserArgs(PORT);
  const udf = path.join(WORK_DIR, `webview2-dual-${phase}`);
  rmSync(udf, { recursive: true, force: true });
  const env = { ...process.env, MG_TEST_MEMORY_GB: "128", WEBVIEW2_USER_DATA_FOLDER: udf, MG_TEST_BROWSER_ARGS: args, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: args, ...extraEnv };
  delete env.MG_TEST_PICK_FOLDER; delete env.MG_TEST_SAVE_PATH;
  if (!extraEnv.MG_TEST_FREE_GB) delete env.MG_TEST_FREE_GB;
  const log = openSync(APP_LOG(phase), "w");
  console.log(`--- phase ${phase}: starting the app (debug port ${PORT}, extra env ${JSON.stringify(extraEnv)})`);
  appExited = false; appExitCode = null;
  const child = spawn(APP_EXE, [], { env, stdio: ["ignore", log, log] });
  app = child; child.on("exit", (c) => { if (app === child) { appExited = true; appExitCode = c; } }); child.on("error", (e) => console.log("spawn error: " + e.message));
  const portFile = path.join(udf, "EBWebView", "DevToolsActivePort");
  const probe = await waitForEndpoint(() => PORT, 120, { isAlive: () => !appExited, onTick: () => { if (existsSync(portFile)) { const p = parseDevToolsActivePort(readFileSync(portFile, "utf8")); if (p && p !== PORT) PORT = p; } } });
  if (probe.state !== "ok") {
    const lines = run(`powershell -NoProfile -Command "Get-CimInstance Win32_Process | Where-Object { $_.Name -like 'msedgewebview2*' -or $_.Name -like 'medgemma*' } | ForEach-Object { ($_.ProcessId.ToString() + ' ' + $_.CommandLine) }"`);
    const v = finalVerdict({ probe, analysis: analyzeBrowserArgs(lines, PORT), appExited, appExitCode, port: PORT });
    console.log(`--- ${v.headline}: ${v.explanation}\n--- app output:\n` + (existsSync(APP_LOG(phase)) ? readFileSync(APP_LOG(phase), "utf8").slice(-2000) : "(none)"));
    throw new Error(`WebView2 debugging endpoint never came up [${v.code}]`);
  }
  await cdp.connect(probe.wsUrl);
  await cdp.send("Runtime.enable"); await cdp.send("Page.enable");
}
const h = { ev: cdp.ev, waitFor: cdp.waitFor, check, engines: async () => engines(), osFreeGb: async () => osFreeGb() };

const dataDir = path.join(process.env.APPDATA || "", "com.nouman.medgemma.offline");
const watchdog = setTimeout(() => { check("dual e2e finished within 20 minutes", false, "watchdog fired"); killApp(); finish(); }, 20 * 60 * 1000);
function finish() {
  writeFileSync(path.join(WORK_DIR, "e2e-dual-results.json"), JSON.stringify(results, null, 2));
  const failed = results.filter((r) => !r.ok);
  console.log(`\n${results.length - failed.length}/${results.length} checks passed; failures: ${failed.length}`);
  process.exit(failed.length ? 1 : 0);
}
async function failureDump(label) {
  console.log(`--- UI STATE (${label}) ---`);
  try { console.log(await cdp.ev(`JSON.stringify({ badge: document.getElementById('badge').innerText, gate: document.getElementById('gate-body').innerText.slice(0, 600), warn: (document.getElementById('warn') || {}).innerText })`)); } catch (e) { console.log("(page not reachable: " + e.message + ")"); }
  const logDir = path.join(process.env.LOCALAPPDATA || "", "com.nouman.medgemma.offline", "logs");
  for (const f of ["diagnostics.log", "backend-4b.log", "backend-27b.log"]) { const fp = path.join(logDir, f); console.log(`--- ${f} ---\n` + (existsSync(fp) ? readFileSync(fp, "utf8").slice(-3000) : "(not written)")); }
}

try {
  // a clean start: no remembered model, the installer's own file points at the two-family folder
  killApp(); await sleep(1500);
  rmSync(dataDir, { recursive: true, force: true });
  writeFileSync(path.join(path.dirname(APP_EXE), "install.json"), JSON.stringify({ compute: "cpu", model_dir: DUAL_MODELS }));

  // phase A: the REAL free-RAM reading (nothing overridden)
  await start("a", { MG_TEST_KEEP_REAL_FREE_RAM: "1" });
  await realFreeRamSteps(h);
  cdp.close(); killApp(); await sleep(3000);

  // phase B: 64 GB "free": two REAL engines side by side. The 4B 8-bit model of phase A is restored by the app itself (remembered load).
  await start("b", { MG_TEST_FREE_GB: "64" });
  await dualEngineSteps(h);
} catch (e) {
  check("dual-model e2e run", false, e.stack || e.message);
  await failureDump("after a failure");
} finally {
  clearTimeout(watchdog);
  cdp.close(); killApp();
}
finish();
