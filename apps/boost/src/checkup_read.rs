//! What "What slows this PC" reads on the PC itself (see `checkup.rs`): documented Windows calls, reads only, nothing
//! that asks for administrator rights. About three seconds, most of them watching the processor. Never on the window's
//! thread.

use crate::checkup::{Facts, Hog, sticks_of};
use std::{
    collections::HashMap,
    ffi::c_void,
    sync::{Condvar, Mutex},
    time::Duration,
};
use windows::{
    Wdk::System::SystemInformation::{NtQuerySystemInformation, SYSTEM_INFORMATION_CLASS},
    Win32::{
        Devices::{DeviceAndDriverInstallation as cm, Display as dc},
        Foundation::{CloseHandle, HANDLE, HMODULE, PROPERTYKEY},
        Graphics::{Direct3D as d3d, Direct3D11 as d3d11, Dxgi as dxgi},
        NetworkManagement::{IpHelper as ip, Ndis},
        Storage::FileSystem::{CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDiskFreeSpaceExW, OPEN_EXISTING},
        System::{Com, IO::DeviceIoControl, Ioctl, Performance as pdh, Power, ProcessStatus, SecurityCenter as wsc},
        UI::{
            Shell::{IShellItem2, PropertiesSystem::PSGetPropertyKeyFromName, SHCreateItemFromParsingName},
            WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, REGISTER_NOTIFICATION_FLAGS},
        },
    },
    core::{GUID, HSTRING, PCWSTR, w},
};

/// Everything but what the plan, the rates and the event log say (`Real::facts` adds them).
pub fn read() -> Facts {
    let tables = crate::slower::tables();
    let (hogs, recorders, limit) = watch(Duration::from_secs(3));
    let (card, through_igpu, bar) = graphics();
    let (plugged, drain_mw) = power();
    Facts {
        sticks: tables.as_deref().and_then(sticks_of),
        maker: tables.as_deref().map(crate::slower::maker_of).unwrap_or_default(),
        memory: memory(),
        card,
        through_igpu,
        bar,
        recorders,
        hogs,
        limit,
        plugged,
        drain_mw,
        energy_saver: energy_saver(),
        free_pct: free_pct(),
        ssd: is_ssd(),
        antivirus: antivirus(),
        cables: cables(),
        integrity: integrity(),
        encrypted: encrypted(),
        startup_files: startup_files(),
        ..Default::default()
    }
}

/// The files of the Startup folders, this account's and everybody's. (Run for another account, Plume Boost does not know
/// where that one's folder is: only everybody's.)
fn startup_files() -> Vec<(bool, String)> {
    let mine = std::env::var_os("APPDATA").filter(|_| !crate::backend::real::for_other_user());
    let mut out = Vec::new();
    for (common, base) in [(false, mine), (true, std::env::var_os("ProgramData"))] {
        let Some(dir) = base.map(|b| std::path::PathBuf::from(b).join(r"Microsoft\Windows\Start Menu\Programs\Startup")) else { continue };
        let files = std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|f| f.file_type().is_ok_and(|t| t.is_file()));
        out.extend(files.map(|f| (common, f.file_name().to_string_lossy().into_owned())).filter(|f| !f.1.eq_ignore_ascii_case("desktop.ini")).take(200));
    }
    out
}

/// The disk of Windows: "C:".
fn system_drive() -> String {
    std::env::var("SystemDrive").ok().filter(|d| d.len() == 2).unwrap_or_else(|| "C:".into())
}

// ── processor ────────────────────────────────────────────────────────────────────────────────────────────────────────

/// The processor time each program used so far (100 ns), by process number: SystemProcessInformation, which tells it
/// for every process without administrator rights.
fn process_times() -> Option<HashMap<u32, (String, u64)>> {
    let mut size = 1 << 20;
    for _ in 0..6 {
        let mut buf = vec![0u64; size / 8];
        let mut need = 0u32;
        let r = unsafe { NtQuerySystemInformation(SYSTEM_INFORMATION_CLASS(5), buf.as_mut_ptr() as *mut _, size as u32, &mut need) };
        if r.0 as u32 == 0xC000_0004 {
            size = (need as usize + (256 << 10)).next_multiple_of(8);
            continue;
        }
        if r.is_err() {
            return None;
        }
        let base = buf.as_ptr() as *const u8;
        let len = (need as usize).min(size);
        let mut out = HashMap::new();
        let mut at = 0usize;
        // SYSTEM_PROCESS_INFORMATION (winternl.h), 64 bits: the next one's distance at 0, user and kernel time at 40 and
        // 48, the name (a UNICODE_STRING that points into the same buffer) at 56, the process number at 80
        while at + 88 <= len {
            let u = |o: usize| unsafe { std::ptr::read_unaligned(base.add(at + o) as *const u64) };
            let (name_len, name_at) = (u(56) as u16 as usize, (u(64) as usize).wrapping_sub(base as usize));
            let name = if name_len > 0 && name_at < len && name_at + name_len <= len {
                let w: Vec<u16> = (0..name_len / 2).map(|i| unsafe { std::ptr::read_unaligned(base.add(name_at + i * 2) as *const u16) }).collect();
                String::from_utf16_lossy(&w)
            } else {
                String::new()
            };
            out.insert(u(80) as u32, (name, u(40).wrapping_add(u(48))));
            let next = u(0) as u32 as usize;
            if next == 0 {
                break;
            }
            at += next;
        }
        return Some(out);
    }
    None
}

const RECORDERS: [(&str, &str); 4] =
    [("obs64.exe", "OBS Studio"), ("obs32.exe", "OBS Studio"), ("streamlabs obs.exe", "Streamlabs"), ("streamlabs desktop.exe", "Streamlabs")];

/// Watches the processor for a while: the programs that use it most (without the one in front, nor Plume Boost), the
/// recording programs that run, and the lowest "% Performance Limit".
fn watch(time: Duration) -> (Option<Vec<Hog>>, Option<Vec<String>>, Option<f32>) {
    let (before, t0) = (process_times(), std::time::Instant::now());
    let limit = unsafe {
        let (mut q, mut c) = (pdh::PDH_HQUERY::default(), pdh::PDH_HCOUNTER::default());
        let open = pdh::PdhOpenQueryW(PCWSTR::null(), 0, &mut q) == 0;
        let ready = open && pdh::PdhAddEnglishCounterW(q, w!(r"\Processor Information(_Total)\% Performance Limit"), 0, &mut c) == 0;
        let mut lowest: Option<f32> = None;
        for _ in 0..(time.as_millis() / 500) {
            std::thread::sleep(Duration::from_millis(500));
            let mut v = pdh::PDH_FMT_COUNTERVALUE::default();
            if ready && pdh::PdhCollectQueryData(q) == 0 && pdh::PdhGetFormattedCounterValue(c, pdh::PDH_FMT_DOUBLE, None, &mut v) == 0 && v.CStatus == 0 {
                let v = v.Anonymous.doubleValue as f32;
                // (0: a processor that does not say)
                if v > 0.0 {
                    lowest = Some(lowest.map_or(v, |l| l.min(v)));
                }
            }
        }
        if open {
            pdh::PdhCloseQuery(q);
        }
        lowest
    };
    let (Some(before), Some(after)) = (before, process_times()) else { return (None, None, limit) };
    let whole = t0.elapsed().as_nanos() as f64 / 100.0 * std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
    let front = unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
        pid
    };
    // (all the processes of a program count together: a browser has dozens; the program in front is what the PC is for)
    let front_name = after.get(&front).map(|p| p.0.to_lowercase()).unwrap_or_default();
    let mut by_name: HashMap<&str, u64> = HashMap::new();
    for (pid, (name, t)) in &after {
        if *pid == 0 || *pid == std::process::id() || name.is_empty() || name.to_lowercase() == front_name {
            continue;
        }
        if let Some((old, t0)) = before.get(pid)
            && old == name
        {
            *by_name.entry(name).or_default() += t.saturating_sub(*t0);
        }
    }
    let mut hogs: Vec<Hog> = by_name.into_iter().map(|(n, t)| Hog { name: n.to_string(), pct: (t as f64 * 100.0 / whole) as f32 }).collect();
    hogs.sort_by(|a, b| b.pct.total_cmp(&a.pct));
    hogs.truncate(5);
    let mut recorders: Vec<String> = Vec::new();
    for (name, _) in after.values() {
        if let Some((_, r)) = RECORDERS.iter().find(|r| r.0 == name.to_lowercase())
            && !recorders.iter().any(|x| x == r)
        {
            recorders.push(r.to_string());
        }
    }
    (Some(hogs), Some(recorders), limit)
}

/// Memory in use, and memory promised out of what can be, %.
fn memory() -> Option<(f32, f32)> {
    let mut p = ProcessStatus::PERFORMANCE_INFORMATION { cb: size_of::<ProcessStatus::PERFORMANCE_INFORMATION>() as u32, ..Default::default() };
    unsafe { ProcessStatus::GetPerformanceInfo(&mut p, p.cb) }.ok()?;
    let pct = |a: usize, b: usize| (b > 0).then(|| a as f32 * 100.0 / b as f32);
    Some((pct(p.PhysicalTotal.saturating_sub(p.PhysicalAvailable), p.PhysicalTotal)?, pct(p.CommitTotal, p.CommitLimit)?))
}

// ── power ────────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Plugged in, and what the battery gives all the same.
fn power() -> (Option<bool>, Option<u32>) {
    let mut s = Power::SYSTEM_POWER_STATUS::default();
    let plugged = unsafe { Power::GetSystemPowerStatus(&mut s) }.ok().and(match s.ACLineStatus {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    });
    let mut b = Power::SYSTEM_BATTERY_STATE::default();
    let size = size_of::<Power::SYSTEM_BATTERY_STATE>() as u32;
    let ok = unsafe { Power::CallNtPowerInformation(Power::SystemBatteryState, None, 0, Some(&mut b as *mut _ as *mut _), size) }.is_ok();
    // (the rate is negative while the battery empties; 0x80000000: unknown)
    let rate = b.Rate as i32;
    let drain = (ok && b.BatteryPresent && b.AcOnLine && b.Discharging && rate < 0 && rate != i32::MIN).then_some(rate.unsigned_abs());
    (plugged, drain)
}

/// GUID_ENERGY_SAVER_STATUS: 0 off, 1 the standard energy saver, 2 the high savings one.
const ENERGY_SAVER_STATUS: GUID = GUID::from_u128(0x550e8400_e29b_41d4_a716_446655440000);

/// Windows' energy saver is on. Windows 11 24H2 tells its standard kind (the one of a PC that is plugged in) only
/// through its own setting; before that there is only the battery saver.
fn energy_saver() -> Option<bool> {
    let mut s = Power::SYSTEM_POWER_STATUS::default();
    let old = unsafe { Power::GetSystemPowerStatus(&mut s) }.ok().map(|_| s.SystemStatusFlag == 1);
    match told(&ENERGY_SAVER_STATUS) {
        Some(v) => Some(v != 0 || old == Some(true)),
        None => old,
    }
}

/// The value of a power setting now, as Windows tells it to whoever asks to be told of its changes (at once, on
/// another thread). None: it does not know this setting.
fn told(setting: &GUID) -> Option<u32> {
    // (never freed, unlike something of this call: Windows may still be speaking when this has stopped listening)
    static SAID: Mutex<Vec<(GUID, u32)>> = Mutex::new(Vec::new());
    static NEWS: Condvar = Condvar::new();
    unsafe extern "system" fn say(_ctx: *const c_void, _kind: u32, data: *const c_void) -> u32 {
        // POWERBROADCAST_SETTING: the setting, the size of its value, its value
        let b = data as *const Power::POWERBROADCAST_SETTING;
        unsafe {
            if (*b).DataLength == 4 {
                let v = std::ptr::read_unaligned(std::ptr::addr_of!((*b).Data) as *const u32);
                SAID.lock().unwrap_or_else(|e| e.into_inner()).push(((*b).PowerSetting, v));
                NEWS.notify_all();
            }
        }
        0
    }
    let mut to = Power::DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS { Callback: Some(say), Context: std::ptr::null_mut() };
    let mut at: *mut c_void = std::ptr::null_mut();
    unsafe {
        let how = REGISTER_NOTIFICATION_FLAGS(2); // DEVICE_NOTIFY_CALLBACK
        if Power::PowerSettingRegisterNotification(setting, how, HANDLE(&mut to as *mut _ as *mut c_void), &mut at).0 != 0 {
            return None;
        }
    }
    let list = SAID.lock().unwrap_or_else(|e| e.into_inner());
    let (mut list, _) = NEWS.wait_timeout_while(list, Duration::from_millis(500), |l| !l.iter().any(|s| s.0 == *setting)).unwrap_or_else(|e| e.into_inner());
    let v = list.iter().rev().find(|s| s.0 == *setting).map(|s| s.1);
    list.retain(|s| s.0 != *setting);
    drop(list);
    let _ = unsafe { Power::PowerSettingUnregisterNotification(Power::HPOWERNOTIFY(at as isize)) };
    v
}

// ── graphics ─────────────────────────────────────────────────────────────────────────────────────────────────────────

struct Adapter {
    name: String,
    luid: (u32, i32),
    ids: (u32, u32),
    memory: u64,
    /// It has no memory of its own: it is part of the processor.
    integrated: bool,
}

fn adapters() -> Option<Vec<Adapter>> {
    let mut out = Vec::new();
    unsafe {
        let f: dxgi::IDXGIFactory1 = dxgi::CreateDXGIFactory1().ok()?;
        for i in 0..16 {
            let Ok(a) = f.EnumAdapters1(i) else { break };
            let Ok(d) = a.GetDesc1() else { continue };
            if d.Flags & dxgi::DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 || !matches!(d.VendorId, 0x10DE | 0x1002 | 0x8086) {
                continue;
            }
            let mut dev: Option<d3d11::ID3D11Device> = None;
            let made = d3d11::D3D11CreateDevice(
                &a,
                d3d::D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                Default::default(),
                None,
                d3d11::D3D11_SDK_VERSION,
                Some(&mut dev),
                None,
                None,
            );
            let mut o = d3d11::D3D11_FEATURE_DATA_D3D11_OPTIONS2::default();
            made.ok()?;
            dev?.CheckFeatureSupport(d3d11::D3D11_FEATURE_D3D11_OPTIONS2, &mut o as *mut _ as *mut _, size_of_val(&o) as u32).ok()?;
            out.push(Adapter {
                name: String::from_utf16_lossy(&d.Description).trim_end_matches('\0').trim().to_string(),
                luid: (d.AdapterLuid.LowPart, d.AdapterLuid.HighPart),
                ids: (d.VendorId, d.DeviceId),
                memory: d.DedicatedVideoMemory as u64,
                integrated: o.UnifiedMemoryArchitecture.as_bool(),
            });
        }
    }
    Some(out)
}

/// The graphics cards whose memory the processor can see whole when the PC's firmware allows it: GeForce RTX 30 and
/// later, Radeon RX 6000 and later, Intel Arc.
fn made_for_bar(ids: (u32, u32)) -> bool {
    match ids.0 {
        0x10DE => ids.1 >= 0x2200,
        0x1002 => (0x73A0..0x8000).contains(&ids.1),
        _ => true,
    }
}

/// The dedicated card next to an integrated one; the screens that go through the integrated one; Resizable BAR.
#[allow(clippy::type_complexity)]
fn graphics() -> (Option<String>, Option<Vec<bool>>, Option<Vec<(String, bool)>>) {
    let Some(all) = adapters() else { return (None, None, None) };
    let own = || all.iter().filter(|a| !a.integrated);
    // (memory "seen" by the processor: at least half of the card's; without Resizable BAR it is 256 MB)
    let bar = own()
        .filter(|a| a.memory >= 3 << 30 && made_for_bar(a.ids))
        .filter_map(|a| window_of(a.ids).map(|seen| (a.name.clone(), seen >= a.memory / 2)))
        .collect();
    let card = own().max_by_key(|a| a.memory).filter(|_| all.iter().any(|a| a.integrated)).map(|a| a.name.clone());
    let through = card
        .as_ref()
        .and_then(|_| screens())
        .map(|s| s.into_iter().filter(|(luid, _)| all.iter().any(|a| a.integrated && a.luid == *luid)).map(|(_, laptop)| laptop).collect());
    (card, through, Some(bar))
}

/// The screens in use: the card each is wired to, and whether it is the screen of a laptop.
fn screens() -> Option<Vec<((u32, i32), bool)>> {
    let (mut np, mut nm) = (0u32, 0u32);
    unsafe {
        dc::GetDisplayConfigBufferSizes(dc::QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm).ok().ok()?;
        let mut paths = vec![dc::DISPLAYCONFIG_PATH_INFO::default(); np as usize];
        let mut modes = vec![dc::DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
        dc::QueryDisplayConfig(dc::QDC_ONLY_ACTIVE_PATHS, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), None).ok().ok()?;
        paths.truncate(np as usize);
        Some(
            paths
                .iter()
                .map(|p| {
                    let id = p.targetInfo.adapterId;
                    let inside = [
                        dc::DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL,
                        dc::DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED,
                        dc::DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED,
                        dc::DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS,
                    ];
                    ((id.LowPart, id.HighPart), inside.contains(&p.targetInfo.outputTechnology))
                })
                .collect(),
        )
    }
}

/// The largest window of memory Windows gave to a graphics card (its resources, as Device Manager shows them).
fn window_of(ids: (u32, u32)) -> Option<u64> {
    let start = format!("PCI\\VEN_{:04X}&DEV_{:04X}", ids.0, ids.1);
    // the display adapters that are present
    let class = w!("{4d36e968-e325-11ce-bfc1-08002be10318}");
    let flags = cm::CM_GETIDLIST_FILTER_CLASS | cm::CM_GETIDLIST_FILTER_PRESENT;
    let mut best = None;
    unsafe {
        let mut n = 0u32;
        if cm::CM_Get_Device_ID_List_SizeW(&mut n, class, flags) != cm::CR_SUCCESS || n == 0 {
            return None;
        }
        let mut buf = vec![0u16; n as usize];
        if cm::CM_Get_Device_ID_ListW(class, &mut buf, flags) != cm::CR_SUCCESS {
            return None;
        }
        for id in buf.split(|c| *c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy) {
            if !id.to_uppercase().starts_with(&start) {
                continue;
            }
            let mut node = 0u32;
            if cm::CM_Locate_DevNodeW(&mut node, &HSTRING::from(&id), cm::CM_LOCATE_DEVNODE_NORMAL) != cm::CR_SUCCESS {
                continue;
            }
            let mut conf = 0usize;
            if cm::CM_Get_First_Log_Conf(Some(&mut conf), node, cm::ALLOC_LOG_CONF) != cm::CR_SUCCESS {
                continue;
            }
            let mut at = conf;
            loop {
                let (mut next, mut kind) = (0usize, cm::CM_RESTYPE::default());
                let more = cm::CM_Get_Next_Res_Des(&mut next, at, cm::ResType_All, Some(&mut kind), 0) == cm::CR_SUCCESS;
                if at != conf {
                    let _ = cm::CM_Free_Res_Des_Handle(at);
                }
                if !more {
                    break;
                }
                at = next;
                // MEM_DES and MEM_LARGE_DES begin alike: two numbers, then where the window begins and ends
                let mut size = 0u32;
                if (kind == cm::ResType_Mem || kind == cm::ResType_MemLarge) && cm::CM_Get_Res_Des_Data_Size(&mut size, at, 0) == cm::CR_SUCCESS && size >= 24 {
                    let mut data = vec![0u64; (size as usize).div_ceil(8)];
                    if cm::CM_Get_Res_Des_Data(at, data.as_mut_ptr() as *mut _, size, 0) == cm::CR_SUCCESS && data[2] > data[1] {
                        best = best.max(Some(data[2] - data[1] + 1));
                    }
                }
            }
            let _ = cm::CM_Free_Log_Conf_Handle(conf);
        }
    }
    best
}

// ── disk ─────────────────────────────────────────────────────────────────────────────────────────────────────────────

fn free_pct() -> Option<f32> {
    let (mut free, mut total) = (0u64, 0u64);
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(format!("{}\\", system_drive())), None, Some(&mut total), Some(&mut free)) }.ok()?;
    (total > 0).then(|| (free as f64 * 100.0 / total as f64) as f32)
}

/// The disk of Windows has no moving arm.
fn is_ssd() -> Option<bool> {
    unsafe {
        // (no access asked: enough for its properties, and no administrator rights needed)
        let path = HSTRING::from(format!(r"\\.\{}", system_drive()));
        let h = CreateFileW(&path, 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None).ok()?;
        let q = Ioctl::STORAGE_PROPERTY_QUERY {
            PropertyId: Ioctl::StorageDeviceSeekPenaltyProperty,
            QueryType: Ioctl::PropertyStandardQuery,
            ..Default::default()
        };
        let mut d = Ioctl::DEVICE_SEEK_PENALTY_DESCRIPTOR::default();
        let mut got = 0u32;
        let (qs, ds) = (size_of_val(&q) as u32, size_of_val(&d) as u32);
        let r = DeviceIoControl(
            h,
            Ioctl::IOCTL_STORAGE_QUERY_PROPERTY,
            Some(&q as *const _ as *const _),
            qs,
            Some(&mut d as *mut _ as *mut _),
            ds,
            Some(&mut got),
            None,
        );
        let _ = CloseHandle(h);
        r.ok()?;
        (got >= ds).then_some(!d.IncursSeekPenalty)
    }
}

/// BitLocker or device encryption on the disk of Windows, as Explorer knows it.
fn encrypted() -> Option<bool> {
    unsafe {
        let item: IShellItem2 = SHCreateItemFromParsingName(&HSTRING::from(format!("{}\\", system_drive())), None).ok()?;
        let mut key = PROPERTYKEY::default();
        PSGetPropertyKeyFromName(w!("System.Volume.BitLockerProtection"), &mut key).ok()?;
        // 1 on, 2 off, 3 being encrypted, 4 being decrypted, 5 suspended
        match item.GetInt32(&key).ok()? {
            1 | 3 | 5 => Some(true),
            2 | 4 => Some(false),
            _ => None,
        }
    }
}

// ── protection, network ──────────────────────────────────────────────────────────────────────────────────────────────

/// The antiviruses that are on, as Windows Security lists them.
fn antivirus() -> Option<Vec<String>> {
    unsafe {
        let l: wsc::IWSCProductList = Com::CoCreateInstance(&wsc::WSCProductList, None, Com::CLSCTX_INPROC_SERVER).ok()?;
        l.Initialize(wsc::WSC_SECURITY_PROVIDER_ANTIVIRUS).ok()?;
        let mut out = Vec::new();
        for i in 0..l.Count().ok()?.clamp(0, 16) {
            let p = l.get_Item(i as u32).ok()?;
            let name = p.ProductName().ok()?.to_string();
            if p.ProductState().ok()? == wsc::WSC_SECURITY_PRODUCT_STATE_ON && !out.contains(&name) {
                out.push(name);
            }
        }
        Some(out)
    }
}

/// Memory integrity runs (SystemCodeIntegrityInformation, HVCI_KMCI_ENABLED).
fn integrity() -> Option<bool> {
    let mut v = [8u32, 0];
    let mut got = 0;
    let r = unsafe { NtQuerySystemInformation(SYSTEM_INFORMATION_CLASS(103), v.as_mut_ptr() as *mut _, 8, &mut got) };
    r.is_ok().then_some(v[1] & 0x400 != 0)
}

/// The network cables that carry 100 Mb/s or less.
fn cables() -> Option<Vec<(String, u32)>> {
    unsafe {
        let mut t: *mut ip::MIB_IF_TABLE2 = std::ptr::null_mut();
        ip::GetIfTable2(&mut t).ok().ok()?;
        let rows = std::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize);
        let out = rows
            .iter()
            // a real Ethernet card (6), not a filter on top of one, with a cable in it
            .filter(|r| r.Type == 6 && r.InterfaceAndOperStatusFlags._bitfield & 0b11 == 1 && r.MediaConnectState == Ndis::MediaConnectStateConnected)
            .filter(|r| (1..=100_000_000).contains(&r.TransmitLinkSpeed))
            .map(|r| (String::from_utf16_lossy(&r.Alias).trim_end_matches('\0').to_string(), (r.TransmitLinkSpeed / 1_000_000) as u32))
            .collect();
        ip::FreeMibTable(t as *const _);
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Windows answers for a setting it knows, and nothing is made up for one it does not.
    #[test]
    fn windows_tells_the_value_of_a_power_setting() {
        // (plugged in, on battery, or a UPS: always known)
        let source = GUID::from_u128(0x5d3e9a59_e9d5_4b00_a6bd_ff34ff516548);
        assert!(told(&source).is_some_and(|v| v <= 2), "{:?}", told(&source));
        assert_eq!(told(&GUID::from_u128(0x11111111_2222_3333_4444_555555555555)), None);
        assert!(energy_saver().is_some());
    }

    /// Reads this PC (never writes), and says what it found: `cargo test -p plume-boost this_pc_is_read -- --nocapture`.
    #[test]
    fn this_pc_is_read() {
        unsafe {
            let _ = Com::CoInitializeEx(None, Com::COINIT_MULTITHREADED);
        }
        let be: crate::backend::Shared = std::sync::Arc::new(crate::backend::real::Real::new());
        let f = crate::checkup::look(&be);
        for a in adapters().unwrap_or_default() {
            println!("{} {:x?} {} MB integrated={} window={:?}", a.name, a.ids, a.memory >> 20, a.integrated, window_of(a.ids).map(|b| b >> 20));
        }
        println!("{:?}\n{f:#?}\n{:#?}", screens(), crate::checkup::judge(&f));
        let hogs = f.hogs.unwrap();
        assert!(hogs.iter().all(|h| (0.0..=101.0).contains(&h.pct)), "{hogs:?}");
        assert!(f.memory.is_some_and(|(a, b)| a > 0.0 && a <= 100.0 && b > 0.0) && f.free_pct.is_some() && f.plan_max.is_some());
    }
}
