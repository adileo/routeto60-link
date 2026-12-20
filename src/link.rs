//! The state shared by the window, the local server and the watcher of the game files.

use crate::config::{now, Config};
use crate::{lua, wow};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

#[derive(Default)]
pub struct Shared {
    pub cfg: Config,
    pub game: Option<PathBuf>,
    pub chars: Map<String, Value>,
    pub last: Option<String>,
    /// grows at every change the site should see
    pub stamp: u64,
    pub addon_installed: Option<String>,
    pub addon_latest: Option<crate::addon::Latest>,
    pub addon_busy: bool,
    pub addon_msg: String,
    pub site_seen: Option<Instant>,
    pub port: u16,
    pub errors: Vec<String>,
}

pub struct Link {
    pub s: Mutex<Shared>,
    pub cv: Condvar,
    pub ctx: OnceLock<eframe::egui::Context>,
}

pub type L = Arc<Link>;

impl Link {
    pub fn new(cfg: Config) -> L {
        let game = pick_game(&cfg);
        let s = Shared { cfg, game, ..Default::default() };
        Arc::new(Link { s: Mutex::new(s), cv: Condvar::new(), ctx: OnceLock::new() })
    }
    /// Something changed: wake the site waiting for news, redraw the window
    pub fn changed(&self, s: &mut Shared) {
        s.stamp += 1;
        self.cv.notify_all();
        self.repaint();
    }
    pub fn repaint(&self) {
        if let Some(c) = self.ctx.get() {
            c.request_repaint();
        }
    }
}

/// The game folder: the one the user chose, else the one found (the last one seen, when the game cannot be found now:
/// a disk not plugged in, say)
pub fn pick_game(cfg: &Config) -> Option<PathBuf> {
    let chosen = cfg.wow.clone().filter(|p| p.is_dir());
    if cfg.wow_manual {
        return chosen;
    }
    wow::find().or(chosen)
}

pub fn plan_text(cfg: &Config) -> String {
    lua::plan_file(&cfg.token, cfg.rev, cfg.at, &cfg.plans)
}

/// Writes Plan.lua in the addon folder, if the addon is there
pub fn write_plan(game: &Path, cfg: &Config) -> Result<(), String> {
    let dir = wow::addon_dir(game);
    if !dir.join("RouteTo60.toc").is_file() {
        return Err("the addon is not installed".into());
    }
    let text = plan_text(cfg);
    let f = dir.join("Plan.lua");
    if std::fs::read_to_string(&f).ok().as_deref() == Some(text.as_str()) {
        return Ok(());
    }
    let tmp = dir.join("Plan.lua.tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &f).map_err(|e| e.to_string())
}

/// What the site reads
pub fn state(s: &Shared) -> Value {
    json!({
        "app": "routeto60-link",
        "version": env!("CARGO_PKG_VERSION"),
        "stamp": s.stamp,
        "game": s.game.as_ref().and_then(|g| g.file_name()).map(|n| n.to_string_lossy().into_owned()),
        "addon": { "installed": s.addon_installed, "latest": s.addon_latest.as_ref().map(|l| l.version.clone()), "busy": s.addon_busy, "message": s.addon_msg },
        "chars": s.chars,
        "last": s.last,
        "plan": { "rev": s.cfg.rev, "at": s.cfg.at, "plans": s.cfg.plans },
        "errors": s.errors,
    })
}

/// Sets the plan of one character, as the site sends it
pub fn set_plan(l: &Link, ch: String, items: Vec<lua::Item>) -> Result<u64, String> {
    let mut s = l.s.lock().unwrap();
    if items.is_empty() {
        s.cfg.plans.remove(&ch);
    } else {
        s.cfg.plans.insert(ch, items);
    }
    s.cfg.rev += 1;
    s.cfg.at = now();
    s.cfg.save();
    let r = match &s.game {
        Some(g) => write_plan(g, &s.cfg),
        None => Err("World of Warcraft was not found".into()),
    };
    let rev = s.cfg.rev;
    l.changed(&mut s);
    r.map(|_| rev)
}

/// Watches the files of the game, once a second
pub fn watch(l: L) {
    let mut seen: Vec<(PathBuf, Option<SystemTime>)> = Vec::new();
    let mut files: Vec<PathBuf> = Vec::new();
    let mut last_game: Option<PathBuf> = None;
    let mut tick = 0u64;
    loop {
        // not chosen by the user: the game is looked for again, often while it cannot be found, now and then otherwise
        let (manual, have) = {
            let s = l.s.lock().unwrap();
            (s.cfg.wow_manual, s.game.as_ref().is_some_and(|g| g.is_dir()))
        };
        if !manual && (tick % 60 == 0 || (!have && tick % 5 == 0)) && tick > 0 {
            let found = wow::find();
            let mut s = l.s.lock().unwrap();
            if found.is_some() && found != s.game {
                s.game = found.clone();
                s.cfg.wow = found;
                s.cfg.save();
                l.changed(&mut s);
                drop(s);
                crate::addon::check(l.clone(), false);
            }
        }
        let game = l.s.lock().unwrap().game.clone();
        if let Some(g) = &game {
            let fresh = last_game.as_ref() != Some(g);
            if fresh || tick % 10 == 0 {
                files = wow::saved_files(g);
            }
            let now_seen: Vec<_> = files.iter().map(|f| (f.clone(), std::fs::metadata(f).and_then(|m| m.modified()).ok())).collect();
            if fresh || now_seen != seen {
                seen = now_seen;
                let (chars, last, errors) = wow::read_chars(&files);
                let mut s = l.s.lock().unwrap();
                s.chars = chars;
                s.last = last;
                s.errors = errors;
                l.changed(&mut s);
            }
            if fresh || tick % 3 == 0 {
                let v = wow::addon_version(g);
                let mut s = l.s.lock().unwrap();
                if v != s.addon_installed {
                    s.addon_installed = v;
                    l.changed(&mut s);
                }
                // the addon updated by someone else (CurseForge...) comes with an empty plan: ours goes back
                if s.addon_installed.is_some() {
                    let _ = write_plan(g, &s.cfg);
                }
            }
        } else if last_game.is_some() {
            let mut s = l.s.lock().unwrap();
            s.chars.clear();
            s.addon_installed = None;
            l.changed(&mut s);
        }
        last_game = game;
        tick += 1;
        std::thread::sleep(Duration::from_secs(1));
    }
}
