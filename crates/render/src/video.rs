//! Whole animations: every frame rendered once, then encoded by ffmpeg into each file asked
//! for (MP4 at full size, GIF smaller and at 30 images per second).

use crate::{Renderer, Theme};
use anyhow::{bail, Context, Result};
use markmotion_core::{Logo, Plan};
use std::path::{Path, PathBuf};

/// Sub-frames per frame, averaged into motion blur.
pub const SUB: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Mp4,
    Gif,
}

impl Format {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "mp4" => Some(Self::Mp4),
            "gif" => Some(Self::Gif),
            _ => None,
        }
    }
    pub fn ext(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Gif => "gif",
        }
    }
}

/// ffmpeg, looked for where installers put it too: an app opened from the Finder doesn't
/// get the shell's PATH.
pub fn ffmpeg() -> Option<PathBuf> {
    // The pinned build first: the one this version was tested with (x264, palettegen).
    if let Some(own) = crate::tools::installed_ffmpeg() {
        return Some(own);
    }
    let candidates = ["/opt/homebrew/bin/ffmpeg", "/usr/local/bin/ffmpeg", "/usr/bin/ffmpeg"];
    if let Some(found) = candidates.iter().map(PathBuf::from).find(|p| p.is_file()) {
        return Some(found);
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join(if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" }))
        .find(|p| p.is_file())
}

/// ffmpeg, downloaded the first time as PolishCast does: the build pinned for this version,
/// checked against its SHA-256, into the app's tools folder. `progress` gets 0 to 1 while it
/// downloads (it isn't called when ffmpeg is already there). An ffmpeg installed on the
/// system stands in when the download can't be made (offline, a company network blocking it).
pub fn ensure_ffmpeg(progress: &mut dyn FnMut(f32)) -> Result<PathBuf> {
    match crate::tools::ensure_ffmpeg(&crate::tools::dir(), progress, &|| false) {
        Ok(own) => Ok(own),
        Err(e) => ffmpeg().ok_or_else(|| anyhow::anyhow!("{e}. {}", install_hint())),
    }
}

/// How to install ffmpeg by hand here, for when the download can't be made.
pub fn install_hint() -> String {
    let how = if cfg!(windows) {
        "winget install --id Gyan.FFmpeg -e (in PowerShell), or ask IT"
    } else if cfg!(target_os = "macos") {
        "brew install ffmpeg (in Terminal, with Homebrew)"
    } else {
        "sudo apt install ffmpeg"
    };
    format!(
        "MarkMotion needs ffmpeg for MP4 and GIF and couldn't download it: install it with {how}, or put ffmpeg in {}, then try again",
        crate::tools::dir().display()
    )
}

fn encode(ffmpeg: &Path, frames: &Path, fps: u32, format: Format, width: u32, out: &Path) -> Result<()> {
    let mut cmd = crate::tools::command(ffmpeg);
    cmd.args(["-y", "-loglevel", "error", "-framerate", &fps.to_string(), "-i"]).arg(frames.join("f%05d.png"));
    match format {
        Format::Mp4 => {
            cmd.args(["-c:v", "libx264", "-crf", "16", "-pix_fmt", "yuv420p", "-movflags", "+faststart"]);
        }
        Format::Gif => {
            let filter = format!(
                "fps=30,scale={width}:-2:flags=lanczos,split[a][b];[a]palettegen=max_colors=128:stats_mode=diff[p];[b][p]paletteuse=dither=none:diff_mode=rectangle"
            );
            cmd.args(["-vf", &filter, "-loop", "0"]);
        }
    }
    let output = cmd.arg(out).output().context("ffmpeg could not be started")?;
    if !output.status.success() {
        bail!("ffmpeg failed: {}", String::from_utf8_lossy(&output.stderr).trim());
    }
    Ok(())
}

/// The width a GIF gets for a frame of this shape: 1200 across for a wide frame, 1080 for a
/// square or tall one.
pub fn gif_width(plan: &Plan) -> u32 {
    if plan.frame[2] > plan.frame[3] * 1.1 {
        1200
    } else {
        1080
    }
}

/// Renders the loop once and writes each `(format, file)`. `progress` gets frames done, total.
pub fn write(
    logo: &Logo,
    plan: &Plan,
    theme: Theme,
    width: u32,
    fps: u32,
    outputs: &[(Format, PathBuf)],
    mut progress: impl FnMut(usize, usize),
) -> Result<()> {
    let ffmpeg =
        ffmpeg().context("ffmpeg is needed for MP4 and GIF and isn't installed yet (ensure_ffmpeg downloads it)")?;
    let samples = plan.samples(fps as f64 * SUB as f64);
    let frames: Vec<_> = samples.chunks(SUB).collect();
    let r = Renderer::new(logo, plan, width, theme)?;
    let dir = std::env::temp_dir().join(format!(
        "markmotion-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos())
    ));
    std::fs::create_dir_all(&dir)?;
    let result = (|| {
        for (i, f) in frames.iter().enumerate() {
            r.frame(f)?.save_png(dir.join(format!("f{i:05}.png")))?;
            progress(i + 1, frames.len());
        }
        for (format, out) in outputs {
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent)?;
            }
            encode(&ffmpeg, &dir, fps, *format, gif_width(plan).min(width), out)?;
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result
}
