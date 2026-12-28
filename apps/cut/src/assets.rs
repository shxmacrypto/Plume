//! What the window draws of each media of the project: its thumbnail and filmstrip, the outline of its sound. FFmpeg reads
//! the whole file for them, so two files at a time and the others wait, however many the project has.
//!
//! Two steps for each media: `Look` finds out how its file is to be read (`source::look`, short; the preview needs it
//! too), then `Draw` makes the pictures and the outline. What is left to look at goes before what is left to draw.

use crate::{
    ffmpeg::Ctl,
    model::Media,
    source::{self, Source},
};
use std::{
    collections::VecDeque,
    sync::{Arc, Condvar, Mutex, MutexGuard},
};

const WORKERS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Look,
    Draw,
}

#[derive(Clone)]
pub struct Job {
    pub media: Media,
    /// `App::generation` when it was asked.
    pub born: u64,
    /// What was known of its file then.
    pub known: Option<Source>,
}

#[derive(Default)]
struct Queue {
    look: VecDeque<Job>,
    draw: VecDeque<Job>,
    running: Vec<(u64, Arc<Ctl>)>,
    closed: bool,
}

impl Queue {
    /// Nothing more for the media that `gone` says: what waits is dropped, what runs is stopped.
    fn drop_jobs(&mut self, gone: impl Fn(u64) -> bool) {
        self.look.retain(|j| !gone(j.media.id));
        self.draw.retain(|j| !gone(j.media.id));
        for (_, ctl) in self.running.iter().filter(|(id, _)| gone(*id)) {
            ctl.cancel();
        }
    }
}

pub struct Assets {
    queue: Arc<(Mutex<Queue>, Condvar)>,
}

impl Assets {
    /// `work` does one step of a job, on a worker thread; when its `Ctl` is cancelled nobody waits for the result.
    pub fn new(work: impl Fn(Step, &Job, &Ctl) + Send + Sync + 'static) -> Assets {
        let queue: Arc<(Mutex<Queue>, Condvar)> = Arc::default();
        let work = Arc::new(work);
        for _ in 0..WORKERS {
            let (queue, work) = (queue.clone(), work.clone());
            std::thread::spawn(move || {
                let mut g = lock(&queue.0);
                loop {
                    if g.closed {
                        return;
                    }
                    let next = g.look.pop_front().map(|j| (Step::Look, j)).or_else(|| g.draw.pop_front().map(|j| (Step::Draw, j)));
                    let Some((step, job)) = next else {
                        g = queue.1.wait(g).unwrap_or_else(|e| e.into_inner());
                        continue;
                    };
                    let ctl = Arc::new(Ctl::default());
                    g.running.push((job.media.id, ctl.clone()));
                    drop(g);
                    work(step, &job, &ctl);
                    g = lock(&queue.0);
                    g.running.retain(|(_, c)| !Arc::ptr_eq(c, &ctl));
                    if step == Step::Look && !ctl.cancelled() {
                        g.draw.push_back(job);
                        queue.1.notify_one();
                    }
                }
            });
        }
        Assets { queue }
    }

    /// Asks for the pictures of a media, in place of what was asked for it before.
    pub fn ask(&self, media: &Media, born: u64) {
        let job = Job { media: media.clone(), born, known: source::of(&media.path) };
        let mut g = lock(&self.queue.0);
        g.drop_jobs(|id| id == media.id);
        g.look.push_back(job);
        self.queue.1.notify_one();
    }

    /// The project is left: nothing of it is made any more.
    pub fn clear(&self) {
        lock(&self.queue.0).drop_jobs(|_| true);
    }
}

impl Drop for Assets {
    fn drop(&mut self) {
        let mut g = lock(&self.queue.0);
        g.drop_jobs(|_| true);
        g.closed = true;
        self.queue.1.notify_all();
    }
}

fn lock(m: &Mutex<Queue>) -> MutexGuard<'_, Queue> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::atomic::{AtomicUsize, Ordering},
        time::{Duration, Instant},
    };

    fn media(id: u64) -> Media {
        Media { id, path: format!(r"C:\m\{id}.mp4").into(), ..Media::default() }
    }

    fn until(what: &str, ok: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !ok() {
            assert!(Instant::now() < end, "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Many files: never more than two at once, all of them come, each looked at before it is drawn, and all looked at
    /// before the drawing holds the preview up.
    #[test]
    fn two_files_at_a_time() {
        let (now, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let done: Arc<Mutex<Vec<(Step, u64)>>> = Arc::default();
        let (n, m, d) = (now.clone(), most.clone(), done.clone());
        let a = Assets::new(move |step, job, _| {
            m.fetch_max(n.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(3));
            assert_eq!(job.born, 7);
            d.lock().unwrap().push((step, job.media.id));
            n.fetch_sub(1, Ordering::SeqCst);
        });
        for id in 1..=30 {
            a.ask(&media(id), 7);
        }
        until("all are drawn", || done.lock().unwrap().iter().filter(|d| d.0 == Step::Draw).count() == 30);
        let done = done.lock().unwrap().clone();
        assert_eq!((most.load(Ordering::SeqCst), done.len()), (2, 60));
        let at = |step, id| done.iter().position(|d| *d == (step, id)).unwrap();
        assert!((1..=30).all(|id| at(Step::Look, id) < at(Step::Draw, id)));
        let (last_look, first_draw) = (done.iter().rposition(|d| d.0 == Step::Look).unwrap(), done.iter().position(|d| d.0 == Step::Draw).unwrap());
        assert!(last_look <= first_draw + 1, "{last_look} {first_draw}");
    }

    /// Another project, or the same media read again: what waits never runs, what runs is stopped, and what is asked next
    /// comes.
    #[test]
    fn a_project_that_is_left_asks_for_nothing_more() {
        let done: Arc<Mutex<Vec<(Step, u64, u64)>>> = Arc::default();
        let d = done.clone();
        let a = Assets::new(move |step, job, ctl| {
            d.lock().unwrap().push((step, job.media.id, job.born));
            // the first ones last until they are stopped
            let end = Instant::now() + Duration::from_secs(20);
            while job.born == 1 && !ctl.cancelled() {
                assert!(Instant::now() < end, "nobody stopped it");
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        for id in 1..=10 {
            a.ask(&media(id), 1);
        }
        until("two are under way", || done.lock().unwrap().len() == 2);
        a.clear();
        a.ask(&media(1), 2);
        a.ask(&media(20), 2);
        until("the new ones come", || done.lock().unwrap().iter().filter(|d| d.0 == Step::Draw).count() == 2);
        let mut all = done.lock().unwrap().clone();
        all.retain(|d| d.2 == 1);
        assert!(all.len() == 2 && all.iter().all(|d| d.0 == Step::Look), "{all:?}");
        // one media again: only its own is replaced
        done.lock().unwrap().clear();
        a.ask(&media(3), 1);
        a.ask(&media(4), 1);
        until("both are under way", || done.lock().unwrap().len() == 2);
        a.ask(&media(3), 3);
        until("read again", || done.lock().unwrap().contains(&(Step::Draw, 3, 3)));
        assert!(!done.lock().unwrap().iter().any(|d| d.0 == Step::Draw && d.2 == 1), "the other one is still under way");
        drop(a);
    }
}
