//! Plume Cut's line on the Today page of Plume Suite (`plume_ui::today`): an export running (the project, its
//! progress), then the last export (the file made, when, done or failed) with the project to open on a click (the
//! `plume-cut.exe project.plumecut` of the command line). Written when an export starts, moves on (the kit writes the
//! progress alone at most every few seconds) and ends.

use plume_ui::today::{self, Kind, Line};
use std::path::Path;

/// The export now: (project name, progress 0..1), and the last one ended: (file or project name, done, project file).
pub fn publish(running: Option<(&str, f64)>, last: Option<(&str, bool, Option<&Path>)>) {
    let mut lines = Vec::new();
    if let Some((name, p)) = running {
        lines.push(Line::new(Kind::CutExporting).title(name).progress(p));
    }
    if let Some((name, ok, project)) = last {
        let mut l = Line::new(Kind::CutExported).title(name).at(today::now()).ok(ok);
        if let Some(f) = project {
            l = l.arg(&f.to_string_lossy());
        }
        lines.push(l);
    }
    today::publish(&crate::settings::data_dir(), &lines);
}
