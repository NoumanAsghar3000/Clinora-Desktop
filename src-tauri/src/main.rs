#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Native shell. Owns: config, model-folder validation/re-link, the lifecycle of up to TWO local llama.cpp servers (one per MedGemma model:
//! 27B and 4B, each with its own precision), the chat proxy (webview -> Rust -> loopback server), idle unloading ("memory modes") and PDF saving.
//! All hardware/model decisions live in `mg-core` (shared with the installer helper `mg-probe`).
mod update;
use mg_core::{backend, config::Config, guard, hw, http, requirements::*, select::{self, Compute, Family, Plan}, GIB};
use serde::Serialize;
use std::{
    path::PathBuf,
    process::Child,
    sync::{atomic::{AtomicBool, AtomicU64, Ordering}, Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{ipc::Channel, AppHandle, Emitter, Manager, RunEvent, Runtime, State};
use tauri_plugin_dialog::DialogExt;

/// One model that is loaded (or loading / unloaded to free memory) right now.
#[derive(Clone, Serialize, Default)]
struct LoadedInfo {
    /// "4b" | "27b"
    model: String,
    /// "8bit" | "16bit"
    quant: String,
    label: String,
    /// the header's own tag (Q8_0, F16 ...)
    quant_tag: String,
    /// the processor THIS model was loaded on ("cpu" | "gpu")
    compute: String,
    /// "loading" | "ready" | "idle"
    state: String,
    multimodal: bool,
    file: String,
}

#[derive(Clone, Serialize, Default)]
struct Status {
    /// need_model_folder | need_model_selection | loading | ready | idle | blocked | error
    /// "need_model_selection" = the folder is fine but NO model is connected (first start with both models present, or everything was unloaded): the
    /// Model Selection dialog is shown until the user picks one.
    /// "blocked" = the pick cannot be loaded here (memory requirement, CPU/GPU not available, variant missing, another AI model): a RED WARNING, the window stays usable
    state: String,
    message: String,
    model_dir: String,
    /// the processor the NEXT load will use (loaded models keep their own, see `loaded`)
    compute: String,
    // ---- the ACTIVE model (the one the chat talks to); empty when none is loaded
    model: String,
    quant: String,
    family: String,
    multimodal: bool,
    ctx: u32,
    note: String,
    idle_minutes: u32,
    model_file: String,
    /// every loaded model (at most one per family: 27B and 4B can be loaded together, each in its own precision)
    loaded: Vec<LoadedInfo>,
    /// the family the chat uses: "4b" | "27b" | ""
    active: String,
    /// the user's current pick ("4b" | "27b", "8bit" | "16bit"); the active model when one is loaded
    sel_model: String,
    sel_quant: String,
    /// installed RAM in GB (what the requirement table is compared with)
    total_gb: u64,
    /// RAM that is free right now, in GB (what the second-model rule is compared with); refreshed with every status
    free_gb: u64,
    cpu_available: bool,
    gpu_available: bool,
    /// red warnings (memory requirement, "CPU/GPU is not available in Current System", the MedGemma-only restriction, the last refused / failed load)
    warnings: Vec<String>,
    /// files in the model folder that are ANOTHER AI model (never loaded, never connected)
    rejected: Vec<String>,
    /// the four choices with their requirement / presence, for the Model menu
    options: Vec<backend::OptionInfo>,
    platform: String,
    version: String,
    /// increases with every status change; the UI ignores a status that is older than one it has already shown (events and
    /// get_status answers can arrive out of order, and a stale one must never overwrite a newer state)
    seq: u64,
}

struct Conn { port: u16, token: String }
#[derive(Clone, Copy, PartialEq, Eq)]
enum SlotState { Loading, Ready, Idle }
struct Slot {
    family: Family,
    precision: Precision,
    compute: Compute,
    plan: Plan,
    state: SlotState,
    child: Option<Child>,
    conn: Option<Conn>,
    /// set by an Unload / a new bootstrap: a load in progress stops and its engine is killed
    cancel: Arc<AtomicBool>,
    message: String,
}
/// What the window shows when no slot decides it.
#[derive(Default, Clone)]
enum Phase { #[default] Normal, NeedFolder(String), Error(String), Blocked(String) }
#[derive(Default)]
struct Inner {
    /// everything that does not depend on which model is loaded (folder, hardware, the four choices, processor availability, menu warnings)
    base: Status,
    status: Status,
    slots: Vec<Slot>,
    active: Option<Family>,
    phase: Phase,
    /// the reason of the last refused / failed load while other models keep running (shown as a red warning)
    load_error: Option<String>,
    booting: bool,
}
struct AppState {
    inner: Mutex<Inner>,
    /// loads run one at a time (they share the session-key file and the disk)
    load_lock: Mutex<()>,
    /// incremented by every bootstrap: a worker of an older generation must not touch anything any more
    epoch: AtomicU64,
    chat_cancel: AtomicBool,
    busy: AtomicBool,
    last_active: Mutex<Instant>,
    /// Hardware as detected at the last (re)load, so a menu action is judged against the same numbers the menu showed.
    machine: Mutex<Option<hw::Hardware>>,
    seq: AtomicU64,
}

/// Where `backend/cpu|vulkan/llama-server[.exe]` live. Windows (and a portable layout): next to the exe. Linux packages: the bundle's resource
/// folder (/usr/lib/<app> for .deb/.rpm, inside the mounted image for an AppImage).
fn engine_root<R: Runtime>(app: &AppHandle<R>) -> PathBuf {
    #[cfg(test)] if let Ok(p) = std::env::var("MG_TEST_ENGINE_ROOT") { return PathBuf::from(p); }
    let ex = exe_dir();
    if ex.join("backend").is_dir() { return ex; }
    if let Ok(r) = app.path().resource_dir() { if r.join("backend").is_dir() { return r; } }
    ex
}
/// Hardware, with the CI-only memory override (never set for users) so the requirement logic can be exercised on any runner.
fn detect_hw() -> hw::Hardware {
    let mut h = hw::detect();
    if let Some(g) = std::env::var("MG_TEST_MEMORY_GB").ok().and_then(|v| v.parse::<u64>().ok()) {
        h.total_ram = g * GIB;
        if std::env::var_os("MG_TEST_KEEP_REAL_FREE_RAM").is_none() { h.free_ram = h.total_ram; }     // CI-only: the REAL free RAM can be kept to prove the real reading
    }
    if let Some(g) = test_free_gb() { h.free_ram = g * GIB; }
    h
}
/// CI-only: pretend this much RAM is free (never set for users).
fn test_free_gb() -> Option<u64> { std::env::var("MG_TEST_FREE_GB").ok().and_then(|v| v.parse::<u64>().ok()) }
/// Free RAM right now, in whole GB.
fn free_gb_now() -> u64 { test_free_gb().unwrap_or_else(|| hw::free_ram() / GIB) }
fn platform() -> &'static str { if cfg!(windows) { "windows" } else { "linux" } }

fn exe_dir() -> PathBuf { std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_default() }
fn user_cfg<R: Runtime>(app: &AppHandle<R>) -> PathBuf { app.path().app_data_dir().unwrap_or_else(|_| exe_dir()).join("config.json") }
fn load_cfg<R: Runtime>(app: &AppHandle<R>) -> Config {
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
/// Plain-text diagnostics next to the engines' own logs (backend-4b.log / backend-27b.log): every status change, and the size and outcome of every chat request.
/// Only states, sizes and error messages go in (never the prompt, attachments or answers), so it holds no patient data. Capped at 2 MB.
fn diag<R: Runtime>(app: &AppHandle<R>, msg: &str) {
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

/// Next status number.
fn next_seq(st: &AppState) -> u64 { st.seq.fetch_add(1, Ordering::SeqCst) + 1 }

fn fam_id(f: Family) -> String { f.id().to_string() }
fn compute_id(c: Compute) -> String { if c == Compute::Gpu { "gpu".into() } else { "cpu".into() } }

/// Build the status the window shows from the slots + the base information. Called with the state lock held.
fn compose(g: &mut Inner) -> Status {
    let mut s = g.base.clone();
    s.free_gb = free_gb_now();
    s.loaded = g.slots.iter().map(|sl| LoadedInfo {
        model: fam_id(sl.family), quant: sl.precision.id().into(), label: choice_label(sl.family, sl.precision), quant_tag: sl.plan.quant.clone(), compute: compute_id(sl.compute),
        state: match sl.state { SlotState::Loading => "loading", SlotState::Ready => "ready", SlotState::Idle => "idle" }.into(), multimodal: sl.plan.multimodal,
        file: sl.plan.model.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
    }).collect();
    let active = g.active.and_then(|f| g.slots.iter().find(|sl| sl.family == f));
    if let Some(a) = active {
        s.active = fam_id(a.family); s.family = a.plan.family_label.clone(); s.quant = a.plan.quant.clone(); s.multimodal = a.plan.multimodal; s.ctx = a.plan.ctx; s.note = a.plan.note.clone();
        s.model = a.plan.model.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(); s.model_file = s.model.clone();
        s.sel_model = fam_id(a.family); s.sel_quant = a.precision.id().into();
    }
    let loading = g.slots.iter().find(|sl| sl.state == SlotState::Loading);
    let (state, message) = match &g.phase {
        Phase::NeedFolder(m) => ("need_model_folder", m.clone()),
        Phase::Error(m) => ("error", m.clone()),
        _ if g.booting => ("loading", "Preparing the model...".to_string()),
        _ => {
            if let Some(l) = loading {
                s.family = l.plan.family_label.clone(); s.quant = l.plan.quant.clone();
                ("loading", l.message.clone())
            } else if let Some(a) = active {
                (if a.state == SlotState::Ready { "ready" } else { "idle" },
                 if a.state == SlotState::Idle { "Model unloaded to free memory. It reloads automatically when you send your next message.".to_string() } else { String::new() })
            } else if let Phase::Blocked(m) = &g.phase { ("blocked", m.clone()) }
            else if let Some(e) = &g.load_error { ("error", e.clone()) }
            else { ("need_model_selection", String::new()) }
        }
    };
    s.state = state.into(); s.message = message;
    if let Some(e) = &g.load_error { if !g.slots.is_empty() && !s.warnings.contains(e) { s.warnings.push(e.clone()); } }
    s
}

fn publish<R: Runtime>(app: &AppHandle<R>) {
    let st = app.state::<AppState>();
    let s = { let mut g = st.inner.lock().unwrap(); let mut s = compose(&mut g); s.seq = next_seq(&st); g.status = s.clone(); s };
    diag(app, &format!("status #{} {} model={} compute={} ctx={} loaded=[{}] {}", s.seq, s.state, s.model_file, s.compute, s.ctx,
        s.loaded.iter().map(|l| format!("{}:{}:{}", l.model, l.quant, l.state)).collect::<Vec<_>>().join(","), s.message));
    let _ = app.emit("status", s);
}

fn touch<R: Runtime>(app: &AppHandle<R>) { *app.state::<AppState>().last_active.lock().unwrap() = Instant::now(); }

fn engine_log<R: Runtime>(app: &AppHandle<R>, f: Family) -> PathBuf { app.path().app_log_dir().unwrap_or_else(|_| exe_dir()).join(format!("backend-{}.log", f.id())) }

/// Everything the menu and the red warnings need, independent of which models are loaded.
fn base_status(cfg: &Config, hwd: &hw::Hardware, inv: Option<&select::Inventory>, root: &std::path::Path) -> Status {
    let compute = Compute::parse(&cfg.compute);
    let sel = match (Family::parse(&cfg.model), Precision::parse(&cfg.quant)) { (Some(f), Some(p)) => Some((f, p)), _ => None };
    let cpu_ok = backend::processor_available(Compute::Cpu, hwd, root);
    let gpu_ok = backend::processor_available(Compute::Gpu, hwd, root);
    let mut warnings = vec![];
    if (compute == Compute::Cpu && !cpu_ok) || (compute == Compute::Gpu && !gpu_ok) { warnings.push(backend::processor_warning(compute).to_string()); }
    if compute == Compute::Gpu && gpu_ok {
        if let (Some(i), Some((f, p))) = (inv, sel) { if let Some(plan) = select::find(i, f, p) { if let Some(w) = backend::gpu_memory_warning(&plan, hwd) { warnings.push(w); } } }
    }
    let rejected: Vec<String> = inv.map(|i| i.foreign_names()).unwrap_or_default().into_iter().take(8).collect();
    // another AI model in the folder: the one exact red warning (the files are listed next to it, and are never loaded)
    if !rejected.is_empty() { warnings.push(ONLY_MEDGEMMA.to_string()); }
    Status {
        model_dir: cfg.model_dir.clone(), compute: cfg.compute.clone(), idle_minutes: cfg.idle_minutes,
        sel_model: sel.map(|x| x.0.id().to_string()).unwrap_or_default(), sel_quant: sel.map(|x| x.1.id().to_string()).unwrap_or_default(),
        total_gb: installed_gb(hwd), cpu_available: cpu_ok, gpu_available: gpu_ok, warnings, rejected, options: backend::options(inv, hwd),
        platform: platform().into(), version: env!("CARGO_PKG_VERSION").into(), ..Default::default()
    }
}

/// Persist what is loaded (restored at the next start) and the pick. Unloading the last model clears the pick too: the Model Selection dialog asks again.
fn persist_loaded<R: Runtime>(app: &AppHandle<R>) {
    let (keys, active) = {
        let st = app.state::<AppState>(); let g = st.inner.lock().unwrap();
        (g.slots.iter().map(|s| choice_key(s.family, s.precision)).collect::<Vec<_>>(), g.active.and_then(|f| g.slots.iter().find(|s| s.family == f)).map(|s| (s.family, s.precision)))
    };
    let mut cfg = load_cfg(app);
    cfg.loaded = keys;
    match active { Some((f, p)) => { cfg.model = f.id().into(); cfg.quant = p.id().into(); } None => { cfg.model.clear(); cfg.quant.clear(); } }
    if let Err(e) = cfg.save(&user_cfg(app)) { diag(app, &format!("could not save settings: {e}")); }
}

fn kill_children(children: Vec<Child>) { for mut c in children { backend::kill(&mut c); } }

/// Insert a slot in the "loading" state (synchronously, so two quick requests for the same model cannot both start an engine).
fn begin_slot<R: Runtime>(app: &AppHandle<R>, plan: Plan, compute: Compute, activate: bool) -> (Arc<AtomicBool>, Option<Child>) {
    let st = app.state::<AppState>();
    let cancel = Arc::new(AtomicBool::new(false));
    let mut old = None;
    {
        let mut g = st.inner.lock().unwrap();
        if let Some(i) = g.slots.iter().position(|s| s.family == plan.family) { let mut o = g.slots.remove(i); o.cancel.store(true, Ordering::SeqCst); old = o.child.take(); }
        let msg = format!("Loading {} ({}). Weights are read lazily from disk - a large model can take a few minutes from a USB drive.", plan.family_label, plan.quant);
        g.slots.push(Slot { family: plan.family, precision: plan.precision, compute, plan: plan.clone(), state: SlotState::Loading, child: None, conn: None, cancel: cancel.clone(), message: msg });
        if g.active.is_none() || activate { g.active = Some(plan.family); }
        g.load_error = None; g.booting = false; if matches!(g.phase, Phase::Blocked(_)) { g.phase = Phase::Normal; }
    }
    (cancel, old)
}

/// Start the engine of a slot made by `begin_slot` and wait until it answers (blocking; runs on a worker thread). One load at a time.
fn finish_slot<R: Runtime>(app: &AppHandle<R>, plan: Plan, compute: Compute, cancel: Arc<AtomicBool>) {
    let st = app.state::<AppState>();
    let _one_at_a_time = st.load_lock.lock().unwrap_or_else(|e| e.into_inner());
    let fam = plan.family;
    let fail = |app: &AppHandle<R>, cancel: &Arc<AtomicBool>, msg: String| {
        if cancel.load(Ordering::SeqCst) { return; }
        let st = app.state::<AppState>();
        { let mut g = st.inner.lock().unwrap();
          if let Some(i) = g.slots.iter().position(|s| s.family == fam && Arc::ptr_eq(&s.cancel, cancel)) { g.slots.remove(i); }
          if g.active == Some(fam) { g.active = g.slots.iter().find(|s| s.state != SlotState::Loading).or(g.slots.first()).map(|s| s.family); }
          g.load_error = Some(msg); }
        persist_loaded(app); publish(app);
    };
    if cancel.load(Ordering::SeqCst) { return; }
    publish(app);
    let cfg = load_cfg(app);
    if let Err(m) = backend::revalidate(&cfg.model_path(), &plan) { return fail(app, &cancel, m); }      // the header is read once more right before the start
    let root = engine_root(app);
    let tok = match token() { Ok(t) => t, Err(e) => return fail(app, &cancel, format!("Could not create a secure session key ({e}). The model server was not started.")) };
    match backend::start_ready(&plan, compute, &root, &engine_log(app, fam), &tok, &cancel, Duration::from_secs(30 * 60)) {
        Ok(l) => {
            let mut dead = None;
            { let mut g = st.inner.lock().unwrap();
              // checked INSIDE the lock: an Unload / a new bootstrap sets `cancel` first and only then takes this lock, so either it sees this child (and stops
              // it) or we see `cancel` here. Otherwise the engine would be orphaned, holding all its RAM.
              match g.slots.iter_mut().find(|s| s.family == fam && Arc::ptr_eq(&s.cancel, &cancel)) {
                  Some(sl) if !cancel.load(Ordering::SeqCst) => { sl.child = Some(l.child); sl.conn = Some(Conn { port: l.port, token: tok }); sl.state = SlotState::Ready; sl.message.clear(); }
                  _ => dead = Some(l.child),
              } }
            if let Some(mut c) = dead { backend::kill(&mut c); return; }
            touch(app); persist_loaded(app); publish(app);
        }
        Err(e) => { if e == "cancelled" { return; } fail(app, &cancel, e) }
    }
}

/// (Re)start the whole pipeline on a worker thread; the UI never blocks. Everything that was loaded is stopped first and loaded again as remembered.
fn bootstrap<R: Runtime>(app: AppHandle<R>, announce: bool) {
    let st = app.state::<AppState>();
    let my = st.epoch.fetch_add(1, Ordering::SeqCst) + 1;
    // Show "loading" AT ONCE: until the worker has probed the hardware and read the folder the window would otherwise show the previous state.
    let old: Vec<Child> = {
        let mut g = st.inner.lock().unwrap();
        let mut v = vec![];
        for mut sl in g.slots.drain(..) { sl.cancel.store(true, Ordering::SeqCst); if let Some(c) = sl.child.take() { v.push(c); } }
        g.active = None; g.phase = Phase::Normal; g.load_error = None; g.booting = true;
        v
    };
    diag(&app, "bootstrap: preparing the model");
    if announce { publish(&app); } else { let mut g = st.inner.lock().unwrap(); let mut s = compose(&mut g); s.seq = next_seq(&st); g.status = s; }
    // Stop the previous engines OUTSIDE the lock: releasing a mapped 20+ GB model can take seconds and must not block status queries.
    kill_children(old);

    std::thread::spawn(move || {
        let st = app.state::<AppState>();
        let current = || st.epoch.load(Ordering::SeqCst) == my;
        let cfg = load_cfg(&app);
        let root = engine_root(&app);
        let hwd = detect_hw();
        let inv = if cfg.model_dir.trim().is_empty() { None } else { select::scan(&cfg.model_path()).ok() };
        let base = base_status(&cfg, &hwd, inv.as_ref(), &root);
        *st.machine.lock().unwrap() = Some(hwd.clone());
        if !current() { return; }
        let set_phase = |p: Phase, booting: bool| { if current() { let mut g = st.inner.lock().unwrap(); g.base = base.clone(); g.phase = p; g.booting = booting; } };
        let Some(inv) = inv.filter(|i| i.files.iter().any(|f| !f.is_mmproj)) else { set_phase(Phase::NeedFolder(backend::MSG_NOT_FOUND.into()), false); if current() { publish(&app); } return; };
        if select::variants(&inv).is_empty() {
            // the folder holds nothing the app may load (another AI model -> the exact warning; Q4 files, missing projector, ...)
            set_phase(Phase::NeedFolder(format!("{}. {}", backend::MSG_NOT_FOUND, select::explain_empty(&inv))), false); if current() { publish(&app); } return;
        }
        let choices = backend::startup_choices(&cfg, &inv);
        set_phase(Phase::Normal, !choices.is_empty());
        if choices.is_empty() { if current() { publish(&app); } return; }       // both models present, nothing remembered: the Model Selection dialog asks
        let mut resident: Vec<(Family, Precision)> = vec![];
        for (i, (f, p)) in choices.iter().enumerate() {
            if !current() { return; }
            // a second model restored at start-up is judged on the RAM that is free AFTER the first one was loaded
            let hw_now = if i == 0 { hwd.clone() } else { detect_hw() };
            match backend::check_load(&cfg, &hw_now, &root, *f, *p, &resident) {
                Ok((plan, compute)) => {
                    resident.push((*f, *p));
                    let (cancel, old) = begin_slot(&app, plan.clone(), compute, i == 0);
                    if let Some(mut c) = old { backend::kill(&mut c); }
                    if !current() { cancel.store(true, Ordering::SeqCst); return; }
                    finish_slot(&app, plan, compute, cancel);
                }
                Err(backend::Prep::NeedFolder(m)) => { set_phase(Phase::NeedFolder(m), false); publish(&app); return; }
                Err(backend::Prep::Error(m)) => { set_phase(Phase::Error(m), false); publish(&app); return; }
                Err(backend::Prep::Blocked(m)) => {
                    let mut g = st.inner.lock().unwrap(); g.booting = false;
                    if g.slots.is_empty() { g.phase = Phase::Blocked(m); } else { g.load_error = Some(m); }
                    drop(g); publish(&app);
                }
            }
        }
        { let mut g = st.inner.lock().unwrap(); g.booting = false; }
        if current() { publish(&app); }
    });
}

/// Memory modes: unload the models (kill the servers) when idle so the RAM goes back to the system. They reload when they are used again.
fn start_idle_watcher<R: Runtime>(app: AppHandle<R>) {
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(3));
        let st = app.state::<AppState>();
        let mut g = st.inner.lock().unwrap();
        if st.busy.load(Ordering::SeqCst) || !g.slots.iter().any(|s| s.state == SlotState::Ready) { continue; }
        let mins = g.base.idle_minutes;
        if mins >= 9999 { continue; }
        let limit = if mins == 0 { Duration::from_secs(4) } else { Duration::from_secs(mins as u64 * 60) };
        if st.last_active.lock().unwrap().elapsed() < limit { continue; }
        let mut children = vec![];
        for sl in g.slots.iter_mut().filter(|s| s.state == SlotState::Ready) { sl.state = SlotState::Idle; sl.conn = None; if let Some(c) = sl.child.take() { children.push(c); } }
        drop(g);
        publish(&app);
        kill_children(children);   // outside the lock: freeing a mapped model can take seconds
    });
}

#[tauri::command]
fn get_status(state: State<AppState>) -> Status { state.inner.lock().unwrap().status.clone() }

/// The window asks for a fresh status when a menu opens, so the free-RAM figures it shows (and uses to disable a second model) are current.
#[tauri::command]
fn refresh_status<R: Runtime>(app: AppHandle<R>) { publish(&app); }

/// Re-read the folder / hardware after a settings change that does not touch the loaded models (processor choice).
fn refresh_base<R: Runtime>(app: &AppHandle<R>) {
    let cfg = load_cfg(app); let root = engine_root(app); let hwd = detect_hw();
    let inv = if cfg.model_dir.trim().is_empty() { None } else { select::scan(&cfg.model_path()).ok() };
    let base = base_status(&cfg, &hwd, inv.as_ref(), &root);
    { let st = app.state::<AppState>(); *st.machine.lock().unwrap() = Some(hwd); st.inner.lock().unwrap().base = base; }
    publish(app);
}

#[tauri::command(async)]
fn pick_model_folder<R: Runtime>(app: AppHandle<R>) -> Result<bool, String> {
    // CI-only hook (never set for users): lets the end-to-end test choose the folder without a native dialog.
    let dir = if let Ok(t) = std::env::var("MG_TEST_PICK_FOLDER") { PathBuf::from(t) } else {
        let Some(p) = app.dialog().file().set_title("Select the folder that contains the MedGemma model files").blocking_pick_folder() else {
            return Ok(false);
        };
        p.into_path().map_err(|e| e.to_string())?
    };
    let inv = mg_core::select::scan(&dir).map_err(|e| format!("Cannot read that folder: {e}"))?;
    if select::variants(&inv).is_empty() {
        // another AI model -> exactly the restriction warning; otherwise the precise reason
        return Err(if inv.files.iter().any(|f| f.foreign) { ONLY_MEDGEMMA.to_string() } else {
            format!("No usable MedGemma model files were found in that folder. {}", select::explain_empty(&inv)) });
    }
    let mut cfg = load_cfg(&app);
    cfg.model_dir = dir.display().to_string();
    cfg.loaded.clear(); cfg.model.clear(); cfg.quant.clear();       // another folder: what was loaded belongs to the old one
    cfg.save(&user_cfg(&app)).map_err(|e| format!("Could not save settings: {e}"))?;
    bootstrap(app, true);
    Ok(true)
}

#[tauri::command(async)]
fn retry<R: Runtime>(app: AppHandle<R>) { bootstrap(app, true); }

/// After an idle unload: bring the ACTIVE model back (the others stay unloaded until they are selected). Without any model, start from scratch.
#[tauri::command(async)]
fn wake<R: Runtime>(app: AppHandle<R>) {
    let target = {
        let st = app.state::<AppState>(); let g = st.inner.lock().unwrap();
        g.active.and_then(|f| g.slots.iter().find(|s| s.family == f && s.state == SlotState::Idle)).map(|s| (s.plan.clone(), s.compute))
    };
    match target {
        Some((plan, compute)) => { let (cancel, old) = begin_slot(&app, plan.clone(), compute, true); if let Some(mut c) = old { backend::kill(&mut c); } finish_slot(&app, plan, compute, cancel); }
        None => bootstrap(app, true),
    }
}

/// Model Selection / Model menu: load MedGemma 4B or 27B in 8-bit or 16-bit. RULES:
///  * a model that is already loaded in the OTHER precision is never switched directly: it must be unloaded first;
///  * the same model in the same precision just becomes the active one;
///  * a choice that does not meet the memory table (alone, or together with the model that stays loaded), is not available, or is not MedGemma is refused
///    with its red text. Nothing is replaced by another variant.
#[tauri::command(async)]
fn load_model<R: Runtime>(app: AppHandle<R>, model: String, quant: String) -> Result<(), String> {
    let (Some(f), Some(p)) = (Family::parse(&model), Precision::parse(&quant)) else { return Err("Unknown model or precision.".into()); };
    let st = app.state::<AppState>();
    // only models that really occupy memory count as "already loaded" (one unloaded to free RAM does not)
    let resident: Vec<(Family, Precision)> = {
        let g = st.inner.lock().unwrap();
        if let Some(sl) = g.slots.iter().find(|s| s.family == f) {
            if sl.precision != p {
                return Err(format!("{} is loaded in {}. Unload it first, then load {}.", f.label(), sl.precision.label(), p.label()));
            }
            drop(g);
            return set_active(&app, f);                       // same model, same precision: use it (reloads it when it was unloaded to free memory)
        }
        g.slots.iter().filter(|s| s.state != SlotState::Idle).map(|s| (s.family, s.precision)).collect()
    };
    let cfg = load_cfg(&app);
    // FRESH measurement: the free RAM of this very moment decides whether a second model may be loaded
    let hwd = detect_hw(); *st.machine.lock().unwrap() = Some(hwd.clone());
    let (plan, compute) = match backend::check_load(&cfg, &hwd, &engine_root(&app), f, p, &resident) {
        Ok(x) => x,
        Err(backend::Prep::Blocked(m)) | Err(backend::Prep::NeedFolder(m)) | Err(backend::Prep::Error(m)) => return Err(m),
    };
    let (cancel, old) = begin_slot(&app, plan.clone(), compute, true);
    let app2 = app.clone();
    std::thread::spawn(move || { if let Some(mut c) = old { backend::kill(&mut c); } finish_slot(&app2, plan, compute, cancel); });
    publish(&app);
    Ok(())
}

fn set_active<R: Runtime>(app: &AppHandle<R>, f: Family) -> Result<(), String> {
    let st = app.state::<AppState>();
    let wake_plan = {
        let mut g = st.inner.lock().unwrap();
        let Some(sl) = g.slots.iter().find(|s| s.family == f) else { return Err(format!("{} is not loaded. Load it first.", f.label())); };
        let idle = if sl.state == SlotState::Idle { Some((sl.plan.clone(), sl.compute)) } else { None };
        g.active = Some(f);
        idle
    };
    persist_loaded(app);
    if let Some((plan, compute)) = wake_plan {
        let (cancel, old) = begin_slot(app, plan.clone(), compute, true);
        let app2 = app.clone();
        std::thread::spawn(move || { if let Some(mut c) = old { backend::kill(&mut c); } finish_slot(&app2, plan, compute, cancel); });
    }
    publish(app);
    Ok(())
}

/// Choose which loaded model the chat uses.
#[tauri::command(async)]
fn set_active_model<R: Runtime>(app: AppHandle<R>, model: String) -> Result<(), String> {
    let Some(f) = Family::parse(&model) else { return Err("Unknown model.".into()); };
    set_active(&app, f)
}

/// Unload one model (`model` = "4b" | "27b") or, without a name, every loaded model. The engine is stopped and its memory freed. When no model is left the
/// pick is forgotten and the Model Selection dialog is shown again until the user selects a model.
#[tauri::command(async)]
fn unload_model<R: Runtime>(app: AppHandle<R>, model: Option<String>) -> Result<(), String> {
    let which = match model.as_deref() { None | Some("") | Some("all") => None, Some(m) => Some(Family::parse(m).ok_or("Unknown model.")?) };
    let st = app.state::<AppState>();
    let mut children = vec![];
    {
        let mut g = st.inner.lock().unwrap();
        let mut keep = vec![];
        for mut sl in g.slots.drain(..) {
            if which.map(|f| f == sl.family).unwrap_or(true) { sl.cancel.store(true, Ordering::SeqCst); if let Some(c) = sl.child.take() { children.push(c); } } else { keep.push(sl); }
        }
        g.slots = keep;
        if g.active.map(|a| !g.slots.iter().any(|s| s.family == a)).unwrap_or(true) { g.active = g.slots.iter().find(|s| s.state == SlotState::Ready).or(g.slots.first()).map(|s| s.family); }
        g.load_error = None; g.booting = false;
        if g.slots.is_empty() { g.phase = Phase::Normal; }
    }
    persist_loaded(&app);
    publish(&app);
    kill_children(children);
    Ok(())
}

/// Model menu: the processor for the NEXT load (a loaded model keeps the processor it was loaded on; unload it and load it again to move it).
/// Refused with the exact red message when that processor is not available (GPU also needs the GPU engine).
#[tauri::command(async)]
fn set_compute<R: Runtime>(app: AppHandle<R>, compute: String) -> Result<(), String> {
    let want = compute.trim().to_ascii_lowercase();
    if want != "cpu" && want != "gpu" { return Err("Unknown processor choice.".into()); }
    let c = Compute::parse(&want);
    let hwd = detect_hw();
    if !backend::processor_available(c, &hwd, &engine_root(&app)) { return Err(backend::processor_warning(c).into()); }
    let mut cfg = load_cfg(&app);
    cfg.compute = want;
    cfg.save(&user_cfg(&app)).map_err(|e| format!("Could not save settings: {e}"))?;
    let blocked = { let st = app.state::<AppState>(); let g = st.inner.lock().unwrap(); g.slots.is_empty() && matches!(g.phase, Phase::Blocked(_)) };
    if blocked { bootstrap(app, true); } else { refresh_base(&app); }
    Ok(())
}

#[tauri::command]
fn exit_app<R: Runtime>(app: AppHandle<R>) { app.exit(0); }

#[derive(Serialize)]
struct AppInfo { name: String, version: String, platform: String, repo: String, check_updates: bool }
#[tauri::command]
fn app_info<R: Runtime>(app: AppHandle<R>) -> AppInfo { AppInfo { name: "Clinora".into(), version: env!("CARGO_PKG_VERSION").into(), platform: platform().into(), repo: update::REPO.into(), check_updates: load_cfg(&app).check_updates } }

/// Help > Check for Updates (and the automatic check at start-up). Blocking network call: runs on the async command pool.
#[tauri::command(async)]
fn check_for_updates() -> Result<update::UpdateInfo, String> { update::check(env!("CARGO_PKG_VERSION")) }

#[tauri::command(async)]
fn open_release_page(url: String) -> Result<(), String> { update::open_release_page(&url) }

#[tauri::command(async)]
fn set_memory_mode<R: Runtime>(app: AppHandle<R>, minutes: u32) -> Result<(), String> {
    let mut cfg = load_cfg(&app);
    cfg.idle_minutes = minutes;
    cfg.save(&user_cfg(&app)).map_err(|e| e.to_string())?;
    { let st = app.state::<AppState>(); st.inner.lock().unwrap().base.idle_minutes = minutes; }
    touch(&app);
    publish(&app);
    Ok(())
}

/// Streams the ACTIVE model's reply. `body` is the OpenAI-style JSON built by the UI. Each SSE `data:` payload is
/// pushed to the UI through `on_event`. The server key and port never reach the webview.
#[tauri::command(async)]
fn chat_stream<R: Runtime>(app: AppHandle<R>, body: String, on_event: Channel<String>) -> Result<(), String> {
    // The webview is not trusted to talk to the engine directly: only the allow-listed request shape gets through (see mg_core::guard).
    let body = guard::sanitize_chat_body(&body).map_err(|e| { diag(&app, &format!("chat request REFUSED by the request gate: {e}")); e })?;
    diag(&app, &format!("chat request {} bytes", body.len()));
    let st = app.state::<AppState>();
    // The engine the chat needs may have been unloaded to free memory a moment ago (the window may not have heard about it yet), or may still be loading:
    // wake it / wait for it HERE instead of failing, so a message is never lost to that race.
    let waited = Instant::now();
    let (fam, port, tok) = loop {
        enum Act { Ready(Family, u16, String), Busy, Wake(Plan, Compute), Wait, Nothing }
        let act = {
            let g = st.inner.lock().unwrap();
            match g.active.and_then(|f| g.slots.iter().find(|s| s.family == f)) {
                // `busy` is taken while the state lock is STILL held: the idle unloader looks at `busy` under this same lock, so it can no longer
                // stop the engine in the moment between "the slot is ready" and "a chat is running" (the message would have failed with a dead port).
                // One chat at a time: a second request (e.g. a double click) must not end the first one's "busy" state either.
                Some(s) if s.conn.is_some() && s.state == SlotState::Ready => {
                    if st.busy.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_err() { Act::Busy }
                    else { let c = s.conn.as_ref().unwrap(); Act::Ready(s.family, c.port, c.token.clone()) }
                }
                Some(s) if s.state == SlotState::Idle => Act::Wake(s.plan.clone(), s.compute),
                Some(s) if s.state == SlotState::Loading => Act::Wait,
                _ => Act::Nothing,
            }
        };
        match act {
            Act::Ready(f, port, tok) => break (f, port, tok),
            Act::Busy => return Err("The model is still answering the previous message.".into()),
            Act::Wake(plan, compute) => { diag(&app, "chat request: the model was unloaded to free memory, loading it again"); let (cancel, old) = begin_slot(&app, plan.clone(), compute, true); if let Some(mut c) = old { backend::kill(&mut c); } finish_slot(&app, plan, compute, cancel); }
            Act::Wait => { if waited.elapsed() > Duration::from_secs(30 * 60) { return Err("The model is still loading. Try again in a moment.".into()); } std::thread::sleep(Duration::from_millis(200)); }
            Act::Nothing => return Err("The model is not loaded yet.".into()),
        }
        if waited.elapsed() > Duration::from_secs(30 * 60) { return Err("The model could not be loaded.".into()); }
    };
    st.chat_cancel.store(false, Ordering::SeqCst);
    let r = http::post_sse(port, &tok, &body, &st.chat_cancel, |e| { let _ = on_event.send(e); });
    // the idle clock restarts BEFORE `busy` is released: the other order let the unloader see "not busy, idle for ages" right after a long answer
    touch(&app);
    st.busy.store(false, Ordering::SeqCst);
    match &r { Ok(()) => diag(&app, "chat request finished"), Err(e) => diag(&app, &format!("chat request FAILED: {e}")) }
    if r.is_err() {
        // The engine can no longer serve the chat: it crashed (e.g. out of memory), or the drive that holds the model was unplugged / the folder was
        // moved. A missing folder opens the same re-link dialog as at start-up; a crash shows its log. Either way the dead engine is stopped.
        let mut children = vec![];
        let changed = {
            let mut g = st.inner.lock().unwrap();
            let died = g.slots.iter_mut().find(|s| s.family == fam).and_then(|s| s.child.as_mut()).map(|c| matches!(c.try_wait(), Ok(Some(_)))).unwrap_or(false);
            let gone = backend::folder_missing(&g.base.model_dir);
            if gone {
                for mut sl in g.slots.drain(..) { sl.cancel.store(true, Ordering::SeqCst); if let Some(c) = sl.child.take() { children.push(c); } }
                g.active = None;
                g.phase = Phase::NeedFolder(format!("{}. The folder \"{}\" is no longer available (drive unplugged, or the folder was moved or renamed). Connect the drive or select the folder again.", backend::MSG_NOT_FOUND, g.base.model_dir));
                true
            } else if died {
                let log = engine_log(&app, fam);
                if let Some(i) = g.slots.iter().position(|s| s.family == fam) { let mut sl = g.slots.remove(i); sl.cancel.store(true, Ordering::SeqCst); if let Some(c) = sl.child.take() { children.push(c); } }
                g.active = g.slots.iter().find(|s| s.state == SlotState::Ready).or(g.slots.first()).map(|s| s.family);
                g.load_error = Some(format!("The inference engine of {} stopped unexpectedly (possibly out of memory).\n{}", fam.label(), backend::log_tail(&log)));
                true
            } else { false }
        };
        if changed { diag(&app, "engine unavailable after a failed request"); persist_loaded(&app); publish(&app); }
        kill_children(children);
    }
    r
}

#[tauri::command]
fn chat_cancel(state: State<AppState>) { state.chat_cancel.store(true, Ordering::SeqCst); }

/// Native "Save as" + write. (Browser-style <a download> is unreliable inside WebView2.)
/// Only a PDF is ever written, the file name offered is a bare `*.pdf` name, and the saved file always ends in `.pdf`.
#[tauri::command(async)]
fn save_report<R: Runtime>(app: AppHandle<R>, filename: String, data_b64: String) -> Result<Option<String>, String> {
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
fn start_update_check<R: Runtime>(app: AppHandle<R>) {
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
            load_lock: Mutex::new(()), epoch: AtomicU64::new(0),
            chat_cancel: AtomicBool::new(false), busy: AtomicBool::new(false),
            last_active: Mutex::new(Instant::now()),
            machine: Mutex::new(None),
            seq: AtomicU64::new(0),
        })
        .setup(|app| { create_main_window(app)?; diag(app.handle(), &format!("app started, version {}", env!("CARGO_PKG_VERSION")));
            bootstrap(app.handle().clone(), false); start_idle_watcher(app.handle().clone()); start_update_check(app.handle().clone()); Ok(()) })
        .invoke_handler(tauri::generate_handler![get_status, refresh_status, pick_model_folder, retry, wake, load_model, unload_model, set_active_model, set_compute, set_memory_mode, chat_stream, chat_cancel, save_report, exit_app, app_info, check_for_updates, open_release_page])
        .build(tauri::generate_context!())
        .expect("failed to build app");

    app.run(|h, e| {
        if let RunEvent::Exit = e {
            let children: Vec<Child> = h.state::<AppState>().inner.lock().unwrap().slots.iter_mut().filter_map(|s| s.child.take()).collect();
            kill_children(children);
        }
    });
}

/// The real commands run on Tauri's mock runtime against FAKE engines (python scripts that behave like llama-server for the health probe, the key file and
/// the chat stream): two models loaded together, the unload-first rule, unload, persistence, the memory sums, the MedGemma-only restriction, fine-tunes.
#[cfg(all(test, unix))]
mod dual_tests {
    use super::*;
    use tauri::Listener;
    use std::{fs, io::Write, os::unix::fs::PermissionsExt, path::Path};

    /// The tests below steer the app through PROCESS-WIDE environment variables (HOME, XDG_*, MG_TEST_MEMORY_GB, MG_TEST_FREE_GB, MG_TEST_KEEP_REAL_FREE_RAM,
    /// MG_TEST_ENGINE_ROOT). `cargo test` runs tests on parallel threads of ONE process, so two of them at once read each other's free-RAM override
    /// (the real-engine test keeps the machine's REAL free RAM, which on a small CI runner is below the 16 GB the other test needs for 4B 16-bit: a
    /// flaky "At least 16 GB free RAM is required ..."). Every test takes this lock first, so they run one after the other, each from a clean slate.
    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
    fn serial() -> std::sync::MutexGuard<'static, ()> {
        let g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());      // a failed test must not make the next one fail too
        for k in ["MG_TEST_FREE_GB", "MG_TEST_KEEP_REAL_FREE_RAM", "MG_TEST_MEMORY_GB", "MG_TEST_ENGINE_ROOT", "MG_TEST_PICK_FOLDER", "MG_TEST_SAVE_PATH"] { std::env::remove_var(k); }
        g
    }

    const FAKE: &str = r###"#!/usr/bin/env python3
import sys, os, json, time
from http.server import BaseHTTPRequestHandler, HTTPServer
a = sys.argv[1:]
port = int(a[a.index("--port") + 1]); key = open(a[a.index("--api-key-file") + 1]).read().strip()
time.sleep(0.3)
class H(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *x): pass
    def do_GET(self):
        self.send_response(200); self.send_header("Content-Length", "15"); self.end_headers(); self.wfile.write(b'{"status":"ok"}')
    def do_POST(self):
        n = int(self.headers.get("Content-Length", 0)); body = json.loads(self.rfile.read(n))
        if self.headers.get("Authorization") != "Bearer " + key:
            self.send_response(401); self.send_header("Content-Length", "2"); self.end_headers(); self.wfile.write(b"{}"); return
        self.send_response(200); self.send_header("Content-Type", "text/event-stream"); self.send_header("Transfer-Encoding", "chunked"); self.end_headers()
        tag = os.path.basename(a[a.index("-m") + 1])
        for w in ["answer from " + tag]:
            d = ("data: " + json.dumps({"choices": [{"delta": {"content": w}}]}) + "\n\n").encode()
            self.wfile.write(b"%x\r\n%s\r\n" % (len(d), d)); self.wfile.flush()
        d = b"data: [DONE]\n\n"; self.wfile.write(b"%x\r\n%s\r\n0\r\n\r\n" % (len(d), d)); self.wfile.flush()
HTTPServer(("127.0.0.1", port), H).serve_forever()
"###;

    fn data(n: &str) -> Vec<u8> { fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/mg-core/tests/data").join(n)).unwrap() }
    /// A big sparse file that starts with a REAL GGUF header (the validator reads headers only).
    fn put(p: &Path, hdr: &str, gb: u64) { fs::create_dir_all(p.parent().unwrap()).unwrap(); let mut f = fs::File::create(p).unwrap(); f.write_all(&data(hdr)).unwrap(); f.set_len(gb * GIB).unwrap(); }
    fn put_both(dir: &Path) {
        put(&dir.join("27b/medgemma-27b-it-Q8_0.gguf"), "hdr-27b-q8.gguf", 29);   put(&dir.join("27b/medgemma-27b-it-F16.gguf"), "hdr-27b-f16.gguf", 54);
        put(&dir.join("27b/mmproj-F16.gguf"), "hdr-clip-5376.gguf", 1);
        put(&dir.join("4b/medgemma-4b-it-Q8_0.gguf"), "hdr-4b-q8.gguf", 4);       put(&dir.join("4b/medgemma-4b-it-F16.gguf"), "hdr-4b-f16.gguf", 8);
        put(&dir.join("4b/mmproj-F16.gguf"), "hdr-clip-2560.gguf", 1);
    }
    fn engines(root: &Path) { let be = root.join("backend/cpu"); fs::create_dir_all(&be).unwrap(); let e = be.join("llama-server"); fs::write(&e, FAKE).unwrap(); fs::set_permissions(&e, fs::Permissions::from_mode(0o755)).unwrap(); }

    fn app() -> tauri::App<tauri::test::MockRuntime> {
        tauri::test::mock_builder().manage(AppState {
            inner: Mutex::new(Inner::default()), load_lock: Mutex::new(()), epoch: AtomicU64::new(0), chat_cancel: AtomicBool::new(false), busy: AtomicBool::new(false),
            last_active: Mutex::new(Instant::now()), machine: Mutex::new(None), seq: AtomicU64::new(0),
        }).build(tauri::test::mock_context(tauri::test::noop_assets())).unwrap()
    }
    fn status<R: Runtime>(h: &AppHandle<R>) -> Status { h.state::<AppState>().inner.lock().unwrap().status.clone() }
    fn wait<R: Runtime>(h: &AppHandle<R>, what: &str, secs: u64, f: impl Fn(&Status) -> bool) -> Status {
        let t = Instant::now();
        loop { let s = status(h); if f(&s) { return s; } assert!(t.elapsed() < Duration::from_secs(secs), "timeout waiting for {what}; status: state={} msg={} loaded={:?}", s.state, s.message, s.loaded.iter().map(|l| format!("{}:{}:{}", l.model, l.quant, l.state)).collect::<Vec<_>>()); std::thread::sleep(Duration::from_millis(100)); }
    }
    fn engines_running(models: &Path) -> usize {
        let o = std::process::Command::new("pgrep").args(["-fc", &format!("llama-server -m {}", models.display())]).output().unwrap();
        String::from_utf8_lossy(&o.stdout).trim().parse().unwrap_or(0)
    }
    fn chat<R: Runtime>(h: &AppHandle<R>) -> Result<usize, String> {
        let n = Arc::new(std::sync::atomic::AtomicUsize::new(0)); let n2 = n.clone();
        let ch: Channel<String> = Channel::new(move |_| { n2.fetch_add(1, Ordering::SeqCst); Ok(()) });
        chat_stream(h.clone(), r#"{"messages":[{"role":"user","content":"hi"}],"stream":true}"#.into(), ch)?; Ok(n.load(Ordering::SeqCst))
    }
    fn write_cfg<R: Runtime>(h: &AppHandle<R>, dir: &Path, extra: &str) {
        let p = user_cfg(h); fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, format!(r#"{{"compute":"cpu","model_dir":"{}","idle_minutes":9999,"check_updates":false{}}}"#, dir.display(), extra)).unwrap();
    }

    #[test]
    fn two_models_unload_first_rule_memory_sums_restriction_and_fine_tunes() {
        let _serial = serial();
        let root = std::env::temp_dir().join(format!("mg_dual_{}", std::process::id())); let _ = fs::remove_dir_all(&root); fs::create_dir_all(&root).unwrap();
        for (k, v) in [("HOME", "home"), ("XDG_DATA_HOME", "home/data"), ("XDG_CONFIG_HOME", "home/cfg"), ("XDG_CACHE_HOME", "home/cache")] { std::env::set_var(k, root.join(v)); }
        let app_root = root.join("app"); engines(&app_root); std::env::set_var("MG_TEST_ENGINE_ROOT", &app_root); std::env::set_var("MG_TEST_MEMORY_GB", "128");
        let models = root.join("models"); put_both(&models);
        let app = app(); let h = app.handle().clone();
        write_cfg(&h, &models, "");

        // ---- both models present, nothing remembered: the app ASKS (no engine is started)
        bootstrap(h.clone(), true);
        wait(&h, "need_model_selection", 20, |s| s.state == "need_model_selection");
        assert_eq!(engines_running(&models), 0);
        assert!(status(&h).options.iter().filter(|o| o.installed).count() == 4);

        // ---- load 27B in 8-bit
        load_model(h.clone(), "27b".into(), "8bit".into()).unwrap();
        let s = wait(&h, "27B ready", 20, |s| s.state == "ready");
        assert_eq!((s.active.as_str(), s.loaded.len(), s.loaded[0].quant.as_str()), ("27b", 1, "8bit"));
        // ---- RULE: the same model in the other precision is refused until it is unloaded
        let e = load_model(h.clone(), "27b".into(), "16bit".into()).unwrap_err(); assert!(e.contains("MedGemma 27B is loaded in 8-bit. Unload it first, then load 16-bit."), "{e}");
        // ---- the 4B loads TOGETHER, in its own precision (16-bit next to 27B 8-bit)
        load_model(h.clone(), "4b".into(), "16bit".into()).unwrap();
        let s = wait(&h, "both ready", 20, |s| s.state == "ready" && s.loaded.len() == 2 && s.loaded.iter().all(|l| l.state == "ready"));
        assert_eq!(s.active, "4b"); assert_eq!(engines_running(&models), 2, "two engine processes");
        let q = |m: &str| s.loaded.iter().find(|l| l.model == m).unwrap().quant.clone();
        assert_eq!((q("27b").as_str(), q("4b").as_str()), ("8bit", "16bit"));
        let e = load_model(h.clone(), "4b".into(), "8bit".into()).unwrap_err(); assert!(e.contains("Unload it first, then load 8-bit."), "{e}");
        // ---- the chat talks to the ACTIVE model; switching the active model switches the engine
        assert!(chat(&h).unwrap() >= 1);
        set_active_model(h.clone(), "27b".into()).unwrap(); assert_eq!(status(&h).active, "27b"); assert!(chat(&h).unwrap() >= 1);
        // ---- persistence: what is loaded comes back at the next start
        let cfg = load_cfg(&h); assert_eq!(cfg.loaded.len(), 2); assert_eq!(cfg.model, "27b");
        // ---- unload ONE model: the other stays
        unload_model(h.clone(), Some("27b".into())).unwrap();
        let s = status(&h); assert_eq!((s.loaded.len(), s.active.as_str(), s.state.as_str()), (1, "4b", "ready"));
        std::thread::sleep(Duration::from_millis(500)); assert_eq!(engines_running(&models), 1);
        assert_eq!(load_cfg(&h).loaded, vec!["4b:16bit".to_string()]);
        // after the unload the other precision of 27B can be chosen freely; 27B 16-bit (96) + 4B 16-bit (24) = 120 <= 128
        load_model(h.clone(), "27b".into(), "16bit".into()).unwrap(); wait(&h, "27B 16-bit ready", 20, |s| s.loaded.len() == 2 && s.loaded.iter().all(|l| l.state == "ready"));
        // ---- RESTART: both come back with their own precision, the active one first
        bootstrap(h.clone(), true);
        let s = wait(&h, "restored", 30, |s| s.state == "ready" && s.loaded.len() == 2 && s.loaded.iter().all(|l| l.state == "ready"));
        assert_eq!(s.active, "27b"); assert_eq!(s.loaded.iter().find(|l| l.model == "4b").unwrap().quant, "16bit");
        // ---- unload everything: nothing is connected, the pick is forgotten, the Model Selection dialog asks again
        unload_model(h.clone(), None).unwrap();
        let s = status(&h); assert_eq!((s.state.as_str(), s.loaded.len()), ("need_model_selection", 0));
        let c = load_cfg(&h); assert!(c.loaded.is_empty() && c.model.is_empty() && c.quant.is_empty());
        std::thread::sleep(Duration::from_millis(500)); assert_eq!(engines_running(&models), 0);
        assert!(chat(&h).is_err(), "no model connected: the chat is refused");

        // ---- a SECOND model needs FREE RAM (exact warnings); the first one never does
        std::env::set_var("MG_TEST_FREE_GB", "0"); bootstrap(h.clone(), true); wait(&h, "asks again (0 GB free)", 20, |s| s.state == "need_model_selection");
        load_model(h.clone(), "27b".into(), "8bit".into()).unwrap(); wait(&h, "first model loads with 0 GB free", 20, |s| s.state == "ready");
        std::env::set_var("MG_TEST_FREE_GB", "11");
        let e = load_model(h.clone(), "4b".into(), "8bit".into()).unwrap_err(); assert_eq!(e, "At least 12 GB free RAM is required to load MedGemma 4B in 8-bit.");
        std::env::set_var("MG_TEST_FREE_GB", "15");
        let e = load_model(h.clone(), "4b".into(), "16bit".into()).unwrap_err(); assert_eq!(e, "At least 16 GB free RAM is required to load MedGemma 4B in 16-bit.");
        assert_eq!(status(&h).loaded.len(), 1, "a refused second model changes nothing"); assert_eq!(engines_running(&models), 1);
        std::env::set_var("MG_TEST_FREE_GB", "12"); load_model(h.clone(), "4b".into(), "8bit".into()).unwrap();
        wait(&h, "both ready (12 GB free)", 20, |s| s.loaded.len() == 2 && s.loaded.iter().all(|l| l.state == "ready"));
        unload_model(h.clone(), None).unwrap();
        // 4B first, then the 27B
        std::env::set_var("MG_TEST_FREE_GB", "0"); load_model(h.clone(), "4b".into(), "16bit".into()).unwrap(); wait(&h, "4B first", 20, |s| s.state == "ready");
        std::env::set_var("MG_TEST_FREE_GB", "47");
        let e = load_model(h.clone(), "27b".into(), "8bit".into()).unwrap_err(); assert_eq!(e, "At least 48 GB free RAM is required to load MedGemma 27B in 8-bit.");
        std::env::set_var("MG_TEST_FREE_GB", "63");
        let e = load_model(h.clone(), "27b".into(), "16bit".into()).unwrap_err(); assert_eq!(e, "At least 64 GB free RAM is required to load MedGemma 27B in 16-bit.");
        // the status the window uses carries the current free RAM
        let _ = status(&h); refresh_status(h.clone()); assert_eq!(status(&h).free_gb, 63);
        // a model unloaded to free memory is not "already loaded": nothing is checked against free RAM then
        unload_model(h.clone(), None).unwrap();
        std::env::remove_var("MG_TEST_FREE_GB"); std::env::set_var("MG_TEST_MEMORY_GB", "80");
        let e = load_model(h.clone(), "27b".into(), "16bit".into()).unwrap_err(); assert!(e.contains("needs at least 96 GB") && !e.contains("free RAM"), "the first model uses the installed-memory table: {e}");
        let e = load_model(h.clone(), "x".into(), "8bit".into()).unwrap_err(); assert!(e.contains("Unknown"), "{e}");
        std::env::set_var("MG_TEST_MEMORY_GB", "128");

        // ---- FINE-TUNED / SELF-TRAINED: arbitrary names and sizes, recognised by the header; loaded by itself (one family in the folder)
        let ft = root.join("my_finetunes"); put(&ft.join("mammo-ft-v3.gguf"), "hdr-27b-q8.gguf", 31); put(&ft.join("mammo-ft-v3-vision.gguf"), "hdr-clip-5376.gguf", 1);
        write_cfg(&h, &ft, ""); bootstrap(h.clone(), true);
        let s = wait(&h, "fine-tune ready", 20, |s| s.state == "ready");
        assert_eq!((s.loaded[0].model.as_str(), s.loaded[0].quant.as_str(), s.loaded[0].file.as_str()), ("27b", "8bit", "mammo-ft-v3.gguf"));
        unload_model(h.clone(), None).unwrap();

        // ---- ANOTHER AI MODEL: never loaded, never connected, the exact warning
        let foreign = root.join("other_models"); fs::create_dir_all(&foreign).unwrap(); fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/mg-core/tests/data/foreign-llama.gguf"), foreign.join("llama-3-8b-Q8_0.gguf")).unwrap();
        write_cfg(&h, &foreign, ""); bootstrap(h.clone(), true);
        let s = wait(&h, "folder refused", 20, |s| s.state == "need_model_folder");
        assert!(s.message.contains(ONLY_MEDGEMMA), "{}", s.message); assert_eq!(s.rejected, vec!["llama-3-8b-Q8_0.gguf".to_string()]); assert!(s.warnings.iter().any(|w| w == ONLY_MEDGEMMA));
        let e = load_model(h.clone(), "4b".into(), "8bit".into()).unwrap_err(); assert!(e == ONLY_MEDGEMMA || e.contains(backend::MSG_NOT_FOUND), "{e}");
        assert_eq!(engines_running(&foreign), 0);
        // a real MedGemma next to the other model: usable, the other one reported and ignored
        put(&foreign.join("4b/medgemma-4b-it-Q8_0.gguf"), "hdr-4b-q8.gguf", 4); put(&foreign.join("4b/mmproj-F16.gguf"), "hdr-clip-2560.gguf", 1);
        bootstrap(h.clone(), true); let s = wait(&h, "mixed folder ready", 20, |s| s.state == "ready");
        assert_eq!(s.loaded.len(), 1); assert!(s.warnings.iter().any(|w| w == ONLY_MEDGEMMA) && s.rejected.len() == 1);
        // a model swapped for another AI model AFTER the check is caught right before the start (and while it is loaded nothing else is touched)
        unload_model(h.clone(), None).unwrap();

        // ---- memory modes: idle unload frees the engines, wake brings the ACTIVE one back
        write_cfg(&h, &models, r#","model":"4b","quant":"8bit""#); let mut c = load_cfg(&h); c.idle_minutes = 0; c.save(&user_cfg(&h)).unwrap();
        bootstrap(h.clone(), true); wait(&h, "ready before idle", 20, |s| s.state == "ready");
        start_idle_watcher(h.clone());
        wait(&h, "idle unload", 20, |s| s.state == "idle"); std::thread::sleep(Duration::from_millis(600)); assert_eq!(engines_running(&models), 0, "the RAM is given back");
        assert_eq!(status(&h).loaded.len(), 1, "the model is remembered");
        wake(h.clone()); wait(&h, "woken", 20, |s| s.state == "ready"); assert_eq!(engines_running(&models), 1);
        // the RACE: idle again, and the chat arrives BEFORE any wake (the window had not heard yet): the native command wakes the model itself
        wait(&h, "idle again", 20, |s| s.state == "idle"); std::thread::sleep(Duration::from_millis(600)); assert_eq!(engines_running(&models), 0);
        assert!(chat(&h).unwrap() >= 1, "a message sent right after the unload is answered, not lost");
        assert_eq!(status(&h).state, "ready");
        unload_model(h.clone(), None).unwrap(); std::thread::sleep(Duration::from_millis(500)); assert_eq!(engines_running(&models), 0);
        let _ = fs::remove_dir_all(&root);
    }

    // =====================================================================================================================================================
    // REAL engines. Needs a llama.cpp build (MG_REAL_LLAMA_DIR = the folder holding llama-server + its libraries) and python3 with gguf + numpy; otherwise it
    // prints a note and passes (CI sets both). Starts TWO real llama-server processes together - a "27B-style" and a "4B-style" tiny MedGemma-named model, each
    // WITH a real vision projector - and drives them through the real commands.
    // =====================================================================================================================================================
    const TINY_JPEG: &str = "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAoHBwgHBgoICAgLCgoLDhgQDg0NDh0VFhEYIx8lJCIfIiEmKzcvJik0KSEiMEExNDk7Pj4+JS5ESUM8SDc9Pjv/2wBDAQoLCw4NDhwQEBw7KCIoOzs7Ozs7Ozs7Ozs7Ozs7Ozs7Ozs7Ozs7Ozs7Ozs7Ozs7Ozs7Ozs7Ozs7Ozs7Ozs7Ozv/wAARCAAgACADASIAAhEBAxEB/8QAHwAAAQUBAQEBAQEAAAAAAAAAAAECAwQFBgcICQoL/8QAtRAAAgEDAwIEAwUFBAQAAAF9AQIDAAQRBRIhMUEGE1FhByJxFDKBkaEII0KxwRVS0fAkM2JyggkKFhcYGRolJicoKSo0NTY3ODk6Q0RFRkdISUpTVFVWV1hZWmNkZWZnaGlqc3R1dnd4eXqDhIWGh4iJipKTlJWWl5iZmqKjpKWmp6ipqrKztLW2t7i5usLDxMXGx8jJytLT1NXW19jZ2uHi4+Tl5ufo6erx8vP09fb3+Pn6/8QAHwEAAwEBAQEBAQEBAQAAAAAAAAECAwQFBgcICQoL/8QAtREAAgECBAQDBAcFBAQAAQJ3AAECAxEEBSExBhJBUQdhcRMiMoEIFEKRobHBCSMzUvAVYnLRChYkNOEl8RcYGRomJygpKjU2Nzg5OkNERUZHSElKU1RVVldYWVpjZGVmZ2hpanN0dXZ3eHl6goOEhYaHiImKkpOUlZaXmJmaoqOkpaanqKmqsrO0tba3uLm6wsPExcbHyMnK0tPU1dbX2Nna4uPk5ebn6Onq8vP09fb3+Pn6/9oADAMBAAIRAxEAPwDBooooAKKKKACiiigAooooA//Z";
    fn py(args: &[&str]) -> bool { std::process::Command::new("python3").args(args).output().map(|o| o.status.success()).unwrap_or(false) }
    fn ports(models: &Path) -> Vec<u16> {
        let o = std::process::Command::new("ps").args(["-eo", "args"]).output().unwrap();
        String::from_utf8_lossy(&o.stdout).lines().filter(|l| l.contains("llama-server") && l.contains(&format!("-m {}", models.display())))
            .filter_map(|l| l.split_whitespace().skip_while(|w| *w != "--port").nth(1).and_then(|p| p.parse().ok())).collect()
    }
    fn chat_image<R: Runtime>(h: &AppHandle<R>) -> Result<String, String> {
        let got = Arc::new(Mutex::new(String::new())); let g2 = got.clone();
        let ch: Channel<String> = Channel::new(move |b| { if let tauri::ipc::InvokeResponseBody::Json(j) = b { g2.lock().unwrap().push_str(&j); } Ok(()) });
        let body = format!(r#"{{"messages":[{{"role":"user","content":[{{"type":"text","text":"abc"}},{{"type":"image_url","image_url":{{"url":"data:image/jpeg;base64,{}"}}}}]}}],"max_tokens":8,"stream":true}}"#, TINY_JPEG);
        chat_stream(h.clone(), body, ch)?; let s = got.lock().unwrap().clone(); Ok(s)
    }

    #[test]
    fn two_real_llama_servers_run_together() {
        let _serial = serial();
        let Ok(real) = std::env::var("MG_REAL_LLAMA_DIR") else { println!("MG_REAL_LLAMA_DIR not set: real-engine test skipped"); return; };
        let tools = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools");
        let root = std::env::temp_dir().join(format!("mg_real_dual_{}", std::process::id())); let _ = fs::remove_dir_all(&root); fs::create_dir_all(&root).unwrap();
        let models = root.join("models");
        // four real tiny models (8-bit = Q8_0, 16-bit = F16) + a real tiny vision projector for each family
        let mut ok = py(&[tools.join("make_tiny_mmproj.py").to_str().unwrap(), root.join("mmproj.gguf").to_str().unwrap()]);
        for (fam, kind, file) in [("27b", "q8_0", "medgemma-27b-it-Q8_0.gguf"), ("27b", "f16", "medgemma-27b-it-F16.gguf"), ("4b", "q8_0", "medgemma-4b-it-Q8_0.gguf"), ("4b", "f16", "medgemma-4b-it-F16.gguf")] {
            fs::create_dir_all(models.join(fam)).unwrap();
            ok &= py(&[tools.join("make_tiny_gemma3.py").to_str().unwrap(), models.join(fam).join(file).to_str().unwrap(), kind, &format!("medgemma-{fam}-it-tiny")]);
        }
        if !ok { println!("python3 with gguf + numpy is not available: real-engine test skipped"); return; }
        for fam in ["27b", "4b"] { fs::copy(root.join("mmproj.gguf"), models.join(fam).join(format!("mmproj-medgemma-{fam}-it-F16.gguf"))).unwrap(); }
        for (k, v) in [("HOME", "home"), ("XDG_DATA_HOME", "home/data"), ("XDG_CONFIG_HOME", "home/cfg"), ("XDG_CACHE_HOME", "home/cache")] { std::env::set_var(k, root.join(v)); }
        let app_root = root.join("app"); fs::create_dir_all(app_root.join("backend")).unwrap(); std::os::unix::fs::symlink(&real, app_root.join("backend/cpu")).unwrap();
        std::env::set_var("MG_TEST_ENGINE_ROOT", &app_root);
        std::env::set_var("MG_TEST_MEMORY_GB", "128");     // the INSTALLED memory (this machine may be small); the FREE RAM below is read for real unless overridden
        std::env::set_var("MG_TEST_KEEP_REAL_FREE_RAM", "1");
        std::env::remove_var("MG_TEST_FREE_GB");
        let app = app(); let h = app.handle().clone(); write_cfg(&h, &models, "");
        let real_free = hw::free_ram() / GIB; println!("REAL free RAM on this machine: {real_free} GB");

        bootstrap(h.clone(), true); wait(&h, "need_model_selection", 30, |s| s.state == "need_model_selection");
        assert_eq!(ports(&models).len(), 0);
        // ---- 1. the first model: a REAL engine in multimodal mode; free RAM is not consulted
        load_model(h.clone(), "27b".into(), "8bit".into()).unwrap();
        let s = wait(&h, "27B real engine ready", 60, |s| s.state == "ready");
        assert!(s.loaded[0].multimodal && s.loaded[0].quant == "8bit" && s.loaded[0].quant_tag == "Q8_0");
        assert_eq!(ports(&models).len(), 1);
        assert!(chat_image(&h).unwrap().contains("choices"), "a real image request is answered by the real 27B-style engine");
        // ---- 2. the REAL free-RAM reading decides the second model (no override): refused with the exact text when this machine really has less free RAM
        let expect = |need: u64, msg: &str, r: Result<(), String>| match (real_free >= need, r) {
            (true, Ok(())) => {}, (false, Err(e)) => assert_eq!(e, msg),
            (a, b) => panic!("free {real_free} GB, need {need}: allowed={a}, result={b:?}") };
        let r = load_model(h.clone(), "4b".into(), "8bit".into()); let ok8 = r.is_ok();
        expect(12, "At least 12 GB free RAM is required to load MedGemma 4B in 8-bit.", r);
        if ok8 { wait(&h, "4B loaded (real free RAM was enough)", 60, |s| s.loaded.len() == 2 && s.loaded.iter().all(|l| l.state == "ready")); unload_model(h.clone(), Some("4b".into())).unwrap(); }
        assert_eq!(status(&h).loaded.len(), 1); std::thread::sleep(Duration::from_millis(800)); assert_eq!(ports(&models).len(), 1, "a refused / unloaded second model leaves exactly the first real engine");
        let r = load_model(h.clone(), "4b".into(), "16bit".into()); let ok16 = r.is_ok();
        expect(16, "At least 16 GB free RAM is required to load MedGemma 4B in 16-bit.", r);
        if ok16 { wait(&h, "4B 16-bit loaded", 60, |s| s.loaded.len() == 2 && s.loaded.iter().all(|l| l.state == "ready")); unload_model(h.clone(), Some("4b".into())).unwrap(); }
        // ---- 3. with enough free RAM the second REAL engine starts, next to the first: two processes, two ports, own precisions
        std::env::set_var("MG_TEST_FREE_GB", "16");
        let e = load_model(h.clone(), "4b".into(), "8bit".into()); assert!(e.is_ok(), "{e:?}");
        let s = wait(&h, "both real engines ready", 60, |s| s.loaded.len() == 2 && s.loaded.iter().all(|l| l.state == "ready"));
        assert_eq!(s.active, "4b"); let p = ports(&models); assert_eq!(p.len(), 2, "TWO real llama-server processes"); assert_ne!(p[0], p[1]);
        assert!(s.loaded.iter().all(|l| l.multimodal));
        // each engine answers its own chat (and its own image): ask, switch, ask
        assert!(chat_image(&h).unwrap().contains("choices"));
        set_active_model(h.clone(), "27b".into()).unwrap(); assert!(chat_image(&h).unwrap().contains("choices"));
        // the unload-first rule holds with real engines too
        assert!(load_model(h.clone(), "4b".into(), "16bit".into()).unwrap_err().contains("Unload it first, then load 16-bit."));
        assert!(load_model(h.clone(), "27b".into(), "16bit".into()).unwrap_err().contains("Unload it first, then load 16-bit."));
        // unload one: exactly one real process remains and it still answers
        unload_model(h.clone(), Some("27b".into())).unwrap(); std::thread::sleep(Duration::from_millis(800));
        assert_eq!(ports(&models).len(), 1); assert_eq!(status(&h).active, "4b"); assert!(chat_image(&h).unwrap().contains("choices"));
        // the OTHER direction: 4B (8-bit) is loaded, so the 27B needs 48 / 64 GB free
        std::env::set_var("MG_TEST_FREE_GB", "47"); assert_eq!(load_model(h.clone(), "27b".into(), "8bit".into()).unwrap_err(), "At least 48 GB free RAM is required to load MedGemma 27B in 8-bit.");
        std::env::set_var("MG_TEST_FREE_GB", "63"); assert_eq!(load_model(h.clone(), "27b".into(), "16bit".into()).unwrap_err(), "At least 64 GB free RAM is required to load MedGemma 27B in 16-bit.");
        assert_eq!(ports(&models).len(), 1, "the refused 27B started nothing");
        std::env::set_var("MG_TEST_FREE_GB", "64"); load_model(h.clone(), "27b".into(), "16bit".into()).unwrap();
        let s = wait(&h, "27B 16-bit next to 4B 8-bit", 60, |s| s.loaded.len() == 2 && s.loaded.iter().all(|l| l.state == "ready"));
        assert_eq!((s.loaded.iter().find(|l| l.model == "27b").unwrap().quant_tag.as_str(), s.loaded.iter().find(|l| l.model == "4b").unwrap().quant_tag.as_str()), ("F16", "Q8_0"));
        assert_eq!(ports(&models).len(), 2);
        // restart: both REAL engines come back with their own precisions (the second one is judged on the RAM free after the first - overridden here)
        bootstrap(h.clone(), true); wait(&h, "restored", 90, |s| s.state == "ready" && s.loaded.len() == 2 && s.loaded.iter().all(|l| l.state == "ready"));
        assert_eq!(ports(&models).len(), 2);
        // the idle unloader stops BOTH real engines and the wake brings back the active one
        let mut c = load_cfg(&h); c.idle_minutes = 0; c.save(&user_cfg(&h)).unwrap(); { let st = h.state::<AppState>(); st.inner.lock().unwrap().base.idle_minutes = 0; }
        start_idle_watcher(h.clone()); wait(&h, "idle", 30, |s| s.state == "idle"); std::thread::sleep(Duration::from_millis(1500)); assert_eq!(ports(&models).len(), 0, "all RAM given back");
        wake(h.clone()); wait(&h, "woken", 60, |s| s.state == "ready"); assert_eq!(ports(&models).len(), 1);
        // the race with REAL engines: idle, then a chat request arrives before any wake - the command loads the engine again and answers
        wait(&h, "idle again", 30, |s| s.state == "idle"); std::thread::sleep(Duration::from_millis(1500)); assert_eq!(ports(&models).len(), 0);
        assert!(chat_image(&h).unwrap().contains("choices"), "answered by an engine that was started by the chat request itself"); assert_eq!(ports(&models).len(), 1);
        // ---- unload everything: no process is left
        unload_model(h.clone(), None).unwrap(); std::thread::sleep(Duration::from_millis(1000));
        assert_eq!(ports(&models).len(), 0); assert_eq!(status(&h).state, "need_model_selection");
        assert!(chat_image(&h).is_err());
        std::env::remove_var("MG_TEST_FREE_GB"); std::env::remove_var("MG_TEST_KEEP_REAL_FREE_RAM");
        let _ = fs::remove_dir_all(&root);
    }

    // =====================================================================================================================================================
    // BRIDGE (ignored; started by tools/real_backend_ui_test.mjs): serves the BUILT UI over HTTP and forwards every `invoke` of the page to the REAL commands of
    // this crate (real engines, real hardware reads, real folder scans). The browser (Chrome) therefore tests the real UI against the real backend.
    // =====================================================================================================================================================
    fn json_str(v: &serde_json::Value, k: &str) -> String { v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string() }
    fn http_reply(s: &mut std::net::TcpStream, code: u16, ctype: &str, body: &[u8], extra: &str) {
        let _ = write!(s, "HTTP/1.1 {code} X\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n{extra}\r\n", body.len()); let _ = s.write_all(body);
    }
    fn invoke_real<R: Runtime>(h: &AppHandle<R>, cmd: &str, a: &serde_json::Value) -> Result<serde_json::Value, String> {
        use serde_json::json;
        let st = h.state::<AppState>();
        let ok = |r: Result<(), String>| r.map(|_| serde_json::Value::Null);
        match cmd {
            "get_status" => Ok(serde_json::to_value(get_status(h.state::<AppState>())).unwrap()),
            "refresh_status" => { refresh_status(h.clone()); Ok(json!(null)) }
            "load_model" => ok(load_model(h.clone(), json_str(a, "model"), json_str(a, "quant"))),
            "unload_model" => { let m = a.get("model").and_then(|x| x.as_str()).map(str::to_string); ok(unload_model(h.clone(), m)) }
            "set_active_model" => ok(set_active_model(h.clone(), json_str(a, "model"))),
            "set_compute" => ok(set_compute(h.clone(), json_str(a, "compute"))),
            "set_memory_mode" => ok(set_memory_mode(h.clone(), a.get("minutes").and_then(|x| x.as_u64()).unwrap_or(5) as u32)),
            "pick_model_folder" => pick_model_folder(h.clone()).map(|b| json!(b)),
            "retry" => { retry(h.clone()); Ok(json!(null)) }
            "wake" => { wake(h.clone()); Ok(json!(null)) }
            "chat_cancel" => { chat_cancel(h.state::<AppState>()); Ok(json!(null)) }
            "app_info" => Ok(serde_json::to_value(app_info(h.clone())).unwrap()),
            "check_for_updates" => Err("Could not reach GitHub (no internet connection?).".into()),   // never touch the network from a test
            "open_release_page" => Err("not available in the test bridge".into()),
            "exit_app" => Ok(json!(null)),
            "save_report" => save_report(h.clone(), json_str(a, "filename"), json_str(a, "dataB64")).map(|p| json!(p)),
            "chat_stream" => {
                let events = Arc::new(Mutex::new(vec![])); let e2 = events.clone();
                let ch: Channel<String> = Channel::new(move |b| { if let tauri::ipc::InvokeResponseBody::Json(j) = b { if let Ok(s) = serde_json::from_str::<String>(&j) { e2.lock().unwrap().push(s); } } Ok(()) });
                let r = chat_stream(h.clone(), json_str(a, "body"), ch); let _ = &st;
                match r { Ok(()) => Ok(json!({ "events": *events.lock().unwrap() })), Err(e) => Err(e) }
            }
            other => Err(format!("unknown command {other}")),
        }
    }

    #[test]
    #[ignore]
    fn real_backend_bridge() {
        let _serial = serial();
        let Ok(real) = std::env::var("MG_REAL_LLAMA_DIR") else { panic!("MG_REAL_LLAMA_DIR is required"); };
        let tools = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools");
        let root = PathBuf::from(std::env::var("MG_BRIDGE_ROOT").unwrap_or_else(|_| std::env::temp_dir().join("mg_bridge").display().to_string()));
        let _ = fs::remove_dir_all(&root); fs::create_dir_all(&root).unwrap();
        let models = root.join("models");
        let mut ok = py(&[tools.join("make_tiny_mmproj.py").to_str().unwrap(), root.join("mmproj.gguf").to_str().unwrap()]);
        for (fam, kind, file) in [("27b", "q8_0", "medgemma-27b-it-Q8_0.gguf"), ("27b", "f16", "medgemma-27b-it-F16.gguf"), ("4b", "q8_0", "medgemma-4b-it-Q8_0.gguf"), ("4b", "f16", "medgemma-4b-it-F16.gguf")] {
            fs::create_dir_all(models.join(fam)).unwrap();
            ok &= py(&[tools.join("make_tiny_gemma3.py").to_str().unwrap(), models.join(fam).join(file).to_str().unwrap(), kind, &format!("medgemma-{fam}-it-tiny")]);
        }
        assert!(ok, "python3 with gguf + numpy is required");
        for fam in ["27b", "4b"] { fs::copy(root.join("mmproj.gguf"), models.join(fam).join(format!("mmproj-medgemma-{fam}-it-F16.gguf"))).unwrap(); }
        // MG_BRIDGE_ONLY=4b|27b: a folder with a SINGLE model family (what the Windows e2e has): it must load by itself and show no Model Selection control
        if let Ok(only) = std::env::var("MG_BRIDGE_ONLY") { let drop = if only == "4b" { "27b" } else { "4b" }; let _ = fs::remove_dir_all(models.join(drop)); }
        // a folder that holds another AI model and one with a MedGemma next to it (for the restriction tests of the page)
        let other = root.join("other_models"); fs::create_dir_all(&other).unwrap(); fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/mg-core/tests/data/foreign-llama.gguf"), other.join("llama-3-8b-Q8_0.gguf")).unwrap();
        for (k, v) in [("HOME", "home"), ("XDG_DATA_HOME", "home/data"), ("XDG_CONFIG_HOME", "home/cfg"), ("XDG_CACHE_HOME", "home/cache")] { std::env::set_var(k, root.join(v)); }
        let app_root = root.join("app"); fs::create_dir_all(app_root.join("backend")).unwrap(); std::os::unix::fs::symlink(&real, app_root.join("backend/cpu")).unwrap();
        std::env::set_var("MG_TEST_ENGINE_ROOT", &app_root);
        std::env::set_var("MG_TEST_MEMORY_GB", std::env::var("MG_BRIDGE_INSTALLED_GB").unwrap_or_else(|_| "128".into()));
        std::env::set_var("MG_TEST_KEEP_REAL_FREE_RAM", "1");                                  // the page sees the REAL free RAM of this machine
        std::env::set_var("MG_TEST_SAVE_PATH", root.join("saved-report.pdf"));
        let app = app(); let h = app.handle().clone(); write_cfg(&h, &models, "");
        let queue: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(vec![])); let q2 = queue.clone();
        h.listen("status", move |e| { q2.lock().unwrap().push(e.payload().to_string()); });
        bootstrap(h.clone(), true);
        start_idle_watcher(h.clone());             // the real memory modes (idle unload) work in the bridge too

        let dist = PathBuf::from(std::env::var("MG_DIST").unwrap_or_else(|_| Path::new(env!("CARGO_MANIFEST_DIR")).join("../dist").display().to_string()));
        let shim = fs::read_to_string(tools.join("ui_mock/real-bridge.js")).unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap(); let port = listener.local_addr().unwrap().port();
        fs::write(root.join("bridge.port"), port.to_string()).unwrap(); println!("BRIDGE listening on http://127.0.0.1:{port}/");
        let models_s = models.display().to_string(); let other_s = other.display().to_string(); let root_s = root.display().to_string();
        for conn in listener.incoming() {
            let Ok(mut s) = conn else { continue };
            let h2 = h.clone(); let queue = queue.clone(); let dist = dist.clone(); let shim = shim.clone(); let (models_s, other_s, root_s) = (models_s.clone(), other_s.clone(), root_s.clone());
            std::thread::spawn(move || {
                use std::io::Read;
                let mut buf = vec![]; let mut tmp = [0u8; 8192];
                let (head_end, clen) = loop {
                    let n = match s.read(&mut tmp) { Ok(0) | Err(_) => return, Ok(n) => n }; buf.extend_from_slice(&tmp[..n]);
                    if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..i]).to_ascii_lowercase();
                        let cl = head.lines().find_map(|l| l.strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok())).unwrap_or(0);
                        break (i + 4, cl);
                    }
                    if buf.len() > 4 << 20 { return; }
                };
                while buf.len() < head_end + clen { let n = match s.read(&mut tmp) { Ok(0) | Err(_) => return, Ok(n) => n }; buf.extend_from_slice(&tmp[..n]); }
                let head = String::from_utf8_lossy(&buf[..head_end]).to_string(); let body = &buf[head_end..head_end + clen];
                let mut parts = head.lines().next().unwrap_or("").split_whitespace(); let method = parts.next().unwrap_or(""); let target = parts.next().unwrap_or("/");
                let (path, query) = target.split_once('?').unwrap_or((target, ""));
                let csp = "Content-Security-Policy: default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; media-src 'self' blob:; worker-src 'self' blob:; connect-src 'self'; object-src 'none'\r\n";
                if method == "POST" && path.starts_with("/invoke/") {
                    let cmd = &path["/invoke/".len()..]; let args: serde_json::Value = serde_json::from_slice(body).unwrap_or(serde_json::Value::Null);
                    let out = match invoke_real(&h2, cmd, &args) { Ok(v) => serde_json::json!({ "ok": v }), Err(e) => serde_json::json!({ "err": e }) };
                    return http_reply(&mut s, 200, "application/json", out.to_string().as_bytes(), "");
                }
                if path == "/events" {
                    let since: usize = query.split('&').find_map(|p| p.strip_prefix("since=").and_then(|v| v.parse().ok())).unwrap_or(0);
                    let q = queue.lock().unwrap(); let items: Vec<&String> = q.iter().skip(since).collect();
                    return http_reply(&mut s, 200, "application/json", serde_json::json!({ "next": q.len(), "events": items }).to_string().as_bytes(), "");
                }
                if path == "/test/env" {          // test-only knobs the page's test can turn: free-RAM override, installed memory, the model folder
                    for kv in query.split('&') { if let Some((k, v)) = kv.split_once('=') {
                        let v = v.replace("%2F", "/");
                        match k { "free" => if v.is_empty() { std::env::remove_var("MG_TEST_FREE_GB") } else { std::env::set_var("MG_TEST_FREE_GB", &v) },
                                  "installed" => std::env::set_var("MG_TEST_MEMORY_GB", &v),
                                  "pick" => { let dir = match v.as_str() { "models" => models_s.clone(), "other" => other_s.clone(), x => x.to_string() }; std::env::set_var("MG_TEST_PICK_FOLDER", dir); }
                                  "folder" => { let dir = match v.as_str() { "models" => models_s.clone(), "other" => other_s.clone(), x => x.to_string() }; write_cfg(&h2, Path::new(&dir), ""); }
                                  _ => {} } } }
                    return http_reply(&mut s, 200, "application/json", b"{\"ok\":true}", "");
                }
                if path == "/test/info" {
                    let o = std::process::Command::new("ps").args(["-eo", "args"]).output().unwrap(); let ps = String::from_utf8_lossy(&o.stdout);
                    let n = ps.lines().filter(|l| l.contains("llama-server") && l.contains(&format!("-m {models_s}"))).count();
                    let saved = std::fs::metadata(std::path::Path::new(&root_s).join("saved-report.pdf")).map(|m| m.len()).unwrap_or(0);
                    return http_reply(&mut s, 200, "application/json", serde_json::json!({ "engines": n, "real_free_gb": hw::free_ram() / GIB, "saved_report_bytes": saved }).to_string().as_bytes(), "");
                }
                // static UI
                let rel = if path == "/" { "index.html" } else { path.trim_start_matches('/') };
                if path == "/real-bridge.js" { return http_reply(&mut s, 200, "text/javascript", shim.as_bytes(), csp); }
                if rel.contains("..") { return http_reply(&mut s, 400, "text/plain", b"bad path", ""); }
                let f = dist.join(rel);
                match fs::read(&f) {
                    Ok(mut data) => {
                        let ext = f.extension().and_then(|e| e.to_str()).unwrap_or("");
                        let ct = match ext { "html" => "text/html", "js" | "mjs" => "text/javascript", "css" => "text/css", "wasm" => "application/wasm", "svg" => "image/svg+xml", "png" => "image/png", _ => "application/octet-stream" };
                        if rel == "index.html" { data = String::from_utf8_lossy(&data).replacen("<head>", "<head><script src=\"/real-bridge.js\"></script>", 1).into_bytes(); }
                        http_reply(&mut s, 200, ct, &data, csp)
                    }
                    Err(_) => http_reply(&mut s, 404, "text/plain", b"not found", ""),
                }
            });
        }
    }
}
