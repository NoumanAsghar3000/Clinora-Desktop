//! Real hardware detection (no fakes).
//!  * RAM: GetPhysicallyInstalledSystemMemory (installed) + GlobalMemoryStatusEx (free).
//!  * GPU: a *hardware* DXGI adapter (software/"Basic Render" adapters are rejected)
//!    with >= 2 GiB dedicated VRAM AND a loadable vulkan-1.dll (the GPU backend
//!    we ship is llama.cpp's Vulkan build, which runs on NVIDIA, AMD and Intel Arc).
use crate::GIB;
use serde::Serialize;

#[derive(Debug, Clone, Serialize, Default)]
pub struct Hardware {
    pub total_ram: u64, // bytes physically installed
    pub free_ram: u64,  // bytes currently available
    pub gpu_ok: bool,
    pub gpu_name: String,
    pub vram: u64, // dedicated VRAM bytes of the best adapter
    pub vulkan_loader: bool,
}

pub const MIN_VRAM: u64 = 2 * GIB;

/// RAM that is free RIGHT NOW (bytes): Windows GlobalMemoryStatusEx ullAvailPhys (fallback GetPerformanceInfo), Linux /proc/meminfo MemAvailable. Cheap; used to judge loading a second model.
/// 0 only when the system cannot be read at all (the second-model rule then refuses, i.e. it fails CLOSED).
#[cfg(windows)]
pub fn free_ram() -> u64 { windows_memory().map(|(avail, _)| avail).unwrap_or(0) }
#[cfg(not(windows))]
pub fn free_ram() -> u64 { std::fs::read_to_string("/proc/meminfo").map(|s| parse_meminfo(&s).1).unwrap_or(0) }

/// Windows: (available physical bytes, total physical bytes). GlobalMemoryStatusEx is tried twice (a transient failure must not read as "0 GB free"
/// and refuse a second model for no reason); if it still fails, GetPerformanceInfo (pages x page size) answers instead. A reading that is
/// impossible (nothing available, or more available than installed) is rejected as well.
#[cfg(windows)]
fn windows_memory() -> Option<(u64, u64)> {
    use windows::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
    use windows::Win32::System::SystemInformation::*;
    unsafe {
        for _ in 0..2 {
            let mut ms = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
            if GlobalMemoryStatusEx(&mut ms).is_ok() && plausible(ms.ullAvailPhys, ms.ullTotalPhys) { return Some((ms.ullAvailPhys, ms.ullTotalPhys)); }
        }
        let mut pi = PERFORMANCE_INFORMATION { cb: std::mem::size_of::<PERFORMANCE_INFORMATION>() as u32, ..Default::default() };
        if GetPerformanceInfo(&mut pi, pi.cb).is_ok() {
            let page = pi.PageSize as u64;
            let (avail, total) = ((pi.PhysicalAvailable as u64).saturating_mul(page), (pi.PhysicalTotal as u64).saturating_mul(page));
            if plausible(avail, total) { return Some((avail, total)); }
        }
    }
    None
}
/// A memory reading that can be true: something is available, and not more than is installed.
pub fn plausible(avail: u64, total: u64) -> bool { avail > 0 && total > 0 && avail <= total }

#[cfg(windows)]
pub fn detect() -> Hardware {
    use windows::core::w;
    use windows::Win32::Graphics::Dxgi::*;
    use windows::Win32::Foundation::FreeLibrary;
    use windows::Win32::System::LibraryLoader::LoadLibraryW;
    use windows::Win32::System::SystemInformation::*;

    let mut hw = Hardware::default();

    unsafe {
        if let Some((avail, total)) = windows_memory() { hw.free_ram = avail; hw.total_ram = total; }
        // Installed RAM (includes memory reserved by firmware, so a "4 GB" stick
        // is not reported as 3.7 GiB). Falls back to ullTotalPhys on failure.
        let mut kb: u64 = 0;
        if GetPhysicallyInstalledSystemMemory(&mut kb).is_ok() && kb > 0 {
            hw.total_ram = kb * 1024;
        }

        if let Ok(h) = LoadLibraryW(w!("vulkan-1.dll")) {
            hw.vulkan_loader = true;
            let _ = FreeLibrary(h);
        }

        if let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() {
            let mut i = 0;
            while let Ok(adapter) = factory.EnumAdapters1(i) {
                i += 1;
                if let Ok(d) = adapter.GetDesc1() {
                    let software = (d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0
                        || d.VendorId == 0x1414; // Microsoft Basic Render Driver
                    if software {
                        continue;
                    }
                    let vram = d.DedicatedVideoMemory as u64;
                    if vram > hw.vram {
                        hw.vram = vram;
                        let n = d.Description.iter().take_while(|c| **c != 0).copied().collect::<Vec<u16>>();
                        hw.gpu_name = String::from_utf16_lossy(&n);
                    }
                }
            }
        }
    }
    hw.gpu_ok = hw.vulkan_loader && hw.vram >= MIN_VRAM;
    hw
}

/// Linux (and other Unix): RAM from /proc/meminfo, GPU from the Vulkan loader + the VRAM size the driver reports.
/// MemTotal is what the kernel can use (a "16 GB" PC reports ~15.5 GiB, a "64 GB" PC ~62.5 GiB), so it is rounded UP to the installed size
/// (to the nearest standard memory size), like Windows' GetPhysicallyInstalledSystemMemory; otherwise a 64 GB machine could never satisfy a 64 GB requirement.
#[cfg(not(windows))]
pub fn detect() -> Hardware {
    let mut hw = Hardware::default();
    if let Ok(s) = std::fs::read_to_string("/proc/meminfo") {
        let (t, a) = parse_meminfo(&s); hw.total_ram = installed_from_memtotal(t); hw.free_ram = a;
    }
    hw.vulkan_loader = vulkan_loader_present();
    let (name, vram) = linux_gpu();
    hw.gpu_name = name; hw.vram = vram;
    hw.gpu_ok = hw.vulkan_loader && hw.vram >= MIN_VRAM;
    hw
}

/// (MemTotal, MemAvailable) in bytes. Kernels older than 3.14 have no MemAvailable: MemFree + Buffers + Cached is the same idea (what can be reclaimed).
pub fn parse_meminfo(s: &str) -> (u64, u64) {
    let (mut t, mut a, mut free, mut reclaim, mut has_a) = (0u64, 0u64, 0u64, 0u64, false);
    for l in s.lines() {
        let kb = |l: &str| l.split_whitespace().nth(1).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0).saturating_mul(1024);
        if l.starts_with("MemTotal:") { t = kb(l); }
        else if l.starts_with("MemAvailable:") { a = kb(l); has_a = true; }
        else if l.starts_with("MemFree:") { free = kb(l); }
        else if l.starts_with("Buffers:") || l.starts_with("Cached:") { reclaim = reclaim.saturating_add(kb(l)); }
    }
    (t, if has_a { a } else { free.saturating_add(reclaim).min(t) })
}
pub fn installed_from_memtotal(total: u64) -> u64 {
    // Typical module combinations. A machine reports 90-99 % of its installed size as MemTotal: pick the largest size that
    // the reported total is still at least 90 % of (62 GiB -> 64, 94 GiB -> 96, 15.4 GiB -> 16, 46 GiB -> 48).
    const SIZES: [u64; 22] = [2, 3, 4, 6, 8, 10, 12, 16, 20, 24, 32, 40, 48, 64, 96, 128, 192, 256, 384, 512, 768, 1024];
    if total == 0 { return 0; }
    let gib = total as f64 / GIB as f64;
    SIZES.iter().rev().find(|n| gib >= **n as f64 * 0.9).map(|n| (*n * GIB).max(total)).unwrap_or(total)
}

#[cfg(not(windows))]
fn vulkan_loader_present() -> bool {
    ["/usr/lib/x86_64-linux-gnu", "/usr/lib64", "/usr/lib", "/lib/x86_64-linux-gnu", "/lib64", "/usr/lib/aarch64-linux-gnu", "/usr/local/lib"]
        .iter().any(|d| std::path::Path::new(d).join("libvulkan.so.1").exists())
}

/// Best GPU by dedicated video memory: AMD/Intel report it in sysfs, NVIDIA through `nvidia-smi`. Integrated GPUs share system RAM
/// (tiny dedicated size) and therefore fail the 2 GB rule, exactly as on Windows.
#[cfg(not(windows))]
fn linux_gpu() -> (String, u64) {
    let mut best: (String, u64) = (String::new(), 0);
    if let Ok(rd) = std::fs::read_dir("/sys/class/drm") {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if !n.starts_with("card") || n.contains('-') { continue; }
            let dev = e.path().join("device");
            let v = std::fs::read_to_string(dev.join("mem_info_vram_total")).ok().and_then(|s| s.trim().parse::<u64>().ok()).unwrap_or(0);
            if v > best.1 { best = (std::fs::read_to_string(dev.join("product_name")).map(|s| s.trim().to_string()).unwrap_or_else(|_| "GPU".into()), v); }
        }
    }
    if let Ok(o) = std::process::Command::new("nvidia-smi").args(["--query-gpu=name,memory.total", "--format=csv,noheader,nounits"])
        .stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output() {
        if o.status.success() { if let Some((n, v)) = parse_nvidia_smi(&String::from_utf8_lossy(&o.stdout)) { if v > best.1 { best = (n, v); } } }
    }
    best
}

/// "NVIDIA GeForce RTX 4090, 24564" (MiB) per line -> the card with the most memory.
pub fn parse_nvidia_smi(out: &str) -> Option<(String, u64)> {
    out.lines().filter_map(|l| { let (n, m) = l.rsplit_once(',')?; Some((n.trim().to_string(), m.trim().parse::<u64>().ok()?.checked_mul(1024 * 1024)?)) }).max_by_key(|x| x.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn meminfo_is_parsed_and_rounded_up_to_the_installed_size() {
        let (t, a) = parse_meminfo("MemTotal:       65011684 kB\nMemFree: 1 kB\nMemAvailable:   50000000 kB\n");
        assert_eq!(a, 50_000_000 * 1024); assert_eq!(installed_from_memtotal(t) / GIB, 64, "a 64 GB machine reports ~62 GiB");
        assert_eq!(installed_from_memtotal(16 * GIB - 600 * 1024 * 1024) / GIB, 16);
        assert_eq!(installed_from_memtotal(0), 0);
        assert_eq!(installed_from_memtotal(46 * GIB) / GIB, 48); assert_eq!(installed_from_memtotal(94 * GIB) / GIB, 96); assert_eq!(installed_from_memtotal(31 * GIB) / GIB, 32);
        assert_eq!(installed_from_memtotal(55 * GIB) / GIB, 55, "no standard size within 10 %: unchanged (>= 90 % of 64 is 57.6)");
    }
    #[test] fn old_kernels_without_memavailable_use_free_plus_reclaimable() {
        let (t, a) = parse_meminfo("MemTotal: 8000000 kB\nMemFree: 1000000 kB\nBuffers: 500000 kB\nCached: 2500000 kB\n");
        assert_eq!((t, a), (8_000_000 * 1024, 4_000_000 * 1024));
        let (_, a) = parse_meminfo("MemTotal: 100 kB\nMemFree: 90 kB\nCached: 90 kB\n"); assert_eq!(a, 100 * 1024, "never more than installed");
        let (_, a) = parse_meminfo("MemTotal: 8000000 kB\nMemAvailable: 0 kB\nMemFree: 5 kB\n"); assert_eq!(a, 0, "an explicit MemAvailable always wins");
    }
    #[test] fn impossible_memory_readings_are_rejected() {
        assert!(plausible(1, 2) && plausible(2, 2)); assert!(!plausible(0, 2) && !plausible(3, 2) && !plausible(1, 0));
    }
    #[test] fn nvidia_smi_output_is_parsed() {
        let (n, v) = parse_nvidia_smi("NVIDIA GeForce RTX 3060, 12288\nNVIDIA GeForce GT 1030, 2048\n").unwrap();
        assert_eq!((n.as_str(), v), ("NVIDIA GeForce RTX 3060", 12288 * 1024 * 1024));
        assert!(parse_nvidia_smi("").is_none() && parse_nvidia_smi("garbage").is_none() && parse_nvidia_smi("x, y").is_none());
    }
}
