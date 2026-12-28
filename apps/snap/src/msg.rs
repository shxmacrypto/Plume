//! What the small windows and the worker threads tell the app: everything passes through one list of messages, handled
//! in turn by the main window (`ui::App`), which alone knows the settings and the history.

use crate::{
    area::Px,
    cli::{Ask, Goal, Pick},
    clip,
    history::Item,
    ocr,
    pic::Bgra,
    record, share,
    stage::Do,
};
use plume_ui::Sender;
use std::{
    path::PathBuf,
    sync::{Arc, OnceLock},
};

/// A finished capture.
#[derive(Clone, Default)]
pub struct Shot {
    pub pic: Arc<Bgra>,
    /// Where it was on the desktop, in pixels (0, 0 for a picture of the disk).
    pub area: Px,
    pub title: String,
    pub app: String,
    /// The window it is, when one was chosen.
    pub window: Option<isize>,
    /// From the window that marks up, to be saved: that window and the number of its request. It keeps the picture until
    /// it hears that it is written.
    pub editor: Option<(isize, u32)>,
}

/// What did not work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fail {
    /// Windows gave no picture.
    Screen,
    /// The picture could not be made (memory).
    Picture,
    Clipboard,
    Save,
    /// The folder refused it: it is among the app's own captures.
    Folder,
    Open,
    Print,
}

pub enum Msg {
    /// From a launch, the icon near the clock, a shortcut, the window.
    Ask(Ask),
    /// The count is over: the screen freezes now. Given up: the window comes back.
    Freeze {
        goal: Goal,
        pick: Pick,
        area: Option<Px>,
    },
    Back,
    /// The frozen screen, or the window that marks up: this picture goes there.
    Did(Do, Shot),
    /// It was closed: what to remember.
    Ended {
        ink: u32,
        thick: f32,
        options: [bool; 3],
    },
    Color((u8, u8, u8)),
    Ready(Box<clip::Ready>, bool),
    /// A capture is on the disk (its line for the history), saved in the person's folder or not; what it was for.
    Kept {
        item: Item,
        thumb: Vec<u8>,
        why: Option<Do>,
    },
    /// The editor: this capture of the history, in this file, is now that picture.
    Rewrite(u64, PathBuf, Shot),
    /// What the editor asked to save is on the disk, or not.
    Written {
        editor: (isize, u32),
        ok: bool,
    },
    /// The person chose no file for this capture, or the file could not be written.
    Unsaved {
        shot: Shot,
        failed: bool,
    },
    /// It was written again.
    Again {
        id: u64,
        w: u32,
        h: u32,
        size: u64,
        thumb: Vec<u8>,
    },
    Failed(Fail),
    Read(Result<String, ocr::Failure>),
    Recorded(record::Done, String, String),
    /// Recordings a PC that stopped had left.
    Rescued(Vec<record::Done>),
    Share(share::News),
    /// A button of a small window.
    Do(Act),
}

/// The buttons of the notices and of the small windows.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// This file was just saved: a word says so.
    Saved(PathBuf),
    ShowFile(PathBuf),
    OpenFile(PathBuf),
    CopyFile(PathBuf),
    CopyText(String),
    OpenLink(String),
    /// On a capture of the history.
    Edit(u64),
    PinItem(u64),
    ReadItem(u64),
    CopyItem(u64),
    ShareItem(u64),
    Unshare(u64),
    Bin(u64),
    Convert(PathBuf),
    DropFile(PathBuf),
    Lighter(u64),
    /// Sharing was explained and accepted: this capture goes.
    ShareOk(u64),
    /// The text that was read, in its window.
    SeeText(String),
    /// The first start: Print Screen, or another shortcut.
    TakeKey,
    OtherKey,
    /// Plume Snap starts with Windows from now on.
    Autostart,
    /// The recording.
    Stop,
    Discard,
    CancelShare,
    /// The Settings of Windows, on this page.
    Windows(&'static str),
    Dismiss,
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
