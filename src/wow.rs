//! Where World of Warcraft is, and what the addon left in its SavedVariables.

use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// The game versions the addon is made for, best first
const FLAVOURS: [&str; 4] = ["_forever_", "_classic_era_", "_anniversary_", "_classic_"];

fn is_game(d: &Path) -> bool {
    d.join("Interface").is_dir() || d.join("WTF").is_dir() || d.join("Wow.exe").is_file() || d.join("WowClassic.exe").is_file() || d.join("World of Warcraft Classic.app").exists() || d.join("World of Warcraft.app").exists()
}

#[cfg(test)]
mod tests {
    #[test]
    fn finds_install_paths_in_battle_net_data() {
        let db = b"\x12\x05battle.net\x1a(C:/Program Files (x86)/World of Warcraft\x22\x09_forever_\x00/Applications/Battle.net.app";
        assert_eq!(super::paths_in(db), vec![std::path::PathBuf::from("C:/Program Files (x86)/World of Warcraft")]);
        let mac = b"\x0a\x20/Volumes/Games/World of Warcraft\x10";
        assert_eq!(super::paths_in(mac), vec![std::path::PathBuf::from("/Volumes/Games/World of Warcraft")]);
    }
}

/// From any folder the user picks (the install, a game version, or inside it), the game version folder
pub fn flavour(dir: &Path) -> Option<PathBuf> {
    let mut d = dir.to_path_buf();
    // inside: Interface, AddOns, WTF...
    for _ in 0..4 {
        let n = d.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if n.starts_with('_') && n.ends_with('_') && is_game(&d) {
            return Some(d);
        }
        if !d.pop() {
            break;
        }
    }
    for f in FLAVOURS {
        let p = dir.join(f);
        if p.is_dir() {
            return Some(p);
        }
    }
    // any other game version folder
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| {
        let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        n.starts_with('_') && n.ends_with('_') && is_game(p)
    })
}

/// Where Battle.net installed its games: product.db keeps each install path as plain text (a protobuf), e.g.
/// "C:/Program Files (x86)/World of Warcraft". Every run of printable bytes that looks like a path of the game counts.
fn battle_net() -> Vec<PathBuf> {
    let db = if cfg!(windows) {
        PathBuf::from(std::env::var_os("ProgramData").unwrap_or_else(|| "C:\\ProgramData".into())).join("Battle.net\\Agent\\product.db")
    } else {
        PathBuf::from("/Users/Shared/Battle.net/Agent/product.db")
    };
    std::fs::read(db).map(|b| paths_in(&b)).unwrap_or_default()
}

fn paths_in(bytes: &[u8]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for run in bytes.split(|c| !(0x20..0x7f).contains(c)) {
        let Ok(t) = std::str::from_utf8(run) else { continue };
        let Some(i) = t.find("World of Warcraft") else { continue };
        // the path starts at a drive letter or a slash
        let start = t[..i].rfind(|c: char| c == ':').map(|j| j.saturating_sub(1)).or_else(|| t[..i].find('/')).unwrap_or(i);
        let p = &t[start..i + "World of Warcraft".len()];
        if p.contains('/') || p.contains('\\') {
            out.push(PathBuf::from(p));
        }
    }
    out
}

/// What Windows keeps of the game in the registry: the install folder of the launcher and of the uninstaller
#[cfg(windows)]
fn registry() -> Vec<PathBuf> {
    use std::os::windows::process::CommandExt;
    let mut out = Vec::new();
    for (key, value) in [
        ("HKLM\\SOFTWARE\\WOW6432Node\\Blizzard Entertainment\\World of Warcraft", "InstallPath"),
        ("HKLM\\SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\World of Warcraft", "InstallLocation"),
    ] {
        let Ok(o) = std::process::Command::new("reg").args(["query", key, "/v", value]).creation_flags(0x0800_0000).output() else { continue };
        for l in String::from_utf8_lossy(&o.stdout).lines() {
            if let Some(i) = l.find("REG_SZ") {
                let p = PathBuf::from(l[i + 6..].trim());
                // InstallPath may name a game version folder: its parent is the install
                out.push(p.parent().filter(|_| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('_'))).map(Path::to_path_buf).unwrap_or(p));
            }
        }
    }
    out
}
#[cfg(not(windows))]
fn registry() -> Vec<PathBuf> {
    Vec::new()
}

/// Every place the game may be, most likely first
fn candidates() -> Vec<PathBuf> {
    let mut roots = battle_net();
    roots.extend(registry());
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from);
    if cfg!(windows) {
        for drive in b'C'..=b'Z' {
            let d = PathBuf::from(format!("{}:\\", drive as char));
            if !d.is_dir() {
                continue;
            }
            for sub in ["Program Files (x86)\\World of Warcraft", "Program Files\\World of Warcraft", "World of Warcraft", "Games\\World of Warcraft", "Blizzard\\World of Warcraft", "Battle.net\\World of Warcraft", "Program Files (x86)\\Battle.net\\World of Warcraft"] {
                roots.push(d.join(sub));
            }
        }
    } else if cfg!(target_os = "macos") {
        roots.push(PathBuf::from("/Applications/World of Warcraft"));
        if let Some(h) = &home {
            roots.push(h.join("Applications/World of Warcraft"));
            roots.push(h.join("Games/World of Warcraft"));
        }
        // the game on another disk
        if let Ok(vols) = std::fs::read_dir("/Volumes") {
            for v in vols.flatten() {
                let v = v.path();
                for sub in ["World of Warcraft", "Applications/World of Warcraft", "Games/World of Warcraft", "Blizzard/World of Warcraft"] {
                    roots.push(v.join(sub));
                }
            }
        }
    } else if let Some(h) = &home {
        for prefix in [".wine", "Games/battlenet", "Games/battle-net", "Games/world-of-warcraft", ".local/share/lutris/prefixes/battlenet"] {
            let c = h.join(prefix).join("drive_c");
            roots.push(c.join("Program Files (x86)/World of Warcraft"));
            roots.push(c.join("Program Files/World of Warcraft"));
            for p in std::fs::read(c.join("ProgramData/Battle.net/Agent/product.db")).map(|b| paths_in(&b)).unwrap_or_default() {
                // "C:/..." inside the prefix
                let s = p.to_string_lossy().replace('\\', "/");
                if let Some(rest) = s.strip_prefix("C:/").or_else(|| s.strip_prefix("c:/")) {
                    roots.push(c.join(rest));
                }
            }
        }
    }
    roots
}

/// Looks for the game: the version of the addon (_forever_) wins over the others, wherever it is
pub fn find() -> Option<PathBuf> {
    let games: Vec<PathBuf> = candidates().into_iter().filter(|r| r.is_dir()).filter_map(|r| flavour(&r)).collect();
    for f in FLAVOURS {
        if let Some(g) = games.iter().find(|g| g.file_name().is_some_and(|n| n == f)) {
            return Some(g.clone());
        }
    }
    games.into_iter().next()
}

pub fn addon_dir(game: &Path) -> PathBuf {
    game.join("Interface").join("AddOns").join("RouteTo60")
}

/// The version in the .toc of the installed addon
pub fn addon_version(game: &Path) -> Option<String> {
    let toc = std::fs::read_to_string(addon_dir(game).join("RouteTo60.toc")).ok()?;
    toc.lines().find_map(|l| l.strip_prefix("## Version:")).map(|v| v.trim().to_string())
}

/// The account-wide saved files of the addon, one for each account of the game
pub fn saved_files(game: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(accounts) = std::fs::read_dir(game.join("WTF").join("Account")) {
        for a in accounts.flatten() {
            let f = a.path().join("SavedVariables").join("RouteTo60.lua");
            if f.is_file() {
                out.push(f);
            }
        }
    }
    out.sort();
    out
}

/// The characters saved by the addon, from every account: the most recent save of each wins
pub fn read_chars(files: &[PathBuf]) -> (Map<String, Value>, Option<String>, Vec<String>) {
    let mut chars = Map::new();
    let mut errors = Vec::new();
    let (mut last, mut last_at) = (None, 0i64);
    for f in files {
        let bytes = match std::fs::read(f) {
            Ok(b) => b,
            Err(e) => {
                errors.push(format!("{}: {e}", f.display()));
                continue;
            }
        };
        let g = match crate::lua::globals(&bytes) {
            Ok(g) => g,
            Err(e) => {
                errors.push(format!("{}: {e}", f.display()));
                continue;
            }
        };
        let Some(Value::Object(db)) = g.get("RouteTo60DB") else { continue };
        if let Some(Value::Object(cs)) = db.get("chars") {
            for (k, v) in cs {
                let at = v.get("at").and_then(Value::as_i64).unwrap_or(0);
                let old = chars.get(k).and_then(|o: &Value| o.get("at")).and_then(Value::as_i64).unwrap_or(-1);
                if at > old {
                    chars.insert(k.clone(), v.clone());
                }
                if at > last_at {
                    last_at = at;
                    last = Some(k.clone());
                }
            }
        }
    }
    (chars, last, errors)
}
