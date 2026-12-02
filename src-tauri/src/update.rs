//! "A new version is available" notice. The ONLY outgoing network request the app can make, and it is made by this Rust module (the webview's CSP
//! still forbids every network connection): one HTTPS GET of GitHub's public "latest release" JSON for this project, nothing else, no data about
//! the user or the patient is sent. A failure (offline PC, rate limit, ...) is silent for the automatic check and a plain message for the manual one.
//! The app never downloads or installs anything itself: it shows the version and opens the release page in the user's browser, where the
//! installers (and their signatures / checksums) are published.
use serde::Serialize;
use std::{io::Read, time::Duration};

/// GitHub repository that publishes the releases (owner/name).
pub const REPO: &str = "NoumanAsghar3000/Clinora-Desktop";
const MAX_JSON: u64 = 1 << 20;

#[derive(Clone, Serialize, Default, Debug, PartialEq)]
pub struct UpdateInfo {
    pub available: bool,
    pub current: String,
    pub latest: String,
    /// the release page (https://github.com/<REPO>/releases/...)
    pub url: String,
    pub notes: String,
    /// the file of this release that fits this computer (Setup .exe / AppImage / .deb / .rpm), if the release lists it
    pub asset: String,
}

/// (major, minor, patch, is_prerelease). Accepts "v1.2.3", "1.2", "1.2.3-rc1", "1.2.3+build".
pub fn parse_version(s: &str) -> Option<(u64, u64, u64, bool)> {
    let s = s.trim().trim_start_matches(['v', 'V']);
    let pre = s.contains('-');
    let core = s.split(['-', '+']).next()?;
    let mut it = core.split('.');
    let n = |x: Option<&str>| -> Option<u64> { match x { None => Some(0), Some(v) => v.parse().ok() } };
    let (a, b, c) = (n(it.next())?, n(it.next())?, n(it.next())?);
    if it.next().is_some() || core.is_empty() { return None; }
    Some((a, b, c, pre))
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(l), Some(c)) => { if (l.0, l.1, l.2) != (c.0, c.1, c.2) { (l.0, l.1, l.2) > (c.0, c.1, c.2) } else { c.3 && !l.3 } }   // 1.2.0 is newer than 1.2.0-rc1
        _ => false,
    }
}

/// Only a page of THIS project's releases may be opened.
pub fn is_release_url(u: &str) -> bool {
    let prefix = format!("https://github.com/{REPO}/releases");
    u.starts_with(&prefix) && matches!(u.as_bytes().get(prefix.len()), None | Some(b'/') | Some(b'?') | Some(b'#'))
        && u.chars().all(|c| c.is_ascii_graphic()) && !u.contains(['"', '\'', '<', '>', '`', '\\', '^', '|'])
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { WindowsSetup, AppImage, Deb, Rpm }

/// Which package type this computer uses (only used to point at the right file in the release).
pub fn package_kind() -> Kind {
    if cfg!(windows) { return Kind::WindowsSetup; }
    if std::env::var_os("APPIMAGE").is_some() { return Kind::AppImage; }
    let osr = std::fs::read_to_string("/etc/os-release").unwrap_or_default().to_ascii_lowercase();
    if osr.contains("debian") || osr.contains("ubuntu") || std::path::Path::new("/etc/debian_version").exists() { Kind::Deb }
    else if ["fedora", "rhel", "centos", "suse", "rocky", "almalinux"].iter().any(|d| osr.contains(d)) { Kind::Rpm }
    else { Kind::AppImage }
}

pub fn pick_asset(names: &[String], kind: Kind) -> String {
    let ok = |n: &str| { let l = n.to_ascii_lowercase(); !l.ends_with(".asc") && !l.ends_with(".sig") && match kind {
        Kind::WindowsSetup => l.ends_with(".exe") && !l.contains("with-webview2"),
        Kind::AppImage => l.ends_with(".appimage"), Kind::Deb => l.ends_with(".deb"), Kind::Rpm => l.ends_with(".rpm") } };
    names.iter().find(|n| ok(n)).cloned()
        .or_else(|| if kind == Kind::WindowsSetup { names.iter().find(|n| n.to_ascii_lowercase().ends_with(".exe")).cloned() } else { None })
        .unwrap_or_default()
}

/// Pure part (unit-tested): turn GitHub's JSON into the notice.
pub fn from_release_json(json: &str, current: &str, kind: Kind) -> Result<UpdateInfo, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|_| "GitHub answered with something that is not a release description.".to_string())?;
    if v.get("draft").and_then(|x| x.as_bool()).unwrap_or(false) || v.get("prerelease").and_then(|x| x.as_bool()).unwrap_or(false) {
        return Ok(UpdateInfo { current: current.into(), latest: current.into(), ..Default::default() });
    }
    let tag = v.get("tag_name").and_then(|x| x.as_str()).ok_or("The release description has no version.")?;
    if parse_version(tag).is_none() { return Err(format!("Unrecognised release version \"{}\".", tag.chars().take(40).collect::<String>())); }
    let url = v.get("html_url").and_then(|x| x.as_str()).filter(|u| is_release_url(u)).map(str::to_string).unwrap_or_else(|| format!("https://github.com/{REPO}/releases/latest"));
    let names: Vec<String> = v.get("assets").and_then(|a| a.as_array()).map(|a| a.iter().filter_map(|x| x.get("name").and_then(|n| n.as_str()).map(str::to_string)).collect()).unwrap_or_default();
    let notes: String = v.get("body").and_then(|x| x.as_str()).unwrap_or("").chars().filter(|c| !c.is_control() || *c == '\n').take(800).collect();
    Ok(UpdateInfo { available: is_newer(tag, current), current: current.into(), latest: tag.trim_start_matches(['v', 'V']).into(), url, notes, asset: pick_asset(&names, kind) })
}

/// One HTTPS request, 8 s timeout, no redirects, at most 1 MB read.
pub fn check(current: &str) -> Result<UpdateInfo, String> {
    let mut b = ureq::AgentBuilder::new().timeout(Duration::from_secs(8)).redirects(0).user_agent(&format!("Clinora/{current}"));
    // hospital / corporate networks reach the internet through a proxy: honour the standard environment variable
    if let Some(p) = ["HTTPS_PROXY", "https_proxy"].iter().find_map(|k| std::env::var(k).ok()).filter(|v| !v.trim().is_empty()).and_then(|v| ureq::Proxy::new(v.trim()).ok()) { b = b.proxy(p); }
    let agent = b.build();
    let r = agent.get(&format!("https://api.github.com/repos/{REPO}/releases/latest")).set("Accept", "application/vnd.github+json").call()
        .map_err(|e| match e { ureq::Error::Status(404, _) => "No release has been published yet.".to_string(),
            ureq::Error::Status(c, _) => format!("GitHub answered with status {c}."), ureq::Error::Transport(t) => { let _ = t; "Could not reach GitHub (no internet connection?).".to_string() } })?;
    let mut body = String::new();
    r.into_reader().take(MAX_JSON).read_to_string(&mut body).map_err(|_| "Could not read GitHub's answer.".to_string())?;
    from_release_json(&body, current, package_kind())
}

/// Open the release page in the default browser. Only this project's release URLs are accepted; the URL is passed as ONE argument (no shell).
pub fn open_release_page(url: &str) -> Result<(), String> {
    if !is_release_url(url) { return Err("Refusing to open a page that is not this project's release page.".into()); }
    let r = if cfg!(windows) { std::process::Command::new("explorer.exe").arg(url).spawn() }
        else { std::process::Command::new("xdg-open").arg(url).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() };
    r.map(|_| ()).map_err(|e| format!("Could not open the browser: {e}. Open {url} yourself."))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn versions_parse_and_compare() {
        assert_eq!(parse_version("v1.2.3"), Some((1, 2, 3, false))); assert_eq!(parse_version("1.2"), Some((1, 2, 0, false))); assert_eq!(parse_version("2.0.0-rc1"), Some((2, 0, 0, true)));
        assert_eq!(parse_version("abc"), None); assert_eq!(parse_version("1.2.3.4"), None); assert_eq!(parse_version(""), None);
        assert!(is_newer("v1.10.0", "1.9.9") && is_newer("1.0.1", "1.0.0") && is_newer("2.0.0", "1.99.99"));
        assert!(!is_newer("1.0.0", "1.0.0") && !is_newer("0.9.0", "1.0.0") && !is_newer("garbage", "1.0.0"));
        assert!(is_newer("1.2.0", "1.2.0-rc1") && !is_newer("1.2.0-rc1", "1.2.0"));
    }
    #[test] fn only_this_projects_release_urls_are_openable() {
        for ok in [format!("https://github.com/{REPO}/releases"), format!("https://github.com/{REPO}/releases/latest"), format!("https://github.com/{REPO}/releases/tag/v1.1.0")] { assert!(is_release_url(&ok), "{ok}"); }
        for bad in ["https://evil.example/", "http://github.com/NoumanAsghar3000/Clinora-Desktop/releases", "https://github.com/NoumanAsghar3000/Clinora-Desktop/releasesX", "https://github.com/other/repo/releases",
                    "https://github.com/NoumanAsghar3000/Clinora-Desktop/releases/x y", "file:///C:/Windows/System32/calc.exe", "javascript:alert(1)", "https://github.com/NoumanAsghar3000/Clinora-Desktop/releases/\"&calc"] { assert!(!is_release_url(bad), "{bad}"); }
        assert!(open_release_page("https://evil.example/").is_err());
    }
    fn names(v: &[&str]) -> Vec<String> { v.iter().map(|s| s.to_string()).collect() }
    #[test] fn the_right_file_is_pointed_at_for_each_platform() {
        let n = names(&["Clinora-Setup-1.1.0.exe", "Clinora-Setup-1.1.0-with-WebView2.exe", "Clinora_1.1.0_amd64.AppImage", "Clinora_1.1.0_amd64.AppImage.asc", "Clinora_1.1.0_amd64.deb", "Clinora-1.1.0-1.x86_64.rpm", "SHA256SUMS.txt"]);
        assert_eq!(pick_asset(&n, Kind::WindowsSetup), "Clinora-Setup-1.1.0.exe"); assert_eq!(pick_asset(&n, Kind::AppImage), "Clinora_1.1.0_amd64.AppImage");
        assert_eq!(pick_asset(&n, Kind::Deb), "Clinora_1.1.0_amd64.deb"); assert_eq!(pick_asset(&n, Kind::Rpm), "Clinora-1.1.0-1.x86_64.rpm"); assert_eq!(pick_asset(&names(&["x.txt"]), Kind::Deb), "");
    }
    #[test] fn release_json_becomes_the_notice() {
        let j = |tag: &str, extra: &str| format!(r#"{{"tag_name":"{tag}","html_url":"https://github.com/{REPO}/releases/tag/{tag}","body":"Fixes\nand more","assets":[{{"name":"a.deb"}}]{extra}}}"#);
        let u = from_release_json(&j("v1.2.0", ""), "1.1.0", Kind::Deb).unwrap();
        assert!(u.available && u.latest == "1.2.0" && u.asset == "a.deb" && u.url.ends_with("/tag/v1.2.0") && u.notes.contains("Fixes"));
        assert!(!from_release_json(&j("v1.1.0", ""), "1.1.0", Kind::Deb).unwrap().available);
        assert!(!from_release_json(&j("v1.0.0", ""), "1.1.0", Kind::Deb).unwrap().available);
        assert!(!from_release_json(&j("v9.0.0", r#","prerelease":true"#), "1.1.0", Kind::Deb).unwrap().available, "pre-releases are never announced");
        assert!(from_release_json("<html>", "1.1.0", Kind::Deb).is_err() && from_release_json(r#"{"tag_name":"nightly"}"#, "1.1.0", Kind::Deb).is_err());
        // a hostile html_url is replaced by the project's own release page
        let h = from_release_json(r#"{"tag_name":"v2.0.0","html_url":"https://evil.example/x","assets":[]}"#, "1.0.0", Kind::Deb).unwrap();
        assert_eq!(h.url, format!("https://github.com/{REPO}/releases/latest"));
    }
    /// Needs internet: `cargo test -- --ignored`. Either a real answer or one of our own plain messages, never a panic or a hang.
    #[test] #[ignore] fn live_request_to_github_returns_a_notice_or_a_plain_message() {
        match check("1.1.0") { Ok(u) => println!("LIVE ok: {u:?}"), Err(e) => { println!("LIVE err: {e}"); assert!(e.contains("GitHub") || e.contains("release")); } }
    }
}
