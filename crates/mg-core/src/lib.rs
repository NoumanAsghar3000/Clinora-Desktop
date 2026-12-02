//! Shared logic used by BOTH the installer helper (mg-probe.exe) and the
//! desktop app, so the installer and the runtime can never disagree about
//! hardware detection, model files or the memory requirements.
pub mod backend;
pub mod config;
pub mod gguf;
pub mod guard;
pub mod http;
pub mod hw;
pub mod requirements;
pub mod select;

pub const GIB: u64 = 1024 * 1024 * 1024;
/// Hard rule of the installer: refuse to install below this much *installed* RAM (the per-model requirements in
/// `requirements` are much higher; this only stops installs on machines that could never run any variant).
#[cfg(not(feature = "relax-ram-for-tests"))]
pub const MIN_TOTAL_RAM: u64 = 4 * GIB;
/// TEST BUILDS ONLY (never enabled by CI release builds): lets small CI/dev boxes exercise the install path.
#[cfg(feature = "relax-ram-for-tests")]
pub const MIN_TOTAL_RAM: u64 = GIB;
