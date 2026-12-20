//! Starting with the computer, hidden in the Dock or taskbar.

#[cfg(target_os = "macos")]
fn plist() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Library/LaunchAgents/com.routeto60.link.plist")
}

#[cfg(target_os = "linux")]
fn desktop() -> std::path::PathBuf {
    let cfg = std::env::var_os("XDG_CONFIG_HOME").map(std::path::PathBuf::from).unwrap_or_else(|| std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"));
    cfg.join("autostart/routeto60-link.desktop")
}

fn exe() -> String {
    // inside an AppImage the executable is on a temporary mount: start the AppImage itself
    crate::update::appimage_path().or_else(|| std::env::current_exe().ok()).map(|p| p.display().to_string()).unwrap_or_default()
}

pub fn set(on: bool) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let p = plist();
        if !on {
            let _ = std::fs::remove_file(&p);
            return Ok(());
        }
        let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        // in the .app, open the bundle so it keeps its name and icon
        let exe = exe();
        let args = match crate::update::running_bundle() {
            Some(b) => format!("<string>/usr/bin/open</string><string>-g</string><string>{}</string><string>--args</string><string>--minimized</string>", esc(&b.display().to_string())),
            None => format!("<string>{}</string><string>--minimized</string>", esc(&exe)),
        };
        let x = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>Label</key><string>com.routeto60.link</string><key>ProgramArguments</key><array>{args}</array><key>RunAtLoad</key><true/></dict></plist>\n");
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        std::fs::write(&p, x).map_err(|e| e.to_string())
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
        let mut c = std::process::Command::new("reg");
        if on {
            c.args(["add", key, "/v", "RouteTo60 Link", "/t", "REG_SZ", "/d", &format!("\"{}\" --minimized", exe()), "/f"]);
        } else {
            c.args(["delete", key, "/v", "RouteTo60 Link", "/f"]);
        }
        let out = c.creation_flags(0x0800_0000).output().map_err(|e| e.to_string())?;
        if on && !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
        Ok(())
    }
    #[cfg(target_os = "linux")]
    {
        let p = desktop();
        if !on {
            let _ = std::fs::remove_file(&p);
            return Ok(());
        }
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        std::fs::write(&p, format!("[Desktop Entry]\nType=Application\nName=RouteTo60 Link\nExec=\"{}\" --minimized\nX-GNOME-Autostart-enabled=true\n", exe())).map_err(|e| e.to_string())
    }
}

/// Opens a page in the browser
pub fn open_url(url: &str) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).creation_flags(0x0800_0000).spawn();
    }
    #[cfg(target_os = "linux")]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}
