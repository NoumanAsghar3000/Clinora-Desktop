//! Self-trained MedGemma 27B and 4B, each 8-bit and 16-bit: detection by FILE CONTENT, independence of the two families,
//! 8-bit preference, GPU planning through the real `prepare_with`, and refusal of files that are not Gemma 3.
//! The GGUF files are synthetic HEADERS written here (the app only ever reads the metadata section), so every rule is
//! exercised with exactly the numbers a real 27B / 4B file carries: 62 layers / 5376 wide and 34 layers / 2560 wide.
use mg_core::{requirements::Precision, select::*, GIB};
// only the Linux-only module (sparse multi-GB files) below uses these: importing them unconditionally is an "unused import" warning on Windows
#[cfg(unix)]
use mg_core::{backend::{check_load, prepare_with, revalidate, startup_choices, Prep}, config::Config, hw::Hardware, requirements::{CPU_UNAVAILABLE, GPU_UNAVAILABLE}};
use std::{fs, path::{Path, PathBuf}};

#[derive(Clone, Copy)]
enum Kind { Model { layers: u32, width: u32, ftype: u32 }, Projector { dim: u32 } }
type Item = (&'static str, Kind, f64);

// llama_ftype: 7 = 8-bit (Q8_0), 1 = 16-bit float (F16)
const A8: Item = ("alpha-final.gguf", Kind::Model { layers: 62, width: 5376, ftype: 7 }, 27.2);
const A16: Item = ("alpha-full-precision.gguf", Kind::Model { layers: 62, width: 5376, ftype: 1 }, 51.0);
const AV: Item = ("alpha-vision.gguf", Kind::Projector { dim: 5376 }, 0.9);
const B8: Item = ("beta-final.gguf", Kind::Model { layers: 34, width: 2560, ftype: 7 }, 4.1);
const B16: Item = ("beta-full.gguf", Kind::Model { layers: 34, width: 2560, ftype: 1 }, 7.8);
const BV: Item = ("beta-vision.gguf", Kind::Projector { dim: 2560 }, 0.85);

enum V<'a> { S(&'a str), U(u32) }

fn write_gguf(path: &Path, kvs: &[(&str, V)]) { write_gguf_t(path, kvs, &[]); }

/// `tensors`: (name, dims, ggml type id). Written as a real GGUF tensor table after the metadata.
fn write_gguf_t(path: &Path, kvs: &[(&str, V)], tensors: &[(&str, &[u64], u32)]) {
    let mut b: Vec<u8> = b"GGUF".to_vec();
    b.extend(3u32.to_le_bytes()); b.extend((tensors.len() as u64).to_le_bytes()); b.extend((kvs.len() as u64).to_le_bytes());
    for (k, v) in kvs {
        b.extend((k.len() as u64).to_le_bytes()); b.extend(k.as_bytes());
        match v {
            V::S(s) => { b.extend(8u32.to_le_bytes()); b.extend((s.len() as u64).to_le_bytes()); b.extend(s.as_bytes()); }
            V::U(n) => { b.extend(4u32.to_le_bytes()); b.extend(n.to_le_bytes()); }
        }
    }
    for (name, dims, ty) in tensors {
        b.extend((name.len() as u64).to_le_bytes()); b.extend(name.as_bytes());
        b.extend((dims.len() as u32).to_le_bytes()); for d in *dims { b.extend(d.to_le_bytes()); }
        b.extend(ty.to_le_bytes()); b.extend(0u64.to_le_bytes());
    }
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b).unwrap();
}

fn write_item(dir: &Path, name: &str, kind: Kind) {
    let p = dir.join(name);
    match kind {
        Kind::Model { layers, width, ftype } => write_gguf(&p, &[
            ("general.architecture", V::S("gemma3")), ("general.name", V::S("medgemma-selftrained")),
            ("gemma3.block_count", V::U(layers)), ("gemma3.embedding_length", V::U(width)), ("general.file_type", V::U(ftype)),
        ]),
        Kind::Projector { dim } => write_gguf(&p, &[
            ("general.architecture", V::S("clip")), ("clip.projector_type", V::S("gemma3")),
            ("clip.vision.projection_dim", V::U(dim)), ("general.file_type", V::U(1)),
        ]),
    }
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("mg_self_{name}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&d); fs::create_dir_all(&d).unwrap();
    d
}

/// Writes the headers into a fresh folder and returns the scanned inventory with realistic file sizes applied.
fn folder(name: &str, items: &[Item]) -> (PathBuf, Inventory) {
    let d = tmp(name);
    for (n, k, _) in items { write_item(&d, n, *k); }
    let mut inv = scan(&d).unwrap();
    for f in inv.files.iter_mut() {
        let n = f.path.file_name().unwrap().to_string_lossy().to_string();
        if let Some((_, _, gb)) = items.iter().find(|(x, _, _)| *x == n) { f.size = (gb * GIB as f64) as u64; }
    }
    (d, inv)
}

fn pick(inv: &Inventory, f: Family, p: Precision) -> Option<Plan> { find(inv, f, p) }
fn file_name(p: &Plan) -> String { p.model.file_name().unwrap().to_string_lossy().to_string() }

#[test]
fn all_six_files_are_recognised_by_content_in_a_flat_folder_with_meaningless_names() {
    let (_, inv) = folder("flat", &[A8, A16, AV, B8, B16, BV]);
    assert!(inv.files.iter().all(|f| f.problem.is_none()), "{:?}", inv.files.iter().map(|f| (&f.path, &f.problem)).collect::<Vec<_>>());
    let get = |n: &str| inv.files.iter().find(|f| f.path.ends_with(n)).unwrap().clone();
    for (n, fam, q) in [("alpha-final.gguf", Family::G27, "Q8_0"), ("alpha-full-precision.gguf", Family::G27, "F16"),
                        ("beta-final.gguf", Family::G4, "Q8_0"), ("beta-full.gguf", Family::G4, "F16")] {
        let f = get(n); assert!(!f.is_mmproj, "{n}"); assert_eq!((f.family, f.quant.as_str()), (Some(fam), q), "{n}");
    }
    let (av, bv) = (get("alpha-vision.gguf"), get("beta-vision.gguf"));
    assert!(av.is_mmproj && bv.is_mmproj, "projectors are found by architecture 'clip', not by a 'mmproj' file name");
    assert_eq!((av.family, bv.family), (Some(Family::G27), Some(Family::G4)));
}

#[test]
fn all_four_explicit_choices_resolve_to_their_own_file_and_projector() {
    let (_, inv) = folder("both", &[A8, A16, AV, B8, B16, BV]);
    for (fam, prec, file, mm) in [(Family::G27, Precision::Bit8, "alpha-final.gguf", "alpha-vision.gguf"), (Family::G27, Precision::Bit16, "alpha-full-precision.gguf", "alpha-vision.gguf"),
                                  (Family::G4, Precision::Bit8, "beta-final.gguf", "beta-vision.gguf"), (Family::G4, Precision::Bit16, "beta-full.gguf", "beta-vision.gguf")] {
        let p = pick(&inv, fam, prec).unwrap_or_else(|| panic!("{fam:?} {prec:?}"));
        assert_eq!(p.model.file_name().unwrap().to_string_lossy(), file); assert!(p.multimodal && p.mmproj.as_ref().unwrap().ends_with(mm), "{fam:?} must use ITS OWN projector");
    }
    assert_eq!(variants(&inv).len(), 4);
}

#[test]
fn each_model_works_completely_on_its_own() {
    let (_, only27) = folder("only27", &[A8, A16, AV]);
    assert!(pick(&only27, Family::G27, Precision::Bit8).is_some() && pick(&only27, Family::G27, Precision::Bit16).is_some() && pick(&only27, Family::G4, Precision::Bit8).is_none());
    let (_, only4) = folder("only4", &[B8, B16, BV]);
    assert!(pick(&only4, Family::G4, Precision::Bit8).is_some() && pick(&only4, Family::G27, Precision::Bit8).is_none());
    let (_, no27v) = folder("no27v", &[A8, B8, BV]);
    assert!(pick(&no27v, Family::G27, Precision::Bit8).is_none() && pick(&no27v, Family::G4, Precision::Bit8).is_some(), "no 27B projector only removes 27B");
    let (_, no4v) = folder("no4v", &[A8, AV, B8]);
    assert!(pick(&no4v, Family::G27, Precision::Bit8).is_some() && !pick(&no4v, Family::G4, Precision::Bit8).unwrap().multimodal, "4B without projector runs text-only");
}

#[test]
fn eight_and_sixteen_bit_are_independent_choices_whatever_the_file_names() {
    let (_, a16) = folder("a16", &[A16, AV]);
    assert!(pick(&a16, Family::G27, Precision::Bit8).is_none()); assert_eq!(pick(&a16, Family::G27, Precision::Bit16).unwrap().quant, "F16");
    assert_eq!(default_choice(&a16), Some((Family::G27, Precision::Bit16)), "the default is the first variant PRESENT, not one computed from RAM");
}

#[test]
fn content_beats_misleading_names_and_precision_labels() {
    // names are SWAPPED on purpose: the 27B file is called 4b, the 4B file is called 27b, and a 16-bit file claims Q4_K_M
    let d = tmp("swapped");
    write_item(&d, "medgemma-4b-it-Q8_0.gguf", Kind::Model { layers: 62, width: 5376, ftype: 7 });
    write_item(&d, "mmproj-medgemma-4b-it-F16.gguf", Kind::Projector { dim: 5376 });
    write_item(&d, "medgemma-27b-it-Q4_K_M.gguf", Kind::Model { layers: 34, width: 2560, ftype: 1 });
    write_item(&d, "mmproj-medgemma-27b-it-F16.gguf", Kind::Projector { dim: 2560 });
    let mut inv = scan(&d).unwrap();
    for f in inv.files.iter_mut() {
        let n = f.path.file_name().unwrap().to_string_lossy().to_string();
        f.size = ((if n.contains("mmproj") { 0.9 } else if n.contains("4b-it-Q8") { 27.2 } else { 7.8 }) * GIB as f64) as u64;
    }
    assert!(inv.files.iter().all(|f| f.problem.is_none()), "{:?}", inv.files.iter().map(|f| (&f.path, &f.problem)).collect::<Vec<_>>());
    let big = pick(&inv, Family::G27, Precision::Bit8).unwrap();
    assert_eq!(big.family, Family::G27, "62 layers / 5376 wide is the 27B whatever the file is called");
    assert!(big.model.ends_with("medgemma-4b-it-Q8_0.gguf") && big.mmproj.as_ref().unwrap().ends_with("mmproj-medgemma-4b-it-F16.gguf"));
    assert!(big.note.contains("content"), "the user is told the name was wrong: {}", big.note);
    let small = pick(&inv, Family::G4, Precision::Bit16).unwrap();
    assert_eq!((small.family, small.quant.as_str()), (Family::G4, "F16"), "header file type F16 beats the 'Q4_K_M' in the name");
    assert!(small.model.ends_with("medgemma-27b-it-Q4_K_M.gguf"));
}

#[test]
fn files_that_are_not_gemma3_are_refused_precisely() {
    let d = tmp("foreign");
    write_gguf(&d.join("mystery.gguf"), &[("general.architecture", V::S("llama")), ("llama.block_count", V::U(62)), ("llama.embedding_length", V::U(5376)), ("general.file_type", V::U(7))]);
    let e = explain_empty(&scan(&d).unwrap());
    assert_eq!(e, mg_core::requirements::ONLY_MEDGEMMA, "{e}");
    // a projector of another family is not accepted as a MedGemma projector
    let d2 = tmp("qwen");
    write_item(&d2, A8.0, A8.1);
    write_gguf(&d2.join("qwen-vision.gguf"), &[("general.architecture", V::S("clip")), ("clip.projector_type", V::S("qwen2vl")), ("clip.vision.projection_dim", V::U(3584))]);
    let e = explain_empty(&scan(&d2).unwrap());
    assert_eq!(e, mg_core::requirements::ONLY_MEDGEMMA, "{e}");
}

/// THE STRICT RESTRICTION: whatever name it carries, any file whose HEADER says it is another AI model is never offered, and the exact red warning is produced.
#[test]
fn other_ai_models_are_never_loadable_and_give_the_exact_warning() {
    let w = mg_core::requirements::ONLY_MEDGEMMA;
    assert_eq!(w, "Only medgemma 27 or 4 Billion multimodal in 8 or 16 bit loaded or connected to this app, not other model.");
    let cases: Vec<(&str, Vec<(&str, V)>)> = vec![
        // another architecture, even when it is called MedGemma and has MedGemma's geometry
        ("medgemma-27b-it-Q8_0.gguf", vec![("general.architecture", V::S("llama")), ("llama.block_count", V::U(62)), ("llama.embedding_length", V::U(5376)), ("general.file_type", V::U(7))]),
        ("qwen2-vl-7b-Q8_0.gguf", vec![("general.architecture", V::S("qwen2vl")), ("qwen2vl.block_count", V::U(28)), ("qwen2vl.embedding_length", V::U(3584)), ("general.file_type", V::U(7))]),
        // the other Gemma-3 sizes are other models too (1B: 26 layers, 12B: 48 layers), also when misnamed
        ("medgemma-4b-it-Q8_0.gguf", vec![("general.architecture", V::S("gemma3")), ("gemma3.block_count", V::U(26)), ("gemma3.embedding_length", V::U(1152)), ("general.file_type", V::U(7))]),
        ("gemma-3-12b-it-Q8_0.gguf", vec![("general.architecture", V::S("gemma3")), ("gemma3.block_count", V::U(48)), ("gemma3.embedding_length", V::U(3840)), ("general.file_type", V::U(7))]),
        // a Gemma-3 file with its own geometry that does NOT claim to be MedGemma
        ("my-assistant-Q8_0.gguf", vec![("general.architecture", V::S("gemma3")), ("gemma3.block_count", V::U(20)), ("gemma3.embedding_length", V::U(1000)), ("general.file_type", V::U(7))]),
    ];
    for (i, (name, kv)) in cases.iter().enumerate() {
        let d = tmp(&format!("foreign_case{i}"));
        write_gguf(&d.join(name), kv);
        let inv = scan(&d).unwrap();
        assert!(variants(&inv).is_empty(), "{name} must not be offered");
        for fam in [Family::G4, Family::G27] { for prec in [Precision::Bit8, Precision::Bit16] { assert!(find(&inv, fam, prec).is_none(), "{name}"); } }
        assert_eq!(inv.foreign_names(), vec![name.to_string()], "{name} is reported as another model");
        assert_eq!(explain_empty(&inv), w, "{name}");
    }
}

#[test]
fn a_foreign_model_next_to_real_medgemma_files_is_ignored_but_reported() {
    let (d, _) = folder("mixed", &[A8, AV, B8, BV]);
    write_gguf(&d.join("llama-3-8b-Q8_0.gguf"), &[("general.architecture", V::S("llama")), ("llama.block_count", V::U(32)), ("llama.embedding_length", V::U(4096)), ("general.file_type", V::U(7))]);
    let inv = scan(&d).unwrap();
    assert_eq!(variants(&inv).len(), 2, "the MedGemma files stay usable");
    assert_eq!(inv.foreign_names(), vec!["llama-3-8b-Q8_0.gguf".to_string()]);
    assert!(inv.files.iter().filter(|f| f.foreign).all(|f| f.family.is_none() && f.problem.as_deref() == Some(mg_core::requirements::ONLY_MEDGEMMA)));
}

#[test]
fn the_tiny_ci_model_is_accepted_only_because_it_claims_to_be_medgemma_4b() {
    let t = tmp("tinyci"); let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/tiny-gemma3.gguf");
    fs::copy(&data, t.join("medgemma-4b-it-F32.gguf")).unwrap();
    assert_eq!(variants(&scan(&t).unwrap()).len(), 1);
    let t2 = tmp("tinyci_unnamed"); fs::copy(&data, t2.join("some-model-F32.gguf")).unwrap();
    assert!(variants(&scan(&t2).unwrap()).is_empty(), "the same file without the MedGemma claim is not accepted");
}

/// A converter (convert_hf_to_gguf --outtype f16 / q8_0 / bf16, or a custom export) may leave `general.file_type` out. The tensor table
/// still says what the weights are, so 8-bit and 16-bit are told apart by CONTENT, whatever the file is called.
#[test]
fn precision_is_read_from_the_tensor_table_when_the_header_has_no_file_type() {
    let d = tmp("tensors");
    let kv = |layers: u32, width: u32| vec![("general.architecture", V::S("gemma3")), ("general.name", V::S("medgemma-selftrained")),
                                             ("gemma3.block_count", V::U(layers)), ("gemma3.embedding_length", V::U(width))];
    // (file, layers, width, type of the big matrices): 1 = F16, 8 = Q8_0, 30 = BF16
    let cases: [(&str, u32, u32, u32, &str); 4] = [
        ("run7-sixteen.gguf", 62, 5376, 1, "F16"), ("run7-eight.gguf", 62, 5376, 8, "Q8_0"),
        ("run9-small-sixteen.gguf", 34, 2560, 1, "F16"), ("run9-small-brain.gguf", 34, 2560, 30, "BF16"),
    ];
    for (name, layers, width, ty, _) in cases {
        // 1-D norm weights are F32 (type 0) in every real file; they must not decide the precision
        // small tensors (the file is "complete" once it is padded to the size the table implies)
        write_gguf_t(&d.join(name), &kv(layers, width), &[("output_norm.weight", &[256], 0), ("blk.0.ffn_up.weight", &[256, 512], ty), ("token_embd.weight", &[256, 1024], ty)]);
    }
    for (name, ..) in cases { fs::OpenOptions::new().write(true).open(d.join(name)).unwrap().set_len(2 << 20).unwrap(); }   // tensor data present
    let inv = scan(&d).unwrap();
    for (name, layers, _, _, want) in cases {
        let f = inv.files.iter().find(|f| f.path.ends_with(name)).unwrap();
        assert_eq!(f.quant, want, "{name}");
        assert_eq!(f.family, Some(if layers == 62 { Family::G27 } else { Family::G4 }), "{name}");
        assert!(f.problem.is_none(), "{name}: {:?}", f.problem);
    }
}

#[test]
fn a_damaged_or_missing_tensor_table_never_hides_a_model() {
    let d = tmp("badtensors");
    // tensor_count says 5 but the file ends right after the metadata (header-only export)
    let mut b: Vec<u8> = b"GGUF".to_vec();
    b.extend(3u32.to_le_bytes()); b.extend(5u64.to_le_bytes()); b.extend(4u64.to_le_bytes());
    for (k, v) in [("general.architecture", V::S("gemma3")), ("general.name", V::S("medgemma-selftrained")), ("gemma3.block_count", V::U(62)), ("gemma3.embedding_length", V::U(5376))] {
        b.extend((k.len() as u64).to_le_bytes()); b.extend(k.as_bytes());
        match v { V::S(s) => { b.extend(8u32.to_le_bytes()); b.extend((s.len() as u64).to_le_bytes()); b.extend(s.as_bytes()); } V::U(n) => { b.extend(4u32.to_le_bytes()); b.extend(n.to_le_bytes()); } }
    }
    fs::write(d.join("export.gguf"), b).unwrap();
    let inv = scan(&d).unwrap();
    let f = &inv.files[0];
    assert_eq!((f.family, f.problem.is_none(), f.quant.as_str()), (Some(Family::G27), true, "unknown"));
}

/// The word "text" in a FILE NAME marks MedGemma's text-only release, but a fine-tune may be called anything: the model's own metadata
/// name decides when it is there.
#[test]
fn a_file_name_with_the_word_text_does_not_hide_your_own_multimodal_fine_tune() {
    let build = |dir: &str, general_name: &str| {
        let d = tmp(dir);
        for (n, k) in [("mammo-text-reports-27b-final.gguf", Kind::Model { layers: 62, width: 5376, ftype: 7 }), ("vision-final.gguf", Kind::Projector { dim: 5376 })] { write_item(&d, n, k); }
        write_gguf(&d.join("mammo-text-reports-27b-final.gguf"), &[("general.architecture", V::S("gemma3")), ("general.name", V::S(general_name)),
            ("gemma3.block_count", V::U(62)), ("gemma3.embedding_length", V::U(5376)), ("general.file_type", V::U(7))]);
        scan(&d).unwrap()
    };
    // own fine-tune: metadata name has no "text" -> used
    let own = build("txt_own", "medgemma-mammo-ft");
    let p = pick(&own, Family::G27, Precision::Bit8).unwrap();
    assert_eq!(p.family, Family::G27); assert!(p.note.contains("'text'"), "{}", p.note);
    // the real text-only release names itself "text" in its metadata -> still excluded, with a precise message
    let text_only = build("txt_real", "medgemma-27b-text-it");
    let e = explain_empty(&text_only);
    assert!(e.contains("text-only") && e.contains("rename"), "{e}");
}

/// The tensor table implies a minimum file size. A model copied or downloaded only partly is refused with a precise message; the same
/// file, complete, is accepted.
#[test]
fn an_incomplete_copy_is_refused_precisely_and_the_complete_file_is_accepted() {
    let d = tmp("incomplete");
    let kv = vec![("general.architecture", V::S("gemma3")), ("general.name", V::S("medgemma-selftrained")), ("gemma3.block_count", V::U(34)), ("gemma3.embedding_length", V::U(2560)), ("general.file_type", V::U(1))];
    write_gguf_t(&d.join("beta-full.gguf"), &kv, &[("blk.0.ffn_up.weight", &[4096, 4096], 1)]);      // 4096*4096*2 = 32 MiB of F16 data
    write_item(&d, "beta-vision.gguf", Kind::Projector { dim: 2560 });
    let inv = scan(&d).unwrap();
    let f = inv.files.iter().find(|f| f.path.ends_with("beta-full.gguf")).unwrap();
    assert!(f.problem.as_deref().unwrap_or("").contains("INCOMPLETE"), "{:?}", f.problem);
    let e = explain_empty(&inv);
    assert!(e.contains("cannot be used") && e.contains("INCOMPLETE") && e.contains("copy it again"), "{e}");
    fs::OpenOptions::new().write(true).open(d.join("beta-full.gguf")).unwrap().set_len(40 << 20).unwrap();   // now the data is there
    let ok = scan(&d).unwrap();
    assert!(ok.files.iter().all(|f| f.problem.is_none()), "{:?}", ok.files.iter().map(|f| &f.problem).collect::<Vec<_>>());
    assert_eq!(pick(&ok, Family::G4, Precision::Bit16).unwrap().family, Family::G4);
}

fn raw_header(version: u32, tensors: u64, kvs: u64, body: &[u8]) -> Vec<u8> {
    let mut b: Vec<u8> = b"GGUF".to_vec();
    b.extend(version.to_le_bytes()); b.extend(tensors.to_le_bytes()); b.extend(kvs.to_le_bytes()); b.extend(body);
    b
}
fn kv_key(k: &str) -> Vec<u8> { let mut b = (k.len() as u64).to_le_bytes().to_vec(); b.extend(k.as_bytes()); b }

/// Runs `f` on a thread and fails (instead of hanging the whole test run) when it does not finish: a corrupt header must never loop.
fn finishes_within<T: Send + 'static>(secs: u64, f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || { let _ = tx.send(f()); });
    rx.recv_timeout(std::time::Duration::from_secs(secs)).expect("reading a corrupt header hung or panicked")
}

#[test]
fn damaged_headers_give_clean_errors_never_a_panic_or_a_hang() {
    use mg_core::gguf::read_info;
    let d = tmp("corrupt");
    let w = |name: &str, bytes: &[u8]| { let p = d.join(name); fs::write(&p, bytes).unwrap(); p };
    // 1) arrays whose declared length is absurd / would overflow / would seek backwards
    let mut huge_arr = kv_key("tokenizer.ggml.tokens"); huge_arr.extend(9u32.to_le_bytes()); huge_arr.extend(4u32.to_le_bytes()); huge_arr.extend(u64::MAX.to_le_bytes());   // u32 array, 2^64-1 entries
    let mut str_arr = kv_key("tokenizer.ggml.tokens"); str_arr.extend(9u32.to_le_bytes()); str_arr.extend(8u32.to_le_bytes()); str_arr.extend(1_000_000u64.to_le_bytes());
    str_arr.extend((1u64 << 63).to_le_bytes());                                                                                                                    // first string "length" 2^63 (negative as i64)
    let mut long_str = kv_key("general.description"); long_str.extend(8u32.to_le_bytes()); long_str.extend((1u64 << 40).to_le_bytes());                          // string far past the end of the file
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("huge-array.gguf", raw_header(3, 0, 1, &huge_arr)),
        ("string-array.gguf", raw_header(3, 0, 1, &str_arr)),
        ("long-string.gguf", raw_header(3, 0, 1, &long_str)),
        ("kv-count.gguf", raw_header(3, 0, 1 << 40, b"")),
        ("version-0.gguf", raw_header(0, 0, 0, b"")),
        ("version-99.gguf", raw_header(99, 0, 0, b"")),
        ("empty.gguf", vec![]),
        ("magic-only.gguf", b"GGUF".to_vec()),
        ("not-gguf.gguf", b"PK\x03\x04 this is a zip, not a model".to_vec()),
    ];
    for (name, bytes) in &cases {
        let p = w(name, bytes);
        let r = finishes_within(20, move || read_info(&p));
        assert!(r.is_err(), "{name} must be rejected, got {r:?}");
    }
    // big-endian files are named as such
    let be = w("be.gguf", &[b"GGUF".as_slice(), &3u32.to_be_bytes(), &[0u8; 16]].concat());
    assert!(read_info(&be).unwrap_err().contains("big-endian"), "{:?}", read_info(&be));
    // oversized tensor counts / dimension counts are ignored (the metadata still identifies the file), not followed
    let mut meta = kv_key("general.architecture"); meta.extend(8u32.to_le_bytes()); meta.extend(6u64.to_le_bytes()); meta.extend(b"gemma3");
    let p = w("tensors-huge.gguf", &raw_header(3, u64::MAX, 1, &meta));
    let i = finishes_within(20, move || read_info(&p)).unwrap(); assert_eq!((i.arch.as_str(), i.weight_type, i.expected_min_size), ("gemma3", None, None));
}

/// Truncating a valid header at EVERY byte and flipping/ruining bytes at pseudo-random places: always Ok or Err, never a panic or a hang.
#[test]
fn every_truncation_and_thousands_of_mutations_are_survived() {
    use mg_core::gguf::read_info;
    let d = tmp("fuzz");
    let kv = vec![("general.architecture", V::S("gemma3")), ("general.name", V::S("medgemma-selftrained")), ("gemma3.block_count", V::U(62)), ("gemma3.embedding_length", V::U(5376)), ("general.file_type", V::U(7))];
    write_gguf_t(&d.join("base.gguf"), &kv, &[("output_norm.weight", &[5376], 0), ("blk.0.ffn_up.weight", &[5376, 21504], 8), ("token_embd.weight", &[5376, 262144], 8)]);
    let base = fs::read(d.join("base.gguf")).unwrap();
    let probe = d.join("probe.gguf");
    let outcome = finishes_within(120, move || {
        let (mut ok, mut err) = (0u32, 0u32);
        let mut run = |bytes: &[u8]| { fs::write(&probe, bytes).unwrap(); if read_info(&probe).is_ok() { ok += 1 } else { err += 1 } };
        for cut in 0..=base.len() { run(&base[..cut]); }                                              // every truncation point
        let mut x: u64 = 0x9E3779B97F4A7C15;
        let mut next = || { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x };
        for _ in 0..3000 {                                                                             // random single-byte damage
            let mut m = base.clone(); let at = (next() as usize) % m.len(); m[at] = next() as u8; run(&m);
        }
        for _ in 0..1500 {                                                                             // 8-byte windows set to 0xFF: huge counts / lengths
            let mut m = base.clone(); let at = (next() as usize) % (m.len() - 8); for b in &mut m[at..at + 8] { *b = 0xFF; } run(&m);
        }
        (ok, err)
    });
    assert!(outcome.0 > 0 && outcome.1 > 0, "expected both accepted and rejected inputs, got {outcome:?}");
}

/// All 63 non-empty subsets of the six files: for every explicit choice, `find` returns a file only when ITS OWN files are present and
/// valid (27B also needs its own projector), 4B and 27B never borrow from each other, and the folder's file ORDER never changes the result.
#[test]
fn every_combination_of_the_six_files_obeys_the_selection_invariants() {
    let all = [A8, A16, AV, B8, B16, BV];
    for mask in 1u32..64 {
        let items: Vec<Item> = all.iter().enumerate().filter(|(i, _)| mask & (1 << i) != 0).map(|(_, x)| *x).collect();
        let rev: Vec<Item> = items.iter().rev().copied().collect();
        let (_, inv) = folder(&format!("comb{mask}"), &items); let (_, inv_rev) = folder(&format!("combr{mask}"), &rev);
        let has = |n: &str| items.iter().any(|(x, ..)| *x == n);
        for (fam, prec, file, vision) in [(Family::G27, Precision::Bit8, "alpha-final.gguf", "alpha-vision.gguf"), (Family::G27, Precision::Bit16, "alpha-full-precision.gguf", "alpha-vision.gguf"),
                                           (Family::G4, Precision::Bit8, "beta-final.gguf", "beta-vision.gguf"), (Family::G4, Precision::Bit16, "beta-full.gguf", "beta-vision.gguf")] {
            let a = pick(&inv, fam, prec); let b = pick(&inv_rev, fam, prec);
            assert_eq!(a.as_ref().map(file_name), b.as_ref().map(file_name), "order changed the result: mask {mask} {fam:?} {prec:?}");
            let expect = has(file) && (fam == Family::G4 || has(vision));
            assert_eq!(a.is_some(), expect, "mask {mask} {fam:?} {prec:?}");
            if let Some(p) = a { assert_eq!(file_name(&p), file); if has(vision) { assert!(p.mmproj.as_ref().unwrap().ends_with(vision), "own projector, mask {mask}"); } else { assert!(!p.multimodal); } }
        }
    }
}

fn health_lines(inv: &Inventory) -> std::collections::HashMap<String, String> {
    health(inv).lines.iter().filter_map(|l| l.split_once('=').map(|(k, v)| (k.to_string(), v.to_string()))).collect()
}

/// The doctor's health report: per-family readiness, how every file was identified, and every problem, in a stable KEY=VALUE format.
#[test]
fn the_health_report_says_exactly_what_works_and_why() {
    // everything present
    let (_, all) = folder("h_all", &[A8, A16, AV, B8, B16, BV]);
    let h = health_lines(&all);
    assert_eq!((h["HEALTH.verdict"].as_str(), h["HEALTH.family.27B"].as_str(), h["HEALTH.family.4B"].as_str(), h["HEALTH.files"].as_str()), ("OK", "ready", "ready", "6"));
    for n in 0..6 { assert_eq!(h[&format!("HEALTH.file.{n}.state")], "ok"); assert_eq!(h[&format!("HEALTH.file.{n}.header")], "read"); }
    // the precision of a file with a meaningless name came from the header
    let q: Vec<(&String, &String)> = h.iter().filter(|(k, _)| k.ends_with(".quant_source")).collect();
    assert!(q.iter().all(|(_, v)| v.as_str() == "file_type"), "{q:?}");
    // 27B without its projector, 4B complete -> degraded, with the reason per family
    let (_, no_av) = folder("h_noav", &[A8, B8, BV]);
    let h = health_lines(&no_av);
    assert_eq!((h["HEALTH.verdict"].as_str(), h["HEALTH.family.27B"].as_str(), h["HEALTH.family.4B"].as_str()), ("DEGRADED", "no-projector", "ready"));
    // 4B weights without projector: usable but text-only
    let (_, txt) = folder("h_txt", &[B16]);
    let h = health_lines(&txt);
    assert_eq!((h["HEALTH.verdict"].as_str(), h["HEALTH.family.4B"].as_str(), h["HEALTH.family.27B"].as_str()), ("DEGRADED", "text-only", "absent"));
    // nothing usable
    let (_, only_vision) = folder("h_vis", &[AV, BV]);
    assert_eq!(health_lines(&only_vision)["HEALTH.verdict"], "BROKEN");
    assert_eq!(health_lines(&Inventory::default())["HEALTH.verdict"], "EMPTY");
}

#[test]
fn the_health_report_names_incomplete_wrong_and_unreadable_files() {
    let d = tmp("h_bad");
    // incomplete 4B (tensor table needs 32 MiB, file is tiny)
    let kv = vec![("general.architecture", V::S("gemma3")), ("general.name", V::S("medgemma-selftrained")), ("gemma3.block_count", V::U(34)), ("gemma3.embedding_length", V::U(2560))];
    write_gguf_t(&d.join("cut-off.gguf"), &kv, &[("blk.0.ffn_up.weight", &[4096, 4096], 1)]);
    // wrong architecture
    write_gguf(&d.join("llama.gguf"), &[("general.architecture", V::S("llama")), ("llama.block_count", V::U(62)), ("llama.embedding_length", V::U(5376))]);
    // unreadable (>1 MiB of garbage)
    fs::write(d.join("garbage.gguf"), vec![7u8; 2 << 20]).unwrap();
    let inv = scan(&d).unwrap();
    let h = health_lines(&inv);
    assert_eq!(h["HEALTH.verdict"], "BROKEN");
    let find = |name: &str| (0..3).find(|n| h[&format!("HEALTH.file.{n}.name")] == name).unwrap();
    let (a, b, c) = (find("cut-off.gguf"), find("llama.gguf"), find("garbage.gguf"));
    assert!(h[&format!("HEALTH.file.{a}.detail")].contains("INCOMPLETE")); assert_eq!(h[&format!("HEALTH.file.{a}.state")], "bad");
    assert!(h[&format!("HEALTH.file.{b}.detail")].contains("Only medgemma 27 or 4 Billion multimodal")); assert_eq!(h[&format!("HEALTH.file.{b}.state")], "bad");
    assert_eq!(h[&format!("HEALTH.file.{c}.header")], "unreadable"); assert!(h[&format!("HEALTH.file.{c}.detail")].contains("cannot read the GGUF header"));
    assert_eq!(h["HEALTH.family.4B"], "broken");
}

// ---------------------------------------------------------------------------------------------------------------------
// The REAL prepare_with (the function the app calls): explicit pick, memory requirement table, CPU / GPU availability.
// Needs real multi-GB file sizes, which are only cheap as sparse files, so these run on the Linux job.
// ---------------------------------------------------------------------------------------------------------------------
#[cfg(unix)]
mod prepare {
    use super::*;

    fn real_sizes(name: &str, items: &[Item]) -> PathBuf {
        let d = tmp(name);
        for (n, k, gb) in items {
            write_item(&d, n, *k);
            fs::OpenOptions::new().write(true).open(d.join(n)).unwrap().set_len((gb * GIB as f64) as u64).unwrap();   // sparse
        }
        d
    }
    fn engines(cpu: bool, gpu: bool) -> PathBuf {
        let e = tmp(&format!("eng_{cpu}_{gpu}"));
        for (sub, on) in [("cpu", cpu), ("vulkan", gpu)] {
            if !on { continue; }
            fs::create_dir_all(e.join("backend").join(sub)).unwrap();
            fs::write(e.join("backend").join(sub).join("llama-server"), b"stub").unwrap();
        }
        e
    }
    fn hw(total_gb: u64, vram_gb: u64, gpu_ok: bool) -> Hardware {
        Hardware { total_ram: total_gb * GIB, free_ram: 2 * GIB, gpu_ok, gpu_name: "Test GPU".into(), vram: vram_gb * GIB, vulkan_loader: gpu_ok }
    }
    fn cfg(dir: &Path, compute: &str, model: &str, quant: &str) -> Config { Config { compute: compute.into(), model_dir: dir.display().to_string(), model: model.into(), quant: quant.into(), ..Default::default() } }
    fn blocked(r: Result<(Plan, Compute, String), Prep>) -> String { match r { Err(Prep::Blocked(m)) => m, Err(e) => panic!("expected Blocked, got {e:?}"), Ok(_) => panic!("expected Blocked, it loaded") } }

    #[test]
    fn free_ram_plays_no_role_only_installed_ram_and_the_table_do() {
        let d = real_sizes("table", &[A8, A16, AV, B8, B16, BV]); let e = engines(true, false);
        // almost nothing is FREE (2 GB) but 64 GB are installed: 27B 8-bit is allowed
        let (p, c, _) = prepare_with(&cfg(&d, "cpu", "27b", "8bit"), &hw(64, 0, false), &e).unwrap();
        assert_eq!((p.family, p.precision, c), (Family::G27, Precision::Bit8, Compute::Cpu));
        for (gb, model, quant, ok) in [(63, "27b", "8bit", false), (64, "27b", "8bit", true), (95, "27b", "16bit", false), (96, "27b", "16bit", true),
                                       (11, "4b", "8bit", false), (12, "4b", "8bit", true), (23, "4b", "16bit", false), (24, "4b", "16bit", true)] {
            let r = prepare_with(&cfg(&d, "cpu", model, quant), &hw(gb, 0, false), &e);
            if ok { assert!(r.is_ok(), "{gb} GB {model} {quant}: {:?}", r.err()); } else { let m = blocked(r); assert!(m.contains("needs at least") && m.contains(&format!("{gb} GB")), "{m}"); }
        }
    }
    #[test]
    fn a_pick_that_fails_the_requirement_is_refused_never_replaced_by_a_smaller_model() {
        let d = real_sizes("norepl", &[A8, AV, B8, BV]); let e = engines(true, false);
        let m = blocked(prepare_with(&cfg(&d, "cpu", "27b", "8bit"), &hw(32, 0, false), &e));
        assert!(m.contains("MedGemma 27B 8-bit") && m.contains("64 GB"), "{m}");
    }
    #[test]
    fn nothing_chosen_yet_uses_the_first_present_variant_whatever_the_ram() {
        let d = real_sizes("dflt", &[A8, AV, B8, BV]); let e = engines(true, false);
        let (p, _, _) = prepare_with(&cfg(&d, "cpu", "", ""), &hw(128, 0, false), &e).unwrap();
        assert_eq!((p.family, p.precision), (Family::G4, Precision::Bit8), "same answer on a 128 GB machine as on a 16 GB one");
    }
    #[test]
    fn a_missing_variant_is_a_warning_naming_it_not_a_silent_switch() {
        let d = real_sizes("missing", &[B8, BV]); let e = engines(true, false);
        let m = blocked(prepare_with(&cfg(&d, "cpu", "27b", "16bit"), &hw(128, 0, false), &e));
        assert!(m.contains("MedGemma 27B 16-bit") && m.contains("not found"), "{m}");
    }
    #[test]
    fn processor_availability_gives_the_exact_red_messages_and_never_falls_back() {
        let d = real_sizes("proc", &[B8, BV]);
        assert_eq!(blocked(prepare_with(&cfg(&d, "gpu", "4b", "8bit"), &hw(32, 0, false), &engines(true, false))), GPU_UNAVAILABLE);          // no GPU
        assert_eq!(blocked(prepare_with(&cfg(&d, "gpu", "4b", "8bit"), &hw(32, 24, true), &engines(true, false))), GPU_UNAVAILABLE);          // GPU but no GPU engine
        assert_eq!(blocked(prepare_with(&cfg(&d, "gpu", "4b", "8bit"), &hw(32, 1, false), &engines(true, true))), GPU_UNAVAILABLE);           // GPU too small
        assert_eq!(blocked(prepare_with(&cfg(&d, "cpu", "4b", "8bit"), &hw(32, 24, true), &engines(false, true))), CPU_UNAVAILABLE);          // CPU engine missing
        let (_, c, _) = prepare_with(&cfg(&d, "gpu", "4b", "8bit"), &hw(32, 24, true), &engines(true, true)).unwrap(); assert_eq!(c, Compute::Gpu);
        assert_eq!(GPU_UNAVAILABLE, "GPU is not available in Current System"); assert_eq!(CPU_UNAVAILABLE, "CPU is not available in Current System");
    }
    #[test]
    fn a_second_model_needs_free_ram_and_the_first_one_never_does() {
        let d = real_sizes("dual", &[A8, A16, AV, B8, B16, BV]); let e = engines(true, false); let c = cfg(&d, "cpu", "", "");
        let free = |total: u64, free_gb: u64| Hardware { total_ram: total * GIB, free_ram: free_gb * GIB, ..hw(total, 0, false) };
        let msg = |r: Result<(Plan, Compute), Prep>| blocked(r.map(|(p, c)| (p, c, String::new())));
        // the FIRST model: free RAM is not looked at (0 GB free is fine, the installed-memory table decides)
        assert!(check_load(&c, &free(128, 0), &e, Family::G27, Precision::Bit8, &[]).is_ok());
        // 27B is loaded -> 4B: 8-bit 12 GB free, 16-bit 16 GB free
        let r27 = [(Family::G27, Precision::Bit8)];
        assert_eq!(msg(check_load(&c, &free(128, 11), &e, Family::G4, Precision::Bit8, &r27)), "At least 12 GB free RAM is required to load MedGemma 4B in 8-bit.");
        assert_eq!(msg(check_load(&c, &free(128, 15), &e, Family::G4, Precision::Bit16, &r27)), "At least 16 GB free RAM is required to load MedGemma 4B in 16-bit.");
        assert!(check_load(&c, &free(128, 12), &e, Family::G4, Precision::Bit8, &r27).is_ok()); assert!(check_load(&c, &free(128, 16), &e, Family::G4, Precision::Bit16, &r27).is_ok());
        // 4B is loaded -> 27B: 8-bit 48 GB free, 16-bit 64 GB free
        let r4 = [(Family::G4, Precision::Bit16)];
        assert_eq!(msg(check_load(&c, &free(128, 47), &e, Family::G27, Precision::Bit8, &r4)), "At least 48 GB free RAM is required to load MedGemma 27B in 8-bit.");
        assert_eq!(msg(check_load(&c, &free(128, 63), &e, Family::G27, Precision::Bit16, &r4)), "At least 64 GB free RAM is required to load MedGemma 27B in 16-bit.");
        assert!(check_load(&c, &free(128, 48), &e, Family::G27, Precision::Bit8, &r4).is_ok()); assert!(check_load(&c, &free(128, 64), &e, Family::G27, Precision::Bit16, &r4).is_ok());
        // the installed-memory table still applies to every model
        assert!(msg(check_load(&c, &free(60, 60), &e, Family::G27, Precision::Bit8, &r4)).contains("needs at least 64 GB"));
    }
    #[test]
    fn start_up_loads_what_was_loaded_last_time_and_asks_when_both_models_exist_and_nothing_is_remembered() {
        let d = real_sizes("startup", &[A8, AV, B8, BV]); let inv = scan(&d).unwrap();
        let mut c = cfg(&d, "cpu", "", "");
        assert!(startup_choices(&c, &inv).is_empty(), "both models present, nothing remembered: the Model Selection dialog asks");
        c.loaded = vec!["27b:8bit".into(), "4b:8bit".into()]; c.model = "4b".into();
        assert_eq!(startup_choices(&c, &inv), vec![(Family::G4, Precision::Bit8), (Family::G27, Precision::Bit8)], "both come back, the active one first");
        c.loaded = vec!["27b:16bit".into()]; c.model = String::new();
        assert!(startup_choices(&c, &inv).is_empty(), "a remembered variant that is no longer in the folder is not loaded");
        c.loaded = vec![]; c.model = "27b".into(); c.quant = "8bit".into();
        assert_eq!(startup_choices(&c, &inv), vec![(Family::G27, Precision::Bit8)]);
        let only4 = real_sizes("startup4", &[B8, B16, BV]); let i4 = scan(&only4).unwrap();
        assert_eq!(startup_choices(&cfg(&only4, "cpu", "", ""), &i4), vec![(Family::G4, Precision::Bit8)], "a single model family needs no dialog");
    }
    #[test]
    fn the_files_are_validated_again_right_before_the_engine_starts() {
        let d = real_sizes("reval", &[B8, BV]); let e = engines(true, false);
        let (plan, _) = check_load(&cfg(&d, "cpu", "", ""), &hw(32, 0, false), &e, Family::G4, Precision::Bit8, &[]).unwrap();
        assert!(revalidate(&d, &plan).is_ok());
        // the file is swapped for another AI model between the check and the start
        write_gguf_llama(&d.join(B8.0));
        let m = revalidate(&d, &plan).unwrap_err(); assert_eq!(m, mg_core::requirements::ONLY_MEDGEMMA);
        fs::remove_file(d.join(B8.0)).unwrap();
        assert!(revalidate(&d, &plan).unwrap_err().contains("changed"));
    }
    fn write_gguf_llama(p: &Path) {
        super::write_gguf(p, &[("general.architecture", super::V::S("llama")), ("llama.block_count", super::V::U(34)), ("llama.embedding_length", super::V::U(2560)), ("general.file_type", super::V::U(7))]);
        fs::OpenOptions::new().write(true).open(p).unwrap().set_len(5 * GIB).unwrap();
    }
    #[test]
    fn a_non_medgemma_model_in_the_folder_blocks_with_the_exact_warning() {
        let d = tmp("onlyforeign"); super::write_gguf(&d.join("llama-3-8b-Q8_0.gguf"), &[("general.architecture", super::V::S("llama")), ("llama.block_count", super::V::U(32)), ("llama.embedding_length", super::V::U(4096)), ("general.file_type", super::V::U(7))]);
        let e = engines(true, false);
        let r = check_load(&cfg(&d, "cpu", "4b", "8bit"), &hw(64, 0, false), &e, Family::G4, Precision::Bit8, &[]);
        match r { Err(Prep::Blocked(m)) => assert_eq!(m, mg_core::requirements::ONLY_MEDGEMMA), other => panic!("{:?}", other.err()) }
    }
    #[test]
    fn options_report_requirement_and_presence_for_the_menu() {
        let d = real_sizes("opts", &[A8, AV, B8, BV]);
        let inv = scan(&d).unwrap();
        let o = mg_core::backend::options(Some(&inv), &hw(16, 0, false));
        let get = |m: &str, q: &str| o.iter().find(|x| x.model == m && x.quant == q).unwrap();
        assert_eq!(o.len(), 4);
        assert!(get("4b", "8bit").memory_ok && get("4b", "8bit").installed);
        assert!(!get("4b", "16bit").memory_ok && !get("4b", "16bit").installed);
        assert!(!get("27b", "8bit").memory_ok && get("27b", "8bit").installed && get("27b", "8bit").required_gb == 64);
    }
}
