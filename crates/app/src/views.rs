//! The window: projects on the left; on the right, the selected project's measures and its
//! versions, each with its keyframe sheet, its render and its files.

use crate::projects::{self, Project, Version};
use base64::Engine;
use dioxus::prelude::*;
use markmotion_render::Theme;
use serde_json::json;
use std::time::Duration;

/// A render was refused for lack of free renders: the Pro window opens saying so.
#[derive(Clone, Copy)]
struct Refused(Signal<bool>);

#[component]
pub fn App() -> Element {
    let mut list = use_signal(projects::list);
    let mut selected = use_signal(|| list.peek().first().map(Project::id));
    let mut error = use_signal(|| None::<String>);
    let mut mcp_open = use_signal(|| false);
    let mut settings_open = use_signal(|| false);
    // Light or dark, from the OS until the Settings window picks one.
    let theme = desktop_kit::ui::use_theme();
    // The licence, checked with api0 at start and daily; the Pro window and its badge.
    let pro = desktop_kit::ui::use_pro();
    let refused = use_context_provider(|| Refused(Signal::new(false)));

    // The MCP server changes the same files: look again every second.
    use_future(move || async move {
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let fresh = projects::list();
            if *list.peek() != fresh {
                list.set(fresh);
            }
        }
    });

    let import = move |_| {
        spawn(async move {
            let Some(file) = rfd::AsyncFileDialog::new().add_filter("SVG", &["svg"]).pick_file().await else { return };
            match projects::import(file.path(), None) {
                Ok(p) => {
                    selected.set(Some(p.id()));
                    list.set(projects::list());
                    error.set(None);
                }
                Err(e) => error.set(Some(format!("{e:#}"))),
            }
        });
    };

    let current = selected().and_then(|id| list.read().iter().find(|p| p.id() == id).cloned());
    rsx! {
        // The header every Mayorana app shows: Settings, MCP, Feedback and the Pro badge.
        desktop_kit::ui::Header {
            on_settings: move |_| settings_open.set(true),
            on_mcp: move |_| mcp_open.set(true),
            pro: rsx! { desktop_kit::ui::ProButton { pro, hint: crate::licence::hint() } },
        }
        desktop_kit::ui::Toolbar {
            span { class: "muted small", "Animates your logo from its SVG, with physics" }
            span { class: "kit-spacer" }
            button { class: "kit-btn kit-import", onclick: import, "Import SVG…" }
        }
        // Update notices; MarkMotion keeps no usage statistics.
        desktop_kit::ui::Banners {}
        if settings_open() {
            desktop_kit::ui::SettingsWindow { theme, on_close: move |_| settings_open.set(false) }
        }
        desktop_kit::ui::ProWindow {
            pro,
            pitch: crate::licence::pitch(refused.0()),
            details: crate::licence::details(&pro.status.read()),
            on_close: move |_| {
                let mut r = refused.0;
                r.set(false);
            },
        }
        if mcp_open() {
            desktop_kit::ui::ConnectWindow {
                lead: "Ask Claude to animate a logo: it imports the SVG, reads the measures, sets the motion, \
                       previews keyframes and renders the videos. Every project it makes shows here, and the other way round.",
                try_it: "\u{201c}Animate the logo at ~/Desktop/logo.svg: the dot of the i rolls into the 0\u{201d}",
                on_close: move |_| mcp_open.set(false),
            }
        }
        div { class: "layout",
            aside { class: "side",
                for p in list.read().iter() {
                    {
                        let id = p.id();
                        let on = selected().as_deref() == Some(id.as_str());
                        rsx! {
                            button {
                                key: "{id}",
                                class: if on { "item on" } else { "item" },
                                onclick: move |_| selected.set(Some(id.clone())),
                                div { class: "item-name", "{p.name}" }
                                div { class: "muted small", "{p.versions.len()} versions" }
                            }
                        }
                    }
                }
                if list.read().is_empty() {
                    p { class: "muted small", "No project yet. Import a logo SVG: MarkMotion looks for the dot of an i and a ring-shaped letter beside it." }
                }
                // The licence, as in the other apps: free unless it is used for work.
                p { class: "muted small licence",
                    "Free for noncommercial use. "
                    a {
                        href: "#",
                        onclick: move |e| {
                            e.prevent_default();
                            desktop_kit::browser::open("https://github.com/bennekrouf/markmotion/blob/main/LICENSE");
                        },
                        "Licence"
                    }
                    " · "
                    a {
                        href: "#",
                        onclick: move |e| {
                            e.prevent_default();
                            desktop_kit::browser::open("https://mayorana.ch/en/contact");
                        },
                        "Commercial use"
                    }
                }
            }
            main { class: "main",
                if let Some(msg) = error() {
                    div { class: "error", "{msg}"
                        button { class: "link", onclick: move |_| error.set(None), "Dismiss" }
                    }
                }
                match current {
                    Some(p) => rsx! { ProjectView { key: "{p.id()}", project: p, error } },
                    None => rsx! {
                        div { class: "empty",
                            h2 { "Animate an existing logo" }
                            p { class: "muted", "Import its SVG. The dot drops into the slit, rolls through the ring or spins inside it, and leaves: measured from the file, the same frames every time." }
                        }
                    },
                }
            }
        }
    }
}

#[component]
fn ProjectView(project: Project, error: Signal<Option<String>>) -> Element {
    let geo = projects::geometry(&project).unwrap_or_else(|e| json!({ "warnings": [format!("{e:#}")] }));
    let num = |v: &serde_json::Value| v.as_f64().map_or("–".into(), |x| format!("{x:.0}"));
    let hand = |v: Option<f64>| v.map_or("measured".to_string(), |x| format!("{x:.0}"));
    let by_hand = format!("{} / {}", hand(project.shape.ring_outer), hand(project.shape.ring_inner));
    let warnings: Vec<String> = geo["warnings"]
        .as_array()
        .map(|a| a.iter().filter_map(|w| w.as_str().map(String::from)).collect())
        .unwrap_or_default();
    rsx! {
        h1 { "{project.name}" }
        div { class: "facts",
            div { class: "fact", span { class: "muted small", "Dot" } span { "radius {num(&geo[\"dot\"][\"radius\"])}" } }
            div { class: "fact", span { class: "muted small", "Ring" } span { "{num(&geo[\"ring\"][\"outer\"])} / {num(&geo[\"ring\"][\"inner\"])}" } }
            div { class: "fact", span { class: "muted small", "Slit" } span { "{num(&geo[\"slit\"][\"angle_deg\"])}°, cut {num(&geo[\"slit\"][\"cut_width\"])} wide" } }
            if project.shape.ring_outer.is_some() || project.shape.ring_inner.is_some() {
                div { class: "fact", span { class: "muted small", "Spin ring, set by hand" }
                    span { "{by_hand}" } }
            }
        }
        for w in warnings {
            div { class: "warn", "{w}" }
        }
        for v in project.versions.iter() {
            VersionCard { key: "{v.name}", project: project.clone(), version: v.clone(), error }
        }
        p { class: "muted small", "Folder: {project.dir.display()}" }
    }
}

fn data_url(path: &std::path::Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

#[component]
fn VersionCard(project: Project, version: Version, error: Signal<Option<String>>) -> Element {
    let mut busy = use_signal(|| false);
    let id = project.id();
    let name = version.name.clone();
    let previewed = project.is_previewed(&version);
    let job = project.job(&name);
    let sheet = project.keyframes_file(&name);
    // The sheet is read again whenever the project changes on disk (a new preview included).
    let img = data_url(&sheet);

    let preview = {
        let (id, name) = (id.clone(), name.clone());
        move |_| {
            let (id, name) = (id.clone(), name.clone());
            busy.set(true);
            spawn(async move {
                let res =
                    tokio::task::spawn_blocking(move || projects::preview(&id, Some(&name), 12, &[], Theme::Light))
                        .await;
                busy.set(false);
                match res {
                    Ok(Ok(_)) => error.set(None),
                    Ok(Err(e)) => error.set(Some(format!("{e:#}"))),
                    Err(e) => error.set(Some(e.to_string())),
                }
            });
        }
    };
    let render = {
        let (id, name) = (id.clone(), name.clone());
        let pro = use_context::<desktop_kit::ui::Pro>();
        let refused = use_context::<Refused>();
        move |_| {
            let key = Project::open(&id).map(|p| p.licence_key(&name)).unwrap_or_default();
            if !pro.status.peek().is_pro() && !crate::licence::allows_render(&key) {
                // Out of free renders: the Pro window says so and where Pro comes from.
                let (mut r, mut open) = (refused.0, pro.open);
                r.set(true);
                open.set(true);
                return;
            }
            match projects::render(&id, Some(&name), &[], &[], &[]) {
                Ok(_) => error.set(None),
                Err(e) => error.set(Some(format!("{e:#}"))),
            }
        }
    };
    let set = {
        let (id, name) = (id.clone(), name.clone());
        move |key: &'static str, value: serde_json::Value| {
            let args = json!({ "version": name.clone(), key: value });
            if let Err(e) = projects::set_motion(&id, &args) {
                error.set(Some(format!("{e:#}")));
            }
        }
    };
    let duplicate = {
        let (id, name) = (id.clone(), name.clone());
        let taken: Vec<String> = project.versions.iter().map(|v| v.name.clone()).collect();
        move |_| {
            let new = (2..).map(|n| format!("{name}-{n}")).find(|n| !taken.contains(n)).unwrap_or_default();
            if let Err(e) = projects::duplicate(&id, &name, &new) {
                error.set(Some(format!("{e:#}")));
            }
        }
    };
    let running = job.as_ref().is_some_and(|j| j.state == "running");
    let m = version.motion.clone();
    let (mut set_v, mut set_c, mut set_l) = (set.clone(), set.clone(), set);
    rsx! {
        section { class: "card",
            div { class: "card-head",
                h2 { "{name}" }
                span { class: "muted", "{m.summary()}" }
                div { class: "spacer" }
                if version.locked {
                    span { class: "badge", "Rendered, locked" }
                    button { class: "btn", onclick: duplicate, "Duplicate" }
                }
            }
            if !version.locked {
                div { class: "controls",
                    label { "Motion"
                        select {
                            value: "{m.variant}",
                            onchange: move |e| set_v("variant", json!(e.value())),
                            option { value: "roll", "Roll through" }
                            option { value: "spin", "Spin inside" }
                        }
                    }
                    if m.variant == "spin" {
                        label { "Colour"
                            select {
                                value: "{m.color}",
                                onchange: move |e| set_c("color", json!(e.value())),
                                option { value: "none", "Keeps its colour" }
                                option { value: "blend", "Blends into the ring's" }
                                option { value: "fill", "Fills from the wall" }
                            }
                        }
                        label { "Laps"
                            input {
                                r#type: "number", min: "1", max: "30", value: "{m.loops}",
                                onchange: move |e| if let Ok(n) = e.value().parse::<u64>() { set_l("loops", json!(n)) },
                            }
                        }
                    }
                }
            }
            div { class: "actions",
                button { class: "btn", disabled: busy(), onclick: preview, if busy() { "Rendering keyframes…" } else { "Preview keyframes" } }
                button {
                    class: "btn primary",
                    disabled: !previewed || running,
                    title: if previewed { "MP4 and GIF, light and dark, 16:9" } else { "Preview the keyframes of these settings first" },
                    onclick: render,
                    "Render"
                }
                if !previewed {
                    span { class: "muted small", "Preview these settings before rendering." }
                }
            }
            if let Some(j) = job.as_ref() {
                match j.state.as_str() {
                    "running" => rsx! {
                        div { class: "progress",
                            div { class: "bar", style: "width: {j.done * 100 / j.total.max(1)}%" }
                        }
                        if let Some(step) = j.step.as_ref() {
                            p { class: "muted small", "Before rendering: {step}" }
                        } else {
                            p { class: "muted small", "Rendering: frame {j.done} of {j.total}" }
                        }
                    },
                    "failed" => rsx! { div { class: "error", "Render failed: {j.error.clone().unwrap_or_default()}" } },
                    _ => rsx! {
                        ul { class: "files",
                            for f in j.files.iter() {
                                {
                                    let path = f.clone();
                                    let label = std::path::Path::new(f).file_name().map_or(f.clone(), |n| n.to_string_lossy().into_owned());
                                    rsx! {
                                        li { key: "{f}",
                                            span { "{label}" }
                                            button { class: "link", onclick: move |_| { let _ = open::that(std::path::Path::new(&path).parent().unwrap_or(std::path::Path::new("."))); }, "Show folder" }
                                        }
                                    }
                                }
                            }
                        }
                    },
                }
            }
            if let Some(src) = img {
                img { class: if previewed { "sheet" } else { "sheet stale" }, src: "{src}" }
            }
        }
    }
}
