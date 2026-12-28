//! What runs in the background (an archive, a transfer with a server, a rename): the label and the progress of the
//! status bar, the Cancel button, the questions a job asks on its way, and the question before the window closes on it.

use super::{
    App,
    sheet::{Sheet, SheetKind},
};
use crate::{
    shell::work::{Going, Work},
    ui::{Window, window::Hook},
};
use std::{
    collections::VecDeque,
    rc::Rc,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};
use windows::Win32::{Foundation::LRESULT, UI::WindowsAndMessaging::WM_CLOSE};

pub struct Run {
    id: u64,
    pub label: String,
    pub since: Instant,
    pub work: Arc<Work>,
    /// Long enough to be worth a Cancel button, and safe to stop anywhere.
    pub stoppable: bool,
}

#[derive(Default)]
pub struct Jobs {
    runs: Vec<Run>,
    next: u64,
    /// Questions of jobs that wait for the box on screen to close.
    waiting: VecDeque<Sheet>,
    /// The window closes as soon as nothing runs any more.
    closing: bool,
}

impl Jobs {
    /// The last job under way; the last one asked when they all wait for their turn.
    fn shown(&self) -> Option<usize> {
        self.runs.iter().rposition(|r| r.work.started.load(Ordering::Relaxed)).or(self.runs.len().checked_sub(1))
    }

    /// Tells the jobs that can be to stop. `waiting`: those that wait for their turn on a server too, whatever they are.
    fn stop(&self, waiting: bool) {
        for r in self.runs.iter().filter(|r| r.stoppable || waiting && !r.work.started.load(Ordering::Relaxed)) {
            r.work.stop.store(true, Ordering::Relaxed);
        }
    }
}

/// How long the window waits, closing, for its jobs to remove what they had half made.
const PATIENCE: Duration = Duration::from_secs(3);

impl App {
    /// A job begins: its number, to give to `end`, and what its thread holds until it has finished.
    pub(super) fn begin(&mut self, label: String, stoppable: bool) -> (u64, Going) {
        let (id, going) = self.queue(label, stoppable);
        going.start();
        (id, going)
    }

    /// The same for a job that waits for its turn (one server does one thing at a time): it says itself when it starts.
    pub(super) fn queue(&mut self, label: String, stoppable: bool) -> (u64, Going) {
        self.jobs.next += 1;
        let work = Arc::new(Work::default());
        work.running.store(true, Ordering::Relaxed);
        self.jobs.runs.push(Run { id: self.jobs.next, label, since: Instant::now(), work: work.clone(), stoppable });
        self.win.repaint();
        (self.jobs.next, Going(work))
    }

    pub(super) fn end(&mut self, id: u64) {
        self.jobs.runs.retain(|r| r.id != id);
        if self.jobs.closing && self.jobs.runs.is_empty() {
            self.win.close();
        }
        self.win.repaint();
    }

    /// The job the status bar shows, and that its Cancel button stops.
    pub fn busy(&self) -> Option<&Run> {
        self.jobs.shown().map(|i| &self.jobs.runs[i])
    }

    /// Cancel, in the status bar: stops the job it shows.
    pub(super) fn stop_shown(&mut self) {
        if let Some(r) = self.jobs.shown().map(|i| &mut self.jobs.runs[i]).filter(|r| r.stoppable) {
            r.work.stop.store(true, Ordering::Relaxed);
            r.label = self.s.stopping.to_string();
        }
        self.win.repaint();
    }

    /// Shows a question of a job, once no other box is open.
    pub(super) fn ask_in_turn(&mut self, kind: SheetKind) {
        self.jobs.waiting.push_back(Sheet { kind, error: None, reveal: false });
        self.next_question();
    }

    /// A box that cannot wait takes the place of a job's question: the question comes back after it.
    pub(super) fn set_question_aside(&mut self) {
        if matches!(self.sheet, Some(Sheet { kind: SheetKind::Taken { .. }, .. })) {
            self.jobs.waiting.extend(self.sheet.take());
        }
    }

    pub(super) fn next_question(&mut self) {
        if self.sheet.is_none()
            && !self.jobs.closing
            && let Some(sheet) = self.jobs.waiting.pop_front()
        {
            self.end_edit(true);
            self.sheet = Some(sheet);
            self.win.repaint();
        }
    }

    /// The window is asked to close. True: it stays for now, with a question, because work is under way.
    pub fn ask_close(&mut self) -> bool {
        let Some(run) = self.jobs.runs.iter().rev().find(|r| r.stoppable) else { return false };
        // (asked a second time while it stops: it closes)
        if self.jobs.closing {
            return false;
        }
        let label = run.label.clone();
        if !matches!(self.sheet, Some(Sheet { kind: SheetKind::Closing { .. }, .. })) {
            self.set_question_aside();
            self.end_edit(true);
            self.sheet = Some(Sheet { kind: SheetKind::Closing { label }, error: None, reveal: false });
        }
        if std::env::var_os("PLUME_FEX_NOACTIVATE").is_none() {
            self.win.bring_to_front();
        }
        self.win.repaint();
        true
    }

    /// "Stop and close": the window goes once what was half made is removed.
    pub(super) fn stop_and_close(&mut self) {
        self.jobs.closing = true;
        self.stop_all();
        // (a delete asked behind a transfer would connect to the server again, and ask for its password, to be done)
        self.jobs.stop(true);
        for r in &mut self.jobs.runs {
            r.label = self.s.stopping.to_string();
        }
        if self.jobs.runs.is_empty() {
            self.win.close();
        }
        self.win.repaint();
    }

    fn stop_all(&mut self) {
        // (a question without an answer: its job gives up)
        self.jobs.waiting.clear();
        self.jobs.stop(false);
    }

    /// The program ends, whatever the reason: every job stops and has a moment to remove what it had half made.
    pub(super) fn finish_jobs(&mut self) {
        self.stop_all();
        if matches!(self.sheet, Some(Sheet { kind: SheetKind::Taken { .. } | SheetKind::Secret { .. } | SheetKind::HostKey { .. }, .. })) {
            self.sheet = None;
        }
        let t0 = Instant::now();
        while t0.elapsed() < PATIENCE && self.jobs.runs.iter().any(|r| r.work.running.load(Ordering::Relaxed)) {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// What the window does with a message before the kit sees it: closing asks first while work is under way.
/// (a menu of Windows puts its own hook for the time it is open, then this one again)
pub fn watch_close(win: Window) {
    let hook: Hook = Rc::new(move |msg, _, _| {
        if msg != WM_CLOSE {
            return None;
        }
        let stay = win.with(|h, _| h.as_any().downcast_mut::<App>().is_some_and(App::ask_close)).unwrap_or(false);
        stay.then_some(LRESULT(0))
    });
    win.set_hook(Some(hook));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two transfers asked of one server: the bar shows the one under way and its Cancel stops that one, not the one that
    /// waits behind it.
    #[test]
    fn the_job_shown_is_the_one_under_way() {
        let run = |id: u64, started: bool| {
            let work = Arc::new(Work::default());
            work.started.store(started, Ordering::Relaxed);
            Run { id, label: String::new(), since: Instant::now(), work, stoppable: true }
        };
        let shown = |runs: Vec<Run>| {
            let jobs = Jobs { runs, ..Default::default() };
            jobs.shown().map(|i| jobs.runs[i].id)
        };
        assert_eq!(shown(vec![]), None);
        assert_eq!(shown(vec![run(1, true), run(2, false)]), Some(1));
        assert_eq!(shown(vec![run(1, true), run(2, false), run(3, true), run(4, false)]), Some(3), "an archive begun after them");
        assert_eq!(shown(vec![run(1, true), run(2, true)]), Some(2), "the last one, for work of this PC");
        assert_eq!(shown(vec![run(1, false), run(2, false)]), Some(2));
    }

    /// "Stop and close": a delete under way ends by itself, one that waits behind a transfer is given up.
    #[test]
    fn closing_gives_up_what_waits() {
        let run = |id: u64, started: bool, stoppable: bool| {
            let work = Arc::new(Work::default());
            work.started.store(started, Ordering::Relaxed);
            Run { id, label: String::new(), since: Instant::now(), work, stoppable }
        };
        let jobs = Jobs { runs: vec![run(1, true, true), run(2, true, false), run(3, false, true), run(4, false, false)], ..Default::default() };
        let stopped = || jobs.runs.iter().filter(|r| r.work.stopping()).map(|r| r.id).collect::<Vec<_>>();
        jobs.stop(false);
        assert_eq!(stopped(), [1, 3]);
        jobs.stop(true);
        assert_eq!(stopped(), [1, 3, 4]);
    }
}
