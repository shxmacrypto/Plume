//! Windows' media controls: the song in the volume overlay and on the lock screen, with its cover, and the
//! keyboard's media keys (play/pause, next, previous) even when Plume Music is in the background.

use crate::ui::{App, with_app};
use plume_ui::{Cx, Window};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, Sender, TryRecvError, channel},
};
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
    last: (String, bool, Option<PathBuf>),
    /// To the thread that tells Windows (it ends when this goes).
    songs: Sender<Song>,
}

/// What Windows shows of a song.
struct Song {
    title: HSTRING,
    artist: HSTRING,
    album: HSTRING,
    cover: Option<PathBuf>,
}

/// Tells Windows about the songs, one at a time and in order: of several waiting, only the last. On its own thread:
/// Windows opens the cover's file, and the window never waits for it.
fn follow(c: &SystemMediaTransportControls, songs: &Receiver<Song>) {
    let mut next = songs.recv().ok();
    while let Some(song) = next {
        let picture = song.cover.as_deref().and_then(picture);
        // (another song came while the file was opened: only that one is told)
        next = match songs.try_recv() {
            Ok(newer) => Some(newer),
            Err(TryRecvError::Disconnected) => None,
            Err(TryRecvError::Empty) => {
                let _ = tell(c, &song, picture.as_ref());
                songs.recv().ok()
            }
        };
    }
}

fn picture(p: &Path) -> Option<RandomAccessStreamReference> {
    let f = StorageFile::GetFileFromPathAsync(&HSTRING::from(p)).ok()?.get().ok()?;
    RandomAccessStreamReference::CreateFromFile(&f).ok()
}

/// Windows keeps what it was last given: a song without a picture says so.
fn tell(c: &SystemMediaTransportControls, song: &Song, picture: Option<&RandomAccessStreamReference>) -> windows::core::Result<()> {
    let u = c.DisplayUpdater()?;
    u.SetType(MediaPlaybackType::Music)?;
    let m = u.MusicProperties()?;
    m.SetTitle(&song.title)?;
    m.SetArtist(&song.artist)?;
    m.SetAlbumTitle(&song.album)?;
    u.SetThumbnail(picture)?;
    u.Update()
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
            let (songs, to_tell) = channel();
            let told = c.clone();
            std::thread::spawn(move || {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
                follow(&told, &to_tell);
            });
            Some(Smtc { c, token, last: (String::new(), false, None), songs })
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
        let _ = self.songs.send(Song { title: title.into(), artist: artist.into(), album: album.into(), cover });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use windows::Win32::{
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
        UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_OVERLAPPED},
    };

    /// Quick skips, songs with and without a picture: Windows ends with the last song and its own picture. (A window
    /// never shown; its media controls are never enabled, so Windows shows nothing.)
    #[test]
    fn the_last_song_is_the_one_told_with_its_own_picture() {
        let dir = std::env::temp_dir().join(format!("plume-music-test-smtc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let class = windows::core::w!("STATIC");
            let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), class, None, WS_OVERLAPPED, 0, 0, 0, 0, None, None, None, None).unwrap();
            let controls = factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()
                .and_then(|i| i.GetForWindow::<SystemMediaTransportControls>(hwnd));
            // (a Windows without media controls: nothing to tell)
            let Ok(c) = controls else { return };
            let (songs, to_tell) = channel();
            let told = c.clone();
            let thread = std::thread::spawn(move || {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                follow(&told, &to_tell);
            });
            // the title Windows was told, and the size of its picture's file
            let shown = || {
                let u = c.DisplayUpdater().unwrap();
                let size = u.Thumbnail().ok().map(|t| t.OpenReadAsync().unwrap().get().unwrap().Size().unwrap());
                // (refused before the first song: it is not music yet)
                (u.MusicProperties().and_then(|m| m.Title()).unwrap_or_default().to_string(), size)
            };
            let song = |n: usize, with: bool| {
                let cover = dir.join(format!("{n}.png"));
                std::fs::write(&cover, vec![0u8; 100 + n]).unwrap();
                Song { title: format!("Song {n}").into(), artist: "The Tin Boats".into(), album: "".into(), cover: with.then_some(cover) }
            };
            let ends_with = |n: usize, size: Option<u64>| {
                let t0 = Instant::now();
                while shown() != (format!("Song {n}"), size) {
                    assert!(t0.elapsed() < Duration::from_secs(10), "{:?} instead of {n}, {size:?}", shown());
                    std::thread::sleep(Duration::from_millis(10));
                }
            };
            songs.send(song(1, true)).unwrap();
            ends_with(1, Some(101));
            songs.send(song(2, false)).unwrap();
            ends_with(2, None);
            for n in 3..=22 {
                songs.send(song(n, n % 3 != 0)).unwrap();
            }
            ends_with(22, Some(122));
            std::thread::sleep(Duration::from_millis(200));
            assert_eq!(shown(), ("Song 22".to_string(), Some(122)));
            drop(songs);
            thread.join().unwrap();
            let _ = DestroyWindow(hwnd);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
