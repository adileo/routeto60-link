// Embeds the app icon and the version into the Windows executable.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon/icon.ico");
    println!("cargo:rerun-if-changed=packaging/windows/app.rc");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let var = |k: &str| std::env::var(k).unwrap_or_default();
        let root = std::path::PathBuf::from(var("CARGO_MANIFEST_DIR"));
        let icon = root.join("assets/icon/icon.ico").to_string_lossy().replace('\\', "\\\\");
        let rc = std::fs::read_to_string(root.join("packaging/windows/app.rc"))
            .expect("packaging/windows/app.rc")
            .replace("@ICON@", &icon)
            .replace("@MAJOR@", &var("CARGO_PKG_VERSION_MAJOR"))
            .replace("@MINOR@", &var("CARGO_PKG_VERSION_MINOR"))
            .replace("@PATCH@", &var("CARGO_PKG_VERSION_PATCH"))
            .replace("@VERSION@", &var("CARGO_PKG_VERSION"));
        let out = std::path::PathBuf::from(var("OUT_DIR")).join("app.rc");
        std::fs::write(&out, rc).expect("write app.rc");
        embed_resource::compile(&out, embed_resource::NONE).manifest_optional().ok();
    }
}
