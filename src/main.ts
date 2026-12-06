import "./style.css";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { processFile, type Att } from "./attachments";
import { answerMode } from "./mode";
import { CameraSession } from "./camera";
import { buildMessages, streamChat, type AnswerMode, type Turn } from "./chat";
import { md } from "./md";
import { bestQuant, bothAvailable, choiceState, famLabel, FAMILIES, QUANTS, QUANT_LABEL, type Family, type Loaded, type Option, type Quant } from "./models";
import { buildReportPdf, isStructured, parseSections, type ReportFile } from "./report";

interface Status { state: "need_model_folder" | "need_model_selection" | "loading" | "ready" | "idle" | "blocked" | "error"; message: string; model_dir: string; compute: string;
  model: string; quant: string; family: string; multimodal: boolean; ctx: number; note: string; idle_minutes: number; model_file: string;
  loaded: Loaded[]; active: string; rejected: string[];
  sel_model: string; sel_quant: string; total_gb: number; free_gb: number; cpu_available: boolean; gpu_available: boolean; warnings: string[]; options: Option[];
  platform: string; version: string; seq?: number }
interface UpdateInfo { available: boolean; current: string; latest: string; url: string; notes: string; asset: string }

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const esc = (s: string) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]!));

let st: Status | null = null;
let atts: Att[] = []; let pending = 0;
const history: Turn[] = [];
let abort: AbortController | null = null;
let busy = false;

/* ---------------- backend status + model-folder gate ---------------- */
const waiters: ((ok: boolean) => void)[] = [];
let lastSeq = 0;
function render(s: Status) {
  // A status older than one already shown must never overwrite it: events and the get_status answer can arrive out of order, and a stale
  // "loading" arriving after "need_model_folder" would leave the window waiting for a change that never comes.
  if (typeof s.seq === "number") { if (s.seq < lastSeq) return; lastSeq = s.seq; }
  st = s;
  const badge = $("badge"); const gate = $("gate"); const body = $("gate-body");
  badge.className = "badge";
  $<HTMLSelectElement>("mem").value = String(s.idle_minutes);
  showWarn();
  buildMenus();
  if (s.state === "ready" || s.state === "error" || s.state === "need_model_folder" || s.state === "need_model_selection" || s.state === "blocked") waiters.splice(0).forEach((w) => w(s.state === "ready"));
  buildModelSelect(s);
  const act = s.loaded.find((l) => l.model === s.active);
  if (s.state === "need_model_selection") {
    badge.classList.add("bad"); badge.textContent = "no model connected";
    gate.hidden = false; body.innerHTML = selectionHtml(s, true);
  } else if (s.state === "idle") {
    badge.textContent = "model unloaded · RAM freed"; gate.hidden = true;
  } else if (s.state === "ready") {
    badge.classList.add("ok");
    badge.textContent = `${s.family} ${s.quant} · ${(act?.compute ?? s.compute).toUpperCase()}${s.multimodal ? " · vision" : " · text only"}${s.loaded.length > 1 ? ` · +${s.loaded.length - 1} loaded` : ""}`;
    gate.hidden = true;
  } else if (s.state === "blocked") {
    badge.classList.add("bad"); badge.textContent = "cannot start · see warning"; gate.hidden = true;     // a red warning, not a dead end: the Model menu stays usable
  } else if (s.state === "loading") {
    badge.textContent = "loading model…";
    gate.hidden = false;
    body.innerHTML = `<div class="spin"></div><h2>Loading ${esc(s.family || "the model")}…</h2><p class="muted">${esc(s.message)}</p>` +
      (s.note ? `<p class="muted">${esc(s.note)}</p>` : "") + `<p class="muted" id="elapsed"></p>`;
    startTimer();
  } else if (s.state === "need_model_folder") {
    badge.classList.add("bad"); badge.textContent = "model files missing";
    gate.hidden = false;
    body.innerHTML = `<h2 class="red">Backend model files not found</h2>
      <p>The folder with the MedGemma model files was moved, renamed, deleted, or the drive is not connected.</p>
      ${s.model_dir ? `<p class="muted">Last known location:</p><div class="path">${esc(s.model_dir)}</div>` : ""}
      ${s.message.replace(/^Backend model files not found\.?\s*/, "").trim() ? `<p class="red">${esc(s.message.replace(/^Backend model files not found\.?\s*/, "").trim())}</p>` : ""}
      <p>Please select the folder that contains the MedGemma <code>.gguf</code> files.</p>
      <div id="gate-err" class="red"></div>
      <div class="btns"><button class="ghost" id="g-retry">Retry</button><button class="primary" id="g-pick">Browse for model folder…</button></div>`;
    $("g-pick").onclick = pickFolder; $("g-retry").onclick = () => invoke("retry");
  } else {
    badge.classList.add("bad"); badge.textContent = "backend error";
    gate.hidden = false;
    body.innerHTML = `<h2 class="red">The model could not start</h2><pre class="log">${esc(s.message)}</pre>
      <div id="gate-err" class="red"></div>
      <div class="btns"><button class="ghost" id="g-pick">Choose another model folder…</button><button class="primary" id="g-retry">Retry</button></div>`;
    $("g-pick").onclick = pickFolder; $("g-retry").onclick = () => invoke("retry");
  }
  updateSend();
}

/** RED warnings: unmet memory requirement, "CPU / GPU is not available in Current System", a blocked pick, and the reason of the last refused menu action. */
let flash = ""; let flashTimer = 0;
function flashWarn(msg: string) { flash = msg; showWarn(); clearTimeout(flashTimer); flashTimer = window.setTimeout(() => { flash = ""; showWarn(); }, 9000); }
function showWarn() {
  const w = $("warn"); const list: string[] = [];
  if (st && st.state !== "need_model_folder") { for (const x of st.warnings ?? []) list.push(x); if (st.state === "blocked" && st.message && !list.includes(st.message)) list.push(st.message); }
  if (flash && !list.includes(flash)) list.push(flash);
  w.hidden = !list.length; w.classList.toggle("hw", list.length > 0);
  const rej = st && st.state !== "need_model_folder" && st.rejected?.length ? `<div class="rejected">Not loaded (other AI model): ${st.rejected.map(esc).join(", ")}</div>` : "";
  w.innerHTML = list.map((x) => `<div>${esc(x)}</div>`).join("") + rej;
}

/* ---------------- menu bar: File / Model / Help ---------------- */
type Item = { act: string; label: string; checked?: boolean; disabled?: boolean; note?: string; red?: boolean; arg?: string; kind?: "radio" | "action" };
const lastAnswer = () => { let r: HTMLElement | null = null; answers.forEach((_v, k) => { r = k; }); return r as HTMLElement | null; };
function itemsHtml(rows: (Item | "sep" | { label: string } | { req: string; bad: boolean })[]): string {
  return rows.map((r) => {
    if (r === "sep") return `<div class="sep"></div>`;
    if ("req" in r) return `<div class="req${r.bad ? " bad" : ""}"><span>${esc(r.req.split("|")[0])}</span><span>${esc(r.req.split("|")[1])}</span></div>`;
    if (!("act" in r)) return `<div class="lbl">${esc(r.label)}</div>`;
    const mark = r.kind === "radio" ? `<span class="mark">${r.checked ? "●" : "○"}</span>` : "";
    return `<button class="it" role="${r.kind === "radio" ? "menuitemradio" : "menuitem"}" ${r.kind === "radio" ? `aria-checked="${!!r.checked}"` : ""} data-act="${r.act}" data-arg="${esc(r.arg ?? "")}"${r.disabled ? " disabled" : ""}>` +
      `<span class="row1">${mark}<span>${esc(r.label)}</span></span>${r.note ? `<small class="${r.red ? "red" : ""}">${esc(r.note)}</small>` : ""}</button>`;
  }).join("");
}
const setDd = (id: string, html: string) => { const el = $(id); if (el.dataset.h !== html) { el.dataset.h = html; el.innerHTML = html; } };   // untouched while nothing changed: a menu that is open is never rebuilt under the cursor
function buildMenus() {
  const hasAnswer = !!lastAnswer();
  setDd("dd-file", itemsHtml([
    { act: "new-case", label: "New Case", kind: "action" },
    { act: "save-report", label: "Save Report as PDF…", kind: "action", disabled: !hasAnswer || busy, note: hasAnswer ? "" : "Available after the first answer" },
    "sep",
    { act: "exit", label: "Exit", kind: "action" },
  ]));
  setDd("dd-help", itemsHtml([
    { act: "check-updates", label: "Check for Updates…", kind: "action" },
    { act: "about", label: "About Clinora", kind: "action" },
  ]));
  // ----- Model menu
  const sd = st; const total = sd?.total_gb ?? 0; const free = sd?.free_gb ?? 0; const opts = sd?.options ?? []; const loaded = sd?.loaded ?? [];
  const known = !!sd && sd.state !== "need_model_folder" && opts.some((o) => o.installed);
  const curM = (sd?.active || sd?.sel_model || "") as string; const curQ = sd?.sel_quant ?? "";
  const rows: (Item | "sep" | { label: string } | { req: string; bad: boolean })[] = [{ label: "Select Model" }];
  for (const m of FAMILIES) {
    const q = bestQuant(opts, loaded, total, free, m, curQ || "8bit"); const here = loaded.find((l) => l.model === m);
    const c = q ? choiceState(opts, loaded, total, free, m, q) : { action: "none" as const, disabled: true, note: choiceState(opts, loaded, total, free, m, (curQ || "8bit") as Quant).note, red: choiceState(opts, loaded, total, free, m, (curQ || "8bit") as Quant).red };
    rows.push({ act: "model", arg: m, label: famLabel(m), kind: "radio", checked: curM === m && !!here, disabled: busy || !known || c.disabled, note: here ? `Loaded in ${QUANT_LABEL[here.quant]}${curM === m ? "" : " - click to use"}` : c.note, red: !here && c.red });
  }
  rows.push({ label: "Select Quantization" });
  const target = (curM || (loaded[0]?.model ?? "4b")) as Family;
  for (const q of QUANTS) {
    const c = choiceState(opts, loaded, total, free, target, q);
    rows.push({ act: "quant", arg: q, label: QUANT_LABEL[q], kind: "radio", checked: c.action === "use", disabled: busy || !known || c.disabled, note: c.action === "use" ? "" : c.note, red: c.red });
  }
  rows.push({ label: "Switch CPU / GPU" });
  const cpuOk = !!sd?.cpu_available, gpuOk = !!sd?.gpu_available;
  const mismatch = loaded.filter((l) => l.compute !== (sd?.compute ?? "cpu"));
  rows.push({ act: "compute", arg: "cpu", label: "CPU", kind: "radio", checked: sd?.compute !== "gpu", disabled: busy || !cpuOk, note: cpuOk ? "" : "CPU is not available in Current System", red: !cpuOk });
  rows.push({ act: "compute", arg: "gpu", label: "GPU", kind: "radio", checked: sd?.compute === "gpu", disabled: busy || !gpuOk, note: gpuOk ? (mismatch.length ? `${mismatch.map((l) => famLabel(l.model)).join(", ")} stays on ${mismatch[0].compute.toUpperCase()} until it is unloaded and loaded again` : "") : "GPU is not available in Current System", red: !gpuOk });
  if (loaded.length) {
    rows.push("sep", { label: "Unload" });
    for (const l of loaded) rows.push({ act: "unload", arg: l.model, label: `Unload ${famLabel(l.model)} (${QUANT_LABEL[l.quant]})`, kind: "action", disabled: busy });
    if (loaded.length > 1) rows.push({ act: "unload", arg: "all", label: "Unload all models", kind: "action", disabled: busy });
  }
  rows.push("sep", { act: "folder", label: "Change Model Folder…", kind: "action", disabled: busy }, "sep", { label: `Minimum memory (this computer: ${total || "?"} GB)` });
  for (const o of opts) rows.push({ req: `${o.label}|${o.required_gb} GB${o.memory_ok ? "" : " - not met"}`, bad: !o.memory_ok });
  setDd("dd-model", itemsHtml(rows));
}

/* ---------------- Model Selection: the dialog (nothing connected) and the chat-window control (both models present) ---------------- */
function modelCard(s: Status, m: Family): string {
  const opts = s.options; const here = s.loaded.find((l) => l.model === m);
  if (!opts.some((o) => o.model === m && o.installed) && !here) return "";
  const state = here ? `<span class="ms-state on">${here.state === "idle" ? "Loaded - unloaded to free memory" : here.state === "loading" ? "Loading..." : "Loaded"} · ${QUANT_LABEL[here.quant]} · ${here.compute.toUpperCase()}${s.active === m ? " · in use" : ""}</span>` : `<span class="ms-state">Not loaded</span>`;
  const btns = QUANTS.map((q) => {
    const o = opts.find((x) => x.model === m && x.quant === q); if (!o?.installed && here?.quant !== q) return "";
    const c = choiceState(opts, s.loaded, s.total_gb, s.free_gb, m, q);
    if (c.action === "use") return s.active === m ? "" : `<button class="ms-btn" data-ms="use" data-model="${m}">Use ${QUANT_LABEL[q]}</button>`;
    return `<button class="ms-btn" data-ms="load" data-model="${m}" data-quant="${q}"${c.disabled ? " disabled" : ""}>Load ${QUANT_LABEL[q]}</button>${c.note ? `<small class="${c.red ? "red" : ""}">${esc(c.note)}</small>` : ""}`;
  }).join("");
  const unload = here ? `<button class="ms-btn ghost" data-ms="unload" data-model="${m}">Unload</button>` : "";
  return `<div class="ms-card"><div class="ms-head"><b>${famLabel(m)}</b>${state}</div><div class="ms-actions">${btns}${unload}</div></div>`;
}
function selectionHtml(s: Status, dialog: boolean): string {
  const cards = FAMILIES.map((m) => modelCard(s, m)).join("");
  const proc = `<div class="ms-proc">Processor for the next load: <button class="ms-btn${s.compute !== "gpu" ? " on" : ""}" data-ms="compute" data-arg="cpu"${s.cpu_available ? "" : " disabled"}>CPU</button> <button class="ms-btn${s.compute === "gpu" ? " on" : ""}" data-ms="compute" data-arg="gpu"${s.gpu_available ? "" : " disabled"}>GPU</button>` +
    `${s.cpu_available ? "" : `<small class="red">CPU is not available in Current System</small>`}${s.gpu_available ? "" : `<small class="red">GPU is not available in Current System</small>`}</div>`;
  const rej = s.rejected?.length ? `<p class="red">${esc(s.warnings.find((w) => w.startsWith("Only medgemma")) ?? "")}</p><p class="muted">Not loaded: ${s.rejected.map(esc).join(", ")}</p>` : "";
  if (!dialog) return cards + proc;
  return `<h2>Model Selection</h2><p class="muted">No model is connected. Choose the MedGemma model to load. 27B and 4B can be loaded together; a model loaded in 8-bit must be unloaded before it can be loaded in 16-bit.</p>${cards}${proc}${rej}<div id="gate-err" class="red"></div><div class="btns"><button class="ghost" id="ms-folder">Change model folder…</button></div>`;
}
/** Shared click handling for the dialog and the popover. */
async function modelSelectClick(e: Event) {
  const b = (e.target as HTMLElement).closest<HTMLButtonElement>("button[data-ms]"); if (!b || b.disabled) return;
  e.stopPropagation();
  try {
    const m = b.dataset.model as Family | undefined; const k = b.dataset.ms;
    if (k === "load") await invoke("load_model", { model: m, quant: b.dataset.quant });
    else if (k === "use") await invoke("set_active_model", { model: m });
    else if (k === "unload") await invoke("unload_model", { model: m });
    else if (k === "compute") await invoke("set_compute", { compute: b.dataset.arg });
  } catch (err) { const ge = document.getElementById("gate-err"); if (ge) ge.textContent = String(err); flashWarn(String(err)); }
}
$("gate-body").addEventListener("click", (e) => { if ((e.target as HTMLElement).closest("#ms-folder")) { void pickFolder(); return; } void modelSelectClick(e); });
$("msel-pop").addEventListener("click", (e) => void modelSelectClick(e));
$("msel").onclick = (e) => { e.stopPropagation(); setMenu(""); void invoke("refresh_status").catch(() => {}); const pop = $("msel-pop"); pop.hidden = !pop.hidden; $("msel").setAttribute("aria-expanded", String(!pop.hidden)); };
document.addEventListener("click", (e) => { if (!(e.target as HTMLElement).closest("#msel-wrap")) { $("msel-pop").hidden = true; $("msel").setAttribute("aria-expanded", "false"); } });
function buildModelSelect(s: Status) {
  const show = bothAvailable(s.options) && s.state !== "need_model_folder" && s.state !== "need_model_selection";
  $("msel-wrap").hidden = !show;
  if (!show) { $("msel-pop").hidden = true; return; }
  const act = s.loaded.find((l) => l.model === s.active);
  $("msel").textContent = `Model Selection${act ? ": " + famLabel(act.model).replace("MedGemma ", "") + " " + QUANT_LABEL[act.quant] : ""} ▾`;
  const html = selectionHtml(s, false); const pop = $("msel-pop"); if (pop.dataset.h !== html) { pop.dataset.h = html; pop.innerHTML = html; }
}
let openMenu = ""; let hoverOpenedAt = 0;
function closeMsel() { const pop = document.getElementById("msel-pop"); if (pop) pop.hidden = true; document.getElementById("msel")?.setAttribute("aria-expanded", "false"); }
function setMenu(name: string) {
  openMenu = name;
  if (name) closeMsel();                       // two open panels would overlap
  for (const b of document.querySelectorAll<HTMLButtonElement>(".mb-btn")) b.setAttribute("aria-expanded", String(b.dataset.menu === name));
  for (const n of ["file", "model", "help"]) $("dd-" + n).hidden = n !== name;
}
for (const b of document.querySelectorAll<HTMLButtonElement>(".mb-btn")) {
  // Moving the pointer onto another title while a menu is open switches to it; the click that follows must NOT toggle it shut again
  // (the pointer always arrives before the click, so a hover-switch + click used to close the menu the user was trying to open).
  b.onclick = (e) => {
    e.stopPropagation(); const name = b.dataset.menu!;
    void invoke("refresh_status").catch(() => {});      // fresh free-RAM figures for the second-model rule
    if (name === openMenu && Date.now() - hoverOpenedAt < 800) return;
    if (name !== openMenu) buildMenus();
    setMenu(openMenu === name ? "" : name);
  };
  b.onmouseenter = () => { if (openMenu && openMenu !== b.dataset.menu) { buildMenus(); setMenu(b.dataset.menu!); hoverOpenedAt = Date.now(); } };
}
document.addEventListener("click", () => setMenu(""));
document.addEventListener("keydown", (e) => { if (e.key === "Escape" && openMenu) setMenu(""); });
for (const n of ["file", "model", "help"]) {
  $("dd-" + n).addEventListener("click", (e) => {
    e.stopPropagation();
    const b = (e.target as HTMLElement).closest<HTMLButtonElement>("button.it"); if (!b || b.disabled) return;
    setMenu(""); void runMenu(b.dataset.act!, b.dataset.arg ?? "");
  });
}
async function runMenu(act: string, arg: string) {
  try {
    if (act === "new-case") newCase();
    else if (act === "save-report") { const el = lastAnswer(); if (el) openCase(el); }
    else if (act === "exit") { abort?.abort(); await invoke("exit_app"); }
    else if (act === "model" && st) {
      const q = bestQuant(st.options, st.loaded, st.total_gb, st.free_gb, arg as Family, st.sel_quant || "8bit"); if (!q) return;
      const c = choiceState(st.options, st.loaded, st.total_gb, st.free_gb, arg as Family, q);
      if (c.action === "use") await invoke("set_active_model", { model: arg }); else await invoke("load_model", { model: arg, quant: q });
    }
    else if (act === "quant" && st) {
      const m = (st.active || st.sel_model || st.loaded[0]?.model || "4b") as Family; const c = choiceState(st.options, st.loaded, st.total_gb, st.free_gb, m, arg as Quant);
      if (c.action === "load") await invoke("load_model", { model: m, quant: arg });
    }
    else if (act === "unload") await invoke("unload_model", { model: arg === "all" ? null : arg });
    else if (act === "compute") { if (arg !== st?.compute) await invoke("set_compute", { compute: arg }); }
    else if (act === "folder") await invoke<boolean>("pick_model_folder");
    else if (act === "check-updates") await showUpdateDialog();
    else if (act === "about") await showAbout();
  } catch (err) { flashWarn(String(err)); }
}

/* ---------------- info dialog, About, updates ---------------- */
function infoDialog(title: string, bodyHtml: string, buttons: { text: string; primary?: boolean; onClick?: () => void }[]) {
  $("info-title").textContent = title; $("info-body").innerHTML = bodyHtml;
  const box = $("info-btns"); box.innerHTML = "";
  for (const b of buttons) { const el = document.createElement("button"); el.className = b.primary ? "primary" : "ghost"; el.textContent = b.text; el.onclick = () => { $("info").hidden = true; b.onClick?.(); }; box.appendChild(el); }
  $("info").hidden = false; (box.lastElementChild as HTMLElement | null)?.focus();
}
document.addEventListener("keydown", (e) => { if (e.key === "Escape" && !$("info").hidden) $("info").hidden = true; });
async function showAbout() {
  let v = st?.version ?? "", plat = st?.platform ?? "";
  try { const i = await invoke<{ version: string; platform: string; repo: string }>("app_info"); v = i.version; plat = i.platform; } catch { /* keep the status values */ }
  infoDialog("About Clinora", `<div class="about-row"><span>Version</span><span>${esc(v)}</span></div><div class="about-row"><span>Platform</span><span>${esc(plat === "windows" ? "Windows" : plat === "linux" ? "Linux" : plat)}</span></div>
    <div class="about-row"><span>Model</span><span>${esc(st && st.family ? `${st.family} ${st.quant} (${st.compute.toUpperCase()})` : "not loaded")}</span></div>
    <p>Clinora is an offline clinical assistant built on Google's MedGemma. All analysis runs on this computer; no patient data leaves it.</p>
    <p class="muted">Decision support only. A qualified clinician must verify every finding. Not for direct diagnosis. The only network request the app can make is the optional update check against this project's GitHub releases (it sends no patient or personal data; set "check_updates": false in config.json to switch the automatic check off).</p>`, [{ text: "Close", primary: true }]);
}
function updateBody(u: UpdateInfo) {
  return `<p><b>Version ${esc(u.latest)}</b> is available (you have ${esc(u.current)}).</p>${u.asset ? `<p class="muted">Recommended file for this computer: <code>${esc(u.asset)}</code></p>` : ""}${u.notes.trim() ? `<div class="notes">${esc(u.notes.trim())}</div>` : ""}
    <p class="muted">The download page also has the checksums and signatures. Close Clinora before installing.</p>`;
}
async function openRelease(url: string) { try { await invoke("open_release_page", { url }); } catch (e) { flashWarn(String(e)); } }
async function showUpdateDialog() {
  infoDialog("Check for Updates", `<div class="spin"></div><p class="muted">Contacting GitHub…</p>`, [{ text: "Close" }]);
  try {
    const u = await invoke<UpdateInfo>("check_for_updates");
    if (u.available) infoDialog("Update available", updateBody(u), [{ text: "Later" }, { text: "Open download page", primary: true, onClick: () => void openRelease(u.url) }]);
    else infoDialog("Check for Updates", `<p class="ok"><b>Clinora is up to date.</b></p><p class="muted">Installed version ${esc(u.current)}; latest release ${esc(u.latest || u.current)}.</p>`, [{ text: "Close", primary: true }]);
  } catch (e) { infoDialog("Check for Updates", `<p class="red">${esc(String(e))}</p><p class="muted">Updates are optional: Clinora keeps working offline.</p>`, [{ text: "Close", primary: true }]); }
}
function showUpdateBar(u: UpdateInfo) {
  let skipped = ""; try { skipped = localStorage.getItem("mg-update-dismissed") ?? ""; } catch { /* ignore */ }
  if (!u.available || skipped === u.latest) return;
  const bar = $("update"); bar.hidden = false;
  bar.innerHTML = `<span class="grow">🔔 <b>Clinora ${esc(u.latest)}</b> is available (you have ${esc(u.current)}).</span><button class="go" id="up-go">View release</button><button id="up-no" title="Hide this notice for this version">Dismiss</button>`;
  $("up-go").onclick = () => infoDialog("Update available", updateBody(u), [{ text: "Later" }, { text: "Open download page", primary: true, onClick: () => void openRelease(u.url) }]);
  $("up-no").onclick = () => { bar.hidden = true; try { localStorage.setItem("mg-update-dismissed", u.latest); } catch { /* ignore */ } };
}

$("mem").onchange = (e) => { void invoke("set_memory_mode", { minutes: Number((e.target as HTMLSelectElement).value) }); };
/** Reload the model after an idle unload and wait until it is ready (or failed). */
function wake(): Promise<boolean> {
  return new Promise((res) => { waiters.push(res); void invoke("wake"); });
}
async function pickFolder() {
  try { await invoke<boolean>("pick_model_folder"); }                      // Rust validates + persists + restarts backend
  catch (e) { const el = document.getElementById("gate-err"); if (el) el.textContent = String(e); }
}
let timer = 0;
function startTimer() {
  clearInterval(timer); const t0 = Date.now();
  timer = window.setInterval(() => { const e = document.getElementById("elapsed"); if (!e) return clearInterval(timer); e.textContent = `Elapsed: ${Math.floor((Date.now() - t0) / 1000)} s`; }, 1000);
}

/* ---------------- attachments ---------------- */
function renderChips() {
  const box = $("chips"); box.innerHTML = "";
  for (const a of atts) {
    const d = document.createElement("div"); d.className = "chip";
    d.innerHTML = `<button class="rm" title="Remove">✕</button>${a.thumb ? `<img src="${a.thumb}" alt="">` : `<div class="ico">📄</div>`}<div><span>${esc(a.name)}</span><small class="${a.warn ? "err" : ""}">${esc(a.warn || a.label)}</small>${a.kind === "image" && a.images.length ? `<button class="rad${a.radiology ? " on" : ""}" title="Radiology images get the full structured report (Findings / Impression / Recommendations). Click if the guess is wrong." aria-pressed="${a.radiology}">${a.radiology ? "Radiology ✓" : "Not radiology"}</button>` : ""}</div>`;
    d.querySelector<HTMLButtonElement>("button.rm")!.onclick = () => { atts = atts.filter((x) => x.id !== a.id); renderChips(); };
    const rad = d.querySelector<HTMLButtonElement>("button.rad"); if (rad) rad.onclick = () => { a.radiology = !a.radiology; renderChips(); };
    box.appendChild(d);
  }
  if (pending) { const d = document.createElement("div"); d.className = "chip busy"; d.innerHTML = `<div class="ico">⏳</div><span>Reading ${pending} file(s)…</span>`; box.appendChild(d); }
  updateSend();
}
async function addFiles(files: File[]) {
  pending += files.length; renderChips();
  for (const f of files) { const a = await processFile(f); pending--; if (a.images.length || a.text) atts.push(a); else { a.thumb = ""; atts.push(a); } renderChips(); }
}

/* ---------------- + menu, file picker, camera ---------------- */
const menu = $("menu");
$("plus").onclick = (e) => { e.stopPropagation(); menu.hidden = !menu.hidden; };
document.addEventListener("click", () => (menu.hidden = true));
$("m-file").onclick = () => $<HTMLInputElement>("file").click();
$<HTMLInputElement>("file").onchange = (e) => { const i = e.target as HTMLInputElement; addFiles([...(i.files ?? [])]); i.value = ""; };
document.addEventListener("paste", (e) => { const f = [...(e.clipboardData?.files ?? [])]; if (f.length) addFiles(f); });
window.addEventListener("dragover", (e) => e.preventDefault());
window.addEventListener("drop", (e) => { e.preventDefault(); addFiles([...(e.dataTransfer?.files ?? [])]); });

const cam = new CameraSession({
  show: () => { $("cam").hidden = false; },
  hide: () => { $("cam").hidden = true; },
  setError: (m) => { $("cam-err").textContent = m; },
  setCaptureEnabled: (on) => { $<HTMLButtonElement>("cam-shot").disabled = !on; },
  showStream: (s) => { $<HTMLVideoElement>("video").srcObject = s; },
  get video() { return $<HTMLVideoElement>("video"); },
});
// Read-only diagnostics for support and for tools/doctor.mjs (read over the debug port): camera session state + backend status. No images, no patient data.
Object.defineProperty(window, "__mgDiagnostics", {
  value: () => ({ camera: cam.diagnose(), backend: st ? { state: st.state, model: st.model_file, quant: st.quant, family: st.family, compute: st.compute, multimodal: st.multimodal, note: st.note } : null }),
  enumerable: false,
});
$("m-cam").onclick = () => { void cam.open(); };       // constraint ladder, readiness gating, disconnect handling: see src/camera.ts
$("cam-cancel").onclick = () => cam.close();
document.addEventListener("keydown", (e) => { if (e.key === "Escape" && cam.visible) cam.close(); });
$("cam-shot").onclick = () => {
  const v = $<HTMLVideoElement>("video"); if (!v.videoWidth) return;
  const c = document.createElement("canvas"); c.width = v.videoWidth; c.height = v.videoHeight;
  c.getContext("2d")!.drawImage(v, 0, 0);
  c.toBlob((b) => { if (b) addFiles([new File([b], `camera-${new Date().toISOString().replace(/[:.]/g, "-")}.jpg`, { type: "image/jpeg" })]); cam.close(); }, "image/jpeg", 0.92);
};

/* ---------------- chat ---------------- */
const input = $<HTMLTextAreaElement>("input"); const sendBtn = $<HTMLButtonElement>("send");
function updateSend() { buildMenus(); sendBtn.disabled = !busy && ((st?.state !== "ready" && st?.state !== "idle") || pending > 0 || (!input.value.trim() && !atts.some((a) => a.images.length || a.text))); sendBtn.textContent = busy ? "■" : "➤"; }
input.addEventListener("input", () => { input.style.height = "auto"; input.style.height = Math.min(input.scrollHeight, 180) + "px"; updateSend(); });
// Enter that commits an IME composition (Urdu, Chinese, Japanese ...) is not "send"
input.addEventListener("keydown", (e) => { if (e.key === "Enter" && !e.shiftKey && !e.isComposing) { e.preventDefault(); send(); } });
sendBtn.onclick = () => (busy ? abort?.abort() : send());

function addMsg(role: "user" | "assistant", html: string): HTMLElement {
  $("empty")?.remove();
  const m = document.createElement("div"); m.className = `msg ${role}`;
  m.innerHTML = `${role === "assistant" ? `<div class="avatar" aria-hidden="true">+</div>` : ""}<div class="bubble">${html}</div>`;
  $("messages").appendChild(m); $("messages").scrollTop = 1e9; return m.querySelector(".bubble") as HTMLElement;
}

/** Findings / Impression / Recommendations as clinical cards when the answer is structured, plain markdown otherwise. */
function renderAnswer(el: HTMLElement, text: string, mode: AnswerMode) {
  // Output rules: report cards ONLY when a radiology image was attached (mode "report"); text-only / documents-only / text + documents is always a normal answer
  if (mode !== "report" || !isStructured(text)) { el.innerHTML = md(text); return; }
  const s = parseSections(text);
  const card = (cls: string, title: string, body: string) => (body.trim() ? `<section class="sec ${cls}"><h3>${title}</h3>${md(body)}</section>` : "");
  el.innerHTML = (s.summary.trim() ? md(s.summary) : "") + card("find", "Findings", s.findings) + card("imp", "Impression", s.impression) + card("rec", "Recommendations", s.recommendations);
}
const answers = new Map<HTMLElement, { question: string; answer: string; files: ReportFile[]; model: string; mode: AnswerMode }>();

async function send() {
  if (!st || busy || (st.state !== "ready" && st.state !== "idle")) return;
  const text = input.value.trim(); const sent = atts; if (!text && !sent.length) return;
  if (sent.some((a) => !a.images.length && !a.text)) { addMsg("assistant", `<span class="err">Some attachments could not be read (see the red notes on the chips). Remove them or fix the files and try again.</span>`); return; }
  const nImg = sent.reduce((n, a) => n + a.images.length, 0);
  if (nImg > 8) { addMsg("assistant", `<span class="err">Too many images (${nImg}). Please send at most 8 images / scanned pages per message.</span>`); return; }
  if (st.state === "idle") {                                   // model was unloaded to free RAM: bring it back
    const note = addMsg("assistant", `<span class="muted">Reloading the model from disk…</span>`);
    busy = true; updateSend();
    const ok = await wake(); busy = false; updateSend();
    if (!ok) { note.innerHTML = `<span class="err">The model could not be reloaded. See the message on screen.</span>`; return; }
    note.parentElement?.remove();
  }
  if (!st!.multimodal && nImg) { addMsg("assistant", `<span class="err">The loaded model is text-only, so images / scanned pages cannot be analysed. Add the matching mmproj file to the model folder, or remove the images.</span>`); return; }
  const mode = answerMode(sent);
  const thumbs = sent.flatMap((a) => a.images).map((u) => `<img src="${u}" alt="">`).join("");
  const names = sent.filter((a) => !a.images.length).map((a) => `<span class="tag">📄 ${esc(a.name)}</span>`).join(" ");
  addMsg("user", `${thumbs ? `<div class="thumbs">${thumbs}</div>` : ""}${names}${names ? "<br>" : ""}${esc(text)}`);
  input.value = ""; input.style.height = "auto"; atts = []; renderChips();

  const epoch = caseEpoch;
  const out = addMsg("assistant", `<span class="muted">Analysing… (large images/PDFs can take a while on CPU)</span>`);
  const msgs = buildMessages(history, text, sent, st!.ctx, mode);
  let acc = ""; let speed = ""; let nTok = 0; let tFirst = 0; busy = true; abort = new AbortController(); updateSend();
  try {
    await streamChat(msgs, (d) => { acc += d; nTok++; if (!tFirst) tFirst = performance.now(); const dt = (performance.now() - tFirst) / 1000; if (dt > 1.5) $("live").textContent = `⚡ ${(nTok / dt).toFixed(2)} tok/s (live)`; renderAnswer(out, acc, mode); $("messages").scrollTop = 1e9; }, abort.signal,
      (t) => { speed = `⚡ ${t.tps.toFixed(2)} tok/s measured · ${t.tokens} tokens`; });
  } catch (e) {
    if ((e as Error).name !== "AbortError") out.innerHTML += `<p class="err">${esc(String(e instanceof Error ? e.message : e))}</p>`;
  } finally {
    busy = false; abort = null; updateSend(); $("live").textContent = "";
    if (epoch !== caseEpoch) return;                      // "New case" was pressed meanwhile: this exchange belongs to the PREVIOUS patient and must not enter the new case
    const doc = sent.filter((a) => a.text).map((a) => `[file: ${a.name}]`).join(" ");
    history.push({ role: "user", text: `${text} ${doc}`.trim() }, { role: "assistant", text: acc });
    if (acc.trim()) {
      const files: ReportFile[] = sent.map((a) => ({ name: a.name, kind: a.label, images: a.images }));
      const model = st ? `${st.family} ${st.quant}${st.multimodal ? "" : " (text-only)"}` : "MedGemma";
      answers.set(out, { question: text, answer: acc, files, model, mode }); buildMenus();
      const bar = document.createElement("div"); bar.className = "actions";
      bar.innerHTML = `<button>📄 Download report (PDF)</button><button class="copy">Copy</button>${speed ? `<span class="speed">${esc(speed)}</span>` : ""}`;
      const [bReport, bCopy] = bar.querySelectorAll("button");
      bReport.onclick = () => openCase(out);
      bCopy.onclick = async () => {
        try { await navigator.clipboard.writeText(acc); } catch { const t = document.createElement("textarea"); t.value = acc; document.body.appendChild(t); t.select(); document.execCommand("copy"); t.remove(); }
        bCopy.textContent = "Copied"; setTimeout(() => (bCopy.textContent = "Copy"), 1500);
      };
      out.appendChild(bar);
    }
  }
}

/* ---------------- report dialog ---------------- */
let reportFor: HTMLElement | null = null;
function openCase(el: HTMLElement) { reportFor = el; $("case-msg").textContent = ""; $("case").hidden = false; $<HTMLInputElement>("c-name").focus(); }
$("case-cancel").onclick = () => ($("case").hidden = true);
$("case-save").onclick = async () => {
  const rec = reportFor && answers.get(reportFor); if (!rec) return;
  const msg = $("case-msg"); msg.className = "muted"; msg.textContent = "Building PDF…";
  try {
    const b64 = await buildReportPdf({
      caseInfo: { patientName: $<HTMLInputElement>("c-name").value, patientId: $<HTMLInputElement>("c-id").value, ageSex: $<HTMLInputElement>("c-age").value,
        clinician: $<HTMLInputElement>("c-doc").value, notes: $<HTMLTextAreaElement>("c-notes").value },
      question: rec.question, answer: rec.answer, files: rec.files, model: rec.model, when: new Date(), mode: rec.mode,
    });
    const stamp = new Date().toISOString().slice(0, 16).replace(/[-:T]/g, "");
    const saved = await invoke<string | null>("save_report", { filename: `MedicalReport_${stamp}.pdf`, dataB64: b64 });
    if (saved) { msg.className = "ok"; msg.textContent = `Saved: ${saved}`; setTimeout(() => ($("case").hidden = true), 1400); } else msg.textContent = "";
  } catch (e) { msg.className = "red"; msg.textContent = `Could not create the report: ${e instanceof Error ? e.message : e}`; }
};

/* ---------------- boot ---------------- */
/* ---------------- starters, new case, theme, lightbox ---------------- */
const emptyHTML = $("empty").outerHTML;
$("messages").addEventListener("click", (e) => {
  const t = e.target as HTMLElement;
  const st = t.closest<HTMLElement>(".starter");
  if (st) { input.value = st.dataset.prompt ?? ""; input.dispatchEvent(new Event("input")); input.focus(); return; }
  if (t instanceof HTMLImageElement && t.closest(".thumbs")) { ($("lightbox-img") as HTMLImageElement).src = t.src; $("lightbox").hidden = false; }
});
$("lightbox").onclick = () => ($("lightbox").hidden = true);
let caseEpoch = 0;                                         // incremented by "New case"; an answer still streaming from the old case is discarded
function newCase() {
  caseEpoch++; abort?.abort(); history.length = 0; atts = []; renderChips(); answers.clear();
  $("messages").innerHTML = emptyHTML; $("live").textContent = ""; input.value = ""; input.style.height = "auto"; updateSend(); buildMenus();
}
function applyTheme(t: string | null) { if (t) document.documentElement.dataset.theme = t; else delete document.documentElement.dataset.theme; }
try { applyTheme(localStorage.getItem("mg-theme")); } catch { /* storage unavailable: follow the system theme */ }
$("theme").onclick = () => {
  const dark = document.documentElement.dataset.theme ? document.documentElement.dataset.theme === "dark" : matchMedia("(prefers-color-scheme: dark)").matches;
  const next = dark ? "light" : "dark"; applyTheme(next);
  try { localStorage.setItem("mg-theme", next); } catch { /* ignore */ }
};

await listen<Status>("status", (e) => render(e.payload));
await listen<UpdateInfo>("update", (e) => showUpdateBar(e.payload));
render(await invoke<Status>("get_status"));   // state may already have been published before the UI loaded
renderChips();
