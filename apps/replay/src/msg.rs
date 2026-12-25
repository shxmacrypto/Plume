//! What the worker threads tell the app: everything passes through one list of messages, handled in turn by the window.

use crate::{
    cost::Cost,
    engine::{Tell, sound::Mic},
    export,
    games::{Game, Seen},
    library, thumbs,
    ui::flow,
};
use plume_ui::Sender;
use std::{path::PathBuf, sync::OnceLock};

pub enum Msg {
    /// What this launch was asked, then what another one asks ("--save"…).
    Ask(Vec<String>),
    /// The key was pressed at that moment (`clock::now()`).
    Key(i64),
    Seen(Seen),
    /// From the capture of this number.
    Tell(u64, Tell),
    /// A clip; when the disk is full or refuses it, it comes back to be tried again.
    Saved(Result<flow::Saved, flow::NotSaved>, Option<Box<flow::Unsaved>>),
    /// The capture that shows that all works.
    Tried(Result<flow::Saved, flow::NotSaved>),
    Library(library::Found),
    Thumb(thumbs::Made),
    /// The file of a job of this number.
    Made(u64, Result<PathBuf, export::Fail>),
    Cost(Cost),
    /// The microphones, and the programs that have a window.
    Lists(Vec<Mic>, Vec<Game>),
    /// There is something new to draw (the player has another picture).
    Wake,
    /// A line of the menu near the clock was chosen.
    Tray(u32),
}

static MAIN: OnceLock<Sender> = OnceLock::new();

pub fn listen(s: Sender) {
    let _ = MAIN.set(s);
}

/// From any thread. Lost when the app is closing.
pub fn post(m: Msg) {
    if let Some(s) = MAIN.get() {
        s.send(move |h, cx| {
            if let Some(a) = h.as_any().downcast_mut::<crate::ui::App>() {
                a.hear(m, cx);
            }
        });
    }
}
