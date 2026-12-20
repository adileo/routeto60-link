//! The icon in the tray (Windows), the menu bar (macOS) or the panel (Linux): the app lives there,
//! the window opens from it and closing the window only hides it.

use eframe::egui;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

pub fn show(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    ctx.request_repaint();
}

pub fn make(ctx: &egui::Context, icon_rgba: Vec<u8>, w: u32, h: u32) -> Result<TrayIcon, String> {
    let open = MenuItem::new("Open RouteTo60 Link", true, None);
    let site = MenuItem::new("Open routeto60.com", true, None);
    let quit = MenuItem::new("Quit", true, None);
    let menu = Menu::new();
    menu.append_items(&[&open, &site, &PredefinedMenuItem::separator(), &quit]).map_err(|e| e.to_string())?;
    let icon = tray_icon::Icon::from_rgba(icon_rgba, w, h).map_err(|e| e.to_string())?;
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("RouteTo60 Link")
        .with_icon(icon)
        .with_menu_on_left_click(cfg!(target_os = "macos"))
        .build()
        .map_err(|e| e.to_string())?;
    let (o, s, q) = (open.id().clone(), site.id().clone(), quit.id().clone());
    let c = ctx.clone();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
        if e.id == o {
            show(&c);
        } else if e.id == s {
            crate::autostart::open_url(crate::SITE);
        } else if e.id == q {
            std::process::exit(0);
        }
    })));
    let c = ctx.clone();
    TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } | TrayIconEvent::DoubleClick { button: MouseButton::Left, .. } = e {
            show(&c);
        }
    }));
    Ok(tray)
}
