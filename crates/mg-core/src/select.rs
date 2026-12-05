//! Model discovery. Detection is by CONTENT: the GGUF header (architecture, layer count, embedding width, projector width, file type)
//! decides which family (27B / 4B) and which precision (8-bit / 16-bit) a file is. File names and folders are only a hint for files
//! whose header says nothing, so your own fine-tunes work whatever they are called and whatever size they have.
//!
//! There is no automatic selection: the user picks the family and the precision (see `requirements`), and `find` returns the file
//! for that pick. Which pick is allowed on this computer is decided by the fixed memory table in `requirements`, never by free RAM.
use crate::{gguf, requirements::{Precision, ALL_CHOICES}};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Family { G27, G4 }
impl Family {
    pub fn label(self) -> &'static str { match self { Family::G27 => "MedGemma 27B", Family::G4 => "MedGemma 4B" } }
    pub fn ctx(self) -> u32 { match self { Family::G27 => 8192, Family::G4 => 16384 } }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compute { Cpu, Gpu }
impl Compute {
    pub fn parse(s: &str) -> Compute { if s.eq_ignore_ascii_case("gpu") { Compute::Gpu } else { Compute::Cpu } }
}

#[derive(Debug, Clone)]
pub struct GgufFile {
    pub path: PathBuf,
    pub size: u64,
    pub family: Option<Family>,
    pub quant: String,
    pub is_mmproj: bool,
    pub text_only: bool,
    /// Where the precision label came from: "name" (a tag in the file name), "file_type" / "tensors" (the header: authoritative), "unknown".
    pub quant_source: &'static str,
    /// Header metadata read from the real file (None for fake paths in tests / unreadable files).
    pub info: Option<gguf::GgufInfo>,
    /// Set when the file is unusable (wrong architecture, mismatched vision projector ...); such files are skipped and reported.
    pub problem: Option<String>,
    pub warnings: Vec<String>,
    /// The header says this is ANOTHER AI model (not a Gemma-3 MedGemma 27B / 4B, or not its vision projector). Never loaded, never connected;
    /// the user is shown `requirements::ONLY_MEDGEMMA`.
    pub foreign: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Inventory { pub files: Vec<GgufFile> }
impl Inventory {
    /// File names of the other AI models found (for the red warning's detail line).
    pub fn foreign_names(&self) -> Vec<String> {
        self.files.iter().filter(|f| f.foreign).filter_map(|f| f.path.file_name().map(|n| n.to_string_lossy().to_string())).collect()
    }
}

/// STRICT RESTRICTION. A weights file is MedGemma 27B / 4B when its header says Gemma-3 architecture AND the real geometry of the 27B (62 layers / 5376 wide)
/// or 4B (34 layers / 2560 wide) - which every fine-tune and self-trained version keeps whatever its file size. A file with its own geometry (the tiny CI test
/// model) is accepted only when it is a Gemma-3 file that CLAIMS to be MedGemma 27B / 4B in its name and is not one of the other Gemma-3 sizes
/// (270M: 18 layers, 1B: 26, 12B: 48). Everything else is another model.
fn is_foreign_model(f: &GgufFile, i: &gguf::GgufInfo) -> bool {
    if i.arch != "gemma3" { return true; }
    if i.family_guess().is_some() { return false; }
    if matches!(i.block_count, Some(18) | Some(26) | Some(48)) { return true; }
    let fname = f.path.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let named = fname.contains("medgemma") || i.name.as_ref().map(|n| n.to_ascii_lowercase().contains("medgemma")).unwrap_or(false);
    !(named && f.family.is_some())
}

const QUANTS: &[&str] = &[
    "IQ4_XS", "IQ4_NL", "IQ3_XXS", "IQ2_XXS", "IQ1_S", "IQ3_XS", "IQ3_M", "IQ2_M", "IQ2_S", "IQ1_M",
    "Q8_K_XL", "Q8_0", "Q6_K_XL", "Q6_K", "Q5_K_XL", "Q5_K_M", "Q5_K_S", "Q5_0", "Q4_K_XL", "Q4_K_M", "Q4_K_S", "Q4_0", "Q4_1",
    "Q3_K_XL", "Q3_K_L", "Q3_K_M", "Q3_K_S", "Q2_K_XL", "Q2_K", "BF16", "F16", "F32",
];

/// "Q8_K_XL" / "Q8_0" -> "8", "IQ4_XS" -> "4", "F16" -> "F16". Two tags of one class (a name's Q8_K_XL vs the header's Q8_0) are the same precision;
/// different classes mean the NAME is wrong (a Q4 file called ...-Q8_0.gguf), and the header wins.
fn bit_class(q: &str) -> String {
    match q.strip_prefix("IQ").or_else(|| q.strip_prefix('Q')) {
        Some(r) => r.chars().take_while(|c| c.is_ascii_digit()).collect(),
        None => q.to_string(),
    }
}

fn has_token(lower: &str, tok: &str) -> bool {
    // match "27b"/"4b" only as a whole size token (not "14b", "24b")
    let b = lower.as_bytes();
    let mut start = 0;
    while let Some(i) = lower[start..].find(tok) {
        let s = start + i;
        let e = s + tok.len();
        let before_ok = s == 0 || !b[s - 1].is_ascii_digit();
        let after_ok = e >= b.len() || !b[e].is_ascii_alphanumeric();
        if before_ok && after_ok { return true; }
        start = s + 1;
    }
    false
}

/// Whole-word match (both sides non-alphanumeric): "text" matches "27b-text-it" but not "context".
fn has_word(lower: &str, w: &str) -> bool {
    let b = lower.as_bytes(); let mut start = 0;
    while let Some(i) = lower[start..].find(w) {
        let (st, e) = (start + i, start + i + w.len());
        if (st == 0 || !b[st - 1].is_ascii_alphanumeric()) && (e >= b.len() || !b[e].is_ascii_alphanumeric()) { return true; }
        start = st + 1;
    }
    false
}

pub fn classify(path: &Path, size: u64) -> Option<GgufFile> {
    let name = path.file_name()?.to_string_lossy().to_string();
    let lower = name.to_ascii_lowercase();
    if !lower.ends_with(".gguf") { return None; }
    let fam_of = |t: &str| if has_token(t, "27b") { Some(Family::G27) } else if has_token(t, "4b") { Some(Family::G4) } else { None };
    // Hugging Face repos name the vision file just `mmproj-F16.gguf` (no size), so when the file name has no
    // size token, the NEAREST parent folder that has one decides (e.g. D:\\Models\\27b\\mmproj-F16.gguf).
    let family = fam_of(&lower).or_else(|| path.ancestors().skip(1).filter_map(|a| a.file_name()).find_map(|n| fam_of(&n.to_string_lossy().to_ascii_lowercase())));
    let upper = name.to_ascii_uppercase().replace('-', "_").replace('.', "_");
    let quant = QUANTS.iter().find(|q| upper.contains(*q)).map(|q| q.to_string()).unwrap_or_else(|| "unknown".into());
    Some(GgufFile {
        path: path.to_path_buf(), size, family, quant,
        is_mmproj: lower.contains("mmproj"),
        text_only: has_word(&lower, "text"),
        quant_source: if QUANTS.iter().any(|q| upper.contains(*q)) { "name" } else { "unknown" },
        info: None, problem: None, warnings: vec![], foreign: false,
    })
}

/// Scan `dir` (depth <= 3) for .gguf files.
pub fn scan(dir: &Path) -> std::io::Result<Inventory> {
    let mut inv = Inventory::default();
    fn walk(d: &Path, depth: u32, inv: &mut Inventory) -> std::io::Result<()> {
        for e in std::fs::read_dir(d)? {
            let e = match e { Ok(e) => e, Err(_) => continue };
            let p = e.path();
            let md = match e.metadata() { Ok(m) => m, Err(_) => continue };
            if md.is_dir() { if depth < 3 { let _ = walk(&p, depth + 1, inv); } }
            else if let Some(f) = classify(&p, md.len()) { inv.files.push(f); }
        }
        Ok(())
    }
    walk(dir, 0, &mut inv)?;
    enrich(&mut inv);
    Ok(inv)
}

/// Read the real headers and (1) let the CONTENT decide family / precision (names only fill in what the header cannot say),
/// (2) detect unusable files and bad pairings.
fn is_split_part(name: &str) -> bool {
    // llama.cpp split naming: <n>-00001-of-00002.gguf
    let l = name.to_ascii_lowercase();
    l.find("-of-").map(|i| i >= 6 && l.as_bytes()[i - 5..i].iter().all(|b| b.is_ascii_digit()) && l[i + 4..].chars().take(5).all(|c| c.is_ascii_digit())).unwrap_or(false)
}

fn human_bytes(b: u64) -> String {
    const GIB: u64 = 1 << 30;
    if b >= GIB { format!("{:.2} GB", b as f64 / GIB as f64) } else { format!("{:.1} MB", b as f64 / (1u64 << 20) as f64) }
}

pub fn enrich(inv: &mut Inventory) {
    for f in inv.files.iter_mut() {
        if is_split_part(&f.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()) && !f.is_mmproj {
            f.problem = Some("this is one part of a SPLIT GGUF (…-00001-of-0000N.gguf); split models are not supported - download the single-file quantization (for example unsloth's Q8_0, 28.7 GB)".into());
            continue;
        }
        match gguf::read_info(&f.path) {
            Ok(i) => {
                if i.arch == "clip" { f.is_mmproj = true; }
                // A file name containing the word "text" marks MedGemma's text-only release, but it is only a name: when the model's OWN
                // metadata name does not say "text", the file is the user's own (multimodal-capable) fine-tune and is NOT dropped.
                if f.text_only { if let Some(n) = &i.name { if !has_word(&n.to_ascii_lowercase(), "text") {
                    f.text_only = false;
                    f.warnings.push(format!("the file name contains 'text' but the model is named '{n}': treated as a normal (multimodal-capable) model"));
                } } }
                // CONTENT WINS over the file name / folder. 8-bit vs 16-bit: the header's file type is authoritative for the exact
                // tags (F32 / F16 / BF16 / Q8_0); other quantization tags keep the name's more specific label (e.g. Q8_K_XL).
                if let Some(q) = i.quant_name() {
                    if f.quant == "unknown" || matches!(q, "F32" | "F16" | "BF16" | "Q8_0") || bit_class(&f.quant) != bit_class(q) {
                        f.quant = q.to_string();
                        f.quant_source = if i.file_type.and_then(gguf::ftype_name).is_some() { "file_type" } else { "tensors" };
                    }
                }
                // family: real Gemma-3 geometry (62 layers / 5376 wide = 27B, 34 layers / 2560 wide = 4B; projector width for mmproj files)
                if let Some(g) = i.family_guess() {
                    if let Some(claimed) = f.family {
                        if claimed != g { f.warnings.push(format!("the file name or folder says {} but the file content is {}: the content is used", claimed.label(), g.label())); }
                    }
                    f.family = Some(g);
                }
                // INCOMPLETE copy / download: the tensor table says how big the file must be at least
                if let Some(need) = i.expected_min_size {
                    if f.size < need {
                        f.problem = Some(format!("the file is INCOMPLETE ({} on disk, its header needs at least {}): an interrupted copy or download - copy it again", human_bytes(f.size), human_bytes(need)));
                    }
                }
                f.info = Some(i);
            }
            Err(e) => { if f.size > 1 << 20 { f.problem = Some(format!("cannot read the GGUF header: {e}")); } }   // tiny/fake files: ignore
        }
    }
    // vision projectors that are not Gemma-3 projectors are unusable
    for f in inv.files.iter_mut().filter(|f| f.is_mmproj) {
        if let Some(i) = &f.info {
            if i.arch != "clip" { f.problem = Some(format!("not a vision projector (architecture '{}')", i.arch)); }
            else if i.projector_type.as_deref().map(|p| p != "gemma3").unwrap_or(false) { f.problem = Some(format!("projector type '{}' is not 'gemma3'", i.projector_type.clone().unwrap())); }
        }
    }
    // per model: architecture / layer-count / projector-dimension checks
    let snapshot = inv.clone();
    for f in inv.files.iter_mut().filter(|f| !f.is_mmproj && f.problem.is_none()) {
        let (Some(fam), Some(info)) = (f.family, f.info.clone()) else { continue };
        let mm = best_mmproj(&snapshot, fam).and_then(|m| m.info.as_ref().map(|i| (m.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), i.clone())));
        let c = gguf::check_pair(fam, &info, mm.as_ref().map(|(n, i)| (n.as_str(), i)));
        if !c.errors.is_empty() { f.problem = Some(c.errors.join("; ")); }
        f.warnings.extend(c.warnings);
        let fname = f.path.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        if let Some(n) = &info.name { if !n.to_ascii_lowercase().contains("medgemma") && !fname.contains("medgemma") {
            f.warnings.push(format!("the model is named '{n}', not MedGemma: accepted (fine for your own fine-tune), but it is a general Gemma 3 model if you did not train it"));
        } }
    }
    mark_foreign(inv);
}

/// Applied last: whatever else was found, a header that identifies another AI model overrides everything with the one exact warning.
fn mark_foreign(inv: &mut Inventory) {
    for f in inv.files.iter_mut() {
        let Some(i) = f.info.clone() else { continue };
        let foreign = if f.is_mmproj { i.arch != "clip" || i.projector_type.as_deref().map(|p| p != "gemma3").unwrap_or(false) } else { is_foreign_model(f, &i) };
        if foreign { f.foreign = true; f.problem = Some(crate::requirements::ONLY_MEDGEMMA.to_string()); f.family = None; }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Plan {
    pub family: Family,
    pub family_label: String,
    pub precision: Precision,
    pub model: PathBuf,
    pub mmproj: Option<PathBuf>,
    pub quant: String,
    pub model_bytes: u64,
    pub mmproj_bytes: u64,
    pub multimodal: bool,
    pub ctx: u32,
    pub note: String,
}
impl Serialize for Precision { fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> { s.serialize_str(self.id()) } }

fn name_of(f: &GgufFile) -> String { f.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default() }

fn best_mmproj(inv: &Inventory, fam: Family) -> Option<&GgufFile> {
    let rank = |f: &GgufFile| match f.quant.as_str() { "F16" => 0, "BF16" => 1, "Q8_0" => 2, _ => 3 };
    inv.files.iter().filter(|f| f.is_mmproj && f.family == Some(fam) && f.problem.is_none()).min_by_key(|f| rank(f))
        .or_else(|| {
            // an mmproj without a size token is shared between families only if there is exactly one
            let m: Vec<_> = inv.files.iter().filter(|f| f.is_mmproj && f.family.is_none() && f.problem.is_none()).collect();
            if m.len() == 1 { Some(m[0]) } else { None }
        })
}

fn build_plan(fam: Family, prec: Precision, m: &GgufFile, mm: Option<&GgufFile>) -> Plan {
    let mut note = String::new();
    if mm.is_none() { note = "No vision projector (mmproj) found for this model: running TEXT-ONLY (images/PDF pages will be ignored).".into(); }
    if !m.warnings.is_empty() { if !note.is_empty() { note.push(' '); } note.push_str(&m.warnings.join("; ")); }
    Plan {
        family: fam, family_label: fam.label().into(), precision: prec, model: m.path.clone(), mmproj: mm.map(|x| x.path.clone()), quant: m.quant.clone(),
        model_bytes: m.size, mmproj_bytes: mm.map(|x| x.size).unwrap_or(0), multimodal: mm.is_some(), ctx: fam.ctx(), note,
    }
}

/// The file for one explicit choice (family + precision), or None when the folder has no usable file for it.
/// 27B additionally needs its own vision projector (a text-only 27B is never offered); 4B without a projector runs text-only (flagged in the note).
pub fn find(inv: &Inventory, fam: Family, prec: Precision) -> Option<Plan> {
    let mm = best_mmproj(inv, fam);
    if mm.is_none() && fam == Family::G27 { return None; }
    inv.files.iter()
        .filter(|f| !f.is_mmproj && f.family == Some(fam) && !f.text_only && f.problem.is_none() && Precision::of_quant(&f.quant) == Some(prec))
        .min_by(|a, b| Precision::rank(&a.quant).cmp(&Precision::rank(&b.quant)).then(b.size.cmp(&a.size)).then(a.path.cmp(&b.path)))
        .map(|m| build_plan(fam, prec, m, mm))
}

/// Every selectable variant that is present in the folder, in the fixed order 4B 8-bit, 4B 16-bit, 27B 8-bit, 27B 16-bit.
pub fn variants(inv: &Inventory) -> Vec<Plan> { ALL_CHOICES.iter().filter_map(|(f, p)| find(inv, *f, *p)).collect() }

/// Starting point when the user has not chosen yet: the first variant that is PRESENT, in the fixed order above (never based on RAM).
pub fn default_choice(inv: &Inventory) -> Option<(Family, Precision)> { variants(inv).first().map(|p| (p.family, p.precision)) }

/// Why the folder offers nothing usable (shown in the "Backend model files not found" dialog).
pub fn explain_empty(inv: &Inventory) -> String {
    let has27 = inv.files.iter().any(|f| !f.is_mmproj && f.family == Some(Family::G27) && !f.text_only && Precision::of_quant(&f.quant).is_some());
    // another AI model in the folder: the one exact warning, nothing else to read
    if inv.files.iter().any(|f| f.foreign) && variants(inv).is_empty() { return crate::requirements::ONLY_MEDGEMMA.to_string(); }
    let problems: Vec<String> = inv.files.iter().filter_map(|f| f.problem.as_ref().map(|p| format!("{}: {}", name_of(f), p))).collect();
    if !problems.is_empty() { return format!("The model files in this folder cannot be used - {}", problems.join(" | ")); }
    let projectors: Vec<String> = inv.files.iter().filter(|f| f.is_mmproj && f.problem.is_none()).map(|f| format!("{} is a {} projector", name_of(f),
        f.family.map(|x| x.label().trim_start_matches("MedGemma ").to_string()).unwrap_or_else(|| "unidentified".into()))).collect();
    if has27 {
        format!("MedGemma 27B weights found but no vision projector (mmproj) that matches 27B was found{} - 27B is skipped because it would not be multimodal, and no 4B model is present.",
            if projectors.is_empty() { String::new() } else { format!(" (found: {})", projectors.join("; ")) })
    } else if inv.files.iter().any(|f| !f.is_mmproj && f.text_only) {
        let names: Vec<String> = inv.files.iter().filter(|f| !f.is_mmproj && f.text_only).map(name_of).collect();
        format!("Only text-only model files were found ({}): they cannot read images, so they are not used. If this is your own multimodal fine-tune, rename the file so its name does not contain the word 'text'.", names.join(", "))
    } else if inv.files.iter().any(|f| !f.is_mmproj) {
        "No 8-bit (Q8_0) or 16-bit (F16 / BF16) MedGemma 4B or 27B model file was found in this folder. Other quantizations (Q4, Q5, ...) are not used.".into()
    } else { "No MedGemma .gguf model files were found in this folder.".into() }
}

/// Readiness of one family, judged from the FILES alone (not from this PC's memory).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FamilyHealth {
    /// weights + (for 27B required, for 4B optional) matching projector, no problems
    Ready,
    /// 4B weights without a projector: usable, text only
    TextOnly,
    /// 27B weights found but no projector that matches: 27B cannot be used
    NoProjector,
    /// no weights for this family in the folder
    Absent,
    /// weights exist but every one of them has a problem (incomplete, wrong architecture, unreadable ...)
    Broken,
}
impl FamilyHealth {
    pub fn label(&self) -> &'static str {
        match self { FamilyHealth::Ready => "ready", FamilyHealth::TextOnly => "text-only", FamilyHealth::NoProjector => "no-projector", FamilyHealth::Absent => "absent", FamilyHealth::Broken => "broken" }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HealthVerdict { Empty, Broken, Degraded, Ok }
impl HealthVerdict {
    pub fn label(&self) -> &'static str { match self { HealthVerdict::Empty => "EMPTY", HealthVerdict::Broken => "BROKEN", HealthVerdict::Degraded => "DEGRADED", HealthVerdict::Ok => "OK" } }
}

#[derive(Debug, Clone)]
pub struct Health { pub verdict: HealthVerdict, pub g27: FamilyHealth, pub g4: FamilyHealth, pub lines: Vec<String> }

fn family_health(inv: &Inventory, fam: Family) -> FamilyHealth {
    let weights: Vec<&GgufFile> = inv.files.iter().filter(|f| !f.is_mmproj && f.family == Some(fam) && !f.text_only).collect();
    if weights.is_empty() { return FamilyHealth::Absent; }
    if weights.iter().all(|f| f.problem.is_some()) { return FamilyHealth::Broken; }
    match (best_mmproj(inv, fam).is_some(), fam) {
        (true, _) => FamilyHealth::Ready,
        (false, Family::G27) => FamilyHealth::NoProjector,
        (false, Family::G4) => FamilyHealth::TextOnly,
    }
}

/// KEY=VALUE health report of a model folder (printed by `mg-probe doctor`, parsed by tools/doctor.mjs): which family works, how every
/// file was identified (header or name), and every problem. Judges the FILES only; speed/memory is the planner's job.
pub fn health(inv: &Inventory) -> Health {
    let g27 = family_health(inv, Family::G27); let g4 = family_health(inv, Family::G4);
    let mut lines = vec![];
    let mut files: Vec<&GgufFile> = inv.files.iter().collect(); files.sort_by(|a, b| a.path.cmp(&b.path));
    let mut any_issue = false;
    for (n, f) in files.iter().enumerate() {
        let name = f.path.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
        let (state, detail) = match (&f.problem, f.warnings.is_empty()) {
            (Some(p), _) => { any_issue = true; ("bad", p.clone()) }
            (None, false) => { any_issue = true; ("warning", f.warnings.join("; ")) }
            (None, true) => ("ok", String::new()),
        };
        lines.push(format!("HEALTH.file.{n}.name={name}"));
        lines.push(format!("HEALTH.file.{n}.kind={}", if f.is_mmproj { "projector" } else if f.text_only { "text-only-weights" } else { "weights" }));
        lines.push(format!("HEALTH.file.{n}.family={}", f.family.map(|x| x.label()).unwrap_or("unknown")));
        lines.push(format!("HEALTH.file.{n}.quant={}", f.quant));
        lines.push(format!("HEALTH.file.{n}.quant_source={}", f.quant_source));
        lines.push(format!("HEALTH.file.{n}.size={}", f.size));
        lines.push(format!("HEALTH.file.{n}.expected_min_size={}", f.info.as_ref().and_then(|i| i.expected_min_size).map(|x| x.to_string()).unwrap_or_else(|| "-".into())));
        lines.push(format!("HEALTH.file.{n}.header={}", if f.info.is_some() { "read" } else { "unreadable" }));
        lines.push(format!("HEALTH.file.{n}.state={state}"));
        if !detail.is_empty() { lines.push(format!("HEALTH.file.{n}.detail={detail}")); }
    }
    let usable = |h: &FamilyHealth| matches!(h, FamilyHealth::Ready | FamilyHealth::TextOnly);
    let verdict = if inv.files.is_empty() { HealthVerdict::Empty }
        else if !usable(&g27) && !usable(&g4) { HealthVerdict::Broken }
        else if any_issue || matches!(g27, FamilyHealth::NoProjector | FamilyHealth::Broken) || matches!(g4, FamilyHealth::TextOnly | FamilyHealth::Broken) { HealthVerdict::Degraded }
        else { HealthVerdict::Ok };
    lines.insert(0, format!("HEALTH.family.4B={}", g4.label()));
    lines.insert(0, format!("HEALTH.family.27B={}", g27.label()));
    lines.insert(0, format!("HEALTH.verdict={}", verdict.label()));
    lines.insert(1, format!("HEALTH.files={}", inv.files.len()));
    Health { verdict, g27, g4, lines }
}

#[cfg(test)]
mod tests {
    #[test] fn bit_class_groups_variants_of_one_precision() {
        assert_eq!(bit_class("Q8_K_XL"), bit_class("Q8_0")); assert_eq!(bit_class("IQ4_XS"), bit_class("Q4_K_M"));
        assert_ne!(bit_class("Q8_0"), bit_class("Q4_K_M")); assert_ne!(bit_class("F16"), bit_class("BF16"));
    }
    #[test] fn a_q4_file_named_q8_is_ranked_by_its_header_not_its_name() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/hdr-4b-q4km.gguf");
        if !src.is_file() { return; }
        let d = std::env::temp_dir().join(format!("mg_misnamed_{}", std::process::id())); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap();
        std::fs::copy(&src, d.join("medgemma-4b-it-Q8_0.gguf")).unwrap();
        let inv = scan(&d).unwrap(); let _ = std::fs::remove_dir_all(&d);
        let m = inv.files.iter().find(|f| !f.is_mmproj).unwrap();
        assert_eq!(m.quant, "Q4_K_M", "name said Q8_0 but the header says Q4_K_M"); assert_eq!(m.quant_source, "file_type");
    }

    use super::*;
    use std::path::PathBuf;
    const GIB: u64 = 1 << 30;
    fn f(name: &str, gb: f64) -> GgufFile { classify(Path::new(name), (gb * GIB as f64) as u64).unwrap() }
    fn inv() -> Inventory {
        Inventory { files: vec![
            f("medgemma-27b-it-Q8_0.gguf", 28.7), f("medgemma-27b-it-F16.gguf", 54.0), f("medgemma-27b-it-Q4_K_M.gguf", 16.5),
            f("mmproj-medgemma-27b-it-F16.gguf", 0.9),
            f("medgemma-4b-it-Q8_0.gguf", 4.1), f("medgemma-4b-it-Q4_K_M.gguf", 2.5), f("medgemma-4b-it-F16.gguf", 7.8),
            f("mmproj-medgemma-4b-it-F16.gguf", 0.85),
        ]}
    }
    #[test] fn classifies() {
        let a = f("medgemma-27b-it-Q4_K_M.gguf", 1.0);
        assert_eq!(a.family, Some(Family::G27)); assert_eq!(a.quant, "Q4_K_M"); assert!(!a.is_mmproj);
        assert!(f("medgemma-27b-text-it-Q4_K_M.gguf", 1.0).text_only);
        assert_eq!(f("gemma-14b.gguf", 1.0).family, None);
    }
    #[test] fn family_comes_from_the_parent_folder_when_the_file_name_has_no_size() {
        // unsloth / HF repos ship `mmproj-F16.gguf` for BOTH sizes -> keep them in 27b/ and 4b/ subfolders
        let a = classify(Path::new("D:/Models/27b/mmproj-F16.gguf"), 1).unwrap();
        let b = classify(Path::new("D:/Models/4b/mmproj-F16.gguf"), 1).unwrap();
        let c = classify(Path::new("D:/medgemma-27b/4b/mmproj-F16.gguf"), 1).unwrap();   // nearest folder wins
        assert_eq!((a.family, b.family, c.family), (Some(Family::G27), Some(Family::G4), Some(Family::G4)));
        assert!(a.is_mmproj && a.quant == "F16");
        let d = classify(Path::new("D:/Models/27b/medgemma-27b-it-UD-Q8_K_XL.gguf"), 1).unwrap(); assert_eq!(d.quant, "Q8_K_XL");
    }
    fn layout(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let root = std::env::temp_dir().join(format!("mg_layout_{name}_{}", std::process::id())); let _ = std::fs::remove_dir_all(&root);
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
        for (dest, fixture) in files { let p = root.join(dest); std::fs::create_dir_all(p.parent().unwrap()).unwrap(); std::fs::copy(data.join(fixture), p).unwrap(); }
        root
    }
    #[test] fn real_fixture_files_are_validated_by_content() {
        let d = std::env::temp_dir().join(format!("mg_enrich_{}", std::process::id())); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(d.join("4b")).unwrap();
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
        std::fs::copy(data.join("tiny-gemma3.gguf"), d.join("4b/medgemma-4b-it-F32.gguf")).unwrap();
        std::fs::copy(data.join("tiny-clip-64.gguf"), d.join("4b/mmproj-F16.gguf")).unwrap();
        let inv = scan(&d).unwrap();
        assert!(inv.files.iter().all(|f| f.problem.is_none()));
        let mm = inv.files.iter().find(|f| f.is_mmproj).unwrap(); assert_eq!((mm.family, mm.quant.as_str()), (Some(Family::G4), "F16"));
        assert!(variants(&inv).iter().all(|p| p.multimodal));
    }
    #[test] fn every_known_hugging_face_file_name_is_recognised() {
        // (path, is_mmproj, family, quant)
        let t: &[(&str, bool, Family, &str)] = &[
            ("models/27b/medgemma-27b-it-Q8_0.gguf", false, Family::G27, "Q8_0"), ("models/27b/medgemma-27b-it-Q6_K.gguf", false, Family::G27, "Q6_K"),
            ("models/27b/medgemma-27b-it-Q5_K_M.gguf", false, Family::G27, "Q5_K_M"), ("models/27b/medgemma-27b-it-Q4_K_M.gguf", false, Family::G27, "Q4_K_M"),
            ("models/27b/medgemma-27b-it-UD-Q4_K_XL.gguf", false, Family::G27, "Q4_K_XL"), ("models/27b/medgemma-27b-it-UD-Q8_K_XL.gguf", false, Family::G27, "Q8_K_XL"),
            ("models/27b/medgemma-27b-it-UD-IQ2_M.gguf", false, Family::G27, "IQ2_M"), ("models/27b/medgemma-27b-it-UD-Q2_K_XL.gguf", false, Family::G27, "Q2_K_XL"),
            ("models/27b/mmproj-F16.gguf", true, Family::G27, "F16"), ("models/27b/mmproj-BF16.gguf", true, Family::G27, "BF16"),
            ("models/27b/MedGemma-27B-IT-Q4_K_M.gguf", false, Family::G27, "Q4_K_M"), ("models/27b/mmproj-MedGemma-27B-IT-F16.gguf", true, Family::G27, "F16"),   // unofficial-jona (names from the brief)
            ("models/27b/google_medgemma-27b-it-Q8_0.gguf", false, Family::G27, "Q8_0"), ("models/27b/google_medgemma-27b-it-IQ2_M.gguf", false, Family::G27, "IQ2_M"),   // bartowski
            ("models/27b/mmproj-google_medgemma-27b-it-bf16.gguf", true, Family::G27, "BF16"),
            ("models/4b/medgemma-4b-it-Q8_0.gguf", false, Family::G4, "Q8_0"), ("models/4b/medgemma-4b-it-Q6_K.gguf", false, Family::G4, "Q6_K"),
            ("models/4b/medgemma-4b-it-Q5_K_M.gguf", false, Family::G4, "Q5_K_M"), ("models/4b/medgemma-4b-it-Q4_K_M.gguf", false, Family::G4, "Q4_K_M"),
            ("models/4b/mmproj-F16.gguf", true, Family::G4, "F16"), ("models/4b/mmproj-BF16.gguf", true, Family::G4, "BF16"),
            ("models/4b/google_medgemma-4b-it-Q4_K_M.gguf", false, Family::G4, "Q4_K_M"), ("models/4b/mmproj-google_medgemma-4b-it-f16.gguf", true, Family::G4, "F16"),   // bartowski 4B
            ("models/4b/mmproj-model-F16.gguf", true, Family::G4, "F16"), ("models/4b/medgemma-4b-it-mmproj-f16.gguf", true, Family::G4, "F16"),
            ("models/4b/mmproj-medgemma-4b-it-Q8_0.gguf", true, Family::G4, "Q8_0"), ("models/4b/medgemma-4b-it.mmproj-Q8_0.gguf", true, Family::G4, "Q8_0"),
            ("models/4b/medgemma-4b-it.F16-mmproj.gguf", true, Family::G4, "F16"),
            // kelkalot 4B 8-bit pair
            ("models/4b/medgemma-4b-it-Q8_0.gguf", false, Family::G4, "Q8_0"), ("models/4b/mmproj-medgemma-4b-it-Q8_0.gguf", true, Family::G4, "Q8_0"),
            // mradermacher 27B (static quants use `<model>.<quant>.gguf` and `<model>.mmproj-<quant>.gguf`)
            ("models/27b/medgemma-27b-multimodal.Q8_0.gguf", false, Family::G27, "Q8_0"), ("models/27b/medgemma-27b-multimodal.mmproj-Q8_0.gguf", true, Family::G27, "Q8_0"),
            ("models/27b/medgemma-27b-multimodal.mmproj-f16.gguf", true, Family::G27, "F16"), ("models/27b/medgemma-27b-multimodal.Q4_K_M.gguf", false, Family::G27, "Q4_K_M"),
            ("models/27b/medgemma-27b-multimodal.i1-Q4_K_M.gguf", false, Family::G27, "Q4_K_M"),
            // 16-bit exports (your own conversions)
            ("models/27b/medgemma-27b-it-f16.gguf", false, Family::G27, "F16"), ("models/27b/medgemma-27b-it-bf16.gguf", false, Family::G27, "BF16"),
            ("models/4b/medgemma-4b-mammography-f16.gguf", false, Family::G4, "F16"), ("models/4b/mmproj-medgemma-4b-mammography-f16.gguf", true, Family::G4, "F16"),
        ];
        for (path, mm, fam, q) in t {
            let f = classify(Path::new(path), 1).unwrap();
            assert!(f.is_mmproj == *mm && f.family == Some(*fam) && f.quant == *q && !f.text_only, "{path}: {f:?}");
        }
        assert!(classify(Path::new("models/27b/medgemma-27b-text-it-Q4_K_M.gguf"), 1).unwrap().text_only);   // text-only 27B is never chosen
        assert!(!classify(Path::new("models/27b/contextual-mammo-27b-Q8_0.gguf"), 1).unwrap().text_only);    // "context" is not "text"
    }
    #[test] fn split_gguf_parts_are_rejected_with_advice() {
        assert!(is_split_part("gemma-3-27b-it-f16-00001-of-00002.gguf") && is_split_part("model-00002-of-00010.gguf"));
        assert!(!is_split_part("medgemma-27b-it-Q8_0.gguf") && !is_split_part("mmproj-F16.gguf"));
        let d = layout("split", &[("27b/medgemma-27b-it-Q8_0-00001-of-00002.gguf", "hdr-27b-q8.gguf"), ("27b/mmproj-F16.gguf", "hdr-clip-5376.gguf")]);
        let inv = scan(&d).unwrap();
        assert!(variants(&inv).is_empty());
        let e = explain_empty(&inv); assert!(e.contains("SPLIT GGUF") && e.contains("single-file"), "{e}");
    }

    // ---- explicit selection (no automatic policy) ----
    #[test] fn find_returns_exactly_the_file_for_the_explicit_choice() {
        let i = inv();
        let a = find(&i, Family::G27, Precision::Bit8).unwrap(); assert!(a.model.ends_with("medgemma-27b-it-Q8_0.gguf") && a.multimodal);
        let b = find(&i, Family::G27, Precision::Bit16).unwrap(); assert!(b.model.ends_with("medgemma-27b-it-F16.gguf"));
        let c = find(&i, Family::G4, Precision::Bit8).unwrap(); assert!(c.model.ends_with("medgemma-4b-it-Q8_0.gguf"));
        let d = find(&i, Family::G4, Precision::Bit16).unwrap(); assert!(d.model.ends_with("medgemma-4b-it-F16.gguf"));
    }
    #[test] fn other_quantizations_are_never_offered() {
        let only_q4 = Inventory { files: vec![f("medgemma-4b-it-Q4_K_M.gguf", 2.5), f("mmproj-medgemma-4b-it-F16.gguf", 0.85), f("medgemma-27b-it-Q4_K_M.gguf", 16.5), f("mmproj-medgemma-27b-it-F16.gguf", 0.9)] };
        assert!(variants(&only_q4).is_empty()); assert!(default_choice(&only_q4).is_none());
        assert!(explain_empty(&only_q4).contains("8-bit"), "{}", explain_empty(&only_q4));
    }
    #[test] fn variants_come_in_the_fixed_order_and_the_default_is_the_first_present_one_never_by_ram() {
        let v: Vec<_> = variants(&inv()).iter().map(|p| (p.family, p.precision)).collect();
        assert_eq!(v, vec![(Family::G4, Precision::Bit8), (Family::G4, Precision::Bit16), (Family::G27, Precision::Bit8), (Family::G27, Precision::Bit16)]);
        assert_eq!(default_choice(&inv()), Some((Family::G4, Precision::Bit8)));
        let only27 = Inventory { files: inv().files.into_iter().filter(|x| x.family == Some(Family::G27)).collect() };
        assert_eq!(default_choice(&only27), Some((Family::G27, Precision::Bit8)));
    }
    #[test] fn a_missing_27b_projector_removes_27b_but_4b_without_projector_stays_text_only() {
        let mut i = inv(); i.files.retain(|x| !(x.is_mmproj && x.family == Some(Family::G27)));
        assert!(find(&i, Family::G27, Precision::Bit8).is_none());
        i.files.retain(|x| !(x.is_mmproj && x.family == Some(Family::G4)));
        let p = find(&i, Family::G4, Precision::Bit8).unwrap(); assert!(!p.multimodal && p.note.contains("TEXT-ONLY"));
    }
    #[test] fn text_only_27b_is_never_used() {
        let i = Inventory { files: vec![f("medgemma-27b-text-it-Q8_0.gguf", 28.0), f("mmproj-medgemma-27b-it-F16.gguf", 0.9)] };
        assert!(find(&i, Family::G27, Precision::Bit8).is_none()); assert!(explain_empty(&i).contains("text-only"));
    }
    #[test] fn q8_k_xl_counts_as_8bit_and_bf16_as_16bit_and_the_canonical_tag_wins_a_tie() {
        let i = Inventory { files: vec![f("medgemma-4b-it-UD-Q8_K_XL.gguf", 5.0), f("medgemma-4b-it-Q8_0.gguf", 4.1), f("medgemma-4b-it-bf16.gguf", 7.8), f("mmproj-F16.gguf", 0.8)] };
        assert!(find(&i, Family::G4, Precision::Bit8).unwrap().model.ends_with("medgemma-4b-it-Q8_0.gguf"));
        assert!(find(&i, Family::G4, Precision::Bit16).unwrap().model.ends_with("medgemma-4b-it-bf16.gguf"));
    }
    #[test] fn the_required_layout_pairs_each_family_with_its_own_projector() {
        let d = layout("ok", &[("models/27b/medgemma-27b-it-Q8_0.gguf", "hdr-27b-q8.gguf"), ("models/27b/mmproj-F16.gguf", "hdr-clip-5376.gguf"),
                               ("models/4b/medgemma-4b-it-Q4_K_M.gguf", "hdr-4b-q4km.gguf"), ("models/4b/mmproj-F16.gguf", "hdr-clip-2560.gguf")]);
        let inv = scan(&d.join("models")).unwrap();
        assert!(inv.files.iter().all(|f| f.problem.is_none()));
        let p = find(&inv, Family::G27, Precision::Bit8).unwrap(); assert!(p.multimodal && p.mmproj.unwrap().to_string_lossy().contains("27b"));
        assert!(find(&inv, Family::G4, Precision::Bit8).is_none(), "the 4B file here is Q4_K_M: not selectable");
    }
    #[test] fn a_27b_projector_in_the_wrong_place_is_reported_and_27b_is_unavailable() {
        let d = layout("bad", &[("models/27b/medgemma-27b-it-Q8_0.gguf", "hdr-27b-q8.gguf"), ("models/27b/mmproj-F16.gguf", "hdr-clip-2560.gguf")]);
        let inv = scan(&d.join("models")).unwrap();
        assert!(find(&inv, Family::G27, Precision::Bit8).is_none());
        let e = explain_empty(&inv); assert!(e.contains("27B") && e.contains("4B projector"), "{e}");
    }
    #[test] fn a_27b_file_in_the_4b_folder_is_caught() {
        let d = layout("misplaced", &[("models/4b/medgemma-4b-it-Q8_0.gguf", "hdr-27b-q8.gguf"), ("models/4b/mmproj-F16.gguf", "hdr-clip-2560.gguf")]);
        let e = explain_empty(&scan(&d.join("models")).unwrap()); assert!(e.contains("62 layers") || e.contains("27B"), "{e}");
    }
    #[test] fn own_fine_tunes_with_arbitrary_names_are_found_by_header() {
        let d = layout("ft_flat", &[("mine/mammo-ft-q8_0.gguf", "hdr-27b-q8.gguf"), ("mine/mammo-ft-mmproj-f16.gguf", "hdr-clip-5376.gguf")]);
        let inv = scan(&d.join("mine")).unwrap();
        let p = find(&inv, Family::G27, Precision::Bit8).unwrap(); assert!(p.mmproj.unwrap().ends_with("mammo-ft-mmproj-f16.gguf"));
    }
    #[test] fn a_wrong_file_name_never_overrides_the_header() {
        let d = layout("swapped", &[("mix/medgemma-4b-it-Q8_0.gguf", "hdr-27b-q8.gguf"), ("mix/mmproj-medgemma-4b-it-F16.gguf", "hdr-clip-5376.gguf")]);
        let inv = scan(&d.join("mix")).unwrap();
        assert!(find(&inv, Family::G4, Precision::Bit8).is_none()); assert!(find(&inv, Family::G27, Precision::Bit8).is_some(), "62 layers = 27B whatever the name claims");
    }
}
