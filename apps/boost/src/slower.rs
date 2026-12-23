//! "Slower than it should be": a screen left at 60 Hz that can do 144, memory below the speed its own chip announces.
//! Read only: Plume Boost says it and where to change it, the person does it (Windows' display settings, the PC's
//! firmware). Memory whose fast profile (XMP, EXPO) is off is not seen: its chip then announces the ordinary speed.

use serde::{Deserialize, Serialize};

/// A screen in use: its number for Windows, its rate now, and the best it can do at the size it shows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Screen {
    pub number: u32,
    pub width: u32,
    pub height: u32,
    pub hz: u32,
    pub best: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rates {
    pub screens: Vec<Screen>,
    /// Memory: its speed now, and the one its slowest module announces (MT/s).
    pub memory: Option<(u32, u32)>,
}

impl Rates {
    /// The screens that could be faster (59 Hz is Windows' word for 60, and 4 Hz more is nothing anyone sees).
    pub fn slow_screens(&self) -> impl Iterator<Item = &Screen> {
        self.screens.iter().filter(|s| s.hz > 1 && s.best >= s.hz + 5)
    }

    /// The memory, when it runs clearly under what it announces.
    pub fn slow_memory(&self) -> Option<(u32, u32)> {
        self.memory.filter(|(now, best)| *now > 0 && *best as u64 * 100 >= *now as u64 * 105)
    }

    pub fn any(&self) -> bool {
        self.slow_memory().is_some() || self.slow_screens().next().is_some()
    }
}

/// The memory's speed now and the one it announces, from the PC's firmware tables (SMBIOS, "Memory Device", type 17).
/// All modules run at one speed, that of the slowest: the slowest of each number is taken.
pub fn memory_of(tables: &[u8]) -> Option<(u32, u32)> {
    let (mut now, mut best) = (None::<u32>, None::<u32>);
    let low = |a: Option<u32>, b: u32| Some(a.map_or(b, |a| a.min(b)));
    for s in structures(tables) {
        let word = |i: usize| s.get(i..i + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]) as u32);
        // 0xFFFF: the number is too large for two bytes, and is further on
        let speed = |i: usize, far: usize| match word(i) {
            0xFFFF => s.get(far..far + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            v => v,
        };
        // (an empty slot has no size)
        if s[0] == 17 && word(0x0c) != 0 {
            let (announced, set) = (speed(0x15, 0x54), speed(0x20, 0x58));
            if announced == 0 || set == 0 {
                return None; // a module that does not say: nothing can be compared
            }
            (now, best) = (low(now, set), low(best, announced));
        }
    }
    Some((now?, best?))
}

/// The structures of the firmware tables, each without its texts, up to the one that says it is the end.
pub fn structures(tables: &[u8]) -> Vec<&[u8]> {
    walk(tables).into_iter().map(|(s, _)| s).collect()
}

fn walk(tables: &[u8]) -> Vec<(&[u8], &[u8])> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 4 <= tables.len() {
        let (kind, len) = (tables[at], tables[at + 1] as usize);
        if len < 4 || at + len > tables.len() {
            break;
        }
        // its texts follow, ended by two zeros
        let mut end = at + len;
        while end + 1 < tables.len() && (tables[end], tables[end + 1]) != (0, 0) {
            end += 1;
        }
        out.push((&tables[at..at + len], &tables[at + len..end.min(tables.len())]));
        if kind == 127 {
            break;
        }
        at = end + 2;
    }
    out
}

/// Who made the PC ("System Information", type 1: its first text).
pub fn maker_of(tables: &[u8]) -> String {
    let text = |(s, texts): (&[u8], &[u8])| {
        let n = *s.get(4)? as usize;
        let t = texts.split(|b| *b == 0).nth(n.checked_sub(1)?)?;
        Some(String::from_utf8_lossy(t).trim().to_string())
    };
    walk(tables).into_iter().find(|(s, _)| s[0] == 1).and_then(text).unwrap_or_default()
}

/// This PC's (reads only).
pub fn read(memory: Option<(u32, u32)>) -> Rates {
    use windows::{
        Win32::Graphics::Gdi::{
            DEVMODEW, DISPLAY_DEVICE_ATTACHED_TO_DESKTOP, DISPLAY_DEVICEW, ENUM_CURRENT_SETTINGS, ENUM_DISPLAY_SETTINGS_MODE, EnumDisplayDevicesW,
            EnumDisplaySettingsW,
        },
        core::PCWSTR,
    };
    let mut out = Rates { screens: Vec::new(), memory };
    unsafe {
        for i in 0..64 {
            let mut d = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
            if !EnumDisplayDevicesW(PCWSTR::null(), i, &mut d, 0).as_bool() {
                break;
            }
            if !d.StateFlags.contains(DISPLAY_DEVICE_ATTACHED_TO_DESKTOP) {
                continue;
            }
            let name = PCWSTR(d.DeviceName.as_ptr());
            let mode = |n: ENUM_DISPLAY_SETTINGS_MODE| {
                let mut m = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
                EnumDisplaySettingsW(name, n, &mut m).as_bool().then_some(m)
            };
            let Some(now) = mode(ENUM_CURRENT_SETTINGS) else { continue };
            // (a mode of the same size, the same colours, and not one that draws every other line)
            let like = |m: &DEVMODEW| {
                (m.dmPelsWidth, m.dmPelsHeight, m.dmBitsPerPel) == (now.dmPelsWidth, now.dmPelsHeight, now.dmBitsPerPel)
                    && m.Anonymous2.dmDisplayFlags == now.Anonymous2.dmDisplayFlags
            };
            let best = (0..4096).map_while(|k| mode(ENUM_DISPLAY_SETTINGS_MODE(k))).filter(like).map(|m| m.dmDisplayFrequency).max();
            let device = String::from_utf16_lossy(&d.DeviceName);
            let number = device.trim_end_matches('\0').trim_start_matches(r"\\.\DISPLAY").parse().unwrap_or(i + 1);
            let hz = now.dmDisplayFrequency;
            out.screens.push(Screen { number, width: now.dmPelsWidth, height: now.dmPelsHeight, hz, best: best.unwrap_or(hz).max(hz) });
        }
    }
    out
}

/// The memory's two speeds on this PC (they change only with a restart: read once).
pub fn memory() -> Option<(u32, u32)> {
    memory_of(&tables()?)
}

/// The tables this PC's firmware leaves for Windows (SMBIOS).
pub fn tables() -> Option<Vec<u8>> {
    use windows::Win32::System::SystemInformation::{GetSystemFirmwareTable, RSMB};
    let size = unsafe { GetSystemFirmwareTable(RSMB, 0, None) } as usize;
    let mut buf = vec![0u8; size];
    let n = unsafe { GetSystemFirmwareTable(RSMB, 0, Some(&mut buf)) } as usize;
    // 8 bytes of Windows before the tables
    buf.get(8..n.min(size)).map(<[u8]>::to_vec)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A memory module as the firmware describes it, with its texts.
    fn module(size: u16, announced: u16, set: u16, far: Option<(u32, u32)>) -> Vec<u8> {
        let mut m = vec![0u8; if far.is_some() { 0x5c } else { 0x28 }];
        (m[0], m[1]) = (17, m.len() as u8);
        m[0x0c..0x0e].copy_from_slice(&size.to_le_bytes());
        m[0x15..0x17].copy_from_slice(&announced.to_le_bytes());
        m[0x20..0x22].copy_from_slice(&set.to_le_bytes());
        if let Some((a, s)) = far {
            m[0x54..0x58].copy_from_slice(&a.to_le_bytes());
            m[0x58..0x5c].copy_from_slice(&s.to_le_bytes());
        }
        m.extend(b"DIMM 1\0Maker\0\0");
        m
    }

    #[test]
    fn the_memory_says_its_speeds() {
        let bios: Vec<u8> = [&[0u8, 5, 0, 0, 1][..], b"text\0\0"].concat();
        let end = [127u8, 4, 0, 0, 0, 0];
        let of = |l: &[Vec<u8>]| memory_of(&[&bios[..], &l.concat(), &end].concat());
        assert_eq!(of(&[module(16384, 3200, 2666, None), module(0, 0, 0, None), module(16384, 3600, 2666, None)]), Some((2666, 3200)));
        assert_eq!(of(&[module(16384, 0xFFFF, 0xFFFF, Some((70_000, 64_000)))]), Some((64_000, 70_000)));
        // one that does not say, no module at all, tables cut short
        assert_eq!(of(&[module(16384, 3200, 0, None)]), None);
        assert_eq!(of(&[]), None);
        assert_eq!(memory_of(&module(1, 3200, 3200, None)[..20]), None);
        assert_eq!(memory_of(&[17, 0, 0, 0]), None);
    }

    #[test]
    fn the_firmware_says_who_made_the_pc() {
        let system = |n: u8| [&[1u8, 8, 0, 0, n, 2, 0, 0][..], b"Micro-Star International Co., Ltd.\0Modern 15\0\0"].concat();
        assert_eq!(maker_of(&system(1)), "Micro-Star International Co., Ltd.");
        // no text, one that isn't there, no such structure
        assert_eq!((maker_of(&system(0)), maker_of(&system(9)), maker_of(&[])), Default::default());
    }

    #[test]
    fn only_what_is_clearly_slower_is_said() {
        let s = |hz, best| Screen { number: 1, hz, best, ..Default::default() };
        let r = Rates { screens: vec![s(60, 144), s(59, 60), s(120, 120), s(1, 60)], memory: Some((2666, 3200)) };
        assert_eq!(r.slow_screens().map(|s| s.best).collect::<Vec<_>>(), [144]);
        assert_eq!(r.slow_memory(), Some((2666, 3200)));
        assert!(r.any());
        let fine = Rates { screens: vec![s(144, 144)], memory: Some((3192, 3200)) };
        assert!(!fine.any() && !Rates::default().any());
    }

    #[test]
    fn this_pc_answers() {
        let r = read(memory());
        assert!(r.screens.iter().all(|s| s.best >= s.hz && s.width > 0));
        println!("{r:?}");
    }
}
