//! The sampling thread: every interval it reads the processes and the PC, turns totals into rates, groups the
//! processes into programs, loads the icons of new programs, and sends the result to the window.
//! While the window is minimized it reads only the few numbers of the whole PC (the graphs keep going).

use crate::{
    model::{self, Group, Proc, Sys},
    pdh, services, sys,
};
use plume_ui::Sender;
use std::{
    collections::{HashMap, HashSet},
    hash::{Hash, Hasher},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

pub struct Sample {
    pub sys: Sys,
    /// None while the window is minimized (the list is not read).
    pub groups: Option<Vec<Group>>,
    /// New icons: (key, width, height, premultiplied BGRA).
    pub icons: Vec<(u64, u32, u32, Vec<u8>)>,
    /// The processes have their rates: they were read a first time before this one.
    pub rates: bool,
    /// The very first reading: the numbers that need two (processor, disks, network, graphics) say nothing yet.
    pub first: bool,
    /// How long reading took, in microseconds (for the test socket).
    pub took_us: u64,
}

/// What the window tells the thread.
pub struct Control {
    /// Milliseconds between samples; 0: paused.
    pub interval: AtomicU32,
    pub visible: AtomicBool,
    wake: mpsc::Sender<()>,
}

impl Control {
    /// Reads again now (after ending a task, a new interval, the window coming back).
    pub fn wake(&self) {
        let _ = self.wake.send(());
    }
}

pub fn icon_key(path: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    path.to_lowercase().hash(&mut h);
    h.finish() | 1 << 63
}

/// How soon the rates come after a reading that has none (the first one, or the window coming back).
const SETTLE: Duration = Duration::from_millis(500);

/// The wait before the next reading: `ms` between two (0: paused, only a wake-up reads again), less the time this one took
/// (`spent`). `settle`: this one had no rates, the next one gives them, even when paused.
fn wait(ms: u32, spent: Duration, settle: bool) -> Duration {
    let normal = if ms == 0 { Duration::from_secs(3600) } else { Duration::from_millis(ms as u64).saturating_sub(spent) };
    if settle { normal.min(SETTLE) } else { normal }
}

/// Work for the window's thread, made from a sample.
pub type Deliver = Box<dyn FnOnce(&mut dyn plume_ui::Handler, &mut plume_ui::Cx) + Send>;
/// An icon: width, height, premultiplied BGRA pixels.
pub type Pixels = (u32, u32, Vec<u8>);

pub fn start(sender: Sender, interval_ms: u32, deliver: fn(Sample) -> Deliver) -> Arc<Control> {
    let (tx, rx) = mpsc::channel();
    let ctl = Arc::new(Control { interval: AtomicU32::new(interval_ms), visible: AtomicBool::new(true), wake: tx });
    let c = ctl.clone();
    std::thread::Builder::new()
        .name("sampler".into())
        .spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
            }
            let mut s = Sampler::new();
            let mut settling = false;
            loop {
                let t = Instant::now();
                let visible = c.visible.load(Ordering::Relaxed);
                let mut sample = s.sample(visible);
                sample.took_us = t.elapsed().as_micros() as u64;
                // (once: a list Windows doesn't give would otherwise be asked for again and again)
                settling = visible && !sample.rates && !settling;
                let f = deliver(sample);
                if !sender.send(move |h, cx| f(h, cx)) {
                    return;
                }
                let ms = c.interval.load(Ordering::Relaxed);
                match rx.recv_timeout(wait(ms, t.elapsed(), settling)) {
                    Ok(()) => {
                        // several wake-ups at once count as one
                        while rx.try_recv().is_ok() {}
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
            }
        })
        .expect("sampling thread");
    ctl
}

struct Prev {
    busy: i64,
    read: u64,
    write: u64,
}

struct Sampler {
    buf: Vec<u8>,
    ncpu: u32,
    cpu_name: String,
    gpu_name: String,
    gpu_mem: u64,
    last: Option<Instant>,
    last_wall: i64,
    sys_times: (u64, u64, u64),
    own_busy: i64,
    net: Vec<(u64, u64, u64)>,
    prev: HashMap<(u32, i64), Prev>,
    paths: HashMap<(u32, i64), Option<String>>,
    names: HashMap<String, Option<(String, String)>>,
    icons: HashSet<String>,
    impact: HashMap<String, f32>,
    gpu_q: Option<pdh::Query>,
    disk_q: Option<pdh::Query>,
    pdh_buf: Vec<u8>,
    items: Vec<(String, f64)>,
    windows: sys::Windows,
    /// The services by process, and when they were read (every few seconds: they rarely change).
    services: (Option<Instant>, HashMap<u32, Vec<String>>),
    /// Free and total bytes of each disk's drives, read twice a minute.
    space: (Option<Instant>, HashMap<String, (u64, u64)>),
}

impl Sampler {
    fn new() -> Sampler {
        let (gpu_name, gpu_mem) = sys::gpu_info();
        let gpu_q = pdh::Query::new(&[r"\GPU Engine(*)\Utilization Percentage"]).filter(|q| q.has(0));
        let disk_q = pdh::Query::new(&[r"\PhysicalDisk(*)\Disk Read Bytes/sec", r"\PhysicalDisk(*)\Disk Write Bytes/sec", r"\PhysicalDisk(*)\% Idle Time"]);
        Sampler {
            buf: Vec::new(),
            ncpu: sys::ncpu(),
            cpu_name: sys::cpu_name(),
            gpu_name,
            gpu_mem,
            last: None,
            last_wall: 0,
            sys_times: sys::system_times(),
            own_busy: 0,
            net: sys::net_counters(),
            prev: HashMap::new(),
            paths: HashMap::new(),
            names: HashMap::new(),
            icons: HashSet::new(),
            impact: HashMap::new(),
            gpu_q,
            disk_q,
            pdh_buf: Vec::new(),
            items: Vec::new(),
            windows: sys::Windows::new(),
            services: Default::default(),
            space: Default::default(),
        }
    }

    fn sample(&mut self, visible: bool) -> Sample {
        let now = Instant::now();
        let wall = sys::now_100ns();
        let first = self.last.is_none();
        let dt = self.last.map(|l| now.duration_since(l).as_secs_f64()).unwrap_or(0.0);
        let dwall = if self.last_wall > 0 { wall - self.last_wall } else { 0 };
        self.last = Some(now);
        self.last_wall = wall;

        let mut out = Sys { ncpu: self.ncpu, cpu_name: self.cpu_name.clone(), gpu_name: self.gpu_name.clone(), gpu_mem: self.gpu_mem, ..Default::default() };
        // the whole PC
        let t = sys::system_times();
        let o = self.sys_times;
        if !first {
            out.cpu = model::system_cpu((o.0, t.0), (o.1, t.1), (o.2, t.2));
        }
        self.sys_times = t;
        let m = sys::memory();
        (out.mem_used, out.mem_total, out.commit, out.commit_limit, out.cached) = (m.used, m.total, m.commit, m.commit_limit, m.cached);
        out.uptime_s = sys::uptime_s();
        let net = sys::net_counters();
        if dt > 0.0 {
            let (rx, tx) = model::net_delta(&self.net, &net);
            out.net_in = rx as f64 / dt;
            out.net_out = tx as f64 / dt;
        }
        self.net = net;
        if let Some(q) = &self.disk_q {
            q.collect();
            let mut lists: [Vec<(String, f64)>; 3] = Default::default();
            for (i, l) in lists.iter_mut().enumerate() {
                q.array(i, &mut self.pdh_buf, l);
            }
            out.disks = model::disks(&lists[0], &lists[1], &lists[2]);
            let old = self.space.0.is_none_or(|t| t.elapsed() > Duration::from_secs(30));
            if old || out.disks.iter().any(|d| !self.space.1.contains_key(&d.name)) {
                let room = |d: &model::Disk| {
                    let each = d.name.split(' ').filter(|n| n.ends_with(':')).filter_map(sys::free_space);
                    each.fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
                };
                self.space = (Some(Instant::now()), out.disks.iter().map(|d| (d.name.clone(), room(d))).collect());
            }
            for d in &mut out.disks {
                (d.free, d.total) = self.space.1.get(&d.name).copied().unwrap_or_default();
                out.disk_read += d.read;
                out.disk_write += d.write;
                out.disk_active = out.disk_active.max(d.active);
            }
        }
        let own = own_busy();
        if dwall > 0 {
            out.own_cpu = model::cpu_percent(self.own_busy, own, dwall, self.ncpu);
        }
        self.own_busy = own;

        // graphics: every engine of every process
        let mut gpu_pid = HashMap::new();
        if let Some(q) = &self.gpu_q {
            out.has_gpu = true;
            if visible {
                q.collect();
                q.array(0, &mut self.pdh_buf, &mut self.items);
                let (per, total) = pdh::gpu_split(&self.items);
                gpu_pid = per;
                out.gpu = total;
                out.gpu_read = true;
            }
        }

        if !visible {
            // nothing per process: the next visible sample starts the rates again
            self.prev.clear();
            return Sample { sys: out, groups: None, icons: Vec::new(), rates: false, first, took_us: 0 };
        }

        let rates = !self.prev.is_empty() && dwall > 0;
        let raw = sys::processes(&mut self.buf);
        let windows = self.windows.read();
        if self.services.0.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
            self.services = (Some(Instant::now()), services::running());
        }
        let mut procs = Vec::with_capacity(raw.len());
        let mut seen = HashSet::with_capacity(raw.len());
        for r in raw {
            let id = (r.pid, r.create);
            seen.insert(id);
            out.threads += r.threads;
            out.handles += r.handles;
            let (cpu, read, write) = match self.prev.get(&id) {
                Some(p) if dwall > 0 => (
                    model::cpu_percent(p.busy, r.busy, dwall, self.ncpu),
                    r.read.saturating_sub(p.read) as f64 / dt.max(0.001),
                    r.write.saturating_sub(p.write) as f64 / dt.max(0.001),
                ),
                _ => (0.0, 0.0, 0.0),
            };
            self.prev.insert(id, Prev { busy: r.busy, read: r.read, write: r.write });
            let path = self.paths.entry(id).or_insert_with(|| sys::image_path(r.pid)).clone();
            procs.push(Proc {
                pid: r.pid,
                ppid: r.ppid,
                name: r.name,
                path,
                create: r.create,
                session: r.session,
                threads: r.threads,
                handles: r.handles,
                cpu,
                mem: r.mem,
                read,
                write,
                gpu: gpu_pid.get(&r.pid).copied().unwrap_or(0.0),
                windowed: windows.contains_key(&r.pid),
                hung: windows.get(&r.pid).copied().unwrap_or(false),
                services: self.services.1.get(&r.pid).cloned().unwrap_or_default(),
            });
        }
        out.procs = procs.len() as u32;
        self.prev.retain(|k, _| seen.contains(k));
        self.paths.retain(|k, _| seen.contains(k));

        let names = &mut self.names;
        let mut groups = model::group(procs, &mut |path| names.entry(path.to_lowercase()).or_insert_with(|| sys::file_info(path)).clone());
        // battery impact: smoothed over about twenty seconds
        let k = (dt / 20.0).clamp(0.05, 1.0) as f32;
        let mut keep = HashSet::new();
        for g in &mut groups {
            keep.insert(g.key.clone());
            if !rates {
                // (nothing to judge by yet: what is known of it stays)
                g.impact = self.impact.get(&g.key).copied().unwrap_or(0.0);
                continue;
            }
            let score = model::impact_score(g.cpu, g.gpu, g.disk());
            let e = self.impact.entry(g.key.clone()).or_insert(score);
            *e += (score - *e) * k;
            g.impact = *e;
        }
        self.impact.retain(|k, _| keep.contains(k));

        // icons of programs seen for the first time (a few per sample, so the first one stays quick)
        let mut icons = Vec::new();
        for g in &groups {
            let Some(path) = &g.path else { continue };
            if icons.len() >= 24 || self.icons.contains(&g.key) {
                continue;
            }
            self.icons.insert(g.key.clone());
            if let Some((w, h, px)) = sys::icon_pixels(path) {
                icons.push((icon_key(path), w, h, px));
            }
        }
        Sample { sys: out, groups: Some(groups), icons, rates, first, took_us: 0 }
    }
}

/// This process's user + kernel time, 100 ns.
fn own_busy() -> i64 {
    use windows::Win32::{
        Foundation::FILETIME,
        System::Threading::{GetCurrentProcess, GetProcessTimes},
    };
    let (mut a, mut b, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe {
        let _ = GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut k, &mut u);
    }
    let v = |f: FILETIME| ((f.dwHighDateTime as i64) << 32) | f.dwLowDateTime as i64;
    v(k) + v(u)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_long_until_the_next_reading() {
        let ms = Duration::from_millis;
        assert_eq!(wait(1000, ms(100), false), ms(900));
        assert_eq!(wait(500, ms(700), false), ms(0), "a slow reading is not waited for twice");
        assert_eq!(wait(0, ms(100), false), Duration::from_secs(3600), "paused");
        // a reading without rates: the next one comes soon, paused or not
        assert_eq!(wait(0, ms(100), true), ms(500));
        assert_eq!(wait(2000, ms(100), true), ms(500));
        assert_eq!(wait(500, ms(100), true), ms(400));
    }

    /// Reads this PC (nothing is changed): what a reading says of itself.
    #[test]
    fn a_reading_says_what_it_knows() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        }
        let mut s = Sampler::new();
        let mut read = |visible| {
            std::thread::sleep(Duration::from_millis(20));
            let r = s.sample(visible);
            assert_eq!(r.sys.gpu_read, visible && r.sys.has_gpu);
            (r.first, r.rates, r.sys.cpu, r.groups.is_some())
        };
        assert_eq!(read(true), (true, false, 0.0, true), "the first one: a list, no rates");
        let r = read(true);
        assert!(!r.0 && r.1);
        let r = read(false);
        assert!(!r.0 && !r.1 && !r.3, "minimized: the whole PC only");
        let r = read(true);
        assert!(!r.0 && !r.1, "the window comes back: the rates start again");
        assert!(read(true).1);
    }
}
