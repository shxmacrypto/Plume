//! A long job (an archive, a transfer) seen from both sides: the thread that does it says how far it is, the window
//! says when to stop.

use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
};

/// `total` at 0: size not known (a folder of a server).
#[derive(Default)]
pub struct Work {
    pub total: AtomicU64,
    pub done: AtomicU64,
    /// Until the thread has finished, its temporary files removed.
    pub running: AtomicBool,
    /// Its turn has come: a job of a server first waits for those asked of that server before it.
    pub started: AtomicBool,
    pub stop: AtomicBool,
    left: Mutex<Left>,
}

/// Items a job could not bring (a link, a file the server refuses to give), while the rest arrived.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Left {
    pub count: u64,
    /// The first ones only.
    pub names: Vec<String>,
}

impl Work {
    pub fn stopping(&self) -> bool {
        self.stop.load(Relaxed)
    }

    pub fn add(&self, bytes: u64) {
        self.done.fetch_add(bytes, Relaxed);
    }

    /// One more item left out. The name comes from a server or an archive: it is only ever shown.
    pub fn leave_out(&self, name: &str) {
        let mut left = self.left.lock().unwrap_or_else(|e| e.into_inner());
        left.count += 1;
        if left.names.len() < 3 {
            let shown: String = name.chars().filter(|c| !c.is_control()).collect();
            left.names.push(if shown.chars().count() > 60 { shown.chars().take(59).chain(['…']).collect() } else { shown });
        }
    }

    pub fn left_out(&self) -> Left {
        self.left.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

/// What the thread of a job holds: the job runs until this is dropped.
pub struct Going(pub std::sync::Arc<Work>);

impl Going {
    /// The turn of this job has come.
    pub fn start(&self) {
        self.started.store(true, Relaxed);
    }
}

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
