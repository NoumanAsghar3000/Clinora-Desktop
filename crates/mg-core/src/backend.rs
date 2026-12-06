//! Spawns and supervises the local inference server (llama.cpp `llama-server`).
//! The UI never blocks on this: callers run `prepare`/`launch`/`wait_ready` on a worker thread.
use crate::{config::Config, hw::Hardware, requirements::*, select::*, MIN_TOTAL_RAM};
use serde::Serialize;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

/// Why the backend cannot start right now.
#[derive(Debug, Clone, PartialEq)]
pub enum Prep {
    /// Model folder missing / moved / deleted / contains no MedGemma files -> show re-link dialog.
    NeedFolder(String),
    /// The pick cannot be loaded here (memory requirement not met, processor not available, variant not in the folder). Shown as a RED WARNING; the
    /// window stays usable so the user can choose something else.
    Blocked(String),
    /// Anything else (less than 4 GB RAM, ...).
    Error(String),
}

pub const MSG_NOT_FOUND: &str = "Backend model files not found";

/// True when the model folder is gone: never set, USB drive unplugged, folder renamed or moved. Used while a session is running to turn
/// "the engine stopped answering" into the re-link dialog instead of a log dump.
pub fn folder_missing(dir: &str) -> bool { dir.trim().is_empty() || !Path::new(dir.trim()).is_dir() }

pub fn backend_dir(exe_dir: &Path, c: Compute) -> PathBuf {
    exe_dir.join("backend").join(if c == Compute::Gpu { "vulkan" } else { "cpu" })
}
pub fn server_exe(exe_dir: &Path, c: Compute) -> PathBuf {
    backend_dir(exe_dir, c).join(if cfg!(windows) { "llama-server.exe" } else { "llama-server" })
}

/// Why a user pick cannot be loaded right now (shown as a red warning; the Model menu stays usable so another pick can be made).
pub fn processor_warning(c: Compute) -> &'static str { if c == Compute::Gpu { GPU_UNAVAILABLE } else { CPU_UNAVAILABLE } }

/// Is the processor usable on this computer? CPU needs the CPU engine; GPU needs a Vulkan GPU with >= 2 GB VRAM AND the GPU engine.
pub fn processor_available(c: Compute, hw: &Hardware, engine_root: &Path) -> bool {
    match c { Compute::Cpu => server_exe(engine_root, Compute::Cpu).is_file(), Compute::Gpu => hw.gpu_ok && server_exe(engine_root, Compute::Gpu).is_file() }
}

/// GPU mode only: the dedicated video memory is compared with the size of the files that would have to be resident. Not a block (llama.cpp offloads as
/// many layers as fit and runs the rest from system RAM), but the user is told in red why it will be slower.
pub fn gpu_memory_warning(plan: &Plan, hw: &Hardware) -> Option<String> {
    let need = plan.model_bytes + plan.mmproj_bytes;
    if hw.vram == 0 || hw.vram >= need { return None; }
    let gb = |b: u64| (b as f64 / (1u64 << 30) as f64).ceil() as u64;
    Some(format!("GPU memory ({} GB) is smaller than {} ({} GB): part of the model runs from system RAM, which is slower.", gb(hw.vram), choice_label(plan.family, plan.precision), gb(need)))
}

/// What the user asked for: the saved pick, else the first variant present in the folder (fixed order, never by RAM).
pub fn selected_choice(cfg: &Config, inv: &Inventory) -> Option<(Family, Precision)> {
    match (Family::parse(&cfg.model), Precision::parse(&cfg.quant)) {
        (Some(f), Some(p)) => Some((f, p)),
        (Some(f), None) => Some((f, Precision::Bit8)),
        (None, Some(p)) => Some((Family::G4, p)),
        (None, None) => default_choice(inv),
    }
}

/// One row of the Model menu: a choice, its memory requirement and whether this computer / this folder can do it.
#[derive(Debug, Clone, Serialize)]
pub struct OptionInfo { pub model: String, pub quant: String, pub label: String, pub required_gb: u64, pub memory_ok: bool, pub installed: bool, pub file: String, pub multimodal: bool }

pub fn options(inv: Option<&Inventory>, hw: &Hardware) -> Vec<OptionInfo> {
    ALL_CHOICES.iter().map(|(f, p)| {
        let plan = inv.and_then(|i| find(i, *f, *p));
        OptionInfo { model: f.id().into(), quant: p.id().into(), label: choice_label(*f, *p), required_gb: required_gb(*f, *p), memory_ok: memory_ok(*f, *p, hw),
            installed: plan.is_some(), file: plan.as_ref().and_then(|x| x.model.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), multimodal: plan.map(|x| x.multimodal).unwrap_or(false) }
    }).collect()
}

/// Everything that must hold before ONE model (family + precision) may be started. Nothing here depends on free RAM: only the fixed requirement table
/// (installed RAM; plus FREE RAM when another model is already loaded - see `second_model_free_ram_warning`), the processor, and a FRESH scan of the folder - so the header of
/// the file is validated again at the moment of loading (a file swapped since the last look is judged as it is now, and anything that is not MedGemma
/// 27B / 4B is refused with `ONLY_MEDGEMMA`).
pub fn check_load(cfg: &Config, hw: &Hardware, engine_root: &Path, fam: Family, prec: Precision, resident: &[(Family, Precision)]) -> Result<(Plan, Compute), Prep> {
    if hw.total_ram < MIN_TOTAL_RAM {
        return Err(Prep::Error("This computer has less than 4 GB of installed RAM, which is below the minimum requirement.".into()));
    }
    let dir = cfg.model_path();
    if cfg.model_dir.trim().is_empty() || !dir.is_dir() { return Err(Prep::NeedFolder(MSG_NOT_FOUND.into())); }
    let inv = scan(&dir).map_err(|_| Prep::NeedFolder(MSG_NOT_FOUND.into()))?;
    if !inv.files.iter().any(|f| !f.is_mmproj) { return Err(Prep::NeedFolder(MSG_NOT_FOUND.into())); }
    let compute = Compute::parse(&cfg.compute);
    if !processor_available(compute, hw, engine_root) { return Err(Prep::Blocked(processor_warning(compute).into())); }
    if let Some(w) = memory_warning(fam, prec, hw) { return Err(Prep::Blocked(w)); }
    if let Some(w) = second_model_free_ram_warning(resident, (fam, prec), hw) { return Err(Prep::Blocked(w)); }
    match find(&inv, fam, prec) {
        Some(p) => Ok((p, compute)),
        None if inv.files.iter().any(|f| f.foreign) && variants(&inv).is_empty() => Err(Prep::Blocked(ONLY_MEDGEMMA.into())),
        None => Err(Prep::Blocked(format!("{} was not found in the model folder. Choose another variant in the Model menu or select another model folder (8-bit / 16-bit files of the right family are needed; 27B also needs its own mmproj file).", choice_label(fam, prec)))),
    }
}

/// Which models are loaded at start-up: the ones that were loaded last time (still present and valid); else the saved pick; else - only when the folder
/// holds a SINGLE model family - its first variant. With both families present and nothing remembered the list is empty: the Model Selection dialog asks.
pub fn startup_choices(cfg: &Config, inv: &Inventory) -> Vec<(Family, Precision)> {
    let present = |c: &(Family, Precision)| find(inv, c.0, c.1).is_some();
    let mut out: Vec<(Family, Precision)> = vec![];
    for c in cfg.loaded.iter().filter_map(|k| parse_choice_key(k)) { if present(&c) && !out.iter().any(|o| o.0 == c.0) { out.push(c); } }
    if out.is_empty() {
        if let (Some(f), Some(p)) = (Family::parse(&cfg.model), Precision::parse(&cfg.quant)) { if present(&(f, p)) { out.push((f, p)); } }
    }
    if out.is_empty() {
        let vs = variants(inv);
        let both = vs.iter().any(|v| v.family == Family::G4) && vs.iter().any(|v| v.family == Family::G27);
        if !both { if let Some(c) = default_choice(inv) { out.push(c); } }
    }
    // the remembered model that was active last time comes first (it is the one the chat uses)
    if let Some(f) = Family::parse(&cfg.model) { if let Some(i) = out.iter().position(|c| c.0 == f) { let c = out.remove(i); out.insert(0, c); } }
    out
}

/// Last look at the files right before the engine is started (the scan above may be minutes old if the user was deciding in a dialog, or the model
/// waited for another one to finish loading): the same file must still be there, the same size, still MedGemma.
pub fn revalidate(model_dir: &Path, plan: &Plan) -> Result<(), String> {
    let inv = scan(model_dir).map_err(|_| MSG_NOT_FOUND.to_string())?;
    match find(&inv, plan.family, plan.precision) {
        Some(p) if p.model == plan.model && p.model_bytes == plan.model_bytes && p.mmproj == plan.mmproj => Ok(()),
        _ if inv.files.iter().any(|f| f.foreign && f.path == plan.model) => Err(ONLY_MEDGEMMA.to_string()),
        _ => Err("The model files changed while loading (moved, replaced or incomplete). Select the model again.".to_string()),
    }
}

/// Validate the saved folder and the user's pick and decide what to load *right now* (the single-model start-up path; kept for the tests and tools).
pub fn prepare_with(cfg: &Config, hw: &Hardware, engine_root: &Path) -> Result<(Plan, Compute, String), Prep> {
    if hw.total_ram < MIN_TOTAL_RAM {
        return Err(Prep::Error("This computer has less than 4 GB of installed RAM, which is below the minimum requirement.".into()));
    }
    let dir = cfg.model_path();
    if cfg.model_dir.trim().is_empty() || !dir.is_dir() { return Err(Prep::NeedFolder(MSG_NOT_FOUND.into())); }
    let inv = scan(&dir).map_err(|_| Prep::NeedFolder(MSG_NOT_FOUND.into()))?;
    if !inv.files.iter().any(|f| !f.is_mmproj) { return Err(Prep::NeedFolder(MSG_NOT_FOUND.into())); }
    let Some((fam, prec)) = selected_choice(cfg, &inv) else { return Err(Prep::NeedFolder(format!("{MSG_NOT_FOUND}. {}", explain_empty(&inv)))); };
    check_load(cfg, hw, engine_root, fam, prec, &[]).map(|(p, c)| (p, c, String::new()))
}

pub struct Launched { pub child: Child, pub port: u16 }

/// Where the per-session key file lives: next to the engine's log (the app's own log folder, which belongs to the current user).
pub fn key_file_path(log: &Path) -> PathBuf { log.with_file_name("session.key") }

/// Create `p` readable by the owner only (0600 on Unix; on Windows the file inherits the current user's profile ACL) and write `data`.
pub fn write_private(p: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(d) = p.parent() { std::fs::create_dir_all(d)?; }
    let _ = std::fs::remove_file(p);
    let mut o = std::fs::OpenOptions::new(); o.write(true).create_new(true);
    #[cfg(unix)] { use std::os::unix::fs::OpenOptionsExt; o.mode(0o600); }
    let mut f = o.open(p)?; f.write_all(data)
}

/// "Colibri-style" memory behaviour comes from llama.cpp's own mechanisms (see README section 4):
///  * weights stay on disk/USB and are memory-mapped (mmap is llama.cpp's default; we never pass --no-mmap or --mlock),
///    so pages are read lazily, count as reclaimable file cache, and Windows can evict them under pressure;
///  * `--no-warmup` skips the full-model warm-up pass so the model becomes ready without touching every page;
///  * `--cache-ram 0` disables the server's extra prompt cache (keeps RAM use predictable);
///  * `--offline` forbids any network access inside llama.cpp (verified to exist in build b12244);
///  * GPU runs offload as many layers as VRAM allows (`-ngl`), so offloaded weights need no system RAM afterwards;
///  * the supervisor in the app UNLOADS the whole server when idle (memory modes), returning the RAM.
/// `optional` args are dropped automatically (see `start_ready`) if the bundled llama.cpp build rejects them.
pub fn launch(plan: &Plan, compute: Compute, exe_dir: &Path, log: &Path, token: &str, optional: bool) -> Result<Launched, String> {
    let exe = server_exe(exe_dir, compute);
    if !exe.is_file() { return Err(format!("Inference engine missing: {}", exe.display())); }
    let port = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| e.to_string())?.local_addr().map_err(|e| e.to_string())?.port();
    if let Some(d) = log.parent() { let _ = std::fs::create_dir_all(d); }
    // The session key goes to the engine through a private file, NOT on the command line: any local user can read another process's
    // command line (ps / Task Manager / /proc), and the key is what guards the engine's port.
    let key_file = key_file_path(log);
    write_private(&key_file, token.as_bytes()).map_err(|e| format!("Could not create the session key file: {e}"))?;
    let out = File::create(log).map_err(|e| format!("log: {e}"))?;
    let err = out.try_clone().map_err(|e| e.to_string())?;

    let mut cmd = Command::new(&exe);
    cmd.current_dir(exe.parent().unwrap())
        .arg("-m").arg(&plan.model)
        .args(["--host", "127.0.0.1", "--port", &port.to_string()])
        .arg("--api-key-file").arg(&key_file)
        .args(["-c", &plan.ctx.to_string()])
        .args(["-np", "1"])               // ONE slot: otherwise llama-server splits the context across 4 slots
        // GPU: `auto` lets llama.cpp's own --fit use the REAL free VRAM; CPU: nothing offloaded
        .args(["-ngl", if compute == Compute::Gpu { "auto" } else { "0" }])
        .arg("--no-webui")
        .stdin(Stdio::null()).stdout(Stdio::from(out)).stderr(Stdio::from(err));
    if let Some(m) = &plan.mmproj { cmd.arg("--mmproj").arg(m); }
    if optional { cmd.args(["--no-warmup", "--cache-ram", "0", "--offline"]); }
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; cmd.creation_flags(0x0800_0000); } // CREATE_NO_WINDOW
    let child = match cmd.spawn() { Ok(c) => c, Err(e) => { let _ = std::fs::remove_file(&key_file); return Err(format!("Could not start inference engine: {e}")); } };
    kill_with_parent(&child);
    Ok(Launched { child, port })
}

/// Raw HTTP/1.0 GET to avoid pulling an HTTP client crate into the binary. Returns the status code.
pub fn http_status(port: u16, path: &str) -> Option<u16> {
    let addr: SocketAddr = ([127, 0, 0, 1], port).into();
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(1)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    s.set_write_timeout(Some(Duration::from_secs(2))).ok()?;
    s.write_all(format!("GET {path} HTTP/1.0\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").as_bytes()).ok()?;
    let mut buf = [0u8; 32];
    let n = s.read(&mut buf).ok()?;
    let head = std::str::from_utf8(&buf[..n]).ok()?;
    head.split_whitespace().nth(1)?.parse().ok()
}

pub fn log_tail(log: &Path) -> String {
    // Only the last 64 KB, decoded leniently: the engine's log can contain bytes that are not valid UTF-8 (ANSI code-page paths of
    // non-English Windows user names), and a strict read would silently return NOTHING exactly when the error text is needed.
    let Ok(mut f) = File::open(log) else { return String::new() };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    if f.seek(SeekFrom::Start(len.saturating_sub(64 * 1024))).is_err() { return String::new(); }
    let mut buf = Vec::new();
    let _ = f.take(64 * 1024).read_to_end(&mut buf);
    let s = String::from_utf8_lossy(&buf);
    let t: Vec<&str> = s.lines().rev().take(12).collect();
    t.into_iter().rev().collect::<Vec<_>>().join("\n")
}

/// Block until /health is 200 (model loaded), the process dies, `cancel` is set, or timeout.
pub fn wait_ready(child: &mut Child, port: u16, cancel: &AtomicBool, timeout: Duration, log: &Path) -> Result<(), String> {
    let t0 = Instant::now();
    loop {
        if cancel.load(Ordering::SeqCst) { return Err("cancelled".into()); }
        if let Ok(Some(st)) = child.try_wait() {
            return Err(format!("The inference engine stopped ({st}).\n{}", log_tail(log)));
        }
        if http_status(port, "/health") == Some(200) { return Ok(()); }
        if t0.elapsed() > timeout { return Err("Timed out while loading the model.".into()); }
        std::thread::sleep(Duration::from_millis(700));
    }
}

/// Launch + wait until the model is loaded. Retries once without the optional tuning flags if the
/// engine exits immediately complaining about an unknown/invalid argument (different llama.cpp version).
pub fn start_ready(plan: &Plan, compute: Compute, exe_dir: &Path, log: &Path, token: &str, cancel: &AtomicBool, timeout: Duration) -> Result<Launched, String> {
    let r = start_ready_inner(plan, compute, exe_dir, log, token, cancel, timeout);
    let _ = std::fs::remove_file(key_file_path(log));   // the engine has read the key at start-up: do not leave it on disk
    r
}
fn start_ready_inner(plan: &Plan, compute: Compute, exe_dir: &Path, log: &Path, token: &str, cancel: &AtomicBool, timeout: Duration) -> Result<Launched, String> {
    for optional in [true, false] {
        let mut l = launch(plan, compute, exe_dir, log, token, optional)?;
        match wait_ready(&mut l.child, l.port, cancel, timeout, log) {
            Ok(()) => return Ok(l),
            Err(e) => {
                kill(&mut l.child);
                // any early exit with the tuning flags -> retry once without them (different llama.cpp build / combination)
                if optional && e.starts_with("The inference engine stopped") { continue; }
                return Err(e);
            }
        }
    }
    Err("unreachable".into())
}

pub fn kill(child: &mut Child) { let _ = child.kill(); let _ = child.wait(); }

/// Windows: put the server in a job object that is killed when this process dies for ANY reason,
/// so a crash/Task-Manager kill of the app can never leave a 20 GB orphan process holding RAM.
#[cfg(windows)]
fn kill_with_parent(child: &Child) {
    use std::{ffi::c_void, os::windows::io::AsRawHandle, sync::OnceLock};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::JobObjects::*;
    static JOB: OnceLock<usize> = OnceLock::new();
    let job = *JOB.get_or_init(|| unsafe {
        let Ok(h) = CreateJobObjectW(None, None) else { return 0 };
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let _ = SetInformationJobObject(h, JobObjectExtendedLimitInformation,
            &info as *const _ as *const c_void, std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32);
        h.0 as usize
    });
    if job != 0 {
        unsafe { let _ = AssignProcessToJobObject(HANDLE(job as *mut c_void), HANDLE(child.as_raw_handle() as *mut c_void)); }
    }
}
#[cfg(not(windows))]
fn kill_with_parent(_: &Child) {}

#[cfg(test)]
mod tests {
    #[test] fn folder_missing_detects_unplugged_moved_and_unset_folders() {
        let d = std::env::temp_dir().join(format!("mg_folder_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap();
        let s = d.display().to_string();
        assert!(!folder_missing(&s), "an existing folder is not missing");
        assert!(!folder_missing(&format!("  {s}  ")), "surrounding blanks are tolerated");
        let moved = d.with_file_name(format!("mg_folder_{}_moved", std::process::id())); let _ = std::fs::remove_dir_all(&moved);
        std::fs::rename(&d, &moved).unwrap();
        assert!(folder_missing(&s), "after the folder is moved / the drive is unplugged it is missing");
        let f = moved.join("a.txt"); std::fs::write(&f, "x").unwrap();
        assert!(folder_missing(&f.display().to_string()), "a file is not a model folder");
        let _ = std::fs::remove_dir_all(&moved);
        assert!(folder_missing(""), "never set"); assert!(folder_missing("   "));
        assert!(folder_missing("C:\\definitely\\not\\here"));
    }

    #[test] fn log_tail_survives_invalid_utf8_and_big_logs() {
        let p = std::env::temp_dir().join(format!("mg_logtail_{}.log", std::process::id()));
        let mut b = vec![b'x'; 200_000]; b.extend_from_slice(b"\nloading C:\\Users\\M\xfcller\\m.gguf\nerror: out of memory\n");
        std::fs::write(&p, &b).unwrap();
        let t = log_tail(&p); let _ = std::fs::remove_file(&p);
        assert!(t.contains("error: out of memory"), "{t}"); assert!(t.contains("loading C:"), "{t}"); assert!(t.len() < 70_000);
        assert_eq!(log_tail(Path::new("/definitely/not/here.log")), "");
    }

    use super::*;
    use crate::GIB;
    fn hw(total_gb: u64) -> Hardware { Hardware { total_ram: total_gb * GIB, free_ram: total_gb * GIB, ..Default::default() } }

    #[test] fn a_gpu_smaller_than_the_model_gets_a_warning_but_never_a_block() {
        let plan = Plan { family: Family::G27, family_label: "MedGemma 27B".into(), precision: Precision::Bit8, model: "m.gguf".into(), mmproj: None, quant: "Q8_0".into(),
            model_bytes: 29 * GIB, mmproj_bytes: GIB, multimodal: true, ctx: 8192, note: String::new() };
        let small = Hardware { vram: 12 * GIB, ..Default::default() }; let big = Hardware { vram: 48 * GIB, ..Default::default() };
        let w = gpu_memory_warning(&plan, &small).unwrap(); assert!(w.contains("12 GB") && w.contains("30 GB") && w.contains("MedGemma 27B 8-bit"), "{w}");
        assert!(gpu_memory_warning(&plan, &big).is_none() && gpu_memory_warning(&plan, &Hardware::default()).is_none());
    }
    #[test] fn missing_folder_triggers_relink() {
        let cfg = Config { compute: "cpu".into(), model_dir: "/definitely/not/here".into(), ..Default::default() };
        assert_eq!(prepare_with(&cfg, &hw(16), Path::new(".")).unwrap_err(), Prep::NeedFolder(MSG_NOT_FOUND.into()));
        assert!(matches!(prepare_with(&Config::default(), &hw(16), Path::new(".")), Err(Prep::NeedFolder(_))));
    }
    #[test] fn folder_with_no_gguf_triggers_relink() {
        let d = std::env::temp_dir().join("mg_test_empty"); std::fs::create_dir_all(&d).unwrap();
        let cfg = Config { compute: "cpu".into(), model_dir: d.display().to_string(), ..Default::default() };
        assert!(matches!(prepare_with(&cfg, &hw(16), Path::new(".")), Err(Prep::NeedFolder(_))));
    }
    #[test] fn under_4gb_is_refused() {
        let h = Hardware { total_ram: 3 * GIB, free_ram: 2 * GIB, ..Default::default() };
        assert!(matches!(prepare_with(&Config::default(), &h, Path::new(".")), Err(Prep::Error(_))));
    }
    #[test] fn the_session_key_file_is_private_and_holds_the_key() {
        let d = std::env::temp_dir().join(format!("mg_key_{}", std::process::id())); let _ = std::fs::remove_dir_all(&d);
        let p = key_file_path(&d.join("backend.log")); write_private(&p, b"abc123").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"abc123");
        #[cfg(unix)] { use std::os::unix::fs::PermissionsExt; assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600); }
        write_private(&p, b"def").unwrap(); assert_eq!(std::fs::read(&p).unwrap(), b"def");   // an old file is replaced, never appended to
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test] fn health_probe_parses_status() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap(); let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for (i, s) in l.incoming().enumerate().take(2) {
                let mut s = s.unwrap(); crate::http::tests::drain_request(&mut s);
                let _ = s.write_all(if i == 0 { b"HTTP/1.1 503 Loading\r\n\r\n" } else { b"HTTP/1.1 200 OK\r\n\r\n{}" });
            }
        });
        assert_eq!(http_status(port, "/health"), Some(503));
        assert_eq!(http_status(port, "/health"), Some(200));
    }
}
