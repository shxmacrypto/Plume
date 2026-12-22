// The version in a program's version information (VS_FIXEDFILEINFO), read from its bytes: build.rs gives each
// program of the installer its version (PlumeSetup.exe --list says it), and the tests check it. Never compiled into
// the installer itself: published hubs read an installer's version by looking for the FIRST such signature in its
// bytes, so the installer must not carry those eight bytes anywhere before its own version information.

/// "a.b.c", looked for in the program's resources only (the PE headers say where): a program whose code looks for
/// the same signature (Plume Suite, the apps that use plume-update) carries it earlier too.
pub fn exe_version(b: &[u8]) -> Option<String> {
    let (at, len) = resource_range(b)?;
    fixed(b.get(at..at.checked_add(len)?.min(b.len()))?)
}

fn fixed(bytes: &[u8]) -> Option<String> {
    let sig = [0xBD, 0x04, 0xEF, 0xFE, 0x00, 0x00, 0x01, 0x00];
    let at = bytes.windows(sig.len()).position(|w| w == sig)?;
    let word = |o: usize| bytes.get(at + o..at + o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let (ms, ls) = (word(8)?, word(12)?);
    Some(format!("{}.{}.{}", ms >> 16, ms & 0xffff, ls >> 16))
}

/// Where the resources lie in the file (offset, length).
fn resource_range(h: &[u8]) -> Option<(usize, usize)> {
    let u16_at = |o: usize| h.get(o..o + 2).map(|x| u16::from_le_bytes([x[0], x[1]]) as usize);
    let u32_at = |o: usize| h.get(o..o + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as usize);
    if h.get(..2)? != b"MZ" {
        return None;
    }
    let pe = u32_at(0x3c)?;
    if h.get(pe..pe + 4)? != b"PE\0\0" {
        return None;
    }
    let (sections, opt_size, opt) = (u16_at(pe + 6)?, u16_at(pe + 20)?, pe + 24);
    let dirs = match u16_at(opt)? {
        0x20b => opt + 112,
        0x10b => opt + 96,
        _ => return None,
    };
    if u32_at(dirs - 4)? < 3 {
        return None;
    }
    let (rva, size) = (u32_at(dirs + 16)?, u32_at(dirs + 20)?);
    if rva == 0 || size == 0 {
        return None;
    }
    (0..sections).find_map(|k| {
        let s = opt + opt_size + k * 40;
        let (vsize, vaddr, raw_size, raw_at) = (u32_at(s + 8)?, u32_at(s + 12)?, u32_at(s + 16)?, u32_at(s + 20)?);
        (rva >= vaddr && rva < vaddr + vsize.max(raw_size)).then(|| (raw_at + (rva - vaddr), size.min(raw_size.saturating_sub(rva - vaddr))))
    })
}
