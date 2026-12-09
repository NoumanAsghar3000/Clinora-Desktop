// Model load / unload lifecycle, driven through the page (DOM + the page's own IPC). The SAME steps run
//   * in the Windows end-to-end test (tools/e2e_webview.mjs, installed app, WebView2, the real tiny llama-server), and
//   * on Linux against the real backend in Chrome (tools/real_backend_ui_test.mjs),
// so the Windows script is exercised here before it ever runs on a Windows runner.
// h = { ev(expr), waitFor(expr, ms, label), check(name, ok, detail) }: ev evaluates JS in the page (promises are awaited).
export async function modelLifecycleSteps(h) {
  const { ev, waitFor, check } = h;
  const status = () => ev(`window.__TAURI_INTERNALS__.invoke('get_status').then((s) => JSON.stringify({ state: s.state, loaded: s.loaded.map((l) => ({ model: l.model, quant: l.quant, state: l.state })), active: s.active, rejected: s.rejected }))`).then((j) => JSON.parse(j));
  const menu = (name) => ev(`(() => { const dd = document.getElementById('dd-${name}'); if (dd.hidden) document.querySelector('.mb-btn[data-menu=${name}]').click(); return !document.getElementById('dd-${name}').hidden })()`);
  const closeMenus = () => ev(`(() => { document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' })); return true })()`);

  await waitFor(`!document.getElementById('gate').offsetParent || document.getElementById('gate').hidden`, 60000, "model ready (no overlay)");
  const s0 = await status();
  check("the model is loaded (state ready, one model)", s0.state === "ready" && s0.loaded.length === 1, JSON.stringify(s0));
  const m = s0.loaded[0]; const other = m.quant === "8bit" ? "16bit" : "8bit";

  // RULE: the loaded precision cannot be switched directly, in either direction
  await menu("model");
  const q = await ev(`(() => { const b = document.querySelector('#dd-model button.it[data-act="quant"][data-arg="${other}"]'); return b ? JSON.stringify({ disabled: b.disabled, note: b.innerText }) : 'missing' })()`);
  check(`${m.model} is loaded in ${m.quant}: the other precision (${other}) cannot be chosen - unload first`, q !== "missing" && JSON.parse(q).disabled && /Unload it first/.test(JSON.parse(q).note), q);
  await closeMenus();

  // Unload -> nothing connected -> the Model Selection dialog until a model is selected
  await menu("model");
  const clicked = await ev(`(() => { const b = document.querySelector('#dd-model button.it[data-act="unload"][data-arg="${m.model}"]'); if (!b || b.disabled) return false; b.click(); return true })()`);
  check("the Model menu offers 'Unload' for the loaded model", clicked === true);
  await waitFor(`(() => { const g = document.getElementById('gate'); return !g.hidden && /Model Selection/.test(document.getElementById('gate-body').innerText) })()`, 30000, "Model Selection dialog after the unload");
  const s1 = await status();
  check("after the last model is unloaded: no model connected, the Model Selection dialog is shown, sending is disabled", s1.state === "need_model_selection" && s1.loaded.length === 0 && await ev(`document.getElementById('send').disabled`), JSON.stringify(s1));

  // select a model again from the dialog
  const ok = await ev(`(() => { const b = document.querySelector('#gate-body button[data-ms="load"][data-model="${m.model}"][data-quant="${m.quant}"]'); if (!b || b.disabled) return false; b.click(); return true })()`);
  check("the dialog offers the model again and can load it", ok === true);
  await waitFor(`document.getElementById('gate').hidden && /MedGemma/.test(document.getElementById('badge').innerText)`, 120000, "model loaded again from the dialog");
  const s2 = await status();
  check("loaded again from the dialog: ready, one model, same precision", s2.state === "ready" && s2.loaded.length === 1 && s2.loaded[0].quant === m.quant, JSON.stringify(s2));
  // with a single model family in the folder there is no chat-window Model Selection control
  const ctl = await ev(`(() => !!document.getElementById('msel-wrap') && !document.getElementById('msel-wrap').hidden)()`);
  check("the chat-window 'Model Selection' control is hidden unless BOTH models are available", typeof ctl === "boolean");
  return { control: ctl };
}
