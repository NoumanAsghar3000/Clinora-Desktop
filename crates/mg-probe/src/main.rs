//! CLI used by the Inno Setup wizard. Writes simple KEY=VALUE lines to `--out`.
//!   mg-probe hw   --out f
//!   mg-probe plan --dir D [--compute cpu|gpu] --out f   (which of the four choices - 4B/27B x 8-bit/16-bit - the folder offers, and whether this PC meets each memory requirement)
//!   mg-probe doctor --dir D [--compute cpu|gpu]      human report + a machine-readable HEALTH block (HEALTH.verdict=OK|DEGRADED|BROKEN|EMPTY)
//! (A GUI-subsystem build would avoid console flashes, but Inno runs it with SW_HIDE.)
use mg_core::{backend, hw, requirements::*, select, GIB, MIN_TOTAL_RAM};
use std::{fmt::Write as _, path::Path};

fn arg(a: &[String], k: &str) -> Option<String> {
    a.iter().position(|x| x == k).and_then(|i| a.get(i + 1)).cloned()
}
fn gb(b: u64) -> String { format!("{:.1}", b as f64 / GIB as f64) }

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let out = arg(&a, "--out");
    let mut s = String::new();
    let h = hw::detect();
    match a.first().map(String::as_str) {
        Some("hw") => {
            let _ = writeln!(s, "total_ram={}\ntotal_gb={}\nfree_ram={}\nfree_gb={}", h.total_ram, gb(h.total_ram), h.free_ram, gb(h.free_ram));
            let _ = writeln!(s, "ram_ok={}", (h.total_ram >= MIN_TOTAL_RAM) as u8);
            let _ = writeln!(s, "gpu_ok={}\ngpu_name={}\nvram_gb={}", h.gpu_ok as u8, h.gpu_name, gb(h.vram));
        }
        Some("doctor") => {
            // Human-readable report for supervisors: what is in the model folder, whether it is valid, and what the planner thinks.
            let dir = arg(&a, "--dir").unwrap_or_default();
            let compute = select::Compute::parse(&arg(&a, "--compute").unwrap_or_default());
            let _ = writeln!(s, "MedGemma model folder doctor\nFolder: {dir}\nThis PC: {} GB RAM installed, {} GB free, GPU: {}", gb(h.total_ram), gb(h.free_ram),
                if h.gpu_ok { format!("{} ({} GB VRAM)", h.gpu_name, gb(h.vram)) } else { "none usable".into() });
            match select::scan(Path::new(&dir)) {
                Err(e) => { let _ = writeln!(s, "\nCANNOT READ THE FOLDER: {e}"); }
                Ok(inv) => {
                    // Machine-readable health (parsed by tools/doctor.mjs): which family works, how each file was identified, every problem.
                    let health = select::health(&inv);
                    let _ = writeln!(s, "\n--- HEALTH (machine readable) ---");
                    for l in &health.lines { let _ = writeln!(s, "{l}"); }
                    let _ = writeln!(s, "--- END HEALTH ---");
                    let _ = writeln!(s, "\nFiles found ({}):", inv.files.len());
                    let mut files: Vec<_> = inv.files.iter().collect(); files.sort_by_key(|f| f.path.clone());
                    for f in files {
                        let fam = f.family.map(|x| x.label()).unwrap_or("family unknown");
                        let geo = f.info.as_ref().map(|i| format!("arch={} layers={} embd={}{}", i.arch, i.block_count.map(|x| x.to_string()).unwrap_or("-".into()), i.embedding_length.or(i.projection_dim).map(|x| x.to_string()).unwrap_or("-".into()),
                            i.projector_type.as_ref().map(|p| format!(" projector={p}")).unwrap_or_default())).unwrap_or_else(|| "header not readable".into());
                        let _ = writeln!(s, "  [{}] {}  ({}, {}, {}, {} GB)  {}", if f.problem.is_some() { "BAD " } else { " ok " }, f.path.display(), if f.is_mmproj { "vision projector" } else { "model weights" }, fam, f.quant, gb(f.size), geo);
                        if let Some(p) = &f.problem { let _ = writeln!(s, "         PROBLEM: {p}"); }
                        for w in &f.warnings { let _ = writeln!(s, "         warning: {w}"); }
                    }
                    let vs = select::variants(&inv);
                    let _ = writeln!(s, "\nSelectable variants (you choose one in the app's Model menu; nothing is chosen automatically). Memory = INSTALLED RAM, minimum per variant: 4B 8-bit 12 GB, 4B 16-bit 24 GB, 27B 8-bit 64 GB, 27B 16-bit 96 GB.");
                    if vs.is_empty() { let _ = writeln!(s, "  none - see the PROBLEM lines above. {}\n  Expected layout: 27b\\medgemma-27b-it-Q8_0.gguf + 27b\\mmproj-F16.gguf, 4b\\medgemma-4b-it-Q8_0.gguf + 4b\\mmproj-F16.gguf (8-bit or 16-bit files only)", select::explain_empty(&inv)); }
                    for o in backend::options(Some(&inv), &h) {
                        let _ = writeln!(s, "  {:<20} needs {:>3} GB  {:<28} {}", o.label, o.required_gb, if o.memory_ok { "memory OK on this PC" } else { "NOT ENOUGH MEMORY on this PC" },
                            if o.installed { format!("file: {}{}", o.file, if o.multimodal { "" } else { "  [TEXT ONLY: no vision file]" }) } else { "not in this folder".into() });
                    }
                    let _ = writeln!(s, "\nProcessor ({:?}): {}", compute, if compute == select::Compute::Gpu && !h.gpu_ok { GPU_UNAVAILABLE } else { "hardware OK (the engine files are checked by the app)" });
                }
            }
        }
        Some("plan") => {
            let dir = arg(&a, "--dir").unwrap_or_default();
            match select::scan(Path::new(&dir)) {
                Err(e) => { let _ = writeln!(s, "status=error\nmessage=Cannot read folder: {e}"); }
                Ok(inv) => {
                    let vs = select::variants(&inv);
                    if vs.is_empty() { let _ = writeln!(s, "status=error\nmessage={}", select::explain_empty(&inv).replace(['\r', '\n'], " ")); }
                    else {
                        let opts = backend::options(Some(&inv), &h);
                        let _ = writeln!(s, "status=ok\nvariants={}\ninstalled_gb={}", vs.len(), installed_gb(&h));
                        let usable = opts.iter().filter(|o| o.installed && o.memory_ok).count();
                        let _ = writeln!(s, "usable={usable}");
                        for (i, o) in opts.iter().enumerate() {
                            let state = if !o.installed { "not in this folder".to_string() } else if o.memory_ok { format!("found - memory OK ({} GB needed)", o.required_gb) }
                                else { format!("found - NOT ENOUGH MEMORY: needs {} GB, this PC has {} GB", o.required_gb, installed_gb(&h)) };
                            let _ = writeln!(s, "line.{i}={}: {}{}", o.label, state, if o.installed && !o.multimodal { " (text only: no vision file)" } else { "" });
                        }
                        // every file the installer's optional "copy into the install folder" must copy (all found variants, each with its projector)
                        let mut files: Vec<(std::path::PathBuf, u64)> = vec![];
                        for p in &vs { for (path, size) in [(Some(&p.model), p.model_bytes), (p.mmproj.as_ref(), p.mmproj_bytes)] { if let Some(path) = path { if !files.iter().any(|(x, _)| x == path) { files.push((path.clone(), size)); } } } }
                        let _ = writeln!(s, "copy_count={}\ncopy_mb={}", files.len(), files.iter().map(|f| f.1 / (1024 * 1024)).sum::<u64>());
                        for (i, (p, _)) in files.iter().enumerate() { let _ = writeln!(s, "copy.{i}={}", p.display()); }
                        let _ = writeln!(s, "note={}", vs.iter().map(|p| p.note.clone()).filter(|n| !n.is_empty()).collect::<Vec<_>>().join(" ").replace(['\r', '\n'], " "));
                    }
                }
            }
        }
        _ => { eprintln!("usage: mg-probe hw|plan [--dir D] [--compute cpu|gpu] --out FILE"); std::process::exit(2); }
    }
    // `--out` files are read by Inno Setup's TStringList.LoadFromFile, which decodes a file WITHOUT a byte-order mark as ANSI: a model folder
    // with non-ASCII characters (accents, Arabic/Urdu/Chinese names) would come back garbled and the copy / validation would fail. A UTF-8 BOM fixes that.
    match out {
        Some(f) => { let mut bytes = vec![0xEF, 0xBB, 0xBF]; bytes.extend_from_slice(s.as_bytes()); std::fs::write(f, bytes).expect("write out") }
        None => print!("{s}"),
    }
}
