//! Measures the capture without any window: `plume-replay --bench <seconds> [fake|fake:<w>x<h>|screen|window:<handle>] [file.mp4] [fps] [tall] [sharp]`.

use crate::engine::{self, Engine, Want, grab::Target, sound};
use std::sync::atomic::Ordering::Relaxed;
use windows::Win32::{
    Foundation::FILETIME,
    System::{
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX},
        Threading::{GetCurrentProcess, GetProcessTimes},
    },
};

fn cpu() -> f64 {
    let mut t = [FILETIME::default(); 4];
    let [a, b, c, d] = &mut t;
    unsafe {
        let _ = GetProcessTimes(GetCurrentProcess(), a, b, c, d);
    }
    let of = |f: FILETIME| ((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) as f64 / 1e7;
    of(t[2]) + of(t[3])
}

/// What the Task Manager shows: the memory of this program alone that is really in the PC's memory.
fn resident() -> f64 {
    use windows::Win32::System::ProcessStatus::PROCESS_MEMORY_COUNTERS_EX2;
    let mut m = PROCESS_MEMORY_COUNTERS_EX2 { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32, ..Default::default() };
    unsafe {
        let _ = GetProcessMemoryInfo(GetCurrentProcess(), &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS, m.cb);
    }
    m.PrivateWorkingSetSize as f64 / 1e6
}

/// Where the memory goes, step by step: `--memory [w] [h]`.
fn steps(w: u32, h: u32) {
    use crate::engine::{card::Card, convert::Convert, encode::Encoder, mf};
    use windows::Win32::Graphics::Gdi::HMONITOR;
    let say = |what: &str| println!("{what:<34} {:>6.0} MB asked for, {:>6.0} MB in memory", memory(), resident());
    say("the program");
    let _s = mf::Session::start().unwrap();
    say("Media Foundation");
    let card = Card::of(HMONITOR(engine::main_screen() as _)).unwrap();
    say("the card");
    let m = mf::manager(&card.unknown().unwrap()).unwrap();
    let v = mf::Video { w, h, fps: 60, bits: engine::encode::bits(w, h, 60, "normal"), wide: 1.0 };
    let c = Convert::new(&card, &v, &m, None).unwrap();
    say("the pictures given to the encoder");
    let e = Encoder::open(&card, &v, &m, Box::new(|_, _, _| {})).unwrap();
    say("the encoder");
    std::thread::sleep(std::time::Duration::from_millis(500));
    say("half a second later");
    drop(e);
    say("without the encoder");
    drop(c);
    say("without the pictures");
    drop(m);
    drop(card);
    say("without the card");
}

/// What the program used until now, over `secs` seconds.
pub fn cost(secs: f64) {
    let mut m = PROCESS_MEMORY_COUNTERS::default();
    unsafe {
        let _ = GetProcessMemoryInfo(GetCurrentProcess(), &mut m, size_of_val(&m) as u32);
    }
    println!("processor {:.2} s ({:.0} % of one core), at most {:.0} MB in memory", cpu(), cpu() / secs * 100.0, m.PeakWorkingSetSize as f64 / 1e6);
    // (those that are over are no longer counted)
    for (_, name, t) in threads().into_iter().filter(|t| t.2 > 0.1) {
        println!("   {name:<12} {t:.2} s");
    }
}

fn memory() -> f64 {
    let mut m = PROCESS_MEMORY_COUNTERS_EX { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
    unsafe {
        let _ = GetProcessMemoryInfo(GetCurrentProcess(), &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS, m.cb);
    }
    m.PrivateUsage as f64 / 1e6
}

/// The processor time of each thread, by name.
fn threads() -> Vec<(u32, String, f64)> {
    use windows::Win32::{
        Foundation::CloseHandle,
        System::{
            Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next},
            Threading::{GetThreadDescription, GetThreadTimes, OpenThread, THREAD_QUERY_LIMITED_INFORMATION},
        },
    };
    let mut out = vec![];
    unsafe {
        let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) else { return out };
        let mut e = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..Default::default() };
        let mut ok = Thread32First(s, &mut e).is_ok();
        while ok {
            if e.th32OwnerProcessID == std::process::id()
                && let Ok(h) = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, false, e.th32ThreadID)
            {
                let name = GetThreadDescription(h).ok().and_then(|n| n.to_string().ok()).unwrap_or_default();
                let mut t = [FILETIME::default(); 4];
                let [a, b, c, d] = &mut t;
                let _ = GetThreadTimes(h, a, b, c, d);
                let of = |f: FILETIME| ((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) as f64 / 1e7;
                out.push((e.th32ThreadID, name, of(t[2]) + of(t[3])));
                let _ = CloseHandle(h);
            }
            ok = Thread32Next(s, &mut e).is_ok();
        }
        let _ = CloseHandle(s);
    }
    out
}

/// The last libraries Windows took out of this program's memory: name, place, size.
fn taken_out() -> Vec<(String, usize, usize)> {
    // (RTL_UNLOAD_EVENT_TRACE, as Windows documents it)
    #[repr(C)]
    struct Unloaded {
        base: usize,
        size: usize,
        number: u32,
        date: u32,
        sum: u32,
        name: [u16; 32],
        version: [u32; 2],
    }
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn RtlGetUnloadEventTraceEx(size: *mut *const u32, count: *mut *const u32, all: *mut *const *const std::ffi::c_void);
    }
    let (mut size, mut count, mut all) = (std::ptr::null(), std::ptr::null(), std::ptr::null());
    unsafe {
        RtlGetUnloadEventTraceEx(&mut size, &mut count, &mut all);
        if size.is_null() || count.is_null() || all.is_null() || (*all).is_null() {
            return vec![];
        }
        (0..*count as usize)
            .map(|i| &*((*all as *const u8).add(i * *size as usize) as *const Unloaded))
            .filter(|u| u.base != 0)
            .map(|u| (String::from_utf16_lossy(&u.name).split('\0').next().unwrap_or("").to_string(), u.base, u.size))
            .collect()
    }
}

/// A crash of a test build tells where it was: in which part of Windows or of ours, and who called it.
pub fn tell_crashes() {
    use std::ffi::c_void;
    use windows::Win32::{
        Foundation::HMODULE,
        System::{
            LibraryLoader::{GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW, GetModuleHandleExW},
            Threading::GetCurrentThreadId,
        },
    };
    // (EXCEPTION_RECORD and EXCEPTION_POINTERS, as Windows documents them)
    #[repr(C)]
    struct Record {
        code: u32,
        flags: u32,
        next: *mut Record,
        at: usize,
        count: u32,
        about: [usize; 15],
    }
    #[repr(C)]
    struct Pointers {
        record: *mut Record,
        context: *mut c_void,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AddVectoredExceptionHandler(first: u32, f: unsafe extern "system" fn(*mut Pointers) -> i32) -> *mut c_void;
        fn RtlCaptureStackBackTrace(skip: u32, most: u32, at: *mut usize, hash: *mut u32) -> u16;
    }
    fn place(at: usize) -> String {
        let (mut m, mut name) = (HMODULE::default(), [0u16; 260]);
        let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
        unsafe {
            if GetModuleHandleExW(flags, windows::core::PCWSTR(at as _), &mut m).is_ok() {
                let n = GetModuleFileNameW(Some(m), &mut name) as usize;
                let name = String::from_utf16_lossy(&name[..n]);
                return format!("{}+{:x}", name.rsplit('\\').next().unwrap_or(""), at - m.0 as usize);
            }
        }
        match taken_out().iter().find(|(_, base, size)| at >= *base && at < base + size) {
            Some((name, base, _)) => format!("{name} (taken out)+{:x}", at - base),
            None => format!("{at:x}"),
        }
    }
    unsafe extern "system" fn told(p: *mut Pointers) -> i32 {
        unsafe {
            let r = &*(*p).record;
            // (EXCEPTION_ACCESS_VIOLATION)
            if r.code == 0xC000_0005 {
                let mut at = [0usize; 40];
                let n = RtlCaptureStackBackTrace(0, 40, at.as_mut_ptr(), std::ptr::null_mut()) as usize;
                let all: Vec<String> = at[..n].iter().map(|a| place(*a)).collect();
                eprintln!("CRASH in {} (thread {}), at {:x} of memory: {}", place(r.at), GetCurrentThreadId(), r.about[1], all.join(" < "));
            }
            0
        }
    }
    unsafe { AddVectoredExceptionHandler(1, told) };
}

/// Many games one after the other in the same program, each one closing its window while it is captured: does anything
/// crash, hang or stay behind? `--many <games> [seconds each]`
fn many(n: u32, secs: f64) {
    use std::io::BufRead;
    use windows::Win32::System::Threading::GetProcessHandleCount;
    let me = std::env::current_exe().unwrap();
    let begun = std::time::Instant::now();
    for i in 1..=n {
        let mut game = std::process::Command::new(&me).args(["--game", &secs.to_string(), "1280", "720"]).stdout(std::process::Stdio::piped()).spawn().unwrap();
        let mut said = String::new();
        let mut out = std::io::BufReader::new(game.stdout.take().unwrap());
        let _ = out.read_line(&mut said);
        let hwnd = said.split_whitespace().nth(1).and_then(|h| h.parse().ok()).unwrap_or(0);
        let w = Want {
            target: Target::Window(hwnd),
            fps: 60,
            tall: 0,
            stretch: false,
            sharp: "best".into(),
            keep: 30,
            pointer: false,
            sound: sound::Want { pc: sound::Pc::All, mic: Some(String::new()), mic_gain: 1.0, apart: true },
            names: ["Everything".into(), "Microphone".into()],
        };
        let e = Engine::start(w, None, |_| {});
        let t = std::time::Instant::now();
        while e.alive() && t.elapsed().as_secs() < 150 {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let (kept, ended) = (e.count().kept.load(Relaxed), e.alive());
        // (soon after, or a little later)
        std::thread::sleep(std::time::Duration::from_millis((i % 5) as u64 * 60));
        drop(e);
        let mut handles = 0;
        let _ = unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut handles) };
        println!(
            "{i} at {:.1} s: {kept} pictures, {:.1} s{}, then {:.0} MB asked for, {:.0} MB in memory, {handles} handles, {} threads",
            begun.elapsed().as_secs_f64(),
            t.elapsed().as_secs_f64(),
            if ended { ", STILL THERE" } else { "" },
            memory(),
            resident(),
            threads().len()
        );
        let _ = game.wait();
    }
    // (none of Windows' capture nor encoders may be there, only parts of the graphics driver: see `sys::keep_parts`)
    println!("taken out of memory: {:?}", taken_out().into_iter().map(|t| t.0).collect::<Vec<_>>());
}

/// The encoders and decoders the drivers of this PC brought, and the decoder a clip gets, with and without theirs:
/// `--codecs [clip.mp4]`.
fn codecs(clip: Option<&String>) -> windows::core::Result<()> {
    use crate::engine::{card::Card, encode, mf};
    use windows::{
        Win32::{Graphics::Gdi::HMONITOR, Media::MediaFoundation::*},
        core::{GUID, Interface},
    };
    let _s = mf::Session::start()?;
    let card = Card::of(HMONITOR(engine::main_screen() as _))?;
    println!("the card of the main screen: {:04X} {:04X}", card.vendor, card.device);
    let kinds = [((MFMediaType_Video, MFVideoFormat_NV12), (MFMediaType_Video, MFVideoFormat_H264)); 2];
    for (what, category, (a, b)) in [("encoder", MFT_CATEGORY_VIDEO_ENCODER, kinds[0]), ("decoder", MFT_CATEGORY_VIDEO_DECODER, (kinds[1].1, kinds[1].0))] {
        for at in mf::find(category, MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER, a, b) {
            let at: IMFAttributes = at.cast()?;
            let said = |k| mf::text(&at, k).unwrap_or_default();
            println!("{what}: {} | {} | {}", said(&MFT_FRIENDLY_NAME_Attribute), said(&MFT_ENUM_HARDWARE_VENDOR_ID_Attribute), said(&encode::BY));
        }
    }
    let Some(clip) = clip else { return Ok(()) };
    let m = mf::manager(&card.unknown()?)?;
    for (theirs, _) in [(1, 0), (0, 0), (1, 1), (0, 1)] {
        let how = mf::attributes()?;
        unsafe {
            how.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &m)?;
            how.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, theirs)?;
            let begun = std::time::Instant::now();
            let r = mf::reader(std::path::Path::new(clip), Some(&how))?;
            let video = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
            r.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
            r.SetStreamSelection(video, true)?;
            let t = mf::media_type()?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
            r.SetCurrentMediaType(video, None, &t)?;
            let (mut n, mut first, mut card) = (0, 0.0, false);
            loop {
                let (mut flags, mut at, mut s) = (0u32, 0i64, None);
                r.ReadSample(video, 0, None, Some(&mut flags), Some(&mut at), Some(&mut s))?;
                if let Some(s) = s {
                    if n == 0 {
                        first = begun.elapsed().as_secs_f64() * 1000.0;
                        card = s.GetBufferByIndex(0)?.cast::<IMFDXGIBuffer>().is_ok();
                    }
                    n += 1;
                }
                if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 | MF_SOURCE_READERF_ERROR.0) as u32 != 0 {
                    break;
                }
            }
            let all = begun.elapsed().as_secs_f64();
            let mut with = vec![];
            let ex: IMFSourceReaderEx = r.cast()?;
            for i in 0..4 {
                let (mut category, mut one) = (GUID::zeroed(), None);
                if ex.GetTransformForStream(video, i, Some(&mut category), &mut one).is_err() {
                    break;
                }
                let a = one.and_then(|t: IMFTransform| t.GetAttributes().ok());
                let asked = |k| a.as_ref().and_then(|a| a.GetUINT32(k).ok()).unwrap_or(0);
                let name = a.as_ref().and_then(|a| mf::text(a, &MFT_FRIENDLY_NAME_Attribute)).unwrap_or_default();
                let kind = if category == MFT_CATEGORY_VIDEO_DECODER { "decoder" } else { "other part" };
                with.push(format!("{kind} \"{name}\"{}", if asked(&MF_TRANSFORM_ASYNC) != 0 { " of the driver" } else { " of Windows" }));
            }
            println!("drivers' own {}: {n} pictures, on the card: {card}, first after {first:.0} ms, all in {all:.2} s, {with:?}", theirs != 0);
        }
    }
    Ok(())
}

pub fn main() {
    crate::sys::keep_parts();
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.first().map(String::as_str) == Some("--load") {
        let n = |i: usize, d: f64| a.get(i).and_then(|v| v.parse().ok()).unwrap_or(d);
        return crate::load::main(n(1, 5.0), n(2, 8.0));
    }
    if a.first().map(String::as_str) == Some("--game") {
        let n = |i: usize, d: f64| a.get(i).and_then(|v| v.parse().ok()).unwrap_or(d);
        return crate::load::window(n(1, 10.0), n(2, 1920.0) as i32, n(3, 1080.0) as i32, n(4, 1e9), n(5, 1e9));
    }
    if a.first().map(String::as_str) == Some("--many") {
        let n = |i: usize, d: f64| a.get(i).and_then(|v| v.parse().ok()).unwrap_or(d);
        return many(n(1, 20.0) as u32, n(2, 1.2));
    }
    if a.first().map(String::as_str) == Some("--codecs") {
        return println!("{:?}", codecs(a.get(1)));
    }
    if a.first().map(String::as_str) == Some("--make") {
        return crate::export::bench(&a[1..]);
    }
    if a.first().map(String::as_str) == Some("--memory") {
        let n = |i: usize, d: u32| a.get(i).and_then(|v| v.parse().ok()).unwrap_or(d);
        return steps(n(1, 1920), n(2, 1080));
    }
    if a.first().map(String::as_str) == Some("--shaders") {
        let to = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/engine");
        use engine::{planes, tone};
        println!("{:?} {:?}", tone::compile(tone::SOURCE, &tone::PROGRAMS, &to), tone::compile(planes::SOURCE, &planes::PROGRAMS, &to));
        return;
    }
    if a.first().map(String::as_str) == Some("--mics") {
        for m in engine::sound::mics() {
            println!("{m:?}");
        }
        println!("a mixer: {:?}", engine::sound::devices().map(|all| engine::sound::mixer(&all)));
        return;
    }
    if a.first().map(String::as_str) != Some("--bench") {
        return;
    }
    let get = |n: usize, d: &str| a.get(n).cloned().unwrap_or_else(|| d.into());
    let secs: u64 = get(1, "10").parse().unwrap_or(10);
    let what = get(2, "fake");
    let file = get(3, "-");
    let fps: u32 = get(4, "60").parse().unwrap_or(60);
    let tall: u32 = get(5, "0").parse().unwrap_or(0);
    let target = match what.as_str() {
        "screen" => Target::Screen(engine::main_screen()),
        w if w.starts_with("window:") => Target::Window(w[7..].parse().unwrap_or(0)),
        // ("fake:2560x1440", another size of made-up picture)
        w => {
            let size = w.strip_prefix("fake:").and_then(|s| s.split_once('x')).and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
            let (w, h) = size.unwrap_or((1920, 1080));
            Target::Fake { w, h, fps }
        }
    };
    let w = Want {
        target,
        fps,
        tall,
        stretch: true,
        sharp: get(6, "normal"),
        keep: 30,
        pointer: false,
        sound: if std::env::var_os("PLUME_REPLAY_DEAF").is_some() {
            sound::Want { pc: sound::Pc::Nothing, mic: None, mic_gain: 1.0, apart: false }
        } else if let Some(pid) = std::env::var("PLUME_REPLAY_LISTEN").ok().and_then(|p| p.parse().ok()) {
            // (the real sound of one program: only of one that was made for that)
            sound::Want { pc: sound::Pc::Program(pid), mic: None, mic_gain: 1.0, apart: false }
        } else {
            // (made up: see Sounds::open)
            sound::Want { pc: sound::Pc::All, mic: Some(String::new()), mic_gain: 1.0, apart: true }
        },
        names: ["Everything".into(), "Microphone".into()],
    };
    eprintln!("windows {} — pid {}", engine::build(), std::process::id());
    // (what a finer clock would change: Intel's encoder looks at its work each time it ticks)
    let _awake = std::env::var_os("PLUME_REPLAY_TIMER").map(|_| crate::export::Awake::new());
    let begun = std::time::Instant::now();
    let e = Engine::start(w, None, move |t| eprintln!("{:.2} s: {t:?}", begun.elapsed().as_secs_f64()));
    std::thread::sleep(std::time::Duration::from_secs(2));
    let before = threads();
    let (c0, k0, l0, t0) = (cpu(), e.count().kept.load(Relaxed), e.count().late.load(Relaxed), std::time::Instant::now());
    std::thread::sleep(std::time::Duration::from_secs(secs));
    let dt = t0.elapsed().as_secs_f64();
    let (c1, k1, l1) = (cpu(), e.count().kept.load(Relaxed), e.count().late.load(Relaxed));
    let (long, held) = e.state();
    println!(
        "{:.1} pictures/s, {} late, processor {:.2} % of one core ({:.3} ms a picture), memory {:.0} MB asked for, {:.0} MB in memory, of which kept {:.1} MB for {:.1} s",
        (k1 - k0) as f64 / dt,
        l1 - l0,
        (c1 - c0) / dt * 100.0,
        (c1 - c0) * 1000.0 / (k1 - k0).max(1) as f64,
        memory(),
        resident(),
        held as f64 / 1e6,
        long as f64 / 1e7
    );
    let n = (k1).max(1) as f64;
    let s: Vec<f64> = e.count().spent.iter().map(|s| s.load(Relaxed) as f64 / 1e4 / n).collect();
    println!("   a picture: {:.3} ms to convert, {:.3} ms to give", s[0], s[1]);
    for (id, name, t) in threads() {
        let was = before.iter().find(|b| b.0 == id).map_or(0.0, |b| b.2);
        if t - was > 0.001 {
            println!("   {name:<12} {:.2} % of a core", (t - was) / dt * 100.0);
        }
    }
    if file != "-" {
        let pressed = engine::clock::now();
        std::thread::sleep(engine::SETTLE);
        let t = std::time::Instant::now();
        match e.saver().clip(30, pressed) {
            Some(c) => {
                let s = c.seconds();
                if std::env::var_os("PLUME_REPLAY_TIMES").is_some() {
                    c.tell_times();
                }
                println!("clip of {s:.2} s: {:?} in {:?}", c.write(std::path::Path::new(&file), "Test", engine::mp4::now()), t.elapsed());
            }
            None => println!("no clip"),
        }
    }
    let t = std::time::Instant::now();
    drop(e);
    println!("stopped in {:?}", t.elapsed());
}
