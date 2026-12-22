//! Keeps the PC awake while long work runs, and the screen on while a film plays: a guard to hold for as long as needed.
//!
//! ```ignore
//! let _awake = plume_ui::awake::pc("Plume Backup");     // the PC does not go to sleep by itself (its screen may go dark)
//! let _awake = plume_ui::awake::screen("Plume Media");  // neither does the screen
//! ```
//!
//! Each guard is a power request of its own, so it may be made, moved and dropped on any thread, and several can be held
//! at once: the PC may sleep again when the last one is gone. It only stops the sleep that comes from the PC being left
//! alone: the power button, a closed lid and "Sleep" in the menu still work. When Windows refuses, the work goes on
//! without it. Windows also drops the request when the program ends, however it ends.

use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    sync::atomic::{AtomicU32, Ordering},
};
use windows::{
    Win32::{
        Foundation::HANDLE,
        System::{
            Power::{PowerClearRequest, PowerCreateRequest, PowerRequestDisplayRequired, PowerRequestSystemRequired, PowerSetRequest},
            Threading::{POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0},
        },
    },
    core::PWSTR,
};

/// `POWER_REQUEST_CONTEXT_VERSION`.
const CONTEXT_VERSION: u32 = 0;

static PC: AtomicU32 = AtomicU32::new(0);
static SCREEN: AtomicU32 = AtomicU32::new(0);

/// The PC stays awake for as long as this is held.
#[must_use = "the PC may sleep again as soon as this is dropped"]
pub struct Awake {
    request: Option<OwnedHandle>,
    screen: bool,
}

/// Keeps the PC from going to sleep by itself. `who` is the reason Windows shows to a curious administrator
/// (`powercfg /requests`): the name of the app.
pub fn pc(who: &str) -> Awake {
    hold(who, false)
}

/// The same, and the screen stays on too: for a film or a slideshow being watched, nothing else.
pub fn screen(who: &str) -> Awake {
    hold(who, true)
}

/// How many guards this program holds: (all of them, those that keep the screen on). For the tests of the apps.
pub fn held() -> (u32, u32) {
    (PC.load(Ordering::SeqCst), SCREEN.load(Ordering::SeqCst))
}

fn hold(who: &str, screen: bool) -> Awake {
    PC.fetch_add(1, Ordering::SeqCst);
    if screen {
        SCREEN.fetch_add(1, Ordering::SeqCst);
    }
    Awake { request: request(who, screen), screen }
}

fn request(who: &str, screen: bool) -> Option<OwnedHandle> {
    let mut why: Vec<u16> = who.encode_utf16().chain([0]).collect();
    let context = REASON_CONTEXT {
        Version: CONTEXT_VERSION,
        Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
        Reason: REASON_CONTEXT_0 { SimpleReasonString: PWSTR(why.as_mut_ptr()) },
    };
    // SAFETY: `why` outlives the call, which copies the text; the handle returned is ours alone.
    unsafe {
        let h = PowerCreateRequest(&context).ok().filter(|h| !h.is_invalid())?;
        let owned = OwnedHandle::from_raw_handle(h.0);
        PowerSetRequest(h, PowerRequestSystemRequired).ok()?;
        if screen {
            let _ = PowerSetRequest(h, PowerRequestDisplayRequired);
        }
        Some(owned)
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        if let Some(h) = &self.request {
            let h = HANDLE(h.as_raw_handle());
            // SAFETY: the handle is open until `request` is dropped, after this.
            unsafe {
                if self.screen {
                    let _ = PowerClearRequest(h, PowerRequestDisplayRequired);
                }
                let _ = PowerClearRequest(h, PowerRequestSystemRequired);
            }
        }
        PC.fetch_sub(1, Ordering::SeqCst);
        if self.screen {
            SCREEN.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (One test only: the counts belong to the whole program.)
    #[test]
    fn the_pc_stays_awake_until_the_last_holder_leaves_on_any_thread() {
        assert_eq!(held(), (0, 0));
        let work = pc("Plume test");
        assert!(work.request.is_some(), "Windows accepts the request");
        let film = screen("Plume test, écran");
        assert!(film.request.is_some());
        assert_eq!(held(), (2, 1));
        std::thread::spawn(move || drop(film)).join().unwrap();
        assert_eq!(held(), (1, 0), "one leaves, on another thread: still held");
        drop(work);
        assert_eq!(held(), (0, 0));
    }
}
