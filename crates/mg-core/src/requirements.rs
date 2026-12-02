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

/// Installed memory in whole GB (rounded down; the hardware layer already rounds Linux's slightly smaller MemTotal up).
pub fn installed_gb(hw: &Hardware) -> u64 { hw.total_ram / GIB }

pub fn memory_ok(f: Family, p: Precision, hw: &Hardware) -> bool { installed_gb(hw) >= required_gb(f, p) }

/// The red text shown when a variant does not meet the requirement; `None` when it does.
pub fn memory_warning(f: Family, p: Precision, hw: &Hardware) -> Option<String> {
    if memory_ok(f, p, hw) { return None; }
    Some(format!("{} needs at least {} GB of memory; this computer has {} GB.", choice_label(f, p), required_gb(f, p), installed_gb(hw)))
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
    #[test] fn the_two_processor_messages_are_verbatim() {
        assert_eq!(CPU_UNAVAILABLE, "CPU is not available in Current System"); assert_eq!(GPU_UNAVAILABLE, "GPU is not available in Current System");
    }
}
