//! Plume Convert's line on the Today page of Plume Suite (`plume_ui::today`): the file converting now (its name,
//! its progress, how many wait after it), then the last conversion that ended (the file made, done or failed).
//! Written when a file starts, moves on (the kit writes the progress alone at most every few seconds) and ends.

use crate::ui::{Item, State};
use plume_ui::today::{self, Kind, Line};
use std::{path::Path, sync::Mutex};

/// The last conversion that ended.
static LAST: Mutex<Option<Line>> = Mutex::new(None);

fn name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

/// A file ended (done, failed; a cancelled one says nothing).
pub fn finished(it: &Item) {
    let line = match &it.state {
        State::Done => Line::new(Kind::ConvertDone).title(&name(it.out.as_deref().unwrap_or(&it.src))).ok(true),
        State::Failed(_) => Line::new(Kind::ConvertDone).title(&name(&it.src)).ok(false),
        _ => return,
    };
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(line.at(today::now()));
}

/// The queue now (`running`: the item converting).
pub fn publish(items: &[Item], running: Option<u64>) {
    let mut lines = Vec::new();
    if let Some(it) = running.and_then(|id| items.iter().find(|i| i.id == id)) {
        let waiting = items.iter().filter(|i| i.state == State::Waiting).count() as u64;
        lines.push(Line::new(Kind::ConvertRunning).title(&name(&it.src)).progress(it.frac).n(waiting));
    }
    if let Some(l) = LAST.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        lines.push(l);
    }
    today::publish(&crate::settings::data_dir(), &lines);
}
