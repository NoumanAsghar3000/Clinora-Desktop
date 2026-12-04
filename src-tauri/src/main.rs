#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Native shell. Owns: config, model-folder validation/re-link, lifecycle of the local llama.cpp server,
//! the chat proxy (webview -> Rust -> loopback server), idle unloading ("memory modes") and PDF saving.
//! All hardware/model decisions live in `mg-core` (shared with the installer helper `mg-probe`).
mod update;
use mg_core::{backend, config::Config, guard, hw, http, requirements::*, select::{self, Compute, Family}, GIB};
use serde::Serialize;
use std::{
    path::PathBuf,
    process::Child,
    sync::{atomic::{AtomicBool, AtomicU64, Ordering}, Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{ipc::Channel, AppHandle, Emitter, Manager, RunEvent, State};
use tauri_plugin_dialog::DialogExt;

#[derive(Clone, Serialize, Default)]
struct Status {
    /// need_model_folder | loading | ready | idle | blocked | error
    /// "blocked" = the pick cannot be loaded here (memory requirement, CPU/GPU not available, variant missing): a RED WARNING, the window stays usable
    state: String,
    message: String,
    model_dir: String,
    compute: String,
    model: String,
    quant: String,
    family: String,
    multimodal: bool,
    ctx: u32,
    note: String,
    idle_minutes: u32,
    model_file: String,
    /// the user's current pick ("4b" | "27b", "8bit" | "16bit"); empty until the folder has been read
    sel_model: String,
    sel_quant: String,
    /// installed RAM in GB (what the requirement table is compared with)
    total_gb: u64,
    cpu_available: bool,
    gpu_available: bool,
    /// red warnings for the current pick (memory requirement, "CPU/GPU is not available in Current System")
    warnings: Vec<String>,
    /// the four choices with their requirement / presence, for the Model menu
    options: Vec<backend::OptionInfo>,
    platform: String,
    version: String,
    /// increases with every status change; the UI ignores a status that is older than one it has already shown (events and
    /// get_status answers can arrive out of order, and a stale one must never overwrite a newer state)
    seq: u64,
}

struct Conn { port: u16, token: String }
#[derive(Default)]
struct Inner { child: Option<Child>, status: Status, conn: Option<Conn> }
struct AppState {
    inner: Mutex<Inner>,
    boot_cancel: Mutex<Arc<AtomicBool>>,
    chat_cancel: AtomicBool,
    busy: AtomicBool,
    last_active: Mutex<Instant>,
    /// Hardware as detected at the last (re)load, so a menu action is judged against the same numbers the menu showed.
    machine: Mutex<Option<hw::Hardware>>,
    seq: AtomicU64,
}

/// Where `backend/cpu|vulkan/llama-server[.exe]` live. Windows (and a portable layout): next to the exe. Linux packages: the bundle's resource
/// folder (/usr/lib/<app> for .deb/.rpm, inside the mounted image for an AppImage).
fn engine_root(app: &AppHandle) -> PathBuf {
    let ex = exe_dir();
    if ex.join("backend").is_dir() { return ex; }
    if let Ok(r) = app.path().resource_dir() { if r.join("backend").is_dir() { return r; } }
    ex
}
/// Hardware, with the CI-only memory override (never set for users) so the requirement logic can be exercised on any runner.
fn detect_hw() -> hw::Hardware {
    let mut h = hw::detect();
    if let Some(g) = std::env::var("MG_TEST_MEMORY_GB").ok().and_then(|v| v.parse::<u64>().ok()) { h.total_ram = g * GIB; h.free_ram = h.total_ram; }
    h
}
fn platform() -> &'static str { if cfg!(windows) { "windows" } else { "linux" } }

fn exe_dir() -> PathBuf { std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_default() }
fn user_cfg(app: &AppHandle) -> PathBuf { app.path().app_data_dir().unwrap_or_else(|_| exe_dir()).join("config.json") }
fn load_cfg(app: &AppHandle) -> Config {
    // The user's config (written when the folder is re-linked / a setting is changed) wins over the installer's install.json,
    // unless the installer was run again since: then its new CPU/GPU and model-folder choices apply (see Config::resolve).
    let seed = std::fs::read_to_string(exe_dir().join("install.json")).ok();
    Config::resolve(Config::load(&user_cfg(app)), seed.as_deref())
}
/// Per-session server key. Fails CLOSED: if the OS cannot supply randomness the engine is not started (an ignored error here used to
/// leave an all-zero, guessable key).
fn token() -> Result<String, String> {
    let mut b = [0u8; 32];
    getrandom::getrandom(&mut b).map_err(|e| e.to_string())?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}
/// Plain-text diagnostics next to the engine's own log (backend.log): every status change, and the size and outcome of every chat request.
/// Only states, sizes and error messages go in (never the prompt, attachments or answers), so it holds no patient data. Capped at 2 MB.
fn diag(app: &AppHandle, msg: &str) {
    use std::io::Write;
    let dir = app.path().app_log_dir().unwrap_or_else(|_| exe_dir());
    let _ = std::fs::create_dir_all(&dir);
    let p = dir.join("diagnostics.log");
    if std::fs::metadata(&p).map(|m| m.len() > 2_000_000).unwrap_or(false) { let _ = std::fs::remove_file(&p); }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        let ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        let one_line: String = msg.chars().map(|c| if c.is_control() { ' ' } else { c }).take(400).collect();
        let _ = writeln!(f, "{ms} {one_line}");
    }
}

/// Next status number. Taken while the status lock is held, so the stored status always carries the newest number.
fn next_seq(st: &AppState) -> u64 { st.seq.fetch_add(1, Ordering::SeqCst) + 1 }

fn publish(app: &AppHandle, mut s: Status) {
    let st = app.state::<AppState>();
    { let mut g = st.inner.lock().unwrap(); s.seq = next_seq(&st); g.status = s.clone(); }
    diag(app, &format!("status #{} {} model={} compute={} ctx={} {}", s.seq, s.state, s.model_file, s.compute, s.ctx, s.message));
    let _ = app.emit("status", s);
}

fn touch(app: &AppHandle) { *app.state::<AppState>().last_active.lock().unwrap() = Instant::now(); }

/// Everything the menu and the red warnings need, independent of whether the model can be loaded.
fn base_status(cfg: &Config, hwd: &hw::Hardware, inv: Option<&select::Inventory>, root: &std::path::Path) -> Status {
    let compute = Compute::parse(&cfg.compute);
    let sel = inv.and_then(|i| backend::selected_choice(cfg, i)).or_else(|| match (Family::parse(&cfg.model), Precision::parse(&cfg.quant)) { (Some(f), Some(p)) => Some((f, p)), _ => None });
    let cpu_ok = backend::processor_available(Compute::Cpu, hwd, root);
    let gpu_ok = backend::processor_available(Compute::Gpu, hwd, root);
    let mut warnings = vec![];
    if (compute == Compute::Cpu && !cpu_ok) || (compute == Compute::Gpu && !gpu_ok) { warnings.push(backend::processor_warning(compute).to_string()); }
    if inv.is_some() { if let Some((f, p)) = sel { if let Some(w) = memory_warning(f, p, hwd) { warnings.push(w); } } }
    if compute == Compute::Gpu && gpu_ok {
        if let (Some(i), Some((f, p))) = (inv, sel) { if let Some(plan) = select::find(i, f, p) { if let Some(w) = backend::gpu_memory_warning(&plan, hwd) { warnings.push(w); } } }
    }
    Status {
        model_dir: cfg.model_dir.clone(), compute: cfg.compute.clone(), idle_minutes: cfg.idle_minutes,
        sel_model: sel.map(|x| x.0.id().to_string()).unwrap_or_default(), sel_quant: sel.map(|x| x.1.id().to_string()).unwrap_or_default(),
        total_gb: installed_gb(hwd), cpu_available: cpu_ok, gpu_available: gpu_ok, warnings, options: backend::options(inv, hwd),
        platform: platform().into(), version: env!("CARGO_PKG_VERSION").into(), ..Default::default()
    }
}

/// (Re)start the whole pipeline on a worker thread; the UI never blocks.
fn bootstrap(app: AppHandle, announce: bool) {
    let st = app.state::<AppState>();
    {
        let mut c = st.boot_cancel.lock().unwrap();
        c.store(true, Ordering::SeqCst);
        *c = Arc::new(AtomicBool::new(false));
    }
    // Show "loading" AT ONCE. Until the worker publishes its first status (hardware probe + bandwidth measurement, a second or more),
    // the UI would otherwise show the previous state - at start-up an empty status, which it renders as "The model could not start".
    let (old_child, snapshot) = {
        let mut g = st.inner.lock().unwrap();
        g.conn = None;
        g.status.state = "loading".into();
        g.status.message = "Preparing the model...".into();
        g.status.seq = next_seq(&st);
        (g.child.take(), g.status.clone())
    };
    // At start-up nobody is listening yet (the page asks get_status when it is ready), so nothing is emitted from the setup callback.
    diag(&app, "bootstrap: preparing the model");
    if announce { let _ = app.emit("status", snapshot); }
    // Stop the previous engine OUTSIDE the lock: releasing a mapped 20+ GB model can take seconds and must not block status queries.
    if let Some(mut ch) = old_child { backend::kill(&mut ch); }
    let cancel = st.boot_cancel.lock().unwrap().clone();

    std::thread::spawn(move || {
        // A newer bootstrap supersedes this one: it must not publish anything any more (stale errors / states would overwrite the new run).
        let cancelled = || cancel.load(Ordering::SeqCst);
        let cfg = load_cfg(&app);
        let root = engine_root(&app);
        let hwd = detect_hw();
        let inv = if cfg.model_dir.trim().is_empty() { None } else { select::scan(&cfg.model_path()).ok() };
        let mut s = base_status(&cfg, &hwd, inv.as_ref(), &root);
        *app.state::<AppState>().machine.lock().unwrap() = Some(hwd.clone());
        let prepared = backend::prepare_with(&cfg, &hwd, &root);
        if cancelled() { return; }
        let (plan, compute, note) = match prepared {
            Ok(x) => x,
            Err(backend::Prep::NeedFolder(m)) => { s.state = "need_model_folder".into(); s.message = m; return publish(&app, s); }
            Err(backend::Prep::Blocked(m)) => { s.state = "blocked".into(); s.message = m; return publish(&app, s); }
            Err(backend::Prep::Error(m)) => { s.state = "error".into(); s.message = m; return publish(&app, s); }
        };
        s.state = "loading".into();
        s.model = plan.model.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        s.quant = plan.quant.clone(); s.family = plan.family_label.clone(); s.multimodal = plan.multimodal;
        s.model_file = s.model.clone();
        s.ctx = plan.ctx; s.note = if note.is_empty() { plan.note.clone() } else { note };
        s.compute = if compute == Compute::Gpu { "gpu".into() } else { "cpu".into() };
        s.message = format!("Loading {} ({}). Weights are read lazily from disk - a large model can take a few minutes from a USB drive.", s.family, s.quant);
        publish(&app, s.clone());

        let tok = match token() {
            Ok(t) => t,
            Err(e) => { s.state = "error".into(); s.message = format!("Could not create a secure session key ({e}). The model server was not started."); return publish(&app, s); }
        };
        let log = app.path().app_log_dir().unwrap_or_else(|_| exe_dir()).join("backend.log");
        match backend::start_ready(&plan, compute, &root, &log, &tok, &cancel, Duration::from_secs(30 * 60)) {
            Ok(l) => {
                {
                    let state = app.state::<AppState>();
                    let mut g = state.inner.lock().unwrap();
                    // Checked INSIDE the lock: a newer bootstrap sets `cancel` first and only then takes this lock to collect the child, so either
                    // it sees this child (and stops it) or we see `cancel` here. Otherwise the old engine would be orphaned, holding all its RAM.
                    if cancelled() { drop(g); let mut c = l.child; backend::kill(&mut c); return; }
                    g.child = Some(l.child); g.conn = Some(Conn { port: l.port, token: tok });
                }
                touch(&app);
                s.state = "ready".into(); s.message = String::new();
                publish(&app, s);
            }
            Err(e) => { if e == "cancelled" || cancelled() { return; } s.state = "error".into(); s.message = e; publish(&app, s); }
        }
    });
}

/// Memory modes: unload the model (kill the server) when idle so the RAM goes back to Windows.
fn start_idle_watcher(app: AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(3));
        let st = app.state::<AppState>();
        let mut g = st.inner.lock().unwrap();
        if g.status.state != "ready" || st.busy.load(Ordering::SeqCst) { continue; }
        let mins = g.status.idle_minutes;
        if mins >= 9999 { continue; }
        let limit = if mins == 0 { Duration::from_secs(4) } else { Duration::from_secs(mins as u64 * 60) };
        if st.last_active.lock().unwrap().elapsed() < limit { continue; }
        let child = g.child.take();
        g.conn = None;
        g.status.state = "idle".into();
        g.status.message = "Model unloaded to free memory. It reloads automatically when you send your next message.".into();
        g.status.seq = next_seq(&st);
        let s = g.status.clone(); drop(g);
        let _ = app.emit("status", s);
        if let Some(mut ch) = child { backend::kill(&mut ch); }   // outside the lock: freeing a mapped model can take seconds
    });
}

#[tauri::command]
fn get_status(state: State<AppState>) -> Status { state.inner.lock().unwrap().status.clone() }

#[tauri::command(async)]
fn pick_model_folder(app: AppHandle) -> Result<bool, String> {
    // CI-only hook (never set for users): lets the end-to-end test choose the folder without a native dialog.
    let dir = if let Ok(t) = std::env::var("MG_TEST_PICK_FOLDER") { PathBuf::from(t) } else {
        let Some(p) = app.dialog().file().set_title("Select the folder that contains the MedGemma model files").blocking_pick_folder() else {
            return Ok(false);
        };
        p.into_path().map_err(|e| e.to_string())?
    };
    let inv = mg_core::select::scan(&dir).map_err(|e| format!("Cannot read that folder: {e}"))?;
    if select::variants(&inv).is_empty() {
        return Err("No usable MedGemma model files were found in that folder. The app looks at the content of every .gguf file (27B or 4B Gemma 3 weights, 8-bit or 16-bit only, plus the matching mmproj), not at the file names.".into());
    }
    let mut cfg = load_cfg(&app);
    cfg.model_dir = dir.display().to_string();
    cfg.save(&user_cfg(&app)).map_err(|e| format!("Could not save settings: {e}"))?;
    bootstrap(app, true);
    Ok(true)
}

#[tauri::command(async)]
fn retry(app: AppHandle) { bootstrap(app, true); }

/// Model menu: pick the model (4B / 27B) and the precision (8-bit / 16-bit). Refused (with the red warning text) when the computer does not
/// meet the requirement table or the folder has no such file; nothing is replaced by another variant.
#[tauri::command(async)]
fn select_model(app: AppHandle, model: String, quant: String) -> Result<(), String> {
    let (Some(f), Some(p)) = (Family::parse(&model), Precision::parse(&quant)) else { return Err("Unknown model or precision.".into()); };
    let cfg0 = load_cfg(&app);
    let hwd = app.state::<AppState>().machine.lock().unwrap().clone().unwrap_or_else(detect_hw);
    if let Some(w) = memory_warning(f, p, &hwd) { return Err(w); }
    let inv = select::scan(&cfg0.model_path()).map_err(|_| backend::MSG_NOT_FOUND.to_string())?;
    if select::find(&inv, f, p).is_none() { return Err(format!("{} was not found in the model folder.", choice_label(f, p))); }
    let mut cfg = cfg0; cfg.model = f.id().into(); cfg.quant = p.id().into();
    cfg.save(&user_cfg(&app)).map_err(|e| format!("Could not save settings: {e}"))?;
    bootstrap(app, true);
    Ok(())
}

/// Model menu: switch CPU / GPU. Refused with the exact red message when that processor is not available (GPU also needs the GPU engine).
#[tauri::command(async)]
fn set_compute(app: AppHandle, compute: String) -> Result<(), String> {
    let want = compute.trim().to_ascii_lowercase();
    if want != "cpu" && want != "gpu" { return Err("Unknown processor choice.".into()); }
    let c = Compute::parse(&want);
    let hwd = detect_hw();
    if !backend::processor_available(c, &hwd, &engine_root(&app)) { return Err(backend::processor_warning(c).into()); }
    let mut cfg = load_cfg(&app);
    cfg.compute = want;
    cfg.save(&user_cfg(&app)).map_err(|e| format!("Could not save settings: {e}"))?;
    bootstrap(app, true);
    Ok(())
}

#[tauri::command]
fn exit_app(app: AppHandle) { app.exit(0); }

#[derive(Serialize)]
struct AppInfo { name: String, version: String, platform: String, repo: String, check_updates: bool }
#[tauri::command]
fn app_info(app: AppHandle) -> AppInfo { AppInfo { name: "Clinora".into(), version: env!("CARGO_PKG_VERSION").into(), platform: platform().into(), repo: update::REPO.into(), check_updates: load_cfg(&app).check_updates } }

/// Help > Check for Updates (and the automatic check at start-up). Blocking network call: runs on the async command pool.
#[tauri::command(async)]
fn check_for_updates() -> Result<update::UpdateInfo, String> { update::check(env!("CARGO_PKG_VERSION")) }

#[tauri::command(async)]
fn open_release_page(url: String) -> Result<(), String> { update::open_release_page(&url) }

#[tauri::command(async)]
fn set_memory_mode(app: AppHandle, minutes: u32) -> Result<(), String> {
    let mut cfg = load_cfg(&app);
    cfg.idle_minutes = minutes;
    cfg.save(&user_cfg(&app)).map_err(|e| e.to_string())?;
    let st = app.state::<AppState>();
    let s = { let mut g = st.inner.lock().unwrap(); g.status.idle_minutes = minutes; g.status.seq = next_seq(&st); g.status.clone() };
    touch(&app);
    let _ = app.emit("status", s);
    Ok(())
}

/// Streams the model's reply. `body` is the OpenAI-style JSON built by the UI. Each SSE `data:` payload is
/// pushed to the UI through `on_event`. The server key and port never reach the webview.
#[tauri::command(async)]
fn chat_stream(app: AppHandle, body: String, on_event: Channel<String>) -> Result<(), String> {
    // The webview is not trusted to talk to the engine directly: only the allow-listed request shape gets through (see mg_core::guard).
    let body = guard::sanitize_chat_body(&body).map_err(|e| { diag(&app, &format!("chat request REFUSED by the request gate: {e}")); e })?;
    diag(&app, &format!("chat request {} bytes", body.len()));
    let st = app.state::<AppState>();
    let (port, tok) = {
        let g = st.inner.lock().unwrap();
        match &g.conn {
            // one chat at a time: a second request (e.g. a double click) must not end the first one's "busy" state, which keeps the idle unloader away
            Some(c) => { if st.busy.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_err() { return Err("The model is still answering the previous message.".into()); } (c.port, c.token.clone()) }
            None => return Err("The model is not loaded yet.".into()) }
    };
    st.chat_cancel.store(false, Ordering::SeqCst);
    let r = http::post_sse(port, &tok, &body, &st.chat_cancel, |e| { let _ = on_event.send(e); });
    st.busy.store(false, Ordering::SeqCst);
    touch(&app);
    match &r { Ok(()) => diag(&app, "chat request finished"), Err(e) => diag(&app, &format!("chat request FAILED: {e}")) }
    if r.is_err() {
        // The engine can no longer serve the chat: it crashed (e.g. out of memory), or the drive that holds the model was unplugged / the
        // folder was moved. A missing folder opens the same re-link dialog as at start-up (and "Retry" works once the drive is back);
        // a crash shows its log. Either way the dead engine is stopped and the chat is not left in a state that looks "ready".
        let (child, s) = {
            let mut g = st.inner.lock().unwrap();
            let died = g.child.as_mut().map(|c| matches!(c.try_wait(), Ok(Some(_)))).unwrap_or(false);
            let gone = g.conn.is_some() && backend::folder_missing(&g.status.model_dir);
            if died || gone {
                g.conn = None;
                let child = g.child.take();
                if gone {
                    g.status.state = "need_model_folder".into();
                    g.status.message = format!("{}. The folder \"{}\" is no longer available (drive unplugged, or the folder was moved or renamed). Connect the drive or select the folder again.", backend::MSG_NOT_FOUND, g.status.model_dir);
                } else {
                    g.status.state = "error".into();
                    let log = app.path().app_log_dir().unwrap_or_else(|_| exe_dir()).join("backend.log");
                    g.status.message = format!("The inference engine stopped unexpectedly (possibly out of memory).\n{}", backend::log_tail(&log));
                }
                g.status.seq = next_seq(&st);
                (child, Some(g.status.clone()))
            } else { (None, None) }
        };
        if let Some(s) = s { diag(&app, &format!("engine unavailable after a failed request -> {} {}", s.state, s.message)); let _ = app.emit("status", s); }
        if let Some(mut ch) = child { backend::kill(&mut ch); }
    }
    r
}

#[tauri::command]
fn chat_cancel(state: State<AppState>) { state.chat_cancel.store(true, Ordering::SeqCst); }

/// Native "Save as" + write. (Browser-style <a download> is unreliable inside WebView2.)
/// Only a PDF is ever written, the file name offered is a bare `*.pdf` name, and the saved file always ends in `.pdf`.
#[tauri::command(async)]
fn save_report(app: AppHandle, filename: String, data_b64: String) -> Result<Option<String>, String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    if data_b64.len() > guard::MAX_REPORT_BYTES / 3 * 4 + 8 { return Err("The report is too large.".into()); }
    let bytes = STANDARD.decode(data_b64).map_err(|_| "The report data is not valid.".to_string())?;
    guard::check_report_bytes(&bytes)?;
    // CI-only hook (never set for users): the native Save dialog cannot be clicked by the headless end-to-end test.
    let mut path = if let Ok(t) = std::env::var("MG_TEST_SAVE_PATH") { PathBuf::from(t) } else {
        let Some(p) = app.dialog().file().set_title("Save medical report").set_file_name(guard::safe_report_name(&filename)).add_filter("PDF document", &["pdf"]).blocking_save_file() else {
            return Ok(None);
        };
        p.into_path().map_err(|e| e.to_string())?
    };
    if !path.extension().map(|e| e.eq_ignore_ascii_case("pdf")).unwrap_or(false) {
        let mut os = path.into_os_string(); os.push(".pdf"); path = PathBuf::from(os);
    }
    std::fs::write(&path, bytes).map_err(|e| format!("Could not write the file: {e}"))?;
    Ok(Some(path.display().to_string()))
}

/// The main window is created here (tauri.conf.json has `"create": false`) with exactly the configuration it would otherwise get.
/// The ONLY reason it is created in code: on Windows, Tauri/wry hand WebView2 their own browser arguments through the API, which the
/// WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS environment variable cannot reliably extend. The CI-only hook below (never set for users) lets the
/// end-to-end test add `--remote-debugging-port` and fake-camera flags through the API.
fn create_main_window(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let cfg = app.config().app.windows.first().cloned().ok_or("no window is configured in tauri.conf.json")?;
    let builder = tauri::WebviewWindowBuilder::from_config(app, &cfg)?;
    #[cfg(windows)]
    let builder = match std::env::var("MG_TEST_BROWSER_ARGS") {
        // only the exact Chromium flags the test suite needs are honoured (see guard::allowed_test_browser_args)
        Ok(a) if !guard::allowed_test_browser_args(&a).is_empty() => builder.additional_browser_args(&guard::allowed_test_browser_args(&a)),
        _ => builder,
    };
    // Linux (WebKitGTK) DENIES camera access unless the app answers the permission request, so the "Camera" button would silently never work there.
    // Only the camera is allowed (the user just pressed the camera button, the page is our own bundled UI and its CSP forbids any other origin);
    // microphone, location, notifications and everything else stay denied. Windows keeps WebView2's own behaviour, which is what the e2e suite exercises.
    #[cfg(target_os = "linux")]
    let builder = builder.on_permission_request(|_, kind| match kind {
        tauri::webview::PermissionKind::Camera => tauri::webview::PermissionResponse::Allow,
        _ => tauri::webview::PermissionResponse::Deny,
    });
    builder.build()?;
    Ok(())
}

/// Once per start (unless "check_updates": false in the settings): tell the page when a newer release exists. Silent on any failure.
fn start_update_check(app: AppHandle) {
    std::thread::spawn(move || {
        if !load_cfg(&app).check_updates { return; }
        std::thread::sleep(Duration::from_secs(8));   // never competes with the model load
        match update::check(env!("CARGO_PKG_VERSION")) {
            Ok(u) if u.available => { diag(&app, &format!("update available: {}", u.latest)); let _ = app.emit("update", u); }
            Ok(_) => diag(&app, "update check: up to date"),
            Err(e) => diag(&app, &format!("update check failed: {e}")),
        }
    });
}

fn main() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState {
            inner: Mutex::new(Inner::default()),
            boot_cancel: Mutex::new(Arc::new(AtomicBool::new(false))),
            chat_cancel: AtomicBool::new(false), busy: AtomicBool::new(false),
            last_active: Mutex::new(Instant::now()),
            machine: Mutex::new(None),
            seq: AtomicU64::new(0),
        })
        .setup(|app| { create_main_window(app)?; diag(app.handle(), &format!("app started, version {}", env!("CARGO_PKG_VERSION")));
            bootstrap(app.handle().clone(), false); start_idle_watcher(app.handle().clone()); start_update_check(app.handle().clone()); Ok(()) })
        .invoke_handler(tauri::generate_handler![get_status, pick_model_folder, retry, select_model, set_compute, set_memory_mode, chat_stream, chat_cancel, save_report, exit_app, app_info, check_for_updates, open_release_page])
        .build(tauri::generate_context!())
        .expect("failed to build app");

    app.run(|h, e| {
        if let RunEvent::Exit = e {
            if let Some(mut ch) = h.state::<AppState>().inner.lock().unwrap().child.take() { backend::kill(&mut ch); }
        }
    });
}
