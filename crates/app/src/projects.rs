//! Projects: what the window and the MCP server both work on.
//!
//! A project is a folder: `source.svg` (a copy of the imported logo, never changed),
//! `project.json` (its shape adjustments and its versions), `keyframes/<version>.png` (the
//! last preview of each version) and `renders/<version>/` (finished files, with `job.json`
//! saying how a render is going). Every change reads the file, applies the change and writes
//! it back at once, so the window and a running MCP server can share a project.
//!
//! Rules: the source SVG is never changed; a version with a finished render is locked and
//! is duplicated rather than changed; a render starts only once the version's current
//! settings have been previewed as keyframes.

use anyhow::{anyhow, bail, Context, Result};
use markmotion_core::{analyze, parse_svg, ColorMode, Logo, Params, Plan, Pt, Variant};
use markmotion_render::video::{self, Format, SUB};
use markmotion_render::{contact_sheet, Renderer, Theme};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread::JoinHandle;

/// Shape adjustments, applied on top of what is measured. The SVG itself is never changed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Shape {
    /// The slit's angle below horizontal, degrees, for a logo with no slit drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slit_angle: Option<f64>,
    /// The spin's ring, redrawn as a circle: its radii in the logo's units.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ring_outer: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ring_inner: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Motion {
    /// roll or spin.
    pub variant: String,
    /// none, blend or fill (spin only).
    pub color: String,
    pub loops: u32,
    pub spin_rps: f64,
    pub start_speed: f64,
    pub ease: f64,
}

impl Default for Motion {
    fn default() -> Self {
        let p = Params::default();
        Self {
            variant: "roll".into(),
            color: "none".into(),
            loops: p.loops,
            spin_rps: p.spin_rps,
            start_speed: p.start_speed,
            ease: p.ease,
        }
    }
}

impl Motion {
    pub fn params(&self, shape: &Shape, aspect: f64) -> Result<Params> {
        let variant = match self.variant.as_str() {
            "roll" => Variant::Roll,
            "spin" => Variant::Spin,
            v => bail!("unknown variant {v}: roll or spin"),
        };
        let color = match self.color.as_str() {
            "none" => ColorMode::None,
            "blend" => ColorMode::Blend,
            "fill" => ColorMode::Fill,
            v => bail!("unknown colour {v}: none, blend or fill"),
        };
        Ok(Params {
            variant,
            color,
            loops: self.loops,
            spin_rps: self.spin_rps,
            start_speed: self.start_speed,
            ease: self.ease,
            aspect,
            ring_outer: shape.ring_outer,
            ring_inner: shape.ring_inner,
            ..Params::default()
        })
    }

    pub fn summary(&self) -> String {
        match self.variant.as_str() {
            "spin" => {
                let colour = match self.color.as_str() {
                    "blend" => ", colour blends",
                    "fill" => ", colour fills from the wall",
                    _ => "",
                };
                format!("Spin, {} laps up to {} turns/s{colour}", self.loops, self.spin_rps)
            }
            _ => "Roll through the slit".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Version {
    pub name: String,
    pub motion: Motion,
    /// The settings the last keyframes were rendered with: a render needs them to match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previewed: Option<String>,
    /// Set once a render finished: the version is then duplicated rather than changed.
    #[serde(default)]
    pub locked: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub name: String,
    /// Where the SVG was imported from (it is copied; the original is never read again).
    pub imported_from: String,
    #[serde(default)]
    pub shape: Shape,
    pub versions: Vec<Version>,
    #[serde(skip)]
    pub dir: PathBuf,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Job {
    /// running, done or failed.
    pub state: String,
    pub done: usize,
    pub total: usize,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// What it is doing before the frames, when that takes a while: "downloading ffmpeg (40%)".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    /// The process that runs it, to tell a render cut short from one still going.
    #[serde(default)]
    pub pid: u32,
}

pub fn root() -> PathBuf {
    // MARKMOTION_HOME moves every project elsewhere: tests use it to stay out of the person's.
    if let Some(home) = std::env::var_os("MARKMOTION_HOME") {
        return PathBuf::from(home).join("projects");
    }
    dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("MarkMotion").join("projects")
}

fn slug(name: &str) -> String {
    let s: String =
        name.trim().chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
    let s = s.trim_matches('-').to_string();
    if s.is_empty() {
        "logo".into()
    } else {
        s
    }
}

fn settings_key(shape: &Shape, motion: &Motion) -> String {
    json!({ "shape": shape, "motion": motion }).to_string()
}

impl Project {
    pub fn open(name_or_dir: &str) -> Result<Self> {
        let dir =
            if Path::new(name_or_dir).is_absolute() { PathBuf::from(name_or_dir) } else { root().join(name_or_dir) };
        let text = std::fs::read_to_string(dir.join("project.json"))
            .map_err(|_| anyhow!("no project {name_or_dir}: list_projects gives the names"))?;
        let mut p: Project = serde_json::from_str(&text).context("project.json is not valid")?;
        p.dir = dir;
        Ok(p)
    }

    pub fn save(&self) -> Result<()> {
        let tmp = self.dir.join("project.json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(tmp, self.dir.join("project.json"))?;
        // The media library follows every change: a new version, a preview, a finished render.
        crate::library::sync_project(self);
        Ok(())
    }

    pub fn id(&self) -> String {
        self.dir.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())
    }

    pub fn logo(&self) -> Result<Logo> {
        let text = std::fs::read_to_string(self.dir.join("source.svg"))?;
        analyze(parse_svg(&text)?, self.shape.slit_angle)
    }

    pub fn version(&self, name: Option<&str>) -> Result<&Version> {
        match name {
            Some(n) => self.versions.iter().find(|v| v.name == n).ok_or_else(|| {
                let names: Vec<&str> = self.versions.iter().map(|v| v.name.as_str()).collect();
                anyhow!("no version {n} in {}: its versions are {}", self.name, names.join(", "))
            }),
            None => self.versions.first().context("the project has no version"),
        }
    }

    fn version_mut(&mut self, name: &str) -> Option<&mut Version> {
        self.versions.iter_mut().find(|v| v.name == name)
    }

    pub fn keyframes_file(&self, version: &str) -> PathBuf {
        self.dir.join("keyframes").join(format!("{}.png", slug(version)))
    }

    pub fn render_dir(&self, version: &str) -> PathBuf {
        self.dir.join("renders").join(slug(version))
    }

    pub fn job(&self, version: &str) -> Option<Job> {
        let text = std::fs::read_to_string(self.render_dir(version).join("job.json")).ok()?;
        let mut job: Job = serde_json::from_str(&text).ok()?;
        if job.state == "running" && job.pid != std::process::id() && !alive(job.pid) {
            job.state = "failed".into();
            job.error = Some("the render stopped before the end (the app or server that ran it closed)".into());
        }
        Some(job)
    }

    /// What the free version counts a render of `version` by.
    pub fn licence_key(&self, version: &str) -> String {
        format!("{}#{version}", self.dir.display())
    }

    pub fn is_previewed(&self, v: &Version) -> bool {
        v.previewed.as_deref() == Some(settings_key(&self.shape, &v.motion).as_str())
    }

    pub fn describe(&self) -> Value {
        let versions: Vec<Value> = self
            .versions
            .iter()
            .map(|v| {
                let job = self.job(&v.name);
                json!({
                    "name": v.name,
                    "motion": v.motion,
                    "summary": v.motion.summary(),
                    "keyframes_current": self.is_previewed(v),
                    "locked": v.locked,
                    "render": job.map(|j| json!({ "state": j.state, "step": j.step, "done": j.done, "total": j.total, "files": j.files, "error": j.error })),
                })
            })
            .collect();
        json!({ "project": self.id(), "name": self.name, "folder": self.dir, "shape": self.shape, "versions": versions })
    }
}

#[cfg(unix)]
fn alive(pid: u32) -> bool {
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(not(unix))]
fn alive(_pid: u32) -> bool {
    true
}

pub fn list() -> Vec<Project> {
    let mut out: Vec<Project> = std::fs::read_dir(root())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Project::open(&e.path().to_string_lossy()).ok())
        .collect();
    out.sort_by_key(|p| p.name.to_lowercase());
    out
}

/// Copies an SVG into a new project, after checking MarkMotion can read it.
pub fn import(file: &Path, name: Option<&str>) -> Result<Project> {
    let text = std::fs::read_to_string(file).with_context(|| format!("no file at {}", file.display()))?;
    let logo = analyze(parse_svg(&text)?, None)?;
    let stem = file.file_stem().map_or_else(|| "logo".into(), |s| s.to_string_lossy().into_owned());
    let name = name.map_or(stem, str::to_string);
    let base = slug(&name);
    let mut id = base.clone();
    let mut n = 2;
    while root().join(&id).exists() {
        id = format!("{base}-{n}");
        n += 1;
    }
    let dir = root().join(&id);
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("source.svg"), text)?;
    let mut versions = vec![Version { name: "roll".into(), motion: Motion::default(), previewed: None, locked: false }];
    if logo.ri - logo.dot_r > 0.0 {
        let spin = Motion { variant: "spin".into(), color: "fill".into(), ..Motion::default() };
        versions.push(Version { name: "spin".into(), motion: spin, previewed: None, locked: false });
    }
    let p =
        Project { name, imported_from: file.to_string_lossy().into_owned(), shape: Shape::default(), versions, dir };
    p.save()?;
    Ok(p)
}

fn r1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn pt(p: Pt) -> Value {
    json!([r1(p.x), r1(p.y)])
}

pub fn geometry(p: &Project) -> Result<Value> {
    let logo = p.logo()?;
    let role = |i: usize| {
        if i == logo.dot {
            "dot"
        } else if i == logo.stem {
            "stem under the dot"
        } else if logo.ring.contains(&i) {
            "ring"
        } else {
            "other"
        }
    };
    let shapes: Vec<Value> = logo
        .geo
        .shapes
        .iter()
        .enumerate()
        .map(|(i, s)| {
            json!({
                "role": role(i),
                "fill": s.fill,
                "box": [r1(s.bbox[0]), r1(s.bbox[1]), r1(s.bbox[2]), r1(s.bbox[3])],
                "holes": s.subpaths.len() - 1,
            })
        })
        .collect();
    Ok(json!({
        "project": p.id(),
        "logo_box": [r1(logo.bbox[0]), r1(logo.bbox[1]), r1(logo.bbox[2]), r1(logo.bbox[3])],
        "dot": { "centre": pt(logo.dot_c), "radius": r1(logo.dot_r), "roundness": r1(logo.dot_round) },
        "ring": { "centre": pt(logo.ring_c), "outer": r1(logo.ro), "inner": r1(logo.ri),
                  "spin_outer": p.shape.ring_outer.map(r1), "spin_inner": p.shape.ring_inner.map(r1) },
        "slit": {
            "angle_deg": r1(logo.slope().to_degrees()),
            "through": pt(logo.slit_c),
            "drawn_width": logo.slit_drawn.map(r1),
            "cut_width": r1(logo.slit_width()),
            "angle_set_by_hand": p.shape.slit_angle.is_some(),
        },
        "shapes": shapes,
        "warnings": logo.warnings,
    }))
}

pub fn edit_shape(id: &str, args: &Value) -> Result<Project> {
    let mut p = Project::open(id)?;
    if args["reset"].as_bool() == Some(true) {
        p.shape = Shape::default();
    }
    let num = |k: &str| -> Result<Option<Option<f64>>> {
        match &args[k] {
            Value::Null => Ok(None),
            v if v.as_str() == Some("measured") => Ok(Some(None)),
            v => v.as_f64().map(|x| Some(Some(x))).ok_or_else(|| anyhow!("{k} is a number, or \"measured\"")),
        }
    };
    if let Some(v) = num("slit_angle")? {
        if v.is_some_and(|a| !(5.0..=85.0).contains(&a)) {
            bail!("slit_angle is between 5 and 85 degrees below horizontal");
        }
        p.shape.slit_angle = v;
    }
    if let Some(v) = num("ring_outer")? {
        p.shape.ring_outer = v;
    }
    if let Some(v) = num("ring_inner")? {
        p.shape.ring_inner = v;
    }
    // Check the new shape still gives a motion for every version.
    let logo = p.logo()?;
    for v in &p.versions {
        Plan::new(&logo, &v.motion.params(&p.shape, 16.0 / 9.0)?).with_context(|| format!("version {}", v.name))?;
    }
    p.save()?;
    Ok(p)
}

pub fn set_motion(id: &str, args: &Value) -> Result<Project> {
    let mut p = Project::open(id)?;
    let name = args["version"].as_str().context("version is required: a name, new or existing")?.to_string();
    let mut motion = p.version(Some(&name)).map(|v| v.motion.clone()).unwrap_or_default();
    if p.version(Some(&name)).is_ok_and(|v| v.locked) {
        bail!("version {name} has a finished render and is locked: duplicate_version it, then change the copy");
    }
    if let Some(s) = args["variant"].as_str() {
        motion.variant = s.into();
    }
    if let Some(s) = args["color"].as_str() {
        motion.color = s.into();
    }
    if let Some(n) = args["loops"].as_u64() {
        motion.loops = (n as u32).clamp(1, 30);
    }
    if let Some(x) = args["spin_rps"].as_f64() {
        motion.spin_rps = x.clamp(0.5, 20.0);
    }
    if let Some(x) = args["start_speed"].as_f64() {
        motion.start_speed = x.clamp(0.1, 2.0);
    }
    if let Some(x) = args["ease"].as_f64() {
        motion.ease = x.clamp(0.0, 6.0);
    }
    Plan::new(&p.logo()?, &motion.params(&p.shape, 16.0 / 9.0)?)?;
    match p.version_mut(&name) {
        Some(v) => v.motion = motion,
        None => p.versions.push(Version { name, motion, previewed: None, locked: false }),
    }
    p.save()?;
    Ok(p)
}

pub fn duplicate(id: &str, from: &str, to: &str) -> Result<Project> {
    let mut p = Project::open(id)?;
    if p.version(Some(to)).is_ok() {
        bail!("version {to} already exists");
    }
    let mut v = p.version(Some(from))?.clone();
    v.name = to.to_string();
    v.locked = false;
    v.previewed = None;
    p.versions.push(v);
    p.save()?;
    Ok(p)
}

pub fn aspect_of(s: &str) -> Result<f64> {
    let (w, h) = s.split_once(':').with_context(|| format!("aspect {s} is W:H, like 16:9, 1:1 or 9:16"))?;
    let (w, h): (f64, f64) = (w.trim().parse()?, h.trim().parse()?);
    if w <= 0.0 || h <= 0.0 {
        bail!("aspect {s} is W:H, like 16:9, 1:1 or 9:16");
    }
    Ok(w / h)
}

/// Renders `count` frames spread over the loop (or the frames at `times`) into one sheet.
pub fn preview(id: &str, version: Option<&str>, count: usize, times: &[f64], theme: Theme) -> Result<Value> {
    let mut p = Project::open(id)?;
    let v = p.version(version)?.clone();
    let logo = p.logo()?;
    let plan = Plan::new(&logo, &v.motion.params(&p.shape, 16.0 / 9.0)?)?;
    let rate = 60.0 * SUB as f64;
    let samples = plan.samples(rate);
    let hits = plan.collisions(&logo, &samples, rate);
    let r = Renderer::new(&logo, &plan, 640, theme)?;
    let picks: Vec<f64> = if times.is_empty() {
        (0..count.clamp(1, 24)).map(|i| i as f64 * plan.total / count.clamp(1, 24) as f64).collect()
    } else {
        times.iter().map(|t| t.clamp(0.0, plan.total)).collect()
    };
    let frames = picks
        .iter()
        .map(|t| {
            let i = ((t * rate) as usize).min(samples.len().saturating_sub(1));
            let end = (i + SUB).min(samples.len());
            r.frame(&samples[i..end])
        })
        .collect::<Result<Vec<_>>>()?;
    let file = p.keyframes_file(&v.name);
    std::fs::create_dir_all(file.parent().context("keyframes folder")?)?;
    contact_sheet(&frames, 4)?.save_png(&file)?;
    let key = settings_key(&p.shape, &v.motion);
    if let Some(vm) = p.version_mut(&v.name) {
        vm.previewed = Some(key);
    }
    p.save()?;
    let names = [
        "start",
        "take-off",
        "lands on the slit",
        "in the ring",
        "laps start",
        "laps end",
        "leaves the ring",
        "off the frame",
        "back at the top",
        "on the i",
        "settled",
        "loop end",
    ];
    let phases: Vec<Value> = plan.marks.iter().map(|m| json!((*m * 100.0).round() / 100.0)).collect();
    Ok(json!({
        "project": p.id(),
        "version": v.name,
        "sheet": file,
        "frames_at_seconds": picks.iter().map(|t| (t * 100.0).round() / 100.0).collect::<Vec<_>>(),
        "loop_seconds": (plan.total * 100.0).round() / 100.0,
        "phase_ends_seconds": phases,
        "phase_names": if plan.marks.len() == 12 { json!(names) } else { json!(["start", "take-off", "leaves the ring", "off the frame", "back at the top", "on the i", "settled", "loop end"]) },
        "overlaps_with_ring": hits,
        "notes": logo.warnings.iter().chain(&plan.notes).collect::<Vec<_>>(),
        "can_render": hits == 0,
    }))
}

static RUNNING: Mutex<Vec<JoinHandle<()>>> = Mutex::new(Vec::new());

/// Waits for renders started in this process: a server keeps going until they are done.
pub fn wait_for_renders() {
    let handles: Vec<_> = RUNNING.lock().map(|mut h| h.drain(..).collect()).unwrap_or_default();
    for h in handles {
        let _ = h.join();
    }
}

fn write_job(dir: &Path, job: &Job) {
    if let Ok(text) = serde_json::to_string_pretty(job) {
        let tmp = dir.join("job.json.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(tmp, dir.join("job.json"));
        }
    }
}

/// Starts the full render of a version in the background, one file per format, theme and
/// frame shape. Returns at once; `job.json` follows it.
pub fn render(
    id: &str,
    version: Option<&str>,
    formats: &[String],
    themes: &[String],
    aspects: &[String],
) -> Result<Value> {
    let p = Project::open(id)?;
    let v = p.version(version)?.clone();
    if !p.is_previewed(&v) {
        bail!("render the keyframes of version {} first (preview_keyframes) and look at them: its settings changed since the last preview, or it was never previewed", v.name);
    }
    if p.job(&v.name).is_some_and(|j| j.state == "running") {
        bail!("version {} is already rendering: render_status follows it", v.name);
    }
    let licence_key = p.licence_key(&v.name);
    if !crate::licence::allows_render(&licence_key) {
        bail!("{}", crate::licence::refusal());
    }
    let formats: Vec<Format> = if formats.is_empty() {
        vec![Format::Mp4, Format::Gif]
    } else {
        formats
            .iter()
            .map(|f| Format::parse(f).ok_or_else(|| anyhow!("unknown format {f}: mp4 or gif")))
            .collect::<Result<_>>()?
    };
    let themes: Vec<Theme> = if themes.is_empty() {
        vec![Theme::Light, Theme::Dark]
    } else {
        themes
            .iter()
            .map(|t| match t.as_str() {
                "light" => Ok(Theme::Light),
                "dark" => Ok(Theme::Dark),
                _ => Err(anyhow!("unknown theme {t}: light or dark")),
            })
            .collect::<Result<_>>()?
    };
    let aspects: Vec<(String, f64)> = if aspects.is_empty() {
        vec![("16:9".into(), 16.0 / 9.0)]
    } else {
        aspects.iter().map(|a| aspect_of(a).map(|x| (a.clone(), x))).collect::<Result<_>>()?
    };
    let logo = p.logo()?;
    let mut jobs = Vec::new();
    let mut total = 0;
    for (label, aspect) in &aspects {
        let plan = Plan::new(&logo, &v.motion.params(&p.shape, *aspect)?)?;
        for theme in &themes {
            let frames = (plan.total * 60.0).round() as usize;
            total += frames;
            let tag = format!(
                "{}-{}{}",
                slug(&p.name),
                slug(&v.name),
                if aspects.len() > 1 || label != "16:9" {
                    format!("-{}", label.replace(':', "x"))
                } else {
                    String::new()
                }
            );
            let theme_tag = if *theme == Theme::Dark { "dark" } else { "light" };
            let outs: Vec<(Format, PathBuf)> = formats
                .iter()
                .map(|f| (*f, p.render_dir(&v.name).join(format!("{tag}-{theme_tag}.{}", f.ext()))))
                .collect();
            jobs.push((plan.clone(), *theme, outs));
        }
    }
    let dir = p.render_dir(&v.name);
    std::fs::create_dir_all(&dir)?;
    let mut job = Job {
        state: "running".into(),
        done: 0,
        total,
        files: Vec::new(),
        error: None,
        step: None,
        pid: std::process::id(),
    };
    write_job(&dir, &job);
    let (pid, vname) = (p.id(), v.name.clone());
    let handle = std::thread::spawn(move || {
        // ffmpeg is downloaded on the first render, as PolishCast does on its first export.
        let mut last = -1;
        let got = video::ensure_ffmpeg(&mut |f| {
            let pct = (f * 100.0) as i32;
            if pct != last {
                last = pct;
                job.step = Some(format!("downloading ffmpeg ({pct}%), once"));
                write_job(&dir, &job);
            }
        });
        job.step = None;
        if let Err(e) = got {
            job.state = "failed".into();
            job.error = Some(format!("{e:#}"));
            write_job(&dir, &job);
            return;
        }
        let mut base = 0;
        let mut files = Vec::new();
        for (plan, theme, outs) in &jobs {
            let frames = (plan.total * 60.0).round() as usize;
            let res = video::write(&logo, plan, *theme, 1920, 60, outs, |done, _| {
                job.done = base + done;
                if job.done.is_multiple_of(30) {
                    write_job(&dir, &job);
                }
            });
            if let Err(e) = res {
                job.state = "failed".into();
                job.error = Some(format!("{e:#}"));
                write_job(&dir, &job);
                return;
            }
            base += frames;
            files.extend(outs.iter().map(|(_, f)| f.to_string_lossy().into_owned()));
            job.files = files.clone();
        }
        job.state = "done".into();
        job.done = job.total;
        write_job(&dir, &job);
        crate::licence::count_render(&licence_key);
        if let Ok(mut p) = Project::open(&pid) {
            if let Some(v) = p.version_mut(&vname) {
                v.locked = true;
            }
            let _ = p.save();
        }
    });
    if let Ok(mut running) = RUNNING.lock() {
        running.push(handle);
    }
    Ok(json!({
        "project": p.id(),
        "version": v.name,
        "state": "running",
        "frames": total,
        "files_when_done": jobs_files(&p, &v.name),
        "free_renders_left": crate::licence::free_renders_left(),
        "note": "follow it with render_status; a render takes about a second per second of video and per file shape",
    }))
}

fn jobs_files(p: &Project, version: &str) -> Value {
    json!(p.render_dir(version))
}

pub fn status(id: &str, version: Option<&str>) -> Result<Value> {
    let p = Project::open(id)?;
    let v = p.version(version)?;
    Ok(match p.job(&v.name) {
        Some(j) => {
            json!({ "project": p.id(), "version": v.name, "state": j.state, "step": j.step, "done": j.done, "total": j.total, "files": j.files, "error": j.error })
        }
        None => json!({ "project": p.id(), "version": v.name, "state": "never rendered" }),
    })
}

/// Copies a version's finished files into a folder of the person's choosing.
pub fn export(id: &str, version: Option<&str>, to: &Path) -> Result<Value> {
    let p = Project::open(id)?;
    let v = p.version(version)?;
    let job = p
        .job(&v.name)
        .filter(|j| j.state == "done")
        .with_context(|| format!("version {} has no finished render: render it first", v.name))?;
    if !to.is_absolute() {
        bail!("to is the absolute path of a folder");
    }
    std::fs::create_dir_all(to)?;
    let mut copied = Vec::new();
    for f in &job.files {
        let src = PathBuf::from(f);
        let name = src.file_name().context("file name")?;
        let dst = to.join(name);
        if dst.exists() {
            bail!("{} already exists: choose another folder, or move it first", dst.display());
        }
        std::fs::copy(&src, &dst)?;
        copied.push(dst);
    }
    Ok(json!({ "project": p.id(), "version": v.name, "copied": copied }))
}
