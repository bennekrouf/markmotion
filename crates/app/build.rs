//! Build script: embeds the app icon into the .exe on Windows, as PolishCast and TrackCut do.
//!
//! The icon is `assets/icon.ico`, made from `assets/icon.svg` with the other renderings (see
//! `scripts/icons.sh`). If it's missing, the build still succeeds, icon-less, with a warning.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icon.ico");

    #[cfg(target_os = "windows")]
    {
        if !std::path::Path::new("assets/icon.ico").exists() {
            println!("cargo:warning=assets/icon.ico not found: the .exe ships without an icon. Run scripts/icons.sh.");
            return;
        }
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("FileDescription", "MarkMotion");
        res.set("ProductName", "MarkMotion");
        res.set("CompanyName", "Mayorana");
        res.set("LegalCopyright", "© 2026 Mayorana");
        if let Err(e) = res.compile() {
            // rc.exe / windres isn't on every Windows machine: warn and ship icon-less.
            println!("cargo:warning=Couldn't embed the Windows icon: {e} (the build goes on without it)");
        }
    }
}
