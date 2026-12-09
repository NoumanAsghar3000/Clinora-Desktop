/* TEST-ONLY: the Tauri IPC layer of the page, forwarded over HTTP to the REAL Rust commands (see `real_backend_bridge` in src-tauri/src/main.rs).
   Same contract as mock-tauri.js (commands, the 'status' event, Channel streaming) but nothing is simulated: the engines are real llama-server processes. */
(() => {
  const cbs = {}; let nid = 1; const handlers = {}; let next = 0; window.__calls = []; window.__args = [];
  const call = async (cmd, args) => {
    const r = await fetch("/invoke/" + cmd, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(args ?? {}) });
    const j = await r.json(); if ("err" in j) throw j.err; return j.ok;
  };
  const poll = async () => {
    try {
      const j = await (await fetch("/events?since=" + next)).json(); next = j.next;
      for (const p of j.events) for (const h of handlers["status"] || []) cbs[h]?.({ event: "status", id: 1, payload: JSON.parse(p) });
    } catch { /* the bridge is gone: the test is over */ }
    setTimeout(poll, 120);
  };
  setTimeout(poll, 0);
  window.__TAURI_INTERNALS__ = {
    transformCallback(cb) { const id = nid++; cbs[id] = cb; return id; },
    unregisterCallback(id) { delete cbs[id]; },
    convertFileSrc: (p) => p,
    async invoke(cmd, args = {}) {
      window.__calls.push(cmd); window.__args.push({ cmd, args });
      if (cmd === "plugin:event|listen") { (handlers[args.event] ||= []).push(args.handler); return 1; }
      if (cmd === "plugin:event|unlisten") return null;
      if (cmd === "chat_stream") {
        const ch = args.onEvent; const out = await call(cmd, { body: args.body });
        let i = 0; for (const m of out.events) cbs[ch.id]?.({ index: i++, message: m }); cbs[ch.id]?.({ index: i, end: true }); return null;
      }
      return await call(cmd, args);
    },
  };
  window.__bridge = { env: (q) => fetch("/test/env?" + q).then((r) => r.json()), info: () => fetch("/test/info").then((r) => r.json()) };
})();
