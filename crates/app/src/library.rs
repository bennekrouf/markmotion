//! MarkMotion's animations in the media library every Mayorana app shares, so PublishKit can
//! queue them and PolishCast can use them, as it does a take.
//!
//! One item per version of a project: polishing until it has a finished render, then ready,
//! with its MP4s (videos), its GIFs (clips) and its keyframe sheet (thumbnail). All of it read
//! from the project's folder, so it is right however the version changed (the window, the MCP
//! server, or a render finishing in the background).

use crate::projects::{self, Project};
use desktop_kit::library::{self as shared, modified, Item, Kind, Role, Status};
use std::collections::HashSet;
use std::path::PathBuf;

const APP: &str = "markmotion";

fn id_of(project: &Project, version: &str) -> String {
    format!("{APP}:{}#{version}", project.dir.display())
}

/// A version as the library shows it.
pub fn item_of(project: &Project, version: &str) -> Option<Item> {
    let v = project.version(Some(version)).ok()?;
    let title = format!("{} logo animation, {}", project.name, v.name);
    let done = project.job(&v.name).filter(|j| j.state == "done");
    let files: Vec<PathBuf> =
        done.map(|j| j.files.iter().map(PathBuf::from).filter(|f| f.is_file()).collect()).unwrap_or_default();
    let status = if files.is_empty() { Status::Polishing } else { Status::Ready };
    let mut item = Item::new(id_of(project, &v.name), APP, Kind::Video, title, status);
    for f in &files {
        let role = if f.extension().is_some_and(|e| e == "gif") { Role::Clip } else { Role::Video };
        item = item.with_file(f, role);
    }
    let sheet = project.keyframes_file(&v.name);
    if sheet.is_file() {
        item = item.with_file(&sheet, Role::Thumbnail);
    }
    let dated = files
        .iter()
        .chain(std::iter::once(&sheet))
        .filter_map(|f| modified(f))
        .max()
        .or_else(|| modified(&project.dir.join("project.json")));
    if let Some(at) = dated {
        item.date = shared::day_of(at);
    }
    item.tags = vec!["logo animation".into()];
    // Notes are the person's and Claude's (an idea's outline moves here with fulfil_plan): a
    // sync never writes them.
    item.open = project.dir.to_string_lossy().into_owned();
    Some(item)
}

/// Writes every version of a project as it is now, and takes out the versions it no longer has.
pub fn sync_project(project: &Project) {
    let mut keep = HashSet::new();
    for v in &project.versions {
        if let Some(item) = item_of(project, &v.name) {
            keep.insert(item.id.clone());
            let _ = shared::upsert(item);
        }
    }
    let _ = shared::retain(APP, &format!("{APP}:{}#", project.dir.display()), &keep);
}

/// Every project's versions in the library, and none that is gone.
pub fn sync_all() {
    let mut keep = HashSet::new();
    for p in projects::list() {
        sync_project(&p);
        keep.extend(p.versions.iter().map(|v| id_of(&p, &v.name)));
    }
    let _ = shared::retain(APP, &format!("{APP}:"), &keep);
}
