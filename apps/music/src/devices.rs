//! Where the sound goes ("Play on"): the outputs Windows knows now (speakers, headphones, a screen, USB, Bluetooth
//! devices that are connected), and the Bluetooth speakers and headphones that are paired but not connected.
//!
//! Plume Music's own choice: Windows' default output is never changed. "Like Windows" (no choice) follows Windows'
//! default output, as before. A chosen output is kept by its endpoint id (Windows keeps it for the device, across
//! restarts and reconnections).
//!
//! Connecting a paired Bluetooth audio device: Windows' documented way is the Bluetooth audio driver's
//! KSPROPERTY_ONESHOT_RECONNECT (KSPROPSETID_BtAudio), asked of the device's kernel-streaming filter. The filter is
//! found from the endpoint as Microsoft's "Using the IKsControl Interface to Access Audio Properties" shows: the
//! endpoint's IDeviceTopology, its connector's device id, that device's IMMDevice, IKsControl on it. A success only
//! means the driver tries to connect (it says so): the endpoint is watched until it is active, 10 seconds at most.
//! Nothing is paired, no driver is added, no administrator right is needed. It is what the Sound control panel's
//! "Connect" does.

use std::time::{Duration, Instant};

/// An output.
#[derive(Clone, Debug, PartialEq)]
pub struct Out {
    /// Windows' endpoint id (stable for the device).
    pub id: String,
    pub name: String,
    pub bluetooth: bool,
    /// Usable now (false: a Bluetooth device paired but not connected).
    pub on: bool,
}

/// Where the sound should go, given the choice and what is there.
#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
    /// The chosen output.
    Device(String),
    /// Windows' default output; `lost`: the chosen one is not there any more (say so).
    Default { lost: Option<String> },
}

/// The choice (None: "Like Windows") and whether the chosen output is usable.
pub fn choose(want: Option<&str>, active: &dyn Fn(&str) -> bool) -> Choice {
    match want {
        Some(id) if active(id) => Choice::Device(id.to_string()),
        Some(id) => Choice::Default { lost: Some(id.to_string()) },
        None => Choice::Default { lost: None },
    }
}

/// The output must be opened again: the chosen one went away, or (following Windows) Windows' default output is
/// another one than the one playing.
pub fn must_reopen(want: Option<&str>, opened: Option<&str>, default_now: Option<&str>, want_active: bool) -> bool {
    match want {
        Some(_) => !want_active,
        None => default_now.is_some() && default_now != opened,
    }
}

/// At launch: the remembered output is used only when it is there (otherwise "Like Windows", and nothing is said).
pub fn restore(saved: &str, active: &dyn Fn(&str) -> bool) -> Option<String> {
    (!saved.is_empty() && active(saved)).then(|| saved.to_string())
}

/// Asks Windows to connect a paired Bluetooth audio device (its endpoint id). Behind a trait: tests use a fake and
/// never touch a real device.
pub trait Connect: Send + Sync {
    fn request(&self, id: &str) -> Result<(), String>;
}

/// How a connection ended.
#[derive(Clone, Debug, PartialEq)]
pub enum Connected {
    Yes,
    /// Windows refused the request (the driver does not offer it, the device is off or out of reach).
    Refused(String),
    /// Asked, but the device was still not connected after the time allowed.
    TooLong,
}

/// Asks for the connection, then waits (at most `limit`) for the endpoint to be usable.
pub fn connect_and_wait(conn: &dyn Connect, id: &str, active: &dyn Fn(&str) -> bool, limit: Duration, step: Duration) -> Connected {
    if let Err(e) = conn.request(id) {
        return Connected::Refused(e);
    }
    let end = Instant::now() + limit;
    loop {
        if active(id) {
            return Connected::Yes;
        }
        if Instant::now() >= end {
            return Connected::TooLong;
        }
        std::thread::sleep(step);
    }
}

// ───────────────────────── test switch: pretended outputs ─────────────────────────

/// Test builds: outputs that are only pretended (PLUME_MUSIC_FAKE_OUTPUTS="id|name|bt|on;…", the first one on is
/// Windows' default; the test hook changes them while the app runs). The sound itself still goes to the real default
/// output, silent (tests never make a sound).
#[cfg(feature = "test-hook")]
pub mod fake {
    use super::Out;
    use std::sync::Mutex;

    pub struct Fake {
        pub outs: Vec<Out>,
        pub default: Option<String>,
        /// Connection requests received, and what they do: "ok" (the device connects after 1.5 s), "fail", "never".
        pub asked: Vec<String>,
        pub answer: String,
    }

    pub static FAKE: Mutex<Option<Fake>> = Mutex::new(None);

    pub fn parse(s: &str) -> Vec<Out> {
        s.split(';')
            .filter_map(|d| {
                let f: Vec<&str> = d.split('|').collect();
                let id = f.first().filter(|x| !x.is_empty())?;
                Some(Out { id: id.to_string(), name: f.get(1).unwrap_or(id).to_string(), bluetooth: f.get(2) == Some(&"bt"), on: f.get(3) != Some(&"off") })
            })
            .collect()
    }

    /// Reads the switch once (and keeps what the hook set later).
    pub fn with<R>(f: impl FnOnce(&mut Fake) -> R) -> Option<R> {
        let mut g = FAKE.lock().ok()?;
        if g.is_none() {
            let outs = parse(&std::env::var("PLUME_MUSIC_FAKE_OUTPUTS").ok()?);
            let default = outs.iter().find(|o| o.on).map(|o| o.id.clone());
            *g = Some(Fake { outs, default, asked: Vec::new(), answer: std::env::var("PLUME_MUSIC_FAKE_BT").unwrap_or_else(|_| "ok".into()) });
        }
        g.as_mut().map(f)
    }

    pub struct Conn;
    impl super::Connect for Conn {
        fn request(&self, id: &str) -> Result<(), String> {
            let answer = with(|f| {
                f.asked.push(id.to_string());
                f.answer.clone()
            })
            .unwrap_or_default();
            match answer.as_str() {
                "fail" => Err("refused".into()),
                "never" => Ok(()),
                _ => {
                    let id = id.to_string();
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(1500));
                        with(|f| {
                            if let Some(o) = f.outs.iter_mut().find(|o| o.id == id) {
                                o.on = true;
                            }
                        });
                    });
                    Ok(())
                }
            }
        }
    }
}

/// The outputs are only pretended (a test).
#[cfg(feature = "test-hook")]
pub fn pretended() -> bool {
    fake::with(|_| ()).is_some()
}
#[cfg(not(feature = "test-hook"))]
pub fn pretended() -> bool {
    false
}

// ───────────────────────── Windows ─────────────────────────

/// Every output Windows can play to now, then the Bluetooth audio devices paired but not connected (by name).
pub fn list() -> Vec<Out> {
    #[cfg(feature = "test-hook")]
    if let Some(v) = fake::with(|f| f.outs.clone()) {
        return v;
    }
    win::list().unwrap_or_default()
}

/// Windows' default output (for music: "console"), its id.
pub fn default_id() -> Option<String> {
    #[cfg(feature = "test-hook")]
    if let Some(d) = fake::with(|f| f.default.clone()) {
        return d;
    }
    win::default_id()
}

/// This output can be played to now.
pub fn is_active(id: &str) -> bool {
    #[cfg(feature = "test-hook")]
    if let Some(on) = fake::with(|f| f.outs.iter().any(|o| o.id == id && o.on)) {
        return on;
    }
    win::is_active(id)
}

/// What opens the sound: the real endpoint for a real id; with pretended outputs, Windows' default one (silent).
pub fn real_id(id: Option<&str>) -> Option<String> {
    if pretended() { None } else { id.map(String::from) }
}

/// Pretended outputs, none of them there: nothing can be opened, as when Windows has no output at all.
pub fn none_left() -> bool {
    #[cfg(feature = "test-hook")]
    if let Some(none) = fake::with(|f| f.outs.iter().all(|o| !o.on)) {
        return none;
    }
    false
}

/// The connector (the real one; the pretended one when outputs are pretended).
pub fn connector() -> Box<dyn Connect> {
    #[cfg(feature = "test-hook")]
    if pretended() {
        return Box::new(fake::Conn);
    }
    Box::new(win::Ks)
}

mod win {
    use super::Out;
    use windows::{
        Win32::{
            Foundation::PROPERTYKEY,
            Media::{
                Audio::{
                    DEVICE_STATE, DEVICE_STATE_ACTIVE, DEVICE_STATE_UNPLUGGED, IDeviceTopology, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole,
                    eRender,
                },
                KernelStreaming::{
                    IKsControl, KSIDENTIFIER, KSIDENTIFIER_0, KSIDENTIFIER_0_0, KSPROPERTY_ONESHOT_RECONNECT, KSPROPERTY_TYPE_GET, KSPROPSETID_BtAudio,
                },
            },
            System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ, StructuredStorage::PropVariantToStringAlloc},
        },
        core::{HSTRING, PCWSTR, PWSTR},
    };

    /// PKEY_Device_FriendlyName ("Speakers (Realtek Audio)", "Headphones (WH-1000XM4)").
    const FRIENDLY: PROPERTYKEY = PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };

    fn take(p: PWSTR) -> String {
        if p.is_null() {
            return String::new();
        }
        let s = unsafe { p.to_string().unwrap_or_default() };
        unsafe { CoTaskMemFree(Some(p.0 as *const _)) };
        s
    }

    fn enumerator() -> Option<IMMDeviceEnumerator> {
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok() }
    }

    fn name(d: &IMMDevice) -> String {
        unsafe { d.OpenPropertyStore(STGM_READ).and_then(|s| s.GetValue(&FRIENDLY)).and_then(|v| PropVariantToStringAlloc(&v)).map(take).unwrap_or_default() }
    }

    /// The device behind an endpoint (its kernel-streaming filter), as Windows names it: "{2}.\\?\bthenum#…" for
    /// Bluetooth stereo, "…bthhfenum#…" for Bluetooth hands-free, "…usb#…", "…hdaudio#…".
    fn adapter(d: &IMMDevice) -> Option<String> {
        unsafe {
            let t: IDeviceTopology = d.Activate(CLSCTX_ALL, None).ok()?;
            let c = t.GetConnector(0).ok()?;
            Some(take(c.GetDeviceIdConnectedTo().ok()?))
        }
    }

    pub fn list() -> Option<Vec<Out>> {
        let en = enumerator()?;
        let mut on = Vec::new();
        let mut off: Vec<Out> = Vec::new();
        unsafe {
            let all = en.EnumAudioEndpoints(eRender, DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0)).ok()?;
            for i in 0..all.GetCount().ok()? {
                let Ok(d) = all.Item(i) else { continue };
                let id = take(d.GetId().unwrap_or(PWSTR::null()));
                let active = d.GetState().is_ok_and(|s| s == DEVICE_STATE_ACTIVE);
                let a = adapter(&d).unwrap_or_default().to_lowercase();
                let stereo = a.contains("bthenum");
                let bluetooth = stereo || a.contains("bthhfenum") || a.contains("bthledevice");
                let o = Out { id, name: name(&d), bluetooth, on: active };
                if active {
                    on.push(o);
                } else if stereo && !off.iter().any(|x| x.name == o.name) {
                    // paired, not connected: its stereo endpoint (the hands-free one is the same device)
                    off.push(o);
                }
            }
        }
        on.sort_by_key(|o| o.name.to_lowercase());
        off.sort_by_key(|o| o.name.to_lowercase());
        on.extend(off);
        Some(on)
    }

    pub fn default_id() -> Option<String> {
        unsafe { enumerator()?.GetDefaultAudioEndpoint(eRender, eConsole).ok().and_then(|d| d.GetId().ok()).map(take) }
    }

    pub fn is_active(id: &str) -> bool {
        unsafe { enumerator().and_then(|en| en.GetDevice(&HSTRING::from(id)).ok()).and_then(|d| d.GetState().ok()).is_some_and(|s| s == DEVICE_STATE_ACTIVE) }
    }

    pub struct Ks;
    impl super::Connect for Ks {
        fn request(&self, id: &str) -> Result<(), String> {
            unsafe {
                let en = enumerator().ok_or("no audio devices")?;
                let ep = en.GetDevice(&HSTRING::from(id)).map_err(|e| e.message())?;
                let t: IDeviceTopology = ep.Activate(CLSCTX_ALL, None).map_err(|e| e.message())?;
                let c = t.GetConnector(0).map_err(|e| e.message())?;
                let filter = take(c.GetDeviceIdConnectedTo().map_err(|e| e.message())?);
                let wide: Vec<u16> = filter.encode_utf16().chain(Some(0)).collect();
                let dev = en.GetDevice(PCWSTR(wide.as_ptr())).map_err(|e| e.message())?;
                let ks: IKsControl = dev.Activate(CLSCTX_ALL, None).map_err(|e| e.message())?;
                let prop = KSIDENTIFIER {
                    Anonymous: KSIDENTIFIER_0 {
                        Anonymous: KSIDENTIFIER_0_0 { Set: KSPROPSETID_BtAudio, Id: KSPROPERTY_ONESHOT_RECONNECT.0 as u32, Flags: KSPROPERTY_TYPE_GET },
                    },
                };
                let mut got = 0u32;
                ks.KsProperty(&prop, size_of::<KSIDENTIFIER>() as u32, std::ptr::null_mut(), 0, &mut got).map_err(|e| e.message())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    };

    #[test]
    fn remembered_output_present_or_not() {
        let here = |id: &str| id == "spk";
        assert_eq!(restore("spk", &here), Some("spk".into()));
        assert_eq!(restore("bt", &here), None);
        assert_eq!(restore("", &here), None);
        assert_eq!(choose(Some("spk"), &here), Choice::Device("spk".into()));
        assert_eq!(choose(None, &here), Choice::Default { lost: None });
    }

    #[test]
    fn chosen_output_removed_while_playing() {
        // playing on "bt"; it goes: reopen, and the choice falls back to Windows' output with the loss said
        assert!(must_reopen(Some("bt"), Some("bt"), Some("spk"), false));
        assert_eq!(choose(Some("bt"), &|_| false), Choice::Default { lost: Some("bt".into()) });
        // still there: nothing to do, even when Windows' default changes
        assert!(!must_reopen(Some("bt"), Some("bt"), Some("hdmi"), true));
    }

    #[test]
    fn default_changed_while_like_windows() {
        assert!(must_reopen(None, Some("spk"), Some("hdmi"), false));
        assert!(!must_reopen(None, Some("spk"), Some("spk"), false));
        // no default output at all (none plugged in): wait, nothing to reopen to
        assert!(!must_reopen(None, Some("spk"), None, false));
        assert!(must_reopen(None, None, Some("spk"), false));
    }

    struct FakeConn {
        refuse: bool,
        connects: Arc<AtomicBool>,
        asked: Mutex<Vec<String>>,
    }
    impl Connect for FakeConn {
        fn request(&self, id: &str) -> Result<(), String> {
            self.asked.lock().unwrap().push(id.into());
            if self.refuse {
                return Err("not supported".into());
            }
            let c = self.connects.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(60));
                c.store(true, Ordering::SeqCst);
            });
            Ok(())
        }
    }

    #[test]
    fn connecting_a_bluetooth_device() {
        let ms = Duration::from_millis;
        // it connects a moment after the request
        let on = Arc::new(AtomicBool::new(false));
        let c = FakeConn { refuse: false, connects: on.clone(), asked: Mutex::new(Vec::new()) };
        let o2 = on.clone();
        assert_eq!(connect_and_wait(&c, "bt", &move |_| o2.load(Ordering::SeqCst), ms(2000), ms(10)), Connected::Yes);
        assert_eq!(*c.asked.lock().unwrap(), vec!["bt".to_string()]);
        // refused at once
        let c = FakeConn { refuse: true, connects: Arc::new(AtomicBool::new(false)), asked: Mutex::new(Vec::new()) };
        assert!(matches!(connect_and_wait(&c, "bt", &|_| false, ms(2000), ms(10)), Connected::Refused(_)));
        // asked, but never there: given up after the time allowed
        let c = FakeConn { refuse: false, connects: Arc::new(AtomicBool::new(false)), asked: Mutex::new(Vec::new()) };
        let t = Instant::now();
        assert_eq!(connect_and_wait(&c, "bt", &|_| false, ms(150), ms(10)), Connected::TooLong);
        assert!(t.elapsed() >= ms(150) && t.elapsed() < ms(1000));
    }

    /// Read-only, on this PC's real devices: prints the outputs and the paired Bluetooth audio devices (names and
    /// states). Never switches, never connects. `cargo test -p plume-music real_outputs -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_outputs() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let def = win::default_id();
        for o in win::list().unwrap_or_default() {
            println!(
                "{} | {} | {}{}",
                o.name,
                if o.on { "connected" } else { "paired, not connected" },
                if o.bluetooth { "Bluetooth" } else { "wired/internal" },
                if def.as_deref() == Some(o.id.as_str()) { " | Windows' default" } else { "" }
            );
        }
    }
}
