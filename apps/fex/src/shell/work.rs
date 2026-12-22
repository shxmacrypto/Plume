//! A long job (an archive, a transfer) seen from both sides: the thread that does it says how far it is, the window
//! says when to stop.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

/// `total` at 0: size not known (a folder of a server).
#[derive(Default)]
pub struct Work {
    pub total: AtomicU64,
    pub done: AtomicU64,
    /// Until the thread has finished, its temporary files removed.
    pub running: AtomicBool,
    pub stop: AtomicBool,
}

impl Work {
    pub fn stopping(&self) -> bool {
        self.stop.load(Relaxed)
    }

    pub fn add(&self, bytes: u64) {
        self.done.fetch_add(bytes, Relaxed);
    }
}

/// What the thread of a job holds: the job runs until this is dropped.
pub struct Going(pub std::sync::Arc<Work>);

impl std::ops::Deref for Going {
    type Target = Work;
    fn deref(&self) -> &Work {
        &self.0
    }
}

impl Drop for Going {
    fn drop(&mut self) {
        self.running.store(false, Relaxed);
    }
}
