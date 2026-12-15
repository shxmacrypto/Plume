//! Windows' media controls: the song in the volume overlay and on the lock screen, with its cover, and the
//! keyboard's media keys (play/pause, next, previous) even when Plume Music is in the background.

use crate::ui::{App, with_app};
use plume_ui::{Cx, Window};
use std::path::Path;
use windows::{
    Foundation::TypedEventHandler,
    Media::{
        MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls, SystemMediaTransportControlsButton,
        SystemMediaTransportControlsButtonPressedEventArgs,
    },
    Storage::{StorageFile, Streams::RandomAccessStreamReference},
    Win32::System::WinRT::ISystemMediaTransportControlsInterop,
    core::{HSTRING, factory},
};

pub struct Smtc {
    c: SystemMediaTransportControls,
    /// The handler of its buttons (taken off when it goes).
    token: i64,
    last: (String, bool, Option<std::path::PathBuf>),
}

/// A button of Windows' media controls (its overlay, the lock screen, headphones, the media keys): Play only plays and
/// Pause only pauses, whatever was shown last (headphones taken off send Pause: never a start; put back on, Play:
/// never a stop). Windows itself turns the play/pause key into Play or Pause from the state it was told.
pub fn pressed(app: &mut App, b: SystemMediaTransportControlsButton, cx: &mut Cx) {
    match b {
        // (a song on its way from the network: it starts by itself)
        SystemMediaTransportControlsButton::Play if !app.st.playing && app.loading.is_none() => app.toggle_play(cx),
        SystemMediaTransportControlsButton::Pause if app.st.playing => app.toggle_play(cx),
        SystemMediaTransportControlsButton::Next => app.skip(1, cx),
        SystemMediaTransportControlsButton::Previous => app.skip(-1, cx),
        _ => {}
    }
}

impl Drop for Smtc {
    /// Notifications switched off: the song leaves Windows' media overlay at once, and its buttons stop coming.
    fn drop(&mut self) {
        let _ = self.c.RemoveButtonPressed(self.token);
        let _ = self.c.SetIsEnabled(false);
    }
}

impl Smtc {
    pub fn new(win: &Window) -> Option<Smtc> {
        unsafe {
            let interop = factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>().ok()?;
            let c: SystemMediaTransportControls = interop.GetForWindow(win.hwnd).ok()?;
            c.SetIsEnabled(true).ok()?;
            let _ = c.SetIsPlayEnabled(true);
            let _ = c.SetIsPauseEnabled(true);
            let _ = c.SetIsNextEnabled(true);
            let _ = c.SetIsPreviousEnabled(true);
            let sender = win.sender();
            let handler = TypedEventHandler::<SystemMediaTransportControls, SystemMediaTransportControlsButtonPressedEventArgs>::new(move |_, args| {
                if let Some(a) = args.as_ref() {
                    let b = a.Button()?;
                    sender.send(move |h, cx| {
                        if let Some(app) = with_app(h) {
                            pressed(app, b, cx);
                        }
                    });
                }
                Ok(())
            });
            let token = c.ButtonPressed(&handler).unwrap_or_default();
            Some(Smtc { c, token, last: (String::new(), false, None) })
        }
    }

    /// Windows shows the song (for the tests).
    #[cfg(feature = "test-hook")]
    pub fn enabled(&self) -> bool {
        self.c.IsEnabled().unwrap_or(false)
    }

    pub fn update(&mut self, title: &str, artist: &str, album: &str, playing: bool, cover: Option<&Path>) {
        let id = format!("{title}\u{1}{artist}");
        let cover = cover.map(Path::to_path_buf);
        if self.last == (id.clone(), playing, cover.clone()) {
            return;
        }
        let new_song = self.last.0 != id || self.last.2 != cover;
        self.last = (id, playing, cover.clone());
        let _ = self.c.SetPlaybackStatus(if playing { MediaPlaybackStatus::Playing } else { MediaPlaybackStatus::Paused });
        if !new_song {
            return;
        }
        // Windows opens the cover's file: on another thread, the window never waits for it
        let (c, title, artist, album) = (self.c.clone(), HSTRING::from(title), HSTRING::from(artist), HSTRING::from(album));
        std::thread::spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            let Ok(u) = c.DisplayUpdater() else { return };
            let _ = u.SetType(MediaPlaybackType::Music);
            if let Ok(mp) = u.MusicProperties() {
                let _ = mp.SetTitle(&title);
                let _ = mp.SetArtist(&artist);
                let _ = mp.SetAlbumTitle(&album);
            }
            if let Some(p) = cover
                && let Ok(op) = StorageFile::GetFileFromPathAsync(&HSTRING::from(p.as_path()))
                && let Ok(f) = op.get()
                && let Ok(r) = RandomAccessStreamReference::CreateFromFile(&f)
            {
                let _ = u.SetThumbnail(&r);
            }
            let _ = u.Update();
        });
    }
}
