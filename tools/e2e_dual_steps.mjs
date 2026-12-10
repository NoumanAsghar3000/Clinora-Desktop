// Dual-model steps: the REAL free-RAM reading, the second-model rule with its exact red texts, TWO real llama-server processes at once,
// switching, per-model unload and the Model Selection dialog. Driven through the page (DOM + the page's own IPC), so the SAME steps run
//   * on Windows in the REAL WebView2 against the installed app (tools/e2e_windows_dual.mjs), and
//   * on Linux in Chrome against the REAL Rust backend (tools/real_backend_dual_steps.mjs),
// which means the Windows script is exercised here before it ever runs on a Windows runner.
//
// h = {
//   ev(expr)            evaluate JS in the page (a returned promise is awaited)
//   waitFor(expr, ms, label)   poll a page expression until it is truthy, else throw
//   check(name, ok, detail)
//   engines()           how many REAL llama-server processes are running right now (number)
//   osFreeGb()          RAM that the OS says is available, in GB, read INDEPENDENTLY of the app (number), or null when it cannot be read
// }
// The folder must hold BOTH families (4B 8-bit and 27B 8-bit are used); nothing may be remembered.

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const GB48 = "At least 48 GB free RAM is required to load MedGemma 27B in 8-bit.";

function helpers(h) {
  const { ev, waitFor } = h;
  const status = async () => JSON.parse(await ev(`window.__TAURI_INTERNALS__.invoke('get_status').then((s) => JSON.stringify({ state: s.state, free_gb: s.free_gb, total_gb: s.total_gb, active: s.active,
    loaded: s.loaded.map((l) => ({ model: l.model, quant: l.quant, state: l.state })), warnings: s.warnings, message: s.message }))`));
  /** a native command through the page; resolves to "ok" or the error text (never throws) */
  const cmd = (name, args = {}) => ev(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(name)}, ${JSON.stringify(args)}).then(() => 'ok', (e) => String(e))`);
  const refresh = async () => { await cmd("refresh_status"); await sleep(400); return status(); };
  const eventually = async (label, fn, ms = 20000) => { const t = Date.now(); let last; for (;;) { try { last = await fn(); if (last) return last; } catch { /* retry */ } if (Date.now() - t > ms) throw new Error("timeout: " + label); await sleep(250); } };
  const engines = async (n, label) => eventually(label ?? `${n} real engine(s) running`, async () => (await h.engines()) === n, 30000).then(() => true, () => false);
  const ask = async (text) => {
    const before = await ev(`document.querySelectorAll('.msg.assistant').length`);
    await ev(`(() => { const i = document.getElementById('input'); i.value = ${JSON.stringify(text)}; i.dispatchEvent(new Event('input', { bubbles: true })); return true })()`);
    await ev(`document.getElementById('send').click(), true`);
    // an answer shows an action bar; an error shows a red note in the NEW assistant bubble: fail at once with the words on screen
    await waitFor(`(() => { const a = [...document.querySelectorAll('.msg.assistant')]; if (a.length <= ${before}) return false; const l = a[a.length - 1]; return !!l.querySelector('.actions button') || !!l.querySelector('.err'); })()`, 120000, "an answer to: " + text);
    return ev(`(() => { const a = [...document.querySelectorAll('.msg.assistant')]; const l = a[a.length - 1]; return JSON.stringify({ err: !!l.querySelector('.err'), text: l.innerText.replace(/\\s+/g, ' ').slice(0, 200) }) })()`).then(JSON.parse);
  };
  return { status, cmd, refresh, eventually, engines, ask };
}

/** Part 1 - real free RAM (nothing overridden). Starts with the Model Selection dialog (both families present, nothing remembered). */
export async function realFreeRamSteps(h) {
  const { check, ev, waitFor } = h; const t = helpers(h);
  await waitFor(`(() => { const g = document.getElementById('gate'); return !!g && !g.hidden && /Model Selection/.test(document.getElementById('gate-body').innerText) })()`, 90000, "Model Selection dialog (both families, nothing remembered)");
  const s0 = await t.status();
  check("both families in the folder + nothing remembered: Model Selection dialog, no model connected", s0.state === "need_model_selection" && s0.loaded.length === 0, JSON.stringify(s0));
  check("no engine is running before a model is chosen", await t.engines(0));

  // the FIRST model is never checked against free RAM
  const clicked = await ev(`(() => { const b = document.querySelector('#gate-body button[data-ms="load"][data-model="4b"][data-quant="8bit"]'); if (!b || b.disabled) return false; b.click(); return true })()`);
  check("the dialog offers MedGemma 4B 8-bit and it is enabled (first model: no free-RAM rule)", clicked === true);
  await waitFor(`document.getElementById('gate').hidden && /MedGemma 4B/.test(document.getElementById('badge').innerText)`, 120000, "4B loaded");
  const s1 = await t.refresh();
  check("MedGemma 4B 8-bit is loaded and ready (one model)", s1.state === "ready" && s1.loaded.length === 1 && s1.loaded[0].model === "4b" && s1.loaded[0].quant === "8bit", JSON.stringify(s1));
  check("exactly one REAL llama-server process", await t.engines(1), String(await h.engines()));

  // the free-RAM figure is a REAL reading of this machine: compare it with what the OS reports independently
  const os = await h.osFreeGb();
  check("the free RAM the app reports is real: positive, not above installed, and within 3 GB of the OS's own figure",
    Number.isFinite(s1.free_gb) && s1.free_gb >= 0 && (os === null || Math.abs(s1.free_gb - os) <= 3) && (s1.total_gb === 0 || s1.free_gb <= Math.max(s1.total_gb, 1024)),
    `app free_gb=${s1.free_gb}, OS available=${os === null ? "unreadable" : os.toFixed(1)}`);

  // the SECOND model: allowed exactly when this machine really has >= 48 GB free for MedGemma 27B 8-bit (judged by the app's own fresh reading)
  const s2 = await t.refresh();
  if (Math.abs(s2.free_gb - 48) <= 1) { check("27B 8-bit next to the 4B: free RAM is within 1 GB of the 48 GB limit on this machine - result not asserted", true, `free_gb=${s2.free_gb}`); return; }
  const r = await t.cmd("load_model", { model: "27b", quant: "8bit" });
  if (s2.free_gb < 48) {
    check(`REAL free RAM ${s2.free_gb} GB: 27B 8-bit next to the loaded 4B is refused with the exact text`, r === GB48, r);
    check("the refused load started nothing: still exactly one REAL engine and the 4B is still the active model", await t.engines(1) && (await t.status()).active === "4b");
    await ev(`document.getElementById('msel').click(), true`);
    await waitFor(`!document.getElementById('msel-pop').hidden`, 5000, "Model Selection popover");
    const ui = await ev(`(() => { const b = document.querySelector('#msel-pop button[data-ms="load"][data-model="27b"][data-quant="8bit"]'); return b ? JSON.stringify({ disabled: b.disabled, note: (b.nextElementSibling || {}).innerText || '' }) : 'missing' })()`);
    check("the chat-window Model Selection shows 27B 8-bit disabled with the same red text", ui !== "missing" && JSON.parse(ui).disabled && JSON.parse(ui).note === GB48, ui);
    await ev(`document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' })), document.body.click(), true`);
  } else {
    check(`REAL free RAM ${s2.free_gb} GB (>= 48): 27B 8-bit is allowed next to the 4B and starts a second real engine`, r === "ok" && await t.engines(2), r);
    await t.cmd("unload_model", { model: "27b" });
    check("27B unloaded again: one real engine left", await t.engines(1));
  }
}

/** Part 2 - the machine is made to have plenty of free RAM (>= 64 GB, by the caller). The 4B 8-bit model from part 1 is loaded (or restored). */
export async function dualEngineSteps(h) {
  const { check, ev, waitFor } = h; const t = helpers(h);
  await waitFor(`document.getElementById('gate').hidden && /MedGemma 4B/.test(document.getElementById('badge').innerText)`, 120000, "4B ready (loaded or restored)");
  const s0 = await t.refresh();
  check("free RAM for the second model is >= 64 GB", s0.free_gb >= 64, `free_gb=${s0.free_gb}`);
  check("MedGemma 4B 8-bit is the one loaded model, real engine running", s0.loaded.length === 1 && s0.loaded[0].model === "4b" && await t.engines(1), JSON.stringify(s0.loaded));

  const r = await t.cmd("load_model", { model: "27b", quant: "8bit" });
  check("with enough free RAM the 27B 8-bit is accepted next to the 4B 8-bit", r === "ok", r);
  await waitFor(`/\\+1 loaded/.test(document.getElementById('badge').innerText)`, 120000, "badge shows the second loaded model");
  const s1 = await t.refresh();
  check("TWO real llama-server processes run together, each model in its own precision", s1.loaded.length === 2 && s1.loaded.every((l) => l.state === "ready" && l.quant === "8bit") && await t.engines(2), JSON.stringify(s1.loaded) + " engines=" + await h.engines());
  check("the model that was loaded last is the active one (27B)", s1.active === "27b", s1.active);

  const a27 = await t.ask("Summarise: patient has a cough for two weeks.");
  check("the REAL 27B-style engine answers", !a27.err && a27.text.length > 3, a27.text);
  check("switching to the other loaded model needs no reload", (await t.cmd("set_active_model", { model: "4b" })) === "ok" && (await t.refresh()).active === "4b" && await t.engines(2));
  const a4 = await t.ask("Summarise: patient has a fever.");
  check("the REAL 4B-style engine answers", !a4.err && a4.text.length > 3, a4.text);

  // unload-first rule, with both engines running
  const u1 = await t.cmd("load_model", { model: "27b", quant: "16bit" });
  const u2 = await t.cmd("load_model", { model: "4b", quant: "16bit" });
  check("27B is loaded in 8-bit: 16-bit is refused until it is unloaded", /Unload it first, then load 16-bit\./.test(u1), u1);
  check("4B is loaded in 8-bit: 16-bit is refused until it is unloaded", /Unload it first, then load 16-bit\./.test(u2), u2);
  check("the refusals left both real engines running", await t.engines(2));

  // unload one: exactly that process goes away, the other keeps answering
  check("unload 27B", (await t.cmd("unload_model", { model: "27b" })) === "ok");
  check("exactly one real engine is left after unloading the 27B", await t.engines(1), String(await h.engines()));
  const s2 = await t.refresh();
  check("the 4B stays loaded and active", s2.loaded.length === 1 && s2.loaded[0].model === "4b" && s2.active === "4b", JSON.stringify(s2));
  const a4b = await t.ask("Summarise: patient has a headache.");
  check("the remaining real engine still answers", !a4b.err && a4b.text.length > 3, a4b.text);

  // the last model: nothing connected, the dialog returns, no process is left
  check("unload the last model", (await t.cmd("unload_model", {})) === "ok");
  await waitFor(`(() => { const g = document.getElementById('gate'); return !g.hidden && /Model Selection/.test(document.getElementById('gate-body').innerText) })()`, 30000, "Model Selection dialog after the last unload");
  const s3 = await t.refresh();
  check("no model connected, Model Selection dialog shown, sending disabled", s3.state === "need_model_selection" && s3.loaded.length === 0 && await ev(`document.getElementById('send').disabled`), JSON.stringify(s3));
  check("no llama-server process is left (the RAM went back to the system)", await t.engines(0), String(await h.engines()));
}
