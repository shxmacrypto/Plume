//! A minimal ZIP reader (stored / deflate), safe against "../" paths: enough to take ffmpeg.exe out of its archive,
//! and to unpack yt-dlp's folder build. The same as Plume Web's.

use std::{
    fs,
    path::{Component, Path, PathBuf},
};

fn u16le(d: &[u8], i: usize) -> usize {
    u16::from_le_bytes([d[i], d[i + 1]]) as usize
}
fn u32le(d: &[u8], i: usize) -> usize {
    u32::from_le_bytes([d[i], d[i + 1], d[i + 2], d[i + 3]]) as usize
}

/// Extracts only the named files, flat, into `dir`.
pub fn extract_only(z: &[u8], dir: &Path, names: &[&str]) -> Result<(), String> {
    extract(z, |rel| rel.file_name().and_then(|f| f.to_str()).filter(|f| names.contains(f)).map(|f| dir.join(f)))
}

/// Extracts every file into `dir`, keeping the archive's folders.
pub fn extract_all(z: &[u8], dir: &Path) -> Result<(), String> {
    extract(z, |rel| Some(dir.join(rel)))
}

/// Writes each file of the archive where `to` says (nowhere when it says None). Folder entries and any name that
/// would leave the target ("..", absolute paths) are skipped.
fn extract(z: &[u8], to: impl Fn(&Path) -> Option<PathBuf>) -> Result<(), String> {
    let eocd = (0..z.len().saturating_sub(21)).rev().find(|&i| z[i..].starts_with(&[0x50, 0x4b, 0x05, 0x06])).ok_or("zip: EOCD")?;
    let (count, mut p) = (u16le(z, eocd + 10), u32le(z, eocd + 16));
    for _ in 0..count {
        if p + 46 > z.len() || !z[p..].starts_with(&[0x50, 0x4b, 0x01, 0x02]) {
            return Err("zip: central dir".into());
        }
        let (method, csize) = (u16le(z, p + 10), u32le(z, p + 20));
        let (nlen, elen, clen, local) = (u16le(z, p + 28), u16le(z, p + 30), u16le(z, p + 32), u32le(z, p + 42));
        let name = String::from_utf8_lossy(z.get(p + 46..p + 46 + nlen).ok_or("zip: name")?).replace('\\', "/");
        p += 46 + nlen + elen + clen;
        let rel = Path::new(&name);
        if rel.components().any(|c| !matches!(c, Component::Normal(_))) || name.ends_with('/') {
            continue;
        }
        let Some(dest) = to(rel) else { continue };
        if local + 30 > z.len() {
            return Err("zip: local header".into());
        }
        let data_at = local + 30 + u16le(z, local + 26) + u16le(z, local + 28);
        let raw = z.get(data_at..data_at + csize).ok_or("zip: data")?;
        let bytes = match method {
            0 => raw.to_vec(),
            8 => miniz_oxide::inflate::decompress_to_vec(raw).map_err(|_| "zip: inflate")?,
            m => return Err(format!("zip: method {m}")),
        };
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(dest, bytes).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An archive cut short or damaged: an error, never a slice past its end (audit #15).
    #[test]
    fn a_damaged_archive_is_an_error() {
        let mut z = vec![0u8; 46];
        z[..4].copy_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
        // a name of 500 bytes in an archive of 68
        z[28..30].copy_from_slice(&500u16.to_le_bytes());
        let mut eocd = vec![0u8; 22];
        eocd[..4].copy_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
        eocd[10..12].copy_from_slice(&1u16.to_le_bytes());
        z.extend_from_slice(&eocd);
        let dir = std::env::temp_dir().join(format!("plume-music-test-zip-{}", std::process::id()));
        let r = extract_all(&z, &dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(r.is_err(), "{r:?}");
    }
}
