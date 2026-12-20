//! What the app keeps between runs: where WoW is, the plans sent by the site, the options.

use crate::lua::Item;
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(serde::Serialize, serde::Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    /// The game folder with Interface and WTF (e.g. ".../World of Warcraft/_forever_"), when the user chose it; otherwise the
    /// app looks for the game by itself, at every start and while it runs
    pub wow: Option<PathBuf>,
    pub wow_manual: bool,
    pub token: String,
    pub rev: u64,
    pub at: u64,
    pub plans: BTreeMap<String, Vec<Item>>,
    pub autostart: bool,
    /// start with the computer is turned on once, at the first run; after that it is the user's choice
    pub autostart_done: bool,
    pub addon_auto: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config { wow: None, wow_manual: false, token: String::new(), rev: 0, at: 0, plans: BTreeMap::new(), autostart: false, autostart_done: false, addon_auto: true }
    }
}

pub fn dir() -> PathBuf {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_default();
    if cfg!(target_os = "macos") {
        home.join("Library/Application Support/RouteTo60 Link")
    } else if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or(home).join("RouteTo60 Link")
    } else {
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".config")).join("routeto60-link")
    }
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// A random hex string, from the clock and the process (enough to tell installs apart, not a secret)
fn token() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut out = String::new();
    for i in 0..2u64 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(now() ^ (std::process::id() as u64) << 20 ^ i);
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out
}

impl Config {
    pub fn load() -> Config {
        let mut c: Config = std::fs::read(dir().join("config.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        if c.token.is_empty() {
            c.token = token();
            c.save();
        }
        c
    }
    pub fn save(&self) {
        let d = dir();
        let _ = std::fs::create_dir_all(&d);
        let tmp = d.join("config.json.tmp");
        if let Ok(b) = serde_json::to_vec_pretty(self) {
            if std::fs::write(&tmp, b).is_ok() {
                let _ = std::fs::rename(&tmp, d.join("config.json"));
            }
        }
    }
}
