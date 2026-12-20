//! Self-update from GitHub releases.
//!
//! Release assets are expected to be named `routeto60-link-<target-triple>` (plus
//! `.exe` on Windows), as produced by `.github/workflows/release.yml`.
//!
//! On macOS the app inside `RouteTo60 Link.app` installs [`MAC_APP_ASSET`]
//! instead: the whole signed and notarized bundle, because replacing only the
//! executable would break the bundle's signature.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

pub use crate::GITHUB_REPO;

/// The zipped, signed and notarized `RouteTo60 Link.app` of a release.
pub const MAC_APP_ASSET: &str = "RouteTo60-Link-macOS-app.zip";
/// The Apple Developer ID team that signs RouteTo60 Link: a downloaded app signed
/// by anyone else is never installed.
#[cfg(target_os = "macos")]
pub const MAC_TEAM_ID: &str = "36V573BD55";
/// The bundle identifier, also the signing identifier of the raw macOS binaries.
#[cfg(target_os = "macos")]
pub const MAC_BUNDLE_ID: &str = "com.routeto60.link";

pub fn current_target() -> &'static str {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        "aarch64-apple-darwin"
    } else if cfg!(target_os = "macos") {
        "x86_64-apple-darwin"
    } else if cfg!(all(windows, target_arch = "aarch64")) {
        "aarch64-pc-windows-msvc"
    } else if cfg!(windows) {
        "x86_64-pc-windows-msvc"
    } else if cfg!(target_arch = "aarch64") {
        "aarch64-unknown-linux-gnu"
    } else {
        "x86_64-unknown-linux-gnu"
    }
}

#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    /// The release's description on GitHub, as Markdown.
    /// The executable for this platform (the AppImage when running from one).
    pub asset_url: Option<String>,
    /// macOS, running from `RouteTo60 Link.app`: the zipped signed bundle.
    pub app_url: Option<String>,
}

impl Release {
    /// Whether this release has something this copy of the app can install.
    pub fn installable(&self) -> bool {
        self.asset_url.is_some() || self.app_url.is_some()
    }
}

#[derive(Clone, Debug)]
pub enum State {
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Downloading,
    Ready(String),
    Failed(String),
}

pub struct Updater {
    pub state: Arc<Mutex<State>>,
    pub downloaded: Arc<AtomicU64>,
    pub total: Arc<AtomicU64>,
    /// The newer release last found, kept while it downloads and installs.
    pub latest: Arc<Mutex<Option<Release>>>,
}

#[derive(serde::Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(serde::Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

/// When running from an AppImage, the path of the .AppImage file (set by the
/// AppImage runtime). The executable itself lives on a read-only mount, so
/// updates replace this file instead.
pub fn appimage_path() -> Option<std::path::PathBuf> {
    std::env::var_os("APPIMAGE").map(std::path::PathBuf::from).filter(|p| p.is_file())
}

fn appimage_asset() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "RouteTo60-Link-aarch64.AppImage"
    } else {
        "RouteTo60-Link-x86_64.AppImage"
    }
}

/// Compares dotted versions numerically ("2.10.0" > "2.9.3").
pub fn is_newer(candidate: &str, current: &str) -> bool {
    let parse = |s: &str| -> Vec<u64> {
        s.trim_start_matches('v').split(['.', '-']).map(|p| p.parse().unwrap_or(0)).collect()
    };
    let (a, b) = (parse(candidate), parse(current));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

impl Updater {
    pub fn new() -> Self {
        Updater {
            state: Arc::new(Mutex::new(State::Idle)),
            downloaded: Arc::new(AtomicU64::new(0)),
            total: Arc::new(AtomicU64::new(0)),
            latest: Arc::new(Mutex::new(None)),
        }
    }

    pub fn state(&self) -> State {
        self.state.lock().unwrap().clone()
    }

    pub fn check(&self, ctx: eframe::egui::Context) {
        let (st, latest) = (self.state.clone(), self.latest.clone());
        *st.lock().unwrap() = State::Checking;
        std::thread::spawn(move || {
            let r = (|| -> Result<State, String> {
                let url = format!("https://api.github.com/repos/{GITHUB_REPO}/releases/latest");
                let mut resp = ureq::get(&url)
                    .header("User-Agent", concat!("RouteTo60-Link/", env!("CARGO_PKG_VERSION")))
                    .header("Accept", "application/vnd.github+json")
                    .call()
                    .map_err(|e| e.to_string())?;
                let rel: GhRelease = resp.body_mut().read_json().map_err(|e| e.to_string())?;
                if rel.draft || rel.prerelease || !is_newer(&rel.tag_name, env!("CARGO_PKG_VERSION")) {
                    return Ok(State::UpToDate);
                }
                let want = format!("routeto60-link-{}", current_target());
                let asset = rel
                    .assets
                    .iter()
                    .find(|a| {
                        if appimage_path().is_some() {
                            a.name == appimage_asset()
                        } else {
                            a.name == want || a.name == format!("{want}.exe")
                        }
                    })
                    .map(|a| a.browser_download_url.clone());
                let app = running_bundle()
                    .and_then(|_| rel.assets.iter().find(|a| a.name == MAC_APP_ASSET))
                    .map(|a| a.browser_download_url.clone());
                Ok(State::Available(Release {
                    version: rel.tag_name.trim_start_matches('v').to_string(),
                    asset_url: asset,
                    app_url: app,
                }))
            })();
            if let Ok(State::Available(release)) = &r {
                *latest.lock().unwrap() = Some(release.clone());
            }
            *st.lock().unwrap() = r.unwrap_or_else(State::Failed);
            ctx.request_repaint();
        });
    }

    pub fn install(&self, rel: Release, ctx: eframe::egui::Context) {
        if !rel.installable() {
            *self.state.lock().unwrap() = State::Failed("no build for this platform in the release".into());
            return;
        }
        let (st, dl, total) = (self.state.clone(), self.downloaded.clone(), self.total.clone());
        *st.lock().unwrap() = State::Downloading;
        std::thread::spawn(move || {
            let mut r = Err("no build for this platform in the release".to_string());
            if let (Some(url), Some(bundle)) = (&rel.app_url, running_bundle()) {
                r = install_bundle(url, &bundle, &rel.version, &dl, &total, &ctx);
            }
            if r.is_err() {
                if let Some(url) = &rel.asset_url {
                    dl.store(0, Ordering::Relaxed);
                    total.store(0, Ordering::Relaxed);
                    r = install_executable(url, &dl, &total, &ctx);
                }
            }
            let ok = r.is_ok();
            *st.lock().unwrap() = match r {
                Ok(()) => State::Ready(rel.version.clone()),
                Err(e) => State::Failed(e),
            };
            // a window in the tray draws no frames: the new version starts from here
            if ok && HIDDEN.load(Ordering::Relaxed) {
                restart(true);
            }
            ctx.request_repaint();
        });
    }
}

/// Downloads `url` to `dest`, counting progress in `dl` and `total`.
fn download(url: &str, dest: &Path, dl: &AtomicU64, total: &AtomicU64, ctx: &eframe::egui::Context) -> Result<(), String> {
    let resp = ureq::get(url)
        .header("User-Agent", concat!("RouteTo60-Link/", env!("CARGO_PKG_VERSION")))
        .call()
        .map_err(|e| e.to_string())?;
    total.store(resp.body().content_length().unwrap_or(0), Ordering::Relaxed);
    let mut reader = resp.into_body().into_reader();
    let mut f = std::fs::File::create(dest).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        std::io::Write::write_all(&mut f, &buf[..n]).map_err(|e| e.to_string())?;
        dl.fetch_add(n as u64, Ordering::Relaxed);
        ctx.request_repaint();
    }
    drop(f);
    if std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0) < 300_000 {
        return Err("downloaded file looks broken".into());
    }
    Ok(())
}

/// Replaces the running executable (or the AppImage) with the one at `url`.
fn install_executable(url: &str, dl: &AtomicU64, total: &AtomicU64, ctx: &eframe::egui::Context) -> Result<(), String> {
    let appimage = appimage_path();
    // Download next to the AppImage so the final rename is atomic.
    let tmp = match &appimage {
        Some(p) => p.with_file_name(format!(".routeto60-link-update-{}.AppImage", std::process::id())),
        None => std::env::temp_dir().join(format!("routeto60-link-update-{}", std::process::id())),
    };
    if let Err(e) = download(url, &tmp, dl, total, ctx) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
    }
    match &appimage {
        Some(target) => {
            if let Err(e) = std::fs::rename(&tmp, target) {
                let _ = std::fs::remove_file(&tmp);
                return Err(format!("can't replace {}: {e}", target.display()));
            }
        }
        None => {
            let r = self_replace::self_replace(&tmp).map_err(|e| e.to_string());
            let _ = std::fs::remove_file(&tmp);
            r?;
        }
    }
    Ok(())
}

/// The `RouteTo60 Link.app` this executable runs from, if any (macOS).
pub fn running_bundle() -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    let contents = exe.parent().filter(|p| p.ends_with("MacOS"))?.parent().filter(|p| p.ends_with("Contents"))?;
    contents.parent().filter(|p| p.extension().is_some_and(|e| e == "app")).map(Path::to_path_buf)
}

/// Downloads the zipped app at `url`, checks it is RouteTo60 Link `version`
/// signed by [`MAC_TEAM_ID`], and swaps it into `bundle`. On any error the
/// installed app is left as it was.
#[cfg(target_os = "macos")]
fn install_bundle(url: &str, bundle: &Path, version: &str, dl: &AtomicU64, total: &AtomicU64, ctx: &eframe::egui::Context) -> Result<(), String> {
    let work = std::env::temp_dir().join(format!("routeto60-link-update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let r = (|| {
        let zip = work.join("app.zip");
        download(url, &zip, dl, total, ctx)?;
        let unpacked = work.join("unpacked");
        run("/usr/bin/ditto", &["-x".as_ref(), "-k".as_ref(), zip.as_os_str(), unpacked.as_os_str()])?;
        let new_app = unpacked.join("RouteTo60 Link.app");
        check_app(&new_app, version)?;
        swap_contents(bundle, &new_app.join("Contents"))
    })();
    let _ = std::fs::remove_dir_all(&work);
    r
}

#[cfg(not(target_os = "macos"))]
fn install_bundle(_: &str, _: &Path, _: &str, _: &AtomicU64, _: &AtomicU64, _: &eframe::egui::Context) -> Result<(), String> {
    Err("not on macOS".into())
}

/// Runs a system tool, returning its standard error output.
#[cfg(target_os = "macos")]
fn run(tool: &str, args: &[&std::ffi::OsStr]) -> Result<String, String> {
    let out = std::process::Command::new(tool).args(args).output().map_err(|e| format!("{tool}: {e}"))?;
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    if out.status.success() {
        Ok(err)
    } else {
        Err(format!("{tool}: {}", err.trim()))
    }
}

/// Checks that `app` is a complete RouteTo60 Link `version`, validly signed by
/// [`MAC_TEAM_ID`].
#[cfg(target_os = "macos")]
fn check_app(app: &Path, version: &str) -> Result<(), String> {
    if !app.join("Contents/MacOS/routeto60-link").is_file() {
        return Err("the downloaded app is incomplete".into());
    }
    run("/usr/bin/codesign", &["--verify".as_ref(), "--deep".as_ref(), "--strict".as_ref(), app.as_os_str()])?;
    let info = run("/usr/bin/codesign", &["-dv".as_ref(), app.as_os_str()])?;
    if !info.lines().any(|l| l == format!("TeamIdentifier={MAC_TEAM_ID}")) || !info.lines().any(|l| l == format!("Identifier={MAC_BUNDLE_ID}")) {
        return Err("the downloaded app isn't signed by RouteTo60".into());
    }
    let plist = app.join("Contents/Info.plist");
    let out = std::process::Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleShortVersionString", "raw"])
        .arg(&plist)
        .output()
        .map_err(|e| e.to_string())?;
    let found = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if found != version {
        return Err(format!("the downloaded app is version {found}, not {version}"));
    }
    Ok(())
}

/// Puts `new_contents` in place of `bundle/Contents`, in one atomic step when
/// the file system allows it. Only the bundle's own folder needs to be
/// writable, as for replacing the executable.
#[cfg(target_os = "macos")]
fn swap_contents(bundle: &Path, new_contents: &Path) -> Result<(), String> {
    use std::os::unix::ffi::OsStrExt;
    let contents = bundle.join("Contents");
    // leftovers of an update that was interrupted
    if let Ok(entries) = std::fs::read_dir(bundle) {
        for e in entries.flatten() {
            if e.file_name().as_bytes().starts_with(b".Contents-") {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    let staged = bundle.join(format!(".Contents-new-{}", std::process::id()));
    if std::fs::rename(new_contents, &staged).is_err() {
        // another volume: copy it next to the old one first
        if let Err(e) = run("/usr/bin/ditto", &[new_contents.as_os_str(), staged.as_os_str()]) {
            let _ = std::fs::remove_dir_all(&staged);
            return Err(e);
        }
    }
    let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(|e| e.to_string());
    let (from, to) = (c(&staged)?, c(&contents)?);
    // SAFETY: both are valid NUL-terminated paths.
    if unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_SWAP) } == 0 {
        // `staged` now holds the old contents
        let _ = std::fs::remove_dir_all(&staged);
        return Ok(());
    }
    // no atomic swap on this file system: two renames, undone on failure
    let old = bundle.join(format!(".Contents-old-{}", std::process::id()));
    if let Err(e) = std::fs::rename(&contents, &old) {
        let _ = std::fs::remove_dir_all(&staged);
        return Err(format!("can't replace {}: {e}", contents.display()));
    }
    if let Err(e) = std::fs::rename(&staged, &contents) {
        let _ = std::fs::rename(&old, &contents);
        let _ = std::fs::remove_dir_all(&staged);
        return Err(format!("can't replace {}: {e}", contents.display()));
    }
    let _ = std::fs::remove_dir_all(&old);
    Ok(())
}

/// Relaunches the (updated) executable and exits; `hidden` keeps it in the tray.
/// The window is in the tray (set by the window at each frame)
pub static HIDDEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn restart(hidden: bool) {
    let args: &[&str] = if hidden { &["--minimized"] } else { &[] };
    if let Some(appimage) = appimage_path() {
        let _ = std::process::Command::new(appimage).args(args).spawn();
        std::process::exit(0);
    }
    if let Ok(exe) = std::env::current_exe() {
        // Inside a macOS bundle, relaunch the .app so it keeps its Dock identity.
        let bundle = exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).map(|p| p.to_path_buf());
        match bundle {
            Some(app) if cfg!(target_os = "macos") => {
                let _ = std::process::Command::new("open").arg("-n").arg(app).arg("--args").args(args).spawn();
            }
            _ => {
                let _ = std::process::Command::new(exe).args(args).spawn();
            }
        }
    }
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    #[test]
    fn versions() {
        assert!(super::is_newer("v2.1.0", "2.0.9"));
        assert!(super::is_newer("2.10.0", "2.9.0"));
        assert!(!super::is_newer("2.0.0", "2.0.0"));
        assert!(!super::is_newer("1.9", "2.0.0"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn swapping_contents_keeps_the_bundle_whole() {
        let dir = std::env::temp_dir().join(format!("routeto60-swap-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let bundle = dir.join("RouteTo60 Link.app");
        std::fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
        std::fs::write(bundle.join("Contents/MacOS/routeto60-link"), "old").unwrap();
        std::fs::create_dir_all(bundle.join(".Contents-new-1")).unwrap(); // leftover of an interrupted update
        let new = dir.join("unpacked/RouteTo60 Link.app/Contents");
        std::fs::create_dir_all(new.join("MacOS")).unwrap();
        std::fs::write(new.join("MacOS/routeto60-link"), "new").unwrap();
        super::swap_contents(&bundle, &new).unwrap();
        assert_eq!(std::fs::read_to_string(bundle.join("Contents/MacOS/routeto60-link")).unwrap(), "new");
        let names: Vec<_> = std::fs::read_dir(&bundle).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, ["Contents"]);
        assert!(!new.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// End-to-end check against a real signed app, run by hand:
    /// R60_TEST_BUNDLE=<installed .app> R60_TEST_URL=<zip url> R60_TEST_VERSION=<x.y.z> cargo test -- --ignored install_signed_bundle
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore]
    fn install_signed_bundle() {
        let var = |k| std::env::var(k).unwrap();
        let (dl, total) = (super::AtomicU64::new(0), super::AtomicU64::new(0));
        let r = super::install_bundle(&var("R60_TEST_URL"), std::path::Path::new(&var("R60_TEST_BUNDLE")), &var("R60_TEST_VERSION"), &dl, &total, &Default::default());
        r.unwrap();
    }
}
