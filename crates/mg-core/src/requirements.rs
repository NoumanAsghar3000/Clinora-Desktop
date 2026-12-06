//! The user's explicit model choice (MedGemma 4B / 27B x 8-bit / 16-bit) and the minimum memory each combination needs.
//!
//! There is NO automatic choice any more: nothing here (or anywhere else) picks a model or a quantization from the amount of free RAM.
//! The user selects a variant (File/Model menu); this module only answers "is that variant allowed on this computer?" with the fixed
//! table below, and the UI/installer show a red warning and disable the action when it is not.
use crate::{hw::Hardware, select::Family, GIB};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Precision { Bit8, Bit16 }
impl Precision {
    pub fn parse(s: &str) -> Option<Precision> {
        match s.trim().to_ascii_lowercase().replace(['-', '_', ' '], "").as_str() { "8bit" | "8" | "q8" => Some(Precision::Bit8), "16bit" | "16" | "f16" => Some(Precision::Bit16), _ => None }
    }
    pub fn id(self) -> &'static str { match self { Precision::Bit8 => "8bit", Precision::Bit16 => "16bit" } }
    pub fn label(self) -> &'static str { match self { Precision::Bit8 => "8-bit", Precision::Bit16 => "16-bit" } }
    /// 8-bit = Q8_0 / Q8_K_XL. 16-bit = F16 / BF16 (and F32, full precision, which is never smaller than 16-bit). Every other
    /// quantization (Q4_K_M, ...) is not one of the two selectable precisions and is not offered.
    pub fn of_quant(q: &str) -> Option<Precision> {
        match q { "Q8_0" | "Q8_K_XL" => Some(Precision::Bit8), "F16" | "BF16" | "F32" => Some(Precision::Bit16), _ => None }
    }
    /// Which file wins when several files have the same precision: the canonical tag first.
    pub fn rank(q: &str) -> u8 { match q { "Q8_0" | "F16" => 0, "Q8_K_XL" | "BF16" => 1, _ => 2 } }
}

impl Family {
    pub fn parse(s: &str) -> Option<Family> {
        match s.trim().to_ascii_lowercase().as_str() { "27b" => Some(Family::G27), "4b" => Some(Family::G4), _ => None }
    }
    pub fn id(self) -> &'static str { match self { Family::G27 => "27b", Family::G4 => "4b" } }
}

/// Minimum installed memory (GB) per model and precision. This is the product's requirement table.
pub const REQUIRED_GB: [(Family, Precision, u64); 4] = [
    (Family::G27, Precision::Bit8, 64), (Family::G27, Precision::Bit16, 96),
    (Family::G4, Precision::Bit8, 12), (Family::G4, Precision::Bit16, 24),
];
/// Display / fallback order of the four choices (smallest first).
pub const ALL_CHOICES: [(Family, Precision); 4] = [
    (Family::G4, Precision::Bit8), (Family::G4, Precision::Bit16), (Family::G27, Precision::Bit8), (Family::G27, Precision::Bit16),
];

pub fn required_gb(f: Family, p: Precision) -> u64 {
    REQUIRED_GB.iter().find(|(a, b, _)| *a == f && *b == p).map(|x| x.2).unwrap_or(u64::MAX)
}
pub fn choice_label(f: Family, p: Precision) -> String { format!("{} {}", f.label(), p.label()) }
/// "27b:8bit": how a loaded model is remembered in the settings.
pub fn choice_key(f: Family, p: Precision) -> String { format!("{}:{}", f.id(), p.id()) }
pub fn parse_choice_key(s: &str) -> Option<(Family, Precision)> { let (a, b) = s.split_once(':')?; Some((Family::parse(a)?, Precision::parse(b)?)) }

/// Installed memory in whole GB (rounded down; the hardware layer already rounds Linux's slightly smaller MemTotal up).
pub fn installed_gb(hw: &Hardware) -> u64 { hw.total_ram / GIB }

pub fn memory_ok(f: Family, p: Precision, hw: &Hardware) -> bool { installed_gb(hw) >= required_gb(f, p) }

/// The red text shown when a variant does not meet the requirement; `None` when it does.
pub fn memory_warning(f: Family, p: Precision, hw: &Hardware) -> Option<String> {
    if memory_ok(f, p, hw) { return None; }
    Some(format!("{} needs at least {} GB of memory; this computer has {} GB.", choice_label(f, p), required_gb(f, p), installed_gb(hw)))
}

/// Shown (exact text) whenever a file or folder holds any other AI model. The app loads and connects ONLY MedGemma 27B / 4B multimodal models.
pub const ONLY_MEDGEMMA: &str = "Only medgemma 27 or 4 Billion multimodal in 8 or 16 bit loaded or connected to this app, not other model.";

/// FREE RAM (GB) that must be available to load a SECOND model while the other one is already loaded. It depends on the model being loaded:
/// MedGemma 4B next to a loaded 27B: 8-bit 12 GB, 16-bit 16 GB; MedGemma 27B next to a loaded 4B: 8-bit 48 GB, 16-bit 64 GB.
pub fn second_model_free_gb(new_f: Family, new_p: Precision) -> u64 {
    match (new_f, new_p) { (Family::G4, Precision::Bit8) => 12, (Family::G4, Precision::Bit16) => 16, (Family::G27, Precision::Bit8) => 48, (Family::G27, Precision::Bit16) => 64 }
}
/// The red text (exact wording) when the free RAM does not cover the second model.
pub fn second_model_warning_text(new_f: Family, new_p: Precision) -> String {
    format!("At least {} GB free RAM is required to load {} in {}.", second_model_free_gb(new_f, new_p), new_f.label(), new_p.label())
}
/// Only when ANOTHER model is already loaded (the first model is never checked against free RAM; it has the installed-memory table). `resident` must hold the
/// models that really occupy memory now (loaded or loading), not the ones unloaded to free RAM.
pub fn second_model_free_ram_warning(resident: &[(Family, Precision)], new: (Family, Precision), hw: &Hardware) -> Option<String> {
    if !resident.iter().any(|(f, _)| *f != new.0) { return None; }
    let free_gb = hw.free_ram / GIB;
    if free_gb >= second_model_free_gb(new.0, new.1) { None } else { Some(second_model_warning_text(new.0, new.1)) }
}

pub const CPU_UNAVAILABLE: &str = "CPU is not available in Current System";
pub const GPU_UNAVAILABLE: &str = "GPU is not available in Current System";

#[cfg(test)]
mod tests {
    use super::*;
    fn hw(gb: u64) -> Hardware { Hardware { total_ram: gb * GIB, ..Default::default() } }
    #[test] fn the_table_is_exactly_the_specified_one() {
        assert_eq!(required_gb(Family::G27, Precision::Bit8), 64); assert_eq!(required_gb(Family::G27, Precision::Bit16), 96);
        assert_eq!(required_gb(Family::G4, Precision::Bit8), 12); assert_eq!(required_gb(Family::G4, Precision::Bit16), 24);
    }
    #[test] fn boundaries_are_inclusive() {
        assert!(memory_ok(Family::G4, Precision::Bit8, &hw(12))); assert!(!memory_ok(Family::G4, Precision::Bit8, &hw(11)));
        assert!(memory_ok(Family::G27, Precision::Bit16, &hw(96))); assert!(!memory_ok(Family::G27, Precision::Bit16, &hw(95)));
        assert!(memory_ok(Family::G27, Precision::Bit8, &hw(64))); assert!(!memory_ok(Family::G27, Precision::Bit8, &hw(63)));
        assert!(memory_ok(Family::G4, Precision::Bit16, &hw(24))); assert!(!memory_ok(Family::G4, Precision::Bit16, &hw(23)));
    }
    #[test] fn the_warning_names_the_variant_and_both_numbers() {
        let w = memory_warning(Family::G27, Precision::Bit16, &hw(32)).unwrap();
        assert!(w.contains("MedGemma 27B 16-bit") && w.contains("96 GB") && w.contains("32 GB"), "{w}");
        assert!(memory_warning(Family::G4, Precision::Bit8, &hw(16)).is_none());
    }
    #[test] fn precision_and_family_parsing() {
        assert_eq!(Precision::parse("8bit"), Some(Precision::Bit8)); assert_eq!(Precision::parse("16-bit"), Some(Precision::Bit16)); assert_eq!(Precision::parse("4bit"), None);
        assert_eq!(Family::parse("27B"), Some(Family::G27)); assert_eq!(Family::parse("4b"), Some(Family::G4)); assert_eq!(Family::parse("7b"), None);
        assert_eq!(Precision::of_quant("Q8_K_XL"), Some(Precision::Bit8)); assert_eq!(Precision::of_quant("BF16"), Some(Precision::Bit16));
        assert_eq!(Precision::of_quant("Q4_K_M"), None);
    }
    #[test] fn choices_round_trip_through_their_settings_key() {
        for (f, p) in ALL_CHOICES { assert_eq!(parse_choice_key(&choice_key(f, p)), Some((f, p))); }
        assert_eq!(parse_choice_key("27b"), None); assert_eq!(parse_choice_key("7b:8bit"), None); assert_eq!(parse_choice_key("4b:4bit"), None);
    }
    #[test] fn the_only_medgemma_warning_is_verbatim() {
        assert_eq!(ONLY_MEDGEMMA, "Only medgemma 27 or 4 Billion multimodal in 8 or 16 bit loaded or connected to this app, not other model.");
    }
    fn hw_free(total_gb: u64, free_gb: u64) -> Hardware { Hardware { total_ram: total_gb * GIB, free_ram: free_gb * GIB, ..Default::default() } }
    #[test] fn the_second_model_needs_free_ram_with_the_exact_messages() {
        let r27 = [(Family::G27, Precision::Bit8)]; let r4 = [(Family::G4, Precision::Bit16)];
        for (resident, f, p, need, msg) in [
            (&r27[..], Family::G4, Precision::Bit8, 12, "At least 12 GB free RAM is required to load MedGemma 4B in 8-bit."),
            (&r27[..], Family::G4, Precision::Bit16, 16, "At least 16 GB free RAM is required to load MedGemma 4B in 16-bit."),
            (&r4[..], Family::G27, Precision::Bit8, 48, "At least 48 GB free RAM is required to load MedGemma 27B in 8-bit."),
            (&r4[..], Family::G27, Precision::Bit16, 64, "At least 64 GB free RAM is required to load MedGemma 27B in 16-bit."),
        ] {
            assert_eq!(second_model_free_gb(f, p), need);
            assert_eq!(second_model_free_ram_warning(resident, (f, p), &hw_free(256, need - 1)).as_deref(), Some(msg), "one GB short");
            assert!(second_model_free_ram_warning(resident, (f, p), &hw_free(256, need)).is_none(), "exactly enough");
            assert!(second_model_free_ram_warning(resident, (f, p), &hw_free(256, need + 40)).is_none());
        }
    }
    #[test] fn the_free_ram_rule_never_applies_to_the_first_model_or_to_a_replacement_of_the_same_model() {
        assert!(second_model_free_ram_warning(&[], (Family::G27, Precision::Bit16), &hw_free(256, 0)).is_none(), "first model: not checked here");
        assert!(second_model_free_ram_warning(&[(Family::G27, Precision::Bit8)], (Family::G27, Precision::Bit16), &hw_free(256, 0)).is_none(), "same family = not a second model");
        assert!(second_model_free_ram_warning(&[(Family::G4, Precision::Bit8)], (Family::G4, Precision::Bit16), &hw_free(256, 0)).is_none());
    }
    #[test] fn the_two_processor_messages_are_verbatim() {
        assert_eq!(CPU_UNAVAILABLE, "CPU is not available in Current System"); assert_eq!(GPU_UNAVAILABLE, "GPU is not available in Current System");
    }
}
