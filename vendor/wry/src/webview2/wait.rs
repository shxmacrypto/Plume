// Plume: waiting for an answer of WebView2 that may never come.

use std::{
  sync::mpsc::{Receiver, TryRecvError},
  time::{Duration, Instant},
};

use windows::{
  core::{Error, HRESULT},
  Win32::{Foundation::*, UI::WindowsAndMessaging::*},
};

/// How long the engine may take to start (a cold start with an antivirus reading a large profile is slow).
pub(crate) const ENVIRONMENT: Duration = Duration::from_secs(60);
/// How long one view may take to appear.
pub(crate) const CONTROLLER: Duration = Duration::from_secs(45);
/// How long a script may take to be registered.
pub(crate) const SCRIPT: Duration = Duration::from_secs(10);

/// Waits for an answer that WebView2 gives on this thread, letting the windows work meanwhile. It always ends: with the
/// answer, with `E_ABORT` when the engine let its handler go without calling it, or with a time-out after `limit`.
///
/// `webview2_com::wait_with_pump` does neither of the last two: a closed channel is an empty one for it.
pub fn wait_for_answer<T>(rx: &Receiver<T>, limit: Duration) -> windows::core::Result<T> {
  let end = Instant::now() + limit;
  loop {
    match rx.try_recv() {
      Ok(answer) => return Ok(answer),
      Err(TryRecvError::Disconnected) => return Err(E_ABORT.into()),
      Err(TryRecvError::Empty) => {}
    }
    let left = end.saturating_duration_since(Instant::now());
    if left.is_zero() {
      return Err(Error::from(HRESULT::from_win32(ERROR_TIMEOUT.0)));
    }
    let mut msg = MSG::default();
    unsafe {
      if PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
        if msg.message == WM_QUIT {
          // for the real loop, which ends the program
          PostQuitMessage(msg.wParam.0 as i32);
          return Err(E_ABORT.into());
        }
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
      } else {
        let ms = left.as_millis().clamp(1, 100) as u32;
        MsgWaitForMultipleObjectsEx(None, ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
      }
    }
  }
}
