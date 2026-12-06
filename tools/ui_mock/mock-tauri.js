/* TEST-ONLY mock of the Tauri IPC layer so the built UI can run in a normal browser (Firefox in CI).
   It reproduces the contract the real shell exposes: commands, the 'status' event and Channel streaming. Scenario: ?scenario=relink|ready */
(() => {
  const cbs = {}; let nid = 1; const handlers = {}; let cancel = false;
  const scenario = new URLSearchParams(location.search).get("scenario") || "ready";
  const q = new URLSearchParams(location.search);
  const RAM = Number(q.get("ram") || 64);                       // installed memory of the pretend computer
  const CPU_OK = q.get("cpu") !== "0", GPU_OK = q.get("gpu") !== "0";
  const ANSWER_PLAIN = "A fasting glucose of 101 mg/dL is just above the usual upper limit (100 mg/dL), so it falls in the *prediabetes* range. One value is not a diagnosis: repeat the test and check HbA1c.\n\n- Recheck fasting glucose on another day\n- Ask about diet, weight and family history";
  const emit = (name, payload) => (handlers[name] || []).forEach((h) => cbs[h]?.({ event: name, id: 1, payload }));
  const FREE = q.get("free") === null ? RAM : Number(q.get("free"));       // free RAM of the pretend computer (default: all of it)
  const SECOND = { "4b8bit": 12, "4b16bit": 16, "27b8bit": 48, "27b16bit": 64 };
  const REQ = { "4b8bit": 12, "4b16bit": 24, "27b8bit": 64, "27b16bit": 96 };
  const ONLY = "Only medgemma 27 or 4 Billion multimodal in 8 or 16 bit loaded or connected to this app, not other model.";
  const present = new Set((q.get("present") || "4b8bit,4b16bit,27b8bit,27b16bit").split(","));
  const FOREIGN = q.get("foreign") === "1" ? ["llama-3-8b-Q8_0.gguf"] : [];
  const QL = { "8bit": "8-bit", "16bit": "16-bit" }, FL = (m) => `MedGemma ${m.toUpperCase()}`;
  const options = () => ["4b8bit", "4b16bit", "27b8bit", "27b16bit"].map((k) => { const m = k.startsWith("4b") ? "4b" : "27b", qn = k.slice(m.length);
    return { model: m, quant: qn, label: `${FL(m)} ${QL[qn]}`, required_gb: REQ[k], memory_ok: RAM >= REQ[k], installed: present.has(k), file: present.has(k) ? `medgemma-${m}-it-${qn === "8bit" ? "Q8_0" : "F16"}.gguf` : "", multimodal: true }; });
  // ---- a small model of the shell's rules (the REAL rules are in src-tauri/src/main.rs + mg-core; the UI must offer exactly these)
  let compute = "cpu", slots = [], active = "", phase = null, loadErr = null, seq = 0, idle_minutes = 5, booting = false;
  const sumReq = (list) => list.reduce((a, l) => a + REQ[l.model + l.quant], 0);
  const need = () => ({ ok: true });
  const compose = () => {
    const act = slots.find((x) => x.model === active); const loading = slots.find((x) => x.state === "loading");
    const w = []; if (compute === "cpu" && !CPU_OK) w.push("CPU is not available in Current System"); if (compute === "gpu" && !GPU_OK) w.push("GPU is not available in Current System");
    if (FOREIGN.length) w.push(ONLY); if (loadErr && slots.length) w.push(loadErr);
    let state, message = "";
    if (phase && phase.kind === "folder") { state = "need_model_folder"; message = phase.msg; }
    else if (loading) { state = "loading"; message = "Loading " + FL(loading.model) + " (mock)..."; }
    else if (act) { state = act.state === "ready" ? "ready" : "idle"; }
    else if (phase && phase.kind === "blocked") { state = "blocked"; message = phase.msg; }
    else if (loadErr) { state = "error"; message = loadErr; }
    else state = "need_model_selection";
    return { state, message, model_dir: phase && phase.dir || "D:\\models", compute, model: act ? act.file : "", quant: act ? (act.quant === "8bit" ? "Q8_0" : "F16") : "", family: act ? FL(act.model) : "", multimodal: true, ctx: 8192, note: "",
      idle_minutes, model_file: act ? act.file : "", loaded: slots.map((x) => ({ model: x.model, quant: x.quant, label: `${FL(x.model)} ${QL[x.quant]}`, quant_tag: x.quant === "8bit" ? "Q8_0" : "F16", compute: x.compute, state: x.state, multimodal: true, file: x.file })),
      active: act ? act.model : "", sel_model: act ? act.model : "", sel_quant: act ? act.quant : "", total_gb: RAM, free_gb: FREE, cpu_available: CPU_OK, gpu_available: GPU_OK, warnings: w, rejected: FOREIGN, options: options(), platform: "linux", version: "1.1.0", seq: ++seq };
  };
  let status = compose();
  const pub = () => { status = compose(); emit("status", status); };
  const finishLoad = (m, qn, ms = 600) => setTimeout(() => { const sl = slots.find((x) => x.model === m); if (sl) { sl.state = "ready"; pub(); } }, ms);
  const doLoad = (m, qn, makeActive = true) => {
    const k = m + qn; const o = options().find((x) => x.model === m && x.quant === qn);
    const here = slots.find((x) => x.model === m);
    if (here && here.quant !== qn) throw `${FL(m)} is loaded in ${QL[here.quant]}. Unload it first, then load ${QL[qn]}.`;
    if (here) { active = m; if (here.state === "idle") { here.state = "loading"; finishLoad(m, qn); } pub(); return; }
    if (!o || !o.installed) throw `${FL(m)} ${QL[qn]} was not found in the model folder.`;
    if (!o.memory_ok) throw `${o.label} needs at least ${o.required_gb} GB of memory; this computer has ${RAM} GB.`;
    if (slots.some((x) => x.model !== m && x.state !== "idle") && FREE < SECOND[k]) throw `At least ${SECOND[k]} GB free RAM is required to load ${FL(m)} in ${QL[qn]}.`;
    if ((compute === "cpu" && !CPU_OK) || (compute === "gpu" && !GPU_OK)) throw compute === "cpu" ? "CPU is not available in Current System" : "GPU is not available in Current System";
    slots.push({ model: m, quant: qn, state: "loading", compute, file: o.file }); if (makeActive || !active) active = m; loadErr = null; if (phase && phase.kind === "blocked") phase = null; pub(); finishLoad(m, qn);
  };
  const unload = (m) => { slots = m ? slots.filter((x) => x.model !== m) : []; if (!slots.find((x) => x.model === active)) active = (slots[0] || {}).model || ""; loadErr = null; pub(); };
  const startup = () => {
    const wanted = (q.get("loaded") || "").split(",").filter(Boolean);
    const fams = new Set([...present].map((k) => (k.startsWith("4b") ? "4b" : "27b")));
    let list = wanted.map((k) => { const m = k.startsWith("4b") ? "4b" : "27b"; return [m, k.slice(m.length)]; });
    if (!list.length && fams.size === 1) { const k = ["4b8bit", "4b16bit", "27b8bit", "27b16bit"].find((x) => present.has(x)); const m = k.startsWith("4b") ? "4b" : "27b"; list = [[m, k.slice(m.length)]]; }
    for (const [m, qn] of list) { try { doLoad(m, qn, slots.length === 0); } catch (e) { if (!slots.length) phase = { kind: "blocked", msg: String(e) }; else loadErr = String(e); } }
  };
  if (scenario === "relink") { phase = { kind: "folder", dir: "D:\\models-old", msg: "Backend model files not found. The model files in this folder cannot be used - medgemma-27b-it-Q8_0.gguf: mmproj-F16.gguf was made for a model with embedding size 2560, but this model has 5376: use the matching mmproj (27B: 5376, 4B: 2560)" }; status = compose(); }
  else { startup(); status = compose(); setTimeout(() => { for (const x of slots) if (x.state === "loading") x.state = "ready"; status = compose(); }, 0); }
  window.__idle = () => { for (const x of slots) if (x.state === "ready") x.state = "idle"; pub(); };
  window.__slots = () => JSON.parse(JSON.stringify(slots));
  const ANSWER = "## Findings\n- Right breast, upper outer quadrant: 12 mm irregular, spiculated mass with associated architectural distortion.\n- Scattered fibroglandular density (BI-RADS category B). No suspicious microcalcifications.\n- Left breast: no mass, asymmetry or skin thickening.\n\n## Impression\n1. Suspicious right breast mass - **BI-RADS 4C**; malignancy cannot be excluded.\n2. Left breast: negative (BI-RADS 1).\n\n## Recommendations\n- Image-guided core needle biopsy of the right breast mass.\n- Targeted ultrasound correlation and axillary assessment.\n- Multidisciplinary review once pathology is available.";
  const UPDATE = { available: true, current: "1.1.0", latest: "1.2.0", url: "https://github.com/NoumanAsghar3000/Clinora-Desktop/releases/tag/v1.2.0", notes: "Faster PDF reading.\nBug fixes.", asset: "Clinora_1.2.0_amd64.deb" };
  window.__saved = null; window.__calls = []; window.__args = [];
  if (q.get("update") === "bar") setTimeout(() => emit("update", UPDATE), 1200);
  window.__emit = emit; window.__base = () => status;   // lets a test deliver status events by hand (e.g. out of order)

  window.__TAURI_INTERNALS__ = {
    transformCallback(cb) { const id = nid++; cbs[id] = cb; return id; },
    unregisterCallback(id) { delete cbs[id]; },
    convertFileSrc: (p) => p,
    async invoke(cmd, args = {}) {
      window.__calls.push(cmd); window.__args.push({ cmd, args });
      switch (cmd) {
        case "plugin:event|listen": (handlers[args.event] ||= []).push(args.handler); return 1;
        case "plugin:event|unlisten": return null;
        case "get_status": return status;
        case "refresh_status": pub(); return null;
        case "set_memory_mode": idle_minutes = args.minutes; pub(); return null;
        case "retry": phase = null; slots = []; active = ""; startup(); pub(); return null;
        case "wake": { const a = slots.find((x) => x.model === active); if (a && a.state === "idle") { a.state = "loading"; pub(); finishLoad(a.model, a.quant); } return null; }
        case "set_compute": { if (args.compute === "cpu" && !CPU_OK) throw "CPU is not available in Current System"; if (args.compute === "gpu" && !GPU_OK) throw "GPU is not available in Current System"; compute = args.compute; pub(); return null; }
        case "load_model": {
          if (!["4b", "27b"].includes(args.model) || !["8bit", "16bit"].includes(args.quant)) throw "Unknown model or precision.";
          doLoad(args.model, args.quant, true); return null;
        }
        case "unload_model": unload(args.model && args.model !== "all" ? args.model : null); return null;
        case "set_active_model": { const sl = slots.find((x) => x.model === args.model); if (!sl) throw `${FL(args.model)} is not loaded. Load it first.`; active = args.model; if (sl.state === "idle") { sl.state = "loading"; finishLoad(sl.model, sl.quant); } pub(); return null; }
        case "pick_model_folder": { if (q.get("pick") === "foreign") throw ONLY; phase = null; slots = []; active = ""; startup(); pub(); return true; }
        case "exit_app": window.__exited = true; return null;
        case "app_info": return { name: "Clinora", version: "1.1.0", platform: "linux", repo: "NoumanAsghar3000/Clinora-Desktop", check_updates: true };
        case "check_for_updates": { if (q.get("update") === "err") throw "Could not reach GitHub (no internet connection?)."; return q.get("update") === "none" ? { available: false, current: "1.1.0", latest: "1.1.0", url: "", notes: "", asset: "" } : UPDATE; }
        case "open_release_page": window.__opened = args.url; return null;
        case "chat_cancel": cancel = true; return null;
        case "save_report": window.__saved = { filename: args.filename, bytes: Math.round((args.dataB64.length * 3) / 4), head: atob(args.dataB64.slice(0, 12)) }; return "C:\\Reports\\" + args.filename;
        case "chat_stream": {
          // a test can plug a REAL engine in behind the real UI: window.__chatHook(body, emit) streams the server's SSE payloads through emit();
          // if it throws, the page sees exactly what it sees when the shell returns an error string
          if (window.__chatHook) { const ch0 = args.onEvent; let n = 0; await window.__chatHook(args.body, (message) => cbs[ch0.id]({ index: n++, message })); cbs[ch0.id]({ index: n, end: true }); return null; }
          cancel = false; const ch = args.onEvent; let i = 0;
          const sysPrompt = String(JSON.parse(args.body).messages[0].content); const plainMode = sysPrompt.includes("do NOT write a medical report");
          window.__lastSystem = sysPrompt; window.__lastBody = args.body;
          // __forceStructured: a model that IGNORES the plain-mode prompt and writes a report anyway - the UI must still show a normal answer
          const parts = (plainMode && !window.__forceStructured ? ANSWER_PLAIN : ANSWER).match(/.{1,4}/gs);
          await new Promise((resolve) => {
            const tick = () => {
              if (cancel || i >= parts.length) {
                if (!cancel) {
                  cbs[ch.id]({ index: i++, message: JSON.stringify({ choices: [{ delta: {}, finish_reason: "stop" }], timings: { predicted_per_second: 2.31, predicted_n: parts.length, prompt_per_second: 41.2 } }) });
                  cbs[ch.id]({ index: i++, message: "[DONE]" });
                }
                cbs[ch.id]({ index: i, end: true }); return resolve();
              }
              cbs[ch.id]({ index: i, message: JSON.stringify({ choices: [{ delta: { content: parts[i] } }] }) }); i++; setTimeout(tick, 30);
            }; tick();
          });
          return null;
        }
        default: throw new Error("mock: unhandled command " + cmd);
      }
    },
  };
})();
