/* TEST-ONLY mock of the Tauri IPC layer so the built UI can run in a normal browser (Firefox in CI).
   It reproduces the contract the real shell exposes: commands, the 'status' event and Channel streaming. Scenario: ?scenario=relink|ready */
(() => {
  const cbs = {}; let nid = 1; const handlers = {}; let cancel = false;
  const scenario = new URLSearchParams(location.search).get("scenario") || "ready";
  const q = new URLSearchParams(location.search);
  const RAM = Number(q.get("ram") || 64);                       // installed memory of the pretend computer
  const CPU_OK = q.get("cpu") !== "0", GPU_OK = q.get("gpu") !== "0";
  const ANSWER_PLAIN = "A fasting glucose of 101 mg/dL is just above the usual upper limit (100 mg/dL), so it falls in the *prediabetes* range. One value is not a diagnosis: repeat the test and check HbA1c.\n\n- Recheck fasting glucose on another day\n- Ask about diet, weight and family history";
  const REQ = { "4b8bit": 12, "4b16bit": 24, "27b8bit": 64, "27b16bit": 96 };
  const present = new Set((q.get("present") || "4b8bit,4b16bit,27b8bit,27b16bit").split(","));
  const options = () => ["4b8bit", "4b16bit", "27b8bit", "27b16bit"].map((k) => { const m = k.startsWith("4b") ? "4b" : "27b", qn = k.slice(m.length);
    return { model: m, quant: qn, label: `MedGemma ${m.toUpperCase()} ${qn === "8bit" ? "8-bit" : "16-bit"}`, required_gb: REQ[k], memory_ok: RAM >= REQ[k], installed: present.has(k), file: present.has(k) ? `medgemma-${m}-it-${qn === "8bit" ? "Q8_0" : "F16"}.gguf` : "", multimodal: true }; });
  const warningsFor = (st) => { const w = []; const o = options().find((x) => x.model === st.sel_model && x.quant === st.sel_quant);
    if ((st.compute === "cpu" && !CPU_OK)) w.push("CPU is not available in Current System"); if (st.compute === "gpu" && !GPU_OK) w.push("GPU is not available in Current System");
    if (o && !o.memory_ok) w.push(`${o.label} needs at least ${o.required_gb} GB of memory; this computer has ${RAM} GB.`); return w; };
  const label = (m, qn) => `MedGemma ${m.toUpperCase()}`; void label;
  const base = { state: "ready", message: "", model_dir: "D:\\models", compute: "cpu", model: "Q8_0", quant: "Q8_0", family: "MedGemma 4B", multimodal: true,
    ctx: 8192, note: "", idle_minutes: 5, model_file: "medgemma-4b-it-Q8_0.gguf", sel_model: "4b", sel_quant: "8bit", total_gb: RAM, cpu_available: CPU_OK, gpu_available: GPU_OK,
    warnings: [], options: options(), platform: "linux", version: "1.1.0", seq: 0 };
  let seq = 0;
  const fin = (st) => ({ ...st, total_gb: RAM, cpu_available: CPU_OK, gpu_available: GPU_OK, options: options(), warnings: warningsFor(st), seq: ++seq });
  let status = fin(scenario === "relink"
    ? { ...base, state: "need_model_folder", model: "", model_file: "", family: "", quant: "", sel_model: "", sel_quant: "", message: "Backend model files not found. The model files in this folder cannot be used - medgemma-27b-it-Q8_0.gguf: mmproj-F16.gguf was made for a model with embedding size 2560, but this model has 5376: use the matching mmproj (27B: 5376, 4B: 2560)", model_dir: "D:\\models-old" }
    : { ...base });
  if (status.warnings.length && scenario !== "relink") status = fin({ ...status, state: "blocked", message: status.warnings[0] });
  const ANSWER = "## Findings\n- Right breast, upper outer quadrant: 12 mm irregular, spiculated mass with associated architectural distortion.\n- Scattered fibroglandular density (BI-RADS category B). No suspicious microcalcifications.\n- Left breast: no mass, asymmetry or skin thickening.\n\n## Impression\n1. Suspicious right breast mass - **BI-RADS 4C**; malignancy cannot be excluded.\n2. Left breast: negative (BI-RADS 1).\n\n## Recommendations\n- Image-guided core needle biopsy of the right breast mass.\n- Targeted ultrasound correlation and axillary assessment.\n- Multidisciplinary review once pathology is available.";
  const emit = (name, payload) => (handlers[name] || []).forEach((h) => cbs[h]?.({ event: name, id: 1, payload }));
  const setStatus = (s) => { status = fin(s); emit("status", status); };
  const load = (patch, ms = 700) => { const next = { ...status, ...patch }; const w = warningsFor(next);
    if (w.length) { setStatus({ ...next, state: "blocked", message: w[0] }); return; }
    setStatus({ ...next, state: "loading", message: "Loading model (mock)..." });
    setTimeout(() => setStatus({ ...status, ...patch, state: "ready", message: "", family: `MedGemma ${next.sel_model.toUpperCase()}`, quant: next.sel_quant === "8bit" ? "Q8_0" : "F16" }), ms); };
  const UPDATE = { available: true, current: "1.1.0", latest: "1.2.0", url: "https://github.com/NoumanAsghar3000/Clinora-Desktop/releases/tag/v1.2.0", notes: "Faster PDF reading.\nBug fixes.", asset: "Clinora_1.2.0_amd64.deb" };
  window.__saved = null; window.__calls = []; window.__args = [];
  if (q.get("update") === "bar") setTimeout(() => emit("update", UPDATE), 1200);
  window.__emit = emit; window.__base = base;   // lets a test deliver status events by hand (e.g. out of order)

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
        case "set_memory_mode": status = fin({ ...status, idle_minutes: args.minutes }); emit("status", status); return null;
        case "retry": load({}); return null;
        case "set_compute": { if (args.compute === "cpu" && !CPU_OK) throw "CPU is not available in Current System"; if (args.compute === "gpu" && !GPU_OK) throw "GPU is not available in Current System"; load({ compute: args.compute }); return null; }
        case "select_model": {
          const o = options().find((x) => x.model === args.model && x.quant === args.quant);
          if (!o) throw "Unknown model or precision."; if (!o.memory_ok) throw `${o.label} needs at least ${o.required_gb} GB of memory; this computer has ${RAM} GB.`;
          if (!o.installed) throw `${o.label} was not found in the model folder.`;
          load({ sel_model: args.model, sel_quant: args.quant }); return null;
        }
        case "pick_model_folder": load({ model_dir: "D:\\models", state: "ready" }); return true;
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
