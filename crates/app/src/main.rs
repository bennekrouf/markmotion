// Release builds on Windows are GUI apps: no console window next to the main one.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod kit;
mod library;
mod licence;
mod mcp;
mod projects;
mod views;

use dioxus::desktop::{Config, LogicalSize, WindowBuilder};

const MAIN_CSS: &str = include_str!("../assets/main.css");

fn main() {
    kit::init();
    // `markmotion mcp`: the projects over stdio for an MCP client, and no window.
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        return mcp::serve();
    }
    // Projects changed while the app was closed (or before the library existed) show there too.
    library::sync_all();
    let cfg = Config::new()
        .with_data_directory(dirs::data_local_dir().unwrap_or_else(|| std::path::PathBuf::from(".")).join("MarkMotion"))
        .with_custom_head(format!("<style>{MAIN_CSS}</style>"))
        .with_background_color((24, 24, 27, 255))
        .with_window(
            WindowBuilder::new()
                .with_title(format!(
                    "MarkMotion {}{}",
                    env!("CARGO_PKG_VERSION"),
                    licence::title_badge(&licence::current())
                ))
                .with_inner_size(LogicalSize::new(1240.0, 820.0))
                .with_window_icon(window_icon()),
        );
    dioxus::LaunchBuilder::desktop().with_cfg(cfg).launch(views::App);
}

/// The window icon (title bar, alt-tab and taskbar on Windows and Linux; macOS takes the
/// Dock icon from the app bundle instead). A 64 px rendering of `assets/icon.svg`: the
/// platform gets this one bitmap for every size, and a 1024 px one squeezed into a 16 px
/// title bar looks muddy.
fn window_icon() -> Option<dioxus::desktop::tao::window::Icon> {
    let pixmap = tiny_skia::Pixmap::decode_png(include_bytes!("../assets/icon-64.png")).ok()?;
    let rgba: Vec<u8> = pixmap
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    dioxus::desktop::tao::window::Icon::from_rgba(rgba, pixmap.width(), pixmap.height()).ok()
}
