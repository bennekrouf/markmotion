//! `markmotion mcp`: the projects, served to an MCP client over stdio. No window: the same
//! projects the window shows (`projects`), changed from tool calls. A render runs in the
//! background; the server stays up until it is done, even if the client closes first.

use crate::projects::{self, Project};
use desktop_kit::mcp::Server;
use markmotion_render::Theme;
use serde_json::{json, Value};
use std::path::Path;

const INSTRUCTIONS: &str = "MarkMotion animates an existing logo from its SVG: the dot of an i drops into the \
slit of a ring-shaped letter, rolls through it or spins inside it and leaves, with real physics, so the same \
settings always give the same frames. It never draws or changes a logo: import_svg copies the file. A project \
argument is its id as list_projects gives it. The order: import_svg, get_geometry, set_motion (or keep the \
versions import made), preview_keyframes and look at the sheet it writes (read the PNG), then render, then \
render_status until done, then export to a folder the person names. render refuses until the version's \
current settings were previewed. A version with a finished render is locked: duplicate_version it to try \
a variant. Distances are in the logo's own units (get_geometry gives the measures). Every version is in \
the media library too (app markmotion), ready once rendered, so PublishKit can queue it.";

const SERVER: Server =
    Server { name: "markmotion", version: env!("CARGO_PKG_VERSION"), instructions: INSTRUCTIONS, tools, library: true };

pub fn serve() {
    crate::library::sync_all();
    // The licence as api0 sees it, before the first render: a person who only ever uses
    // MarkMotion from Claude has no window to check it. At most once a day, as the window does;
    // offline, the last answer stands.
    if let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() {
        rt.block_on(desktop_kit::licence::refresh(false));
    }
    SERVER.serve(|name, args| call(name, args).map_err(|e| format!("{e:#}")));
    projects::wait_for_renders();
}

fn project_arg(args: &Value) -> anyhow::Result<&str> {
    args["project"].as_str().ok_or_else(|| anyhow::anyhow!("project is required: its id, as list_projects gives it"))
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}

fn call(name: &str, args: &Value) -> anyhow::Result<Value> {
    let version = args["version"].as_str();
    Ok(match name {
        "list_projects" => {
            let list: Vec<Value> = projects::list().iter().map(Project::describe).collect();
            json!({ "folder": projects::root(), "projects": list })
        }
        "import_svg" => {
            let file =
                args["file"].as_str().ok_or_else(|| anyhow::anyhow!("file is required: the SVG's absolute path"))?;
            if !Path::new(file).is_absolute() {
                anyhow::bail!("file is the SVG's absolute path");
            }
            let p = projects::import(Path::new(file), args["name"].as_str())?;
            json!({ "project": p.describe(), "geometry": projects::geometry(&p)? })
        }
        "get_geometry" => projects::geometry(&Project::open(project_arg(args)?)?)?,
        "edit_shape" => projects::edit_shape(project_arg(args)?, args)?.describe(),
        "set_motion" => projects::set_motion(project_arg(args)?, args)?.describe(),
        "duplicate_version" => {
            let from = version.ok_or_else(|| anyhow::anyhow!("version is required: the one to copy"))?;
            let to = args["new_name"].as_str().ok_or_else(|| anyhow::anyhow!("new_name is required"))?;
            projects::duplicate(project_arg(args)?, from, to)?.describe()
        }
        "preview_keyframes" => {
            let times: Vec<f64> =
                args["times"].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
            let count = args["count"].as_u64().unwrap_or(12) as usize;
            let theme = if args["theme"].as_str() == Some("dark") { Theme::Dark } else { Theme::Light };
            projects::preview(project_arg(args)?, version, count, &times, theme)?
        }
        "render" => projects::render(
            project_arg(args)?,
            version,
            &strings(&args["formats"]),
            &strings(&args["themes"]),
            &strings(&args["aspects"]),
        )?,
        "render_status" => projects::status(project_arg(args)?, version)?,
        "export" => {
            let to =
                args["to"].as_str().ok_or_else(|| anyhow::anyhow!("to is required: the absolute path of a folder"))?;
            projects::export(project_arg(args)?, version, Path::new(to))?
        }
        _ => anyhow::bail!("no tool {name}"),
    })
}

fn tools() -> Value {
    let project = json!({ "type": "string" });
    let version = json!({ "type": "string", "description": "A version's name. Default: the project's first." });
    json!([
        {
            "name": "list_projects",
            "description": "Every project: its versions, what each one's motion is, whether its keyframes match its settings, and its render's state and files.",
            "inputSchema": { "type": "object", "properties": {} },
        },
        {
            "name": "import_svg",
            "description": "Makes a project of a logo SVG (by absolute path), copied, after checking MarkMotion can find a dot (a small round shape just above a taller one, like the dot of an i) and a ring for it to roll into. Shapes must be paths: text outlined first. Makes a roll version, and a spin version when the ring's hole is wide enough. Returns the project and its geometry.",
            "inputSchema": { "type": "object", "properties": { "file": { "type": "string" }, "name": { "type": "string" } }, "required": ["file"] },
        },
        {
            "name": "get_geometry",
            "description": "What MarkMotion measured in the logo: each shape's role (dot, stem, ring, other), colour and box; the dot's centre and radius; the ring's centre and radii; the slit's angle, the width it is drawn and the width it is cut (the dot's); and warnings (a small hole, a slit widened).",
            "inputSchema": { "type": "object", "properties": { "project": project }, "required": ["project"] },
        },
        {
            "name": "edit_shape",
            "description": "Adjusts the shape for the motion, on top of what is measured; the SVG is never changed. slit_angle (5 to 85 degrees below horizontal) sets the slit of a logo that has none drawn; ring_outer and ring_inner set the spin's ring, redrawn as a circle (a rounder or roomier 0). \"measured\" puts one back; reset puts all back. Refused if a version could no longer move.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": project,
                    "slit_angle": { "type": ["number", "string"] },
                    "ring_outer": { "type": ["number", "string"] },
                    "ring_inner": { "type": ["number", "string"] },
                    "reset": { "type": "boolean" },
                },
                "required": ["project"],
            },
        },
        {
            "name": "set_motion",
            "description": "Sets a version's motion, making the version if the name is new (starting from the defaults). roll: the dot drops into the slit, rolls through the ring and leaves. spin: it runs laps inside the ring, slow then fast, and leaves; color blend turns it into the ring's colour as it spins, fill floods it from the wall. Refused on a locked version.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": project,
                    "version": { "type": "string" },
                    "variant": { "type": "string", "enum": ["roll", "spin"] },
                    "color": { "type": "string", "enum": ["none", "blend", "fill"] },
                    "loops": { "type": "integer", "minimum": 1, "maximum": 30, "description": "Laps in the ring. Default 6." },
                    "spin_rps": { "type": "number", "description": "Top speed, turns per second. Default 5." },
                    "start_speed": { "type": "number", "description": "First lap's speed, times the speed the dot came in with. Default 0.55." },
                    "ease": { "type": "number", "description": "How long the laps stay slow before speeding up; 1 is steady. Default 2.5." },
                },
                "required": ["project", "version"],
            },
        },
        {
            "name": "preview_keyframes",
            "description": "Renders frames of a version in a few seconds into one PNG sheet (4 across) and returns its path, the loop's length, when each phase ends, and how many moments the dot overlaps the ring (0 expected). Read the sheet before rendering: render needs this preview of the current settings. count frames spread over the loop (default 12), or the frames at times (seconds).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": project,
                    "version": version,
                    "count": { "type": "integer", "minimum": 1, "maximum": 24 },
                    "times": { "type": "array", "items": { "type": "number" } },
                    "theme": { "type": "string", "enum": ["light", "dark"] },
                },
                "required": ["project"],
            },
        },
        {
            "name": "render",
            "description": "Starts the full render of a version in the background: one file per format, theme and frame shape, 1920 px wide at 60 images per second with motion blur (GIFs 1200 or 1080 px at 30). Defaults: mp4 and gif, light and dark, 16:9. Needs ffmpeg: the first render downloads it (a pinned, checked build, about 30 MB) and render_status says so. The free version renders 5 different versions (rendering one again is free); MarkMotion Pro renders every version. Once done, the version is locked. Follow it with render_status.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "project": project,
                    "version": version,
                    "formats": { "type": "array", "items": { "type": "string", "enum": ["mp4", "gif"] } },
                    "themes": { "type": "array", "items": { "type": "string", "enum": ["light", "dark"] } },
                    "aspects": { "type": "array", "items": { "type": "string" }, "description": "Frame shapes, W:H: 16:9, 1:1, 9:16. The motion is recomputed for each, not cropped." },
                },
                "required": ["project"],
            },
        },
        {
            "name": "render_status",
            "description": "How a version's render is going: running (frames done of total), done (its files), or failed (why).",
            "inputSchema": { "type": "object", "properties": { "project": project, "version": version }, "required": ["project"] },
        },
        {
            "name": "export",
            "description": "Copies a version's finished files into a folder (absolute path), made if needed. Never overwrites a file there.",
            "inputSchema": { "type": "object", "properties": { "project": project, "version": version, "to": { "type": "string" } }, "required": ["project", "to"] },
        },
        {
            "name": "duplicate_version",
            "description": "Copies a version under a new name, unlocked, to try a variant without touching the original.",
            "inputSchema": { "type": "object", "properties": { "project": project, "version": { "type": "string" }, "new_name": { "type": "string" } }, "required": ["project", "version", "new_name"] },
        },
    ])
}
