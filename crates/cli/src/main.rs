//! markmotion: measure a logo and render its animation.
//!
//!   markmotion-cli analyze LOGO.svg [--slit-angle DEG]
//!   markmotion-cli render LOGO.svg --out FILE.(mp4|gif|png) [--variant roll|spin]
//!       [--color none|blend|fill] [--theme light|dark] [--width PX] [--fps N]
//!       [--aspect 16:9] [--loops N] [--sheet N] [--slit-angle DEG] [--ring OUTER:INNER]
//!
//! With --sheet N, the output is one PNG holding N frames spread over the loop.

use anyhow::{bail, Context, Result};
use markmotion_core::{analyze, parse_svg, ColorMode, Logo, Params, Plan, Variant};
use markmotion_render::video::{self, Format, SUB};
use markmotion_render::{contact_sheet, Renderer, Theme};
use serde_json::json;
use std::path::PathBuf;

struct Args {
    cmd: String,
    logo: PathBuf,
    opts: Vec<(String, String)>,
}

impl Args {
    fn parse() -> Result<Self> {
        let mut it = std::env::args().skip(1);
        let cmd = it.next().context("usage: markmotion-cli analyze|render LOGO.svg [options]")?;
        let logo = PathBuf::from(it.next().context("missing the logo file")?);
        let mut opts = Vec::new();
        while let Some(k) = it.next() {
            let Some(name) = k.strip_prefix("--") else { bail!("unexpected argument {k}") };
            opts.push((name.to_string(), it.next().with_context(|| format!("--{name} needs a value"))?));
        }
        Ok(Self { cmd, logo, opts })
    }
    fn get(&self, name: &str) -> Option<&str> {
        self.opts.iter().rev().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
    fn num(&self, name: &str) -> Result<Option<f64>> {
        self.get(name).map(|v| v.parse().with_context(|| format!("--{name} is not a number"))).transpose()
    }
}

fn load(args: &Args) -> Result<Logo> {
    let text = std::fs::read_to_string(&args.logo).with_context(|| format!("reading {}", args.logo.display()))?;
    analyze(parse_svg(&text)?, args.num("slit-angle")?)
}

fn params(args: &Args) -> Result<Params> {
    let variant = match args.get("variant").unwrap_or("roll") {
        "roll" => Variant::Roll,
        "spin" => Variant::Spin,
        v => bail!("unknown variant {v}: roll or spin"),
    };
    let color = match args.get("color").unwrap_or("none") {
        "none" => ColorMode::None,
        "blend" => ColorMode::Blend,
        "fill" => ColorMode::Fill,
        v => bail!("unknown colour mode {v}: none, blend or fill"),
    };
    let mut p = Params { variant, color, ..Params::default() };
    if let Some(r) = args.get("ring") {
        let (o, i) = r.split_once(':').context("--ring is OUTER:INNER, like 780:450")?;
        p.ring_outer = Some(o.parse()?);
        p.ring_inner = Some(i.parse()?);
    }
    if let Some(l) = args.num("loops")? {
        p.loops = l as u32;
    }
    if let Some(a) = args.get("aspect") {
        let (w, h) = a.split_once(':').context("--aspect is W:H, like 16:9")?;
        p.aspect = w.parse::<f64>()? / h.parse::<f64>()?;
    }
    Ok(p)
}

fn main() -> Result<()> {
    let args = Args::parse()?;
    let logo = load(&args)?;
    match args.cmd.as_str() {
        "analyze" => {
            let p = |q: markmotion_core::Pt| json!([round(q.x), round(q.y)]);
            let out = json!({
                "shapes": logo.geo.shapes.len(),
                "colours": logo.geo.fills,
                "dot": { "centre": p(logo.dot_c), "radius": round(logo.dot_r), "roundness": round(logo.dot_round) },
                "ring": { "centre": p(logo.ring_c), "outer": round(logo.ro), "inner": round(logo.ri) },
                "slit": {
                    "angle_deg": round(logo.slope().to_degrees()),
                    "through": p(logo.slit_c),
                    "drawn_width": logo.slit_drawn.map(round),
                    "width": round(logo.slit_width()),
                },
                "warnings": logo.warnings,
            });
            println!("{}", serde_json::to_string_pretty(&out)?);
        }
        "render" => {
            let params = params(&args)?;
            let plan = Plan::new(&logo, &params)?;
            let fps = args.num("fps")?.unwrap_or(60.0) as u32;
            let width = args.num("width")?.unwrap_or(1920.0) as u32;
            let theme = if args.get("theme") == Some("dark") { Theme::Dark } else { Theme::Light };
            let out = PathBuf::from(args.get("out").context("--out is needed")?);
            let samples = plan.samples(fps as f64 * SUB as f64);
            let hits = plan.collisions(&logo, &samples, fps as f64 * SUB as f64);
            for w in logo.warnings.iter().chain(&plan.notes) {
                eprintln!("note: {w}");
            }
            eprintln!("loop {:.2} s, {} frames, {} overlaps with the ring", plan.total, samples.len() / SUB, hits);
            let r = Renderer::new(&logo, &plan, width, theme)?;
            let frames: Vec<&[markmotion_core::DotState]> = samples.chunks(SUB).collect();
            if let Some(n) = args.num("sheet")? {
                let n = n.max(1.0) as usize;
                let picks: Vec<_> = (0..n).map(|i| r.frame(frames[i * frames.len() / n])).collect::<Result<_>>()?;
                contact_sheet(&picks, 4)?.save_png(&out)?;
            } else if out.extension().is_some_and(|e| e == "png") {
                r.frame(frames[0])?.save_png(&out)?;
            } else {
                let ext = out.extension().and_then(|e| e.to_str()).unwrap_or("");
                let format = Format::parse(ext).context("output must end in .mp4, .gif or .png")?;
                video::ensure_ffmpeg(&mut |f| eprint!("\rdownloading ffmpeg, once: {:>3.0}%", f * 100.0))?;
                video::write(&logo, &plan, theme, width, fps, &[(format, out.clone())], |_, _| {})?;
            }
            eprintln!("wrote {}", out.display());
        }
        c => bail!("unknown command {c}: analyze or render"),
    }
    Ok(())
}

fn round(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}
