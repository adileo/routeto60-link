//! The addon kept up to date: the newest `RouteTo60-addon-<version>.zip` of the releases on GitHub,
//! installed in Interface/AddOns of the game. Addon releases are tagged `addon-v<version>` and are never
//! marked "latest", so the app's own updates keep using the latest release.

use crate::link::{self, L};
use crate::GITHUB_REPO;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Latest {
    pub version: String,
    pub url: String,
}

const UA: &str = concat!("RouteTo60-Link/", env!("CARGO_PKG_VERSION"));

fn version_of(name: &str) -> Option<String> {
    name.strip_prefix("RouteTo60-addon-")?.strip_suffix(".zip").map(str::to_string)
}

/// The newest addon on GitHub; for tests, ROUTETO60_ADDON_ZIP names a zip on this computer
pub fn latest() -> Result<Option<Latest>, String> {
    if let Some(p) = std::env::var_os("ROUTETO60_ADDON_ZIP") {
        let p = PathBuf::from(p);
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
        return Ok(version_of(&name).map(|version| Latest { version, url: format!("file:{}", p.display()) }));
    }
    #[derive(serde::Deserialize)]
    struct Rel {
        #[serde(default)]
        draft: bool,
        #[serde(default)]
        assets: Vec<Asset>,
    }
    #[derive(serde::Deserialize)]
    struct Asset {
        name: String,
        browser_download_url: String,
    }
    let rels: Vec<Rel> = ureq::get(&format!("https://api.github.com/repos/{GITHUB_REPO}/releases?per_page=30"))
        .header("User-Agent", UA)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| e.to_string())?
        .body_mut()
        .read_json()
        .map_err(|e| e.to_string())?;
    let mut best: Option<Latest> = None;
    for r in rels.iter().filter(|r| !r.draft) {
        for a in &r.assets {
            if let Some(v) = version_of(&a.name) {
                if best.as_ref().map_or(true, |b| crate::update::is_newer(&v, &b.version)) {
                    best = Some(Latest { version: v, url: a.browser_download_url.clone() });
                }
            }
        }
    }
    Ok(best)
}

fn fetch(url: &str) -> Result<Vec<u8>, String> {
    if let Some(p) = url.strip_prefix("file:") {
        return std::fs::read(p).map_err(|e| e.to_string());
    }
    let mut out = Vec::new();
    ureq::get(url).header("User-Agent", UA).call().map_err(|e| e.to_string())?.into_body().into_reader().take(64 << 20).read_to_end(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Unpacks the zip next to the installed addon, then swaps the folders: the old addon stays if anything fails
pub fn install(game: &Path, url: &str) -> Result<(), String> {
    let bytes = fetch(url)?;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| format!("broken download: {e}"))?;
    let addons = game.join("Interface").join("AddOns");
    std::fs::create_dir_all(&addons).map_err(|e| e.to_string())?;
    let pid = std::process::id();
    let stage = addons.join(format!(".RouteTo60-new-{pid}"));
    let _ = std::fs::remove_dir_all(&stage);
    let r = (|| {
        for i in 0..zip.len() {
            let mut f = zip.by_index(i).map_err(|e| e.to_string())?;
            let Some(rel) = f.enclosed_name() else { return Err("unsafe path in the zip".to_string()) };
            if !rel.starts_with("RouteTo60") {
                continue;
            }
            let out = stage.join(&rel);
            if f.is_dir() {
                std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
                continue;
            }
            if let Some(p) = out.parent() {
                std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
            }
            let mut w = std::fs::File::create(&out).map_err(|e| e.to_string())?;
            std::io::copy(&mut f, &mut w).map_err(|e| e.to_string())?;
        }
        let new = stage.join("RouteTo60");
        if !new.join("RouteTo60.toc").is_file() {
            return Err("the download has no RouteTo60 addon".into());
        }
        let dest = addons.join("RouteTo60");
        let old = addons.join(format!(".RouteTo60-old-{pid}"));
        if dest.exists() {
            std::fs::rename(&dest, &old).map_err(|e| format!("can't replace the addon (is the folder open?): {e}"))?;
        }
        if let Err(e) = std::fs::rename(&new, &dest) {
            let _ = std::fs::rename(&old, &dest);
            return Err(e.to_string());
        }
        let _ = std::fs::remove_dir_all(&old);
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&stage);
    r
}

/// Checks GitHub and, when asked or when automatic, installs the newer addon
pub fn check(l: L, force: bool) {
    {
        let mut s = l.s.lock().unwrap();
        if s.addon_busy {
            return;
        }
        s.addon_busy = true;
        s.addon_msg = "Checking for a newer addon".into();
        l.changed(&mut s);
    }
    std::thread::spawn(move || {
        let r = latest();
        let mut s = l.s.lock().unwrap();
        match r {
            Err(e) => s.addon_msg = format!("Can't check for updates: {e}"),
            Ok(None) => s.addon_msg = "No addon release found yet".into(),
            Ok(Some(lt)) => {
                s.addon_latest = Some(lt.clone());
                let want = s.addon_installed.as_ref().map_or(true, |v| crate::update::is_newer(&lt.version, v));
                match (&s.game, want && (force || s.cfg.addon_auto)) {
                    (Some(g), true) => {
                        let g = g.clone();
                        s.addon_msg = format!("Installing the addon {}", lt.version);
                        l.changed(&mut s);
                        drop(s);
                        let r = install(&g, &lt.url);
                        s = l.s.lock().unwrap();
                        match r {
                            Ok(()) => {
                                s.addon_installed = crate::wow::addon_version(&g);
                                let _ = link::write_plan(&g, &s.cfg);
                                s.addon_msg = format!("Addon {} installed: type /reload in the game", lt.version);
                            }
                            Err(e) => s.addon_msg = format!("Can't install the addon: {e}"),
                        }
                    }
                    (None, _) => s.addon_msg = "Choose the World of Warcraft folder first".into(),
                    (_, false) => s.addon_msg = if want { format!("Addon {} available", lt.version) } else { "The addon is up to date".into() },
                }
            }
        }
        s.addon_busy = false;
        l.changed(&mut s);
    });
}
