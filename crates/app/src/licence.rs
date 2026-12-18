//! MarkMotion Pro: the free version's renders, and what the Pro window says about them, as
//! PolishCast does for its exports. The licence itself (the number, api0's answer, the daily
//! check, the shared file) is `desktop_kit::licence`, and so are the window and the badge.
//!
//! Without Pro, [`FREE_RENDERS`] different versions can be rendered to MP4 and GIF. Rendering
//! one of them again doesn't count again; importing, measuring and previewing keyframes are
//! never limited. Pro renders every version; it comes with a monthly plan on mayorana.ch.

use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub use desktop_kit::licence::{buy_url, current, title_badge, Status};

/// How many different versions the free version renders.
pub const FREE_RENDERS: usize = 5;

/// The versions rendered so far without Pro, by key (`<project folder>#<version>`), in order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rendered {
    #[serde(default)]
    pub versions: Vec<String>,
}

impl Rendered {
    /// Whether `key` may be rendered without Pro: it already was, or a free render is left.
    pub fn allows(&self, key: &str) -> bool {
        self.versions.iter().any(|v| v == key) || self.versions.len() < FREE_RENDERS
    }

    /// Free renders not used yet.
    pub fn left(&self) -> usize {
        FREE_RENDERS.saturating_sub(self.versions.len())
    }

    /// Counts a finished render of `key`; again for the same version changes nothing.
    /// Returns whether anything changed.
    pub fn record(&mut self, key: &str) -> bool {
        if self.versions.iter().any(|v| v == key) {
            return false;
        }
        self.versions.push(key.to_string());
        true
    }
}

/// %LOCALAPPDATA%\MarkMotion, ~/Library/Application Support/MarkMotion, ~/.local/share/MarkMotion;
/// `$MARKMOTION_HOME` when that is set (tests).
pub fn data_dir() -> Option<PathBuf> {
    if let Some(home) = std::env::var_os("MARKMOTION_HOME") {
        return Some(PathBuf::from(home));
    }
    Some(dirs::data_local_dir()?.join("MarkMotion"))
}

fn load() -> Rendered {
    data_dir()
        .and_then(|d| std::fs::read(d.join("rendered.json")).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save(rendered: &Rendered) {
    if let (Some(dir), Ok(json)) = (data_dir(), serde_json::to_vec_pretty(rendered)) {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("rendered.json"), json);
    }
}

/// Whether `key` may be rendered now, from the same file the window and the MCP server share.
pub fn allows_render(key: &str) -> bool {
    current().is_pro() || load().allows(key)
}

/// Counts a finished render of `key` against the free version's (nothing with Pro).
pub fn count_render(key: &str) {
    if current().is_pro() {
        return;
    }
    let mut rendered = load();
    if rendered.record(key) {
        save(&rendered);
    }
}

/// Free renders not used yet; `None` when renders aren't limited.
pub fn free_renders_left() -> Option<usize> {
    (!current().is_pro()).then(|| load().left())
}

/// Why a render was refused, for Claude and the window's error line.
pub fn refusal() -> String {
    format!(
        "The free version of MarkMotion renders {FREE_RENDERS} different versions, and they are used. \
         MarkMotion Pro renders every version: {}",
        buy_url()
    )
}

/// The badge's tooltip while MarkMotion isn't Pro.
pub fn hint() -> String {
    format!("The free version renders {FREE_RENDERS} different versions; Pro renders every version")
}

/// What the free version does and what Pro adds, in the Pro window: first that a render was
/// refused, when one was.
pub fn pitch(refused: bool) -> Element {
    rsx! {
        if refused {
            p { class: "kit-pro-error", "You've used the free version's {FREE_RENDERS} renders." }
        }
        p {
            "The free version renders {FREE_RENDERS} different versions to MP4 and GIF; rendering one "
            "of them again is free. Importing, measuring and previewing keyframes are never limited. "
            "MarkMotion Pro renders every version; it comes with a monthly plan on mayorana.ch."
        }
    }
}

/// The free renders left, while MarkMotion isn't Pro.
pub fn details(status: &Status) -> Option<Element> {
    if status.is_pro() {
        return None;
    }
    let left = load().left();
    Some(rsx! {
        p { "Free renders left: {left} of {FREE_RENDERS}" }
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn five_different_versions_render_free_and_rendering_one_again_costs_nothing() {
        let mut rendered = Rendered::default();
        for i in 0..FREE_RENDERS {
            let key = format!("/p/logo#v{i}");
            assert!(rendered.allows(&key));
            assert!(rendered.record(&key));
        }
        assert_eq!(rendered.left(), 0);
        assert!(rendered.allows("/p/logo#v2"), "a version already rendered can be rendered again");
        assert!(!rendered.record("/p/logo#v2"));
        assert!(!rendered.allows("/p/logo#v9"), "a sixth version needs Pro");
    }
}
