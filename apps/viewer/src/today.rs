//! Plume Viewer's line on the Today page of Plume Suite (`plume_ui::today`): a device connected to this PC right
//! now (its name, since when). Written when a session links or ends (from `update_keep`, which runs after each
//! change of the sessions), only when that changed. The line needs Plume Viewer running: the hub drops it when the
//! process is gone. Nothing about the code, the password or the relay is ever written.

use plume_ui::today::{self, Kind, Line};
use std::time::Instant;

/// The session linked now: its number, the device's name, since when (None: nobody is connected).
pub fn publish(live: Option<(u64, &str, Instant)>) {
    let key = live.map_or_else(|| "none".to_string(), |(run, _, _)| run.to_string());
    today::publish_keyed(&crate::store::dir(), &key, || match live {
        Some((_, name, since)) => vec![Line::new(Kind::ViewerConnected).title(name).at(today::now() - since.elapsed().as_secs() as i64)],
        None => Vec::new(),
    });
}
