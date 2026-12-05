use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// "cpu" or "gpu" (chosen in the installer).
    #[serde(default = "default_compute")]
    pub compute: String,
    /// Folder holding the MedGemma .gguf files (HDD / USB / install dir).
    #[serde(default)]
    pub model_dir: String,
    /// Memory mode: minutes of inactivity before the model is unloaded from RAM.
    /// 0 = unload right after every answer, 9999 = never (keep loaded).
    #[serde(default = "default_idle")]
    pub idle_minutes: u32,
    /// The model the user picked in the Model menu: "4b" or "27b" (empty = not chosen yet: the first variant present in the folder is used).
    #[serde(default)]
    pub model: String,
    /// Models that were LOADED when the app last ran, as "27b:8bit" / "4b:16bit" (at most one per model). They are loaded again at the next start;
    /// an explicit Unload removes the entry, and unloading the last one clears the pick too (the Model Selection dialog then asks again).
    #[serde(default)]
    pub loaded: Vec<String>,
    /// The precision the user picked: "8bit" or "16bit" (empty = not chosen yet).
    #[serde(default)]
    pub quant: String,
    /// Look for a newer release on GitHub when the app starts (Help > Check for Updates always works). Set to false to never contact GitHub on its own.
    #[serde(default = "default_true")]
    pub check_updates: bool,
    /// The install.json text these settings were derived from. If the installer is run again (new CPU/GPU or model-folder choice) the
    /// text changes and the installer's choices replace the saved ones; otherwise the user's own in-app choices are kept.
    #[serde(default)]
    pub seed: String,
}
fn default_idle() -> u32 { 5 }
fn default_compute() -> String { "cpu".into() }
fn default_true() -> bool { true }

impl Default for Config { fn default() -> Self { Config { compute: default_compute(), model_dir: String::new(), idle_minutes: default_idle(), model: String::new(), quant: String::new(), loaded: Vec::new(), check_updates: true, seed: String::new() } } }

impl Config {
    pub fn parse(s: &str) -> Option<Config> {
        // Tolerate a UTF-8 BOM (Inno Setup's SaveStringToFile can emit one).
        serde_json::from_str(s.trim_start_matches('\u{feff}')).ok()
    }
    pub fn load(p: &Path) -> Option<Config> { Config::parse(&std::fs::read_to_string(p).ok()?) }
    /// Combine the user's saved settings with the installer's `install.json` (`seed_raw` = its text).
    /// User settings win, EXCEPT when the installer has been run again since they were derived: then the installer's compute and
    /// model folder win (and the chosen model / precision are dropped), while the memory mode the user chose is kept.
    /// Settings saved by older versions (no `seed` yet) are treated as current.
    pub fn resolve(user: Option<Config>, seed_raw: Option<&str>) -> Config {
        let stamp = seed_raw.map(|s| s.trim_start_matches('\u{feff}').trim().to_string()).unwrap_or_default();
        let seed = seed_raw.and_then(Config::parse);
        match (user, seed) {
            (Some(u), Some(s)) if !u.seed.is_empty() && u.seed != stamp =>
                Config { compute: s.compute, model_dir: s.model_dir, model: String::new(), quant: String::new(), loaded: Vec::new(), idle_minutes: u.idle_minutes, check_updates: u.check_updates, seed: stamp },
            (Some(mut u), _) => { if u.seed.is_empty() { u.seed = stamp; } u }
            (None, Some(mut s)) => { s.seed = stamp; s }
            (None, None) => Config::default(),
        }
    }
    pub fn save(&self, p: &Path) -> std::io::Result<()> {
        if let Some(d) = p.parent() { std::fs::create_dir_all(d)?; }
        // write-then-rename so a crash can never leave a half-written config
        let tmp = p.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self).unwrap())?;
        std::fs::rename(tmp, p)
    }
    pub fn model_path(&self) -> PathBuf { PathBuf::from(&self.model_dir) }
}

#[cfg(test)]
mod tests {
    use super::*;
    const INSTALL_A: &str = r#"{"compute":"cpu","model_dir":"D:\\Models"}"#;
    const INSTALL_B: &str = r#"{"compute":"gpu","model_dir":"E:\\NewModels"}"#;
    fn user(seed: &str) -> Config { Config { compute: "cpu".into(), model_dir: "F:\\Relinked".into(), idle_minutes: 30, model: "27b".into(), quant: "8bit".into(), loaded: vec![], check_updates: true, seed: seed.into() } }

    #[test] fn no_user_settings_use_the_installer_and_remember_it() {
        let c = Config::resolve(None, Some(INSTALL_A));
        assert_eq!((c.compute.as_str(), c.model_dir.as_str()), ("cpu", "D:\\Models")); assert_eq!(c.seed, INSTALL_A);
        assert_eq!(Config::resolve(None, None).compute, "cpu");
    }
    #[test] fn users_own_choices_survive_while_install_json_is_unchanged() {
        let c = Config::resolve(Some(user(INSTALL_A)), Some(INSTALL_A));
        assert_eq!((c.model_dir.as_str(), c.idle_minutes, c.model.as_str(), c.quant.as_str()), ("F:\\Relinked", 30, "27b", "8bit"));
    }
    #[test] fn rerunning_the_installer_replaces_compute_and_folder_but_keeps_memory_mode() {
        let c = Config::resolve(Some(user(INSTALL_A)), Some(INSTALL_B));
        assert_eq!((c.compute.as_str(), c.model_dir.as_str(), c.model.as_str(), c.idle_minutes), ("gpu", "E:\\NewModels", "", 30));
        assert_eq!(c.seed, INSTALL_B);
    }
    #[test] fn settings_from_older_versions_are_kept_and_get_stamped() {
        let c = Config::resolve(Some(user("")), Some(INSTALL_B));
        assert_eq!((c.model_dir.as_str(), c.compute.as_str()), ("F:\\Relinked", "cpu")); assert_eq!(c.seed, INSTALL_B);
    }
    #[test] fn old_settings_files_without_the_new_fields_still_load() {
        let c = Config::parse(r#"{"compute":"gpu","model_dir":"D:\\m","idle_minutes":9999,"forced_model":"x.gguf"}"#).unwrap();
        assert_eq!((c.model.as_str(), c.quant.as_str(), c.check_updates), ("", "", true));
    }
    #[test] fn a_bom_in_install_json_is_tolerated() {
        let raw = format!("\u{feff}{INSTALL_A}");
        assert_eq!(Config::resolve(None, Some(&raw)).model_dir, "D:\\Models");
    }
}
