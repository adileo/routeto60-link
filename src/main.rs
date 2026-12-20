//! RouteTo60 Link: connects the RouteTo60 addon in World of Warcraft with routeto60.com.
//! It reads what the addon saves (level, zone, quests done), gives it to the page through a server on this
//! computer only, writes back the plan made on the page, and keeps the addon and itself up to date.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod addon;
mod autostart;
mod config;
mod link;
mod lua;
mod server;
mod tray;
mod update;
mod wow;

use eframe::egui::{self, Color32, RichText};
use std::time::{Duration, Instant};

pub const GITHUB_REPO: &str = "adileo/routeto60-link";
pub const SITE: &str = "https://routeto60.com";

// the colours of routeto60.com
const BG: Color32 = Color32::from_rgb(0x12, 0x11, 0x0f);
const PANEL: Color32 = Color32::from_rgb(0x1b, 0x19, 0x16);
const PANEL2: Color32 = Color32::from_rgb(0x24, 0x21, 0x1c);
const LINE: Color32 = Color32::from_rgb(0x3a, 0x34, 0x2b);
const LINE2: Color32 = Color32::from_rgb(0x85, 0x7a, 0x67);
const TEXT: Color32 = Color32::from_rgb(0xec, 0xe5, 0xd8);
const MUTED: Color32 = Color32::from_rgb(0xb0, 0xa5, 0x92);
const GOLD: Color32 = Color32::from_rgb(0xf2, 0xb8, 0x4b);
const GREEN: Color32 = Color32::from_rgb(0x7f, 0xd0, 0x8a);
const BAD: Color32 = Color32::from_rgb(0xe8, 0x7a, 0x4a);

struct App {
    l: link::L,
    up: update::Updater,
    server_err: Option<String>,
    autostart_err: Option<String>,
    last_check: Instant,
    minimize: bool,
    logo: Option<egui::TextureHandle>,
    tray: Option<tray_icon::TrayIcon>,
    hidden: bool,
}

fn ago(secs: i64) -> String {
    match secs {
        s if s < 60 => "just now".into(),
        s if s < 3600 => format!("{} min ago", s / 60),
        s if s < 172800 => format!("{} h ago", s / 3600),
        s => format!("{} days ago", s / 86400),
    }
}

fn png(bytes: &[u8]) -> Option<(Vec<u8>, [usize; 2])> {
    let i = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?.to_rgba8();
    let (w, h) = i.dimensions();
    Some((i.into_raw(), [w as usize, h as usize]))
}

fn bold(t: impl Into<String>) -> RichText {
    RichText::new(t).family(egui::FontFamily::Name("bold".into()))
}

/// The site's look: dark warm ground, gold accents, thin lines, square-ish corners
fn style(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert("alegreya".into(), std::sync::Arc::new(egui::FontData::from_static(include_bytes!("../assets/AlegreyaSans-400.ttf"))));
    fonts.font_data.insert("alegreya-bold".into(), std::sync::Arc::new(egui::FontData::from_static(include_bytes!("../assets/AlegreyaSans-700.ttf"))));
    let fallback = fonts.families[&egui::FontFamily::Proportional].clone();
    fonts.families.get_mut(&egui::FontFamily::Proportional).unwrap().insert(0, "alegreya".into());
    let mut b = vec!["alegreya-bold".to_string()];
    b.extend(fallback);
    fonts.families.insert(egui::FontFamily::Name("bold".into()), b);
    ctx.set_fonts(fonts);
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = PANEL;
    v.extreme_bg_color = PANEL2;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = GOLD;
    v.selection.stroke = egui::Stroke::new(1.0, BG);
    v.hyperlink_color = GOLD;
    let r = egui::CornerRadius::same(4);
    for (w, fill, stroke) in [(&mut v.widgets.inactive, BG, LINE2), (&mut v.widgets.hovered, PANEL2, GOLD), (&mut v.widgets.active, PANEL2, GOLD)] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = egui::Stroke::new(1.0, stroke);
        w.fg_stroke = egui::Stroke::new(1.5, TEXT);
        w.corner_radius = r;
        w.expansion = 0.0;
    }
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, LINE);
    v.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, TEXT);
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, v);
    ctx.style_mut_of(egui::Theme::Dark, |s| {
        s.spacing.button_padding = egui::vec2(12.0, 5.0);
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        for (t, size) in [(egui::TextStyle::Body, 16.0), (egui::TextStyle::Button, 15.5), (egui::TextStyle::Small, 13.0)] {
            s.text_styles.insert(t, egui::FontId::proportional(size));
        }
    });
}

/// A gold button, as the main action of the site
fn gold_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(bold(text).color(Color32::from_rgb(0x1a, 0x14, 0x0a))).fill(GOLD).stroke(egui::Stroke::NONE).corner_radius(4))
}

fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::default().fill(PANEL).stroke(egui::Stroke::new(1.0, LINE)).corner_radius(6).inner_margin(egui::Margin::symmetric(14, 12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui)
    }).inner
}

/// A line of the status: a dot, a title, a detail under it, an action on the right
fn status(ui: &mut egui::Ui, colour: Color32, title: &str, detail: &str, action: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(10.0, 22.0), egui::Sense::hover());
        ui.painter().circle_filled(egui::pos2(r.center().x, r.top() + 11.0), 4.5, colour);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.horizontal(|ui| {
                ui.label(bold(title).size(16.5));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), action);
            });
            if !detail.is_empty() {
                ui.label(RichText::new(detail).color(MUTED).size(14.0));
            }
        });
    });
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = &root.ctx().clone();
        let _ = self.l.ctx.set(ctx.clone());
        if std::mem::take(&mut self.minimize) {
            // no tray (a Linux desktop without one): in the taskbar instead
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        // closing the window leaves the app in the tray
        if ctx.input(|i| i.viewport().close_requested()) && self.tray.is_some() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            self.hidden = true;
        }
        if ctx.input(|i| i.viewport().focused == Some(true)) {
            self.hidden = false;
        }
        update::HIDDEN.store(self.hidden, std::sync::atomic::Ordering::Relaxed);
        // every 6 hours a newer app; newer versions install by themselves and restart as soon as they are ready, unless the
        // window is in use (then when it is closed or left)
        if self.last_check.elapsed() > Duration::from_secs(6 * 3600) {
            self.last_check = Instant::now();
            self.up.check(ctx.clone());
        }
        match self.up.state() {
            update::State::Available(rel) if rel.installable() => self.up.install(rel, ctx.clone()),
            update::State::Ready(_) if self.hidden => update::restart(true),
            update::State::Ready(_) if ctx.input(|i| i.viewport().focused != Some(true)) => update::restart(false),
            _ => {}
        }
        ctx.request_repaint_after(Duration::from_secs(5));
        if self.logo.is_none() {
            self.logo = png(include_bytes!("../assets/logo.png")).map(|(px, size)| ctx.load_texture("logo", egui::ColorImage::from_rgba_unmultiplied(size, &px), egui::TextureOptions::LINEAR));
        }
        let (game, addon_v, addon_msg, busy, latest, site, port, chars, last, errors) = {
            let s = self.l.s.lock().unwrap();
            (s.game.clone(), s.addon_installed.clone(), s.addon_msg.clone(), s.addon_busy, s.addon_latest.clone(), s.site_seen, s.port, s.chars.clone(), s.last.clone(), s.errors.clone())
        };
        egui::CentralPanel::default().frame(egui::Frame::default().fill(BG).inner_margin(18)).show(root, |ui| {
            ui.horizontal(|ui| {
                if let Some(t) = &self.logo {
                    ui.add(egui::Image::new(t).fit_to_exact_size(egui::vec2(170.0, 32.0)));
                }
                ui.label(bold("Link").size(22.0).color(GOLD));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(RichText::new(format!("v{}", env!("CARGO_PKG_VERSION"))).color(MUTED).size(13.0)));
            });
            ui.add_space(2.0);
            ui.label(RichText::new("Keep this open while you play. Your plan on routeto60.com goes to the addon, and the page follows your character on a second screen.").color(MUTED));
            ui.add_space(10.0);
            card(ui, |ui| {
                // the game
                let manual = self.l.s.lock().unwrap().cfg.wow_manual;
                let (c, t, d) = match &game {
                    Some(g) => (GREEN, if manual { "World of Warcraft (chosen by you)" } else { "World of Warcraft (found by itself)" }, g.display().to_string()),
                    None => (BAD, "World of Warcraft not found", "Still looking. Or choose the folder where the game is installed".to_string()),
                };
                status(ui, c, t, &d, |ui| {
                    if manual && ui.button("Find it by itself").clicked() {
                        let mut s = self.l.s.lock().unwrap();
                        s.cfg.wow_manual = false;
                        s.game = link::pick_game(&s.cfg);
                        s.cfg.wow = s.game.clone();
                        s.cfg.save();
                        self.l.changed(&mut s);
                        drop(s);
                        addon::check(self.l.clone(), false);
                    }
                    if ui.button("Change").clicked() {
                        if let Some(d) = rfd::FileDialog::new().set_title("Choose your World of Warcraft folder").pick_folder() {
                            let mut s = self.l.s.lock().unwrap();
                            match wow::flavour(&d) {
                                Some(g) => {
                                    s.game = Some(g.clone());
                                    s.cfg.wow = Some(g);
                                    s.cfg.wow_manual = true;
                                    s.cfg.save();
                                    self.l.changed(&mut s);
                                    drop(s);
                                    addon::check(self.l.clone(), false);
                                }
                                None => s.addon_msg = "That folder has no World of Warcraft game in it (look for _forever_ or _classic_era_)".into(),
                            }
                        }
                    }
                });
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(6.0);
                // the addon
                let newer = latest.as_ref().filter(|lt| addon_v.as_ref().map_or(true, |v| update::is_newer(&lt.version, v)));
                let (c, t) = match (&addon_v, newer) {
                    (Some(v), None) => (GREEN, format!("Addon RouteTo60 {v}")),
                    (Some(v), Some(_)) => (GOLD, format!("Addon RouteTo60 {v}")),
                    (None, _) => (BAD, "Addon not installed".to_string()),
                };
                status(ui, c, &t, &addon_msg, |ui| {
                    if busy {
                        ui.spinner();
                    } else if game.is_some() {
                        match (newer, &addon_v) {
                            (Some(lt), Some(_)) => {
                                if gold_button(ui, &format!("Update to {}", lt.version)).clicked() {
                                    addon::check(self.l.clone(), true);
                                }
                            }
                            (_, None) => {
                                if gold_button(ui, "Install").clicked() {
                                    addon::check(self.l.clone(), true);
                                }
                            }
                            _ => {
                                if ui.button("Check").clicked() {
                                    addon::check(self.l.clone(), true);
                                }
                            }
                        }
                    }
                });
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(6.0);
                // the page
                let on = site.is_some_and(|t| t.elapsed() < Duration::from_secs(60));
                let (c, t, d) = match (&self.server_err, on) {
                    (Some(e), _) => (BAD, "Can't wait for the page", e.clone()),
                    (None, true) => (GREEN, "Connected to routeto60.com", "The page and the addon are in sync".to_string()),
                    (None, false) => (GOLD, "Waiting for routeto60.com", "Open the site: it finds this app by itself".to_string()),
                };
                status(ui, c, t, &d, |ui| {
                    let b = if on { ui.button("Open site") } else { gold_button(ui, "Open routeto60.com") };
                    if b.on_hover_text(format!("Only routeto60.com can talk to this app, on port {port} of this computer")).clicked() {
                        autostart::open_url(SITE);
                    }
                });
            });
            ui.add_space(10.0);
            card(ui, |ui| {
                ui.label(bold("Characters").size(16.5));
                if chars.is_empty() {
                    ui.label(RichText::new(if addon_v.is_some() { "Log in to a character and type /reload: it appears here." } else { "They appear here once the addon is installed and you play." }).color(MUTED).size(14.0));
                }
                let now = config::now() as i64;
                let mut list: Vec<_> = chars.iter().collect();
                list.sort_by_key(|(_, v)| -v.get("at").and_then(|a| a.as_i64()).unwrap_or(0));
                for (k, v) in list.into_iter().take(5) {
                    let lvl = v.get("lvl").and_then(|x| x.as_i64()).unwrap_or(0);
                    let cls = v.get("cls").and_then(|x| x.as_str()).unwrap_or("");
                    let cls = cls.chars().take(1).collect::<String>() + &cls.chars().skip(1).collect::<String>().to_lowercase();
                    let at = v.get("at").and_then(|x| x.as_i64()).unwrap_or(0);
                    let current = last.as_deref() == Some(k.as_str());
                    ui.horizontal(|ui| {
                        ui.label(bold(k.split('-').next().unwrap_or(k)).color(if current { GOLD } else { TEXT }));
                        ui.label(RichText::new(format!("level {lvl} {cls}")).color(MUTED));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(RichText::new(format!("saved {}", ago(now - at))).color(MUTED).size(13.0)));
                    });
                }
                for e in errors.iter().take(2) {
                    ui.label(RichText::new(e).color(BAD).size(12.0));
                }
            });
            ui.add_space(8.0);
            let mut s = self.l.s.lock().unwrap();
            let (mut auto, mut addon_auto) = (s.cfg.autostart, s.cfg.addon_auto);
            ui.horizontal(|ui| {
                if ui.checkbox(&mut auto, RichText::new("Start with the computer").color(MUTED)).changed() {
                    self.autostart_err = autostart::set(auto).err();
                    if self.autostart_err.is_none() {
                        s.cfg.autostart = auto;
                        s.cfg.save();
                    }
                }
                if ui.checkbox(&mut addon_auto, RichText::new("Keep the addon up to date").color(MUTED)).changed() {
                    s.cfg.addon_auto = addon_auto;
                    s.cfg.save();
                }
            });
            drop(s);
            if let Some(e) = &self.autostart_err {
                ui.label(RichText::new(e).color(BAD).size(12.0));
            }
            match self.up.state() {
                update::State::Downloading => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new("Downloading the new version").color(MUTED));
                    });
                }
                update::State::Ready(v) => {
                    if gold_button(ui, &format!("Restart to use {v}")).clicked() {
                        update::restart(false);
                    }
                }
                _ => {}
            }
        });
    }
}

/// Asks a running copy of the app (on one of its ports) to show its window: true if there is one
fn already_running(quiet: bool) -> bool {
    use std::io::{Read, Write};
    let body = if quiet { "quiet" } else { "show" };
    // a copy that is restarting for an update quits in a moment: give it that moment, then ask
    let open = |p: u16| std::net::TcpStream::connect_timeout(&std::net::SocketAddr::from(([127, 0, 0, 1], p)), std::time::Duration::from_millis(300)).is_ok();
    if !server::PORTS.iter().any(|&p| open(p)) {
        return false;
    }
    std::thread::sleep(std::time::Duration::from_millis(1500));
    for p in server::PORTS {
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], p));
        let Ok(mut s) = std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(300)) else { continue };
        let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(2)));
        let _ = s.set_write_timeout(Some(std::time::Duration::from_secs(2)));
        let rq = format!("POST /v1/show HTTP/1.1\r\nHost: 127.0.0.1:{p}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        if s.write_all(rq.as_bytes()).is_err() {
            continue;
        }
        let mut out = String::new();
        let _ = s.take(4096).read_to_string(&mut out);
        if out.contains("routeto60-link") {
            return true;
        }
    }
    false
}

fn main() -> eframe::Result {
    if std::env::args().any(|a| a == "--version") {
        println!("routeto60-link {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    // for help when the game is not found: where the app would look, and what it finds
    if std::env::args().any(|a| a == "--find-game") {
        println!("{}", wow::find().map(|g| g.display().to_string()).unwrap_or_else(|| "not found".into()));
        return Ok(());
    }
    let minimized = std::env::args().any(|a| a == "--minimized");
    // one copy only: started again, it brings the running one to the front and quits
    if already_running(minimized) {
        return Ok(());
    }
    let cfg = config::Config::load();
    let l = link::Link::new(cfg);
    // the files written so far go back in place (the addon may have been reinstalled)
    {
        let s = l.s.lock().unwrap();
        if let Some(g) = &s.game {
            let _ = link::write_plan(g, &s.cfg);
        }
    }
    let server_err = server::start(l.clone()).err();
    {
        let l = l.clone();
        std::thread::spawn(move || link::watch(l));
    }
    {
        // the addon: now, then every 6 hours, also while the window is closed
        let l = l.clone();
        std::thread::spawn(move || loop {
            addon::check(l.clone(), false);
            std::thread::sleep(Duration::from_secs(6 * 3600));
        });
    }
    {
        // the first time: start with the computer (the user can turn it off)
        let mut s = l.s.lock().unwrap();
        if !s.cfg.autostart_done {
            s.cfg.autostart_done = true;
            s.cfg.autostart = autostart::set(true).is_ok();
            s.cfg.save();
        } else if s.cfg.autostart {
            // the app may have moved (an update, a new folder): the entry follows it
            let _ = autostart::set(true);
        }
    }
    let icon = png(include_bytes!("../assets/icon.png"));
    let opts = eframe::NativeOptions {
        viewport: {
            let v = egui::ViewportBuilder::default().with_title("RouteTo60 Link").with_inner_size([480.0, 520.0]).with_min_inner_size([400.0, 420.0]).with_visible(!minimized);
            match icon.clone() {
                Some((rgba, [w, h])) => v.with_icon(egui::IconData { rgba, width: w as u32, height: h as u32 }),
                None => v,
            }
        },
        ..Default::default()
    };
    eframe::run_native(
        "RouteTo60 Link",
        opts,
        Box::new(move |cc| {
            let up = update::Updater::new();
            up.check(cc.egui_ctx.clone());
            style(&cc.egui_ctx);
            let tray = icon.and_then(|(rgba, [w, h])| tray::make(&cc.egui_ctx, rgba, w as u32, h as u32).ok());
            // no tray: the window stays, minimized when started with the computer
            if tray.is_none() && minimized {
                cc.egui_ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            }
            update::HIDDEN.store(minimized, std::sync::atomic::Ordering::Relaxed);
            Ok(Box::new(App { l, up, server_err, autostart_err: None, last_check: Instant::now(), minimize: minimized && tray.is_none(), logo: None, tray, hidden: minimized }))
        }),
    )
}
