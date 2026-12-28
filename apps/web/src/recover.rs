//! After a bad end (crash, power cut, process ended): the tabs come back, and the person is told.
//!
//! `plume.open` exists while Plume Web runs and goes when it closes itself, or when Windows closes the session: found at
//! the start, the last run did not end well. It holds how many times in a row that happened soon after the start.
use super::*;
use std::sync::Mutex;

static MARK: Mutex<Option<PathBuf>> = Mutex::new(None);
/// The mark says "running well" (`settled`): written once.
static SETTLED: AtomicBool = AtomicBool::new(false);

fn falls_in(mark: Option<&str>) -> u32 {
    // (a mark that cannot be read is still a mark)
    mark.map_or(0, |s| s.trim().parse::<u32>().unwrap_or(0).saturating_add(1))
}

/// Plume Web starts: how many bad ends in a row there were just before (0: the last one was good). `again`: started by
/// a Plume Web that closed itself.
pub fn opened(dir: &std::path::Path, again: bool) -> u32 {
    let p = dir.join("plume.open");
    let mark = std::fs::read(&p).ok().map(|b| String::from_utf8_lossy(&b).into_owned());
    let n = if again { 0 } else { falls_in(mark.as_deref()) };
    let _ = std::fs::write(&p, n.to_string());
    *MARK.lock().unwrap() = Some(p);
    n
}

/// It has been running for a minute: the next bad end is the first of its series.
pub fn settled() {
    if let Some(p) = MARK.lock().unwrap().as_ref().filter(|_| !SETTLED.swap(true, Ordering::Relaxed)) {
        let _ = std::fs::write(p, "0");
    }
}

/// Everything is saved: the end is a good one.
pub fn closed() {
    if let Some(p) = MARK.lock().unwrap().as_ref() {
        let _ = std::fs::remove_file(p);
    }
}

impl App {
    /// At the start, the tabs of the last session being back (`restore`) or not: what to say about a bad end.
    pub fn recover(&mut self, falls: u32, restore: bool, saved: &Value) {
        let of = |v: &Value| v.as_array().cloned().unwrap_or_default();
        self.lost = of(&saved["lost"]); // offered last time, and not answered before another bad end
        if falls > 0 {
            self.clear_after_fall(saved);
            let rest: Vec<Value> = saved["windows"].as_array().into_iter().flatten().flat_map(|w| of(&w["session"])).collect();
            if restore {
                let n = self.tabs.len() + self.x.stash.iter().map(|s| s.1.len()).sum::<usize>() + rest.len();
                if n > 0 {
                    self.bar(json!({"k": if falls > 1 { "crash2" } else { "crash" }, "n": n}));
                }
            } else {
                self.lost.extend(of(&saved["session"]));
                self.lost.extend(rest);
            }
        }
        self.lost.dedup_by(|a, b| a["u"] == b["u"]);
        if !self.lost.is_empty() {
            self.bar(json!({"k": "lost", "n": self.lost.len()}));
        }
    }

    /// The buttons of the bars above the page.
    pub fn bar_act(&mut self, k: &str, act: &str) {
        self.bars.retain(|b| b["k"] != k);
        if k == "lost" {
            let l = std::mem::take(&mut self.lost);
            if act == "go" {
                // never among InPrivate tabs
                if self.private_win {
                    self.want_window.push(WinReq { url: None, private: false, tab: None, restore: l, active: 0, pos: None, space: 0 });
                } else {
                    let empty = (self.tabs.len() == 1 && self.tabs[0].url.is_empty()).then(|| self.tabs[0].id);
                    self.put_tabs(&l);
                    if let Some(i) = empty.and_then(|id| self.idx(id)).filter(|_| self.tabs.len() > 1) {
                        self.close_tab(i);
                    }
                }
            }
            self.save();
        }
        self.push_all();
    }

    /// Saves in a moment: tabs opened, closed or gone elsewhere, so that a bad end loses nothing of them.
    pub fn save_soon(&self) {
        if self.soon.replace(true) {
            return;
        }
        let p = self.proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(4));
            let _ = p.send_event(Ev::Do(Box::new(|app: &mut App| {
                if app.soon.replace(false) && !app.quit {
                    app.save();
                }
            })));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_ends_in_a_row_are_counted() {
        assert_eq!(falls_in(None), 0);
        assert_eq!(falls_in(Some("0")), 1, "it had been running well");
        assert_eq!(falls_in(Some("1")), 2, "and it fell again right after the start");
        assert_eq!(falls_in(Some("")), 1);
        let d = std::env::temp_dir().join(format!("plume-open-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!((opened(&d, false), opened(&d, false), opened(&d, false)), (0, 1, 2));
        settled();
        assert_eq!(opened(&d, false), 1);
        assert_eq!(opened(&d, true), 0, "a restart asked for is not a bad end");
        closed();
        assert!(!d.join("plume.open").exists());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
