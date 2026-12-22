//! Work done away from the window, a few jobs at a time, the newest first: what was asked last is what is looked at now.
//! Used twice: for the thumbnails, and (its own few workers) for the pictures decoded for the viewer.

use super::com_mta;
use std::sync::{Arc, Mutex, MutexGuard};

type Job = Box<dyn FnOnce() + Send>;

struct State<K> {
    /// Workers running now.
    busy: usize,
    /// The most there ever were at once (looked at by the tests).
    #[cfg_attr(not(any(test, feature = "test-hook")), allow(dead_code))]
    peak: usize,
    waiting: Vec<(K, Job)>,
}

/// Jobs named by `K`, so that those nobody waits for any more can be taken back.
pub struct Pool<K> {
    state: Arc<Mutex<State<K>>>,
    limit: usize,
}

fn lock<K>(s: &Mutex<State<K>>) -> MutexGuard<'_, State<K>> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

impl<K: Send + 'static> Pool<K> {
    /// Never more than `limit` jobs at once.
    pub fn new(limit: usize) -> Pool<K> {
        Pool { state: Arc::new(Mutex::new(State { busy: 0, peak: 0, waiting: Vec::new() })), limit: limit.max(1) }
    }

    pub fn run(&self, name: K, f: impl FnOnce() + Send + 'static) {
        let mut s = lock(&self.state);
        s.waiting.push((name, Box::new(f)));
        if s.busy >= self.limit {
            return;
        }
        s.busy += 1;
        s.peak = s.peak.max(s.busy);
        drop(s);
        let state = self.state.clone();
        std::thread::spawn(move || {
            com_mta();
            loop {
                // (taking a job and giving up the worker's place are one step: a job given at that very moment is seen)
                let job = {
                    let mut s = lock(&state);
                    let job = s.waiting.pop();
                    if job.is_none() {
                        s.busy -= 1;
                    }
                    job
                };
                match job {
                    Some((_, j)) => j(),
                    None => return,
                }
            }
        });
    }

    /// Takes back the jobs not started yet that `keep` does not want; gives their names.
    pub fn keep(&self, keep: impl Fn(&K) -> bool) -> Vec<K> {
        let mut s = lock(&self.state);
        let (stay, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut s.waiting).into_iter().partition(|(k, _)| keep(k));
        s.waiting = stay;
        gone.into_iter().map(|(k, _)| k).collect()
    }

    #[cfg(any(test, feature = "test-hook"))]
    pub fn peak(&self) -> usize {
        lock(&self.state).peak
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::{
            atomic::{AtomicUsize, Ordering},
            mpsc,
        },
        time::Duration,
    };

    /// Fifty steps in the viewer: never more pictures decoded at once than the limit, the last one asked before the
    /// others that wait, and those passed by never decoded at all.
    #[test]
    fn fifty_steps_never_decode_more_than_a_few_at_once() {
        let pool: Pool<usize> = Pool::new(3);
        let (now, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (tx, rx) = mpsc::channel();
        let mut dropped = vec![];
        for step in 0..50usize {
            dropped.extend(pool.keep(|k| k.abs_diff(step) <= 1));
            let (now, most, tx) = (now.clone(), most.clone(), tx.clone());
            pool.run(step, move || {
                most.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(30));
                now.fetch_sub(1, Ordering::SeqCst);
                let _ = tx.send(step);
            });
        }
        drop(tx);
        let done: Vec<usize> = std::iter::from_fn(|| rx.recv_timeout(Duration::from_secs(20)).ok()).collect();
        assert!(most.load(Ordering::SeqCst) <= 3 && pool.peak() <= 3, "{} at once", most.load(Ordering::SeqCst));
        assert!(done.contains(&49), "the picture on screen is decoded: {done:?}");
        assert_eq!(done.len() + dropped.len(), 50, "each one is either decoded or taken back: {done:?} {dropped:?}");
        assert!(dropped.len() >= 40, "those passed by are not decoded: {done:?}");
    }

    #[test]
    fn no_job_is_ever_left_waiting() {
        let pool: Pool<()> = Pool::new(2);
        for _ in 0..400 {
            let (tx, rx) = mpsc::channel();
            pool.run((), move || {
                let _ = tx.send(());
            });
            rx.recv_timeout(Duration::from_secs(10)).expect("done");
        }
    }
}
