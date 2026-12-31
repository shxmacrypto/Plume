//! Screens in HDR. What they show is linear, 1.0 being 80 nits, and the white of ordinary windows is as bright as the
//! person chose in Windows: kept as it is, a capture or a video of one is pale and burnt out everywhere else.
//!
//! On such a screen only, the picture is taken with all its light and one pass of the graphics card brings it to the
//! colours of an ordinary one. What ordinary windows show comes out exactly as they drew it; what shines more than
//! their white is brought down to it, its hue kept. An ordinary screen pays nothing for this.

use crate::{pic::Bgra, record::video::Card, screen::Monitor};
use std::time::{Duration, Instant};
use windows::{
    Win32::{
        Devices::Display::*,
        Graphics::{Direct3D::D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST, Direct3D11::*, Dxgi::Common::*, Dxgi::*},
        Media::MediaFoundation::MF_E_UNEXPECTED,
    },
    core::{Interface, Result},
};

/// What a screen in HDR gives.
pub const LINEAR: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;

/// How bright the white of ordinary windows is on a screen in HDR (1: 80 nits). None: an ordinary screen.
pub fn white(monitor: isize) -> Option<f32> {
    #[cfg(feature = "test-hook")]
    if let Ok(v) = std::env::var("PLUME_SNAP_HDR") {
        return v.parse().ok();
    }
    let name = crate::screen::name_of(monitor)?;
    let (mut n, mut m) = (0, 0);
    unsafe {
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut n, &mut m).ok().ok()?;
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); m as usize];
        QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut n, paths.as_mut_ptr(), &mut m, modes.as_mut_ptr(), None).ok().ok()?;
        for p in paths.iter().take(n as usize) {
            let mut s = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            s.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                size: size_of_val(&s) as u32,
                adapterId: p.sourceInfo.adapterId,
                id: p.sourceInfo.id,
            };
            let end = |s: &[u16]| s.iter().position(|c| *c == 0).unwrap_or(s.len());
            if DisplayConfigGetDeviceInfo(&mut s.header) != 0 || String::from_utf16_lossy(&s.viewGdiDeviceName[..end(&s.viewGdiDeviceName)]) != name {
                continue;
            }
            let of = |kind, size: usize| DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: kind,
                size: size as u32,
                adapterId: p.targetInfo.adapterId,
                id: p.targetInfo.id,
            };
            let mut c = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO::default();
            c.header = of(DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO, size_of_val(&c));
            if DisplayConfigGetDeviceInfo(&mut c.header) != 0 || !hdr(c.Anonymous.value) {
                return None;
            }
            let mut w = DISPLAYCONFIG_SDR_WHITE_LEVEL::default();
            w.header = of(DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL, size_of_val(&w));
            // (1000 is 80 nits; when Windows does not say, its usual 200)
            let known = DisplayConfigGetDeviceInfo(&mut w.header) == 0 && w.SDRWhiteLevel > 0;
            return Some(if known { w.SDRWhiteLevel as f32 / 1000.0 } else { 2.5 });
        }
    }
    None
}

/// Windows' answer about the colours of a screen: they are more than ordinary, and not only truer (a screen Windows
/// corrects the colours of, without more light).
fn hdr(value: u32) -> bool {
    value & 0b010 != 0 && value & 0b100 == 0
}

/// The two small programs of the card that bring a picture down to ordinary colours (light.hlsl).
pub struct Pass {
    corners: ID3D11VertexShader,
    light: ID3D11PixelShader,
    want: ID3D11Buffer,
}

/// The encoder's threads use the same card: nothing of theirs comes in the middle of a pass.
struct Alone(Option<ID3D11Multithread>);

impl Alone {
    fn on(c: &ID3D11DeviceContext) -> Alone {
        let m = c.cast::<ID3D11Multithread>().ok();
        if let Some(m) = &m {
            unsafe { m.Enter() };
        }
        Alone(m)
    }
}

impl Drop for Alone {
    fn drop(&mut self) {
        if let Some(m) = &self.0 {
            unsafe { m.Leave() };
        }
    }
}

impl Pass {
    pub fn new(card: &Card) -> Result<Pass> {
        let (mut corners, mut light, mut want) = (None, None, None);
        let d = D3D11_BUFFER_DESC { ByteWidth: 16, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() };
        unsafe {
            card.dev.CreateVertexShader(include_bytes!("light.vs.bin"), None, Some(&mut corners))?;
            card.dev.CreatePixelShader(include_bytes!("light.ps.bin"), None, Some(&mut light))?;
            card.dev.CreateBuffer(&d, None, Some(&mut want))?;
        }
        match (corners, light, want) {
            (Some(corners), Some(light), Some(want)) => Ok(Pass { corners, light, want }),
            _ => Err(MF_E_UNEXPECTED.into()),
        }
    }

    /// The part of `from` that starts at `at`, brought to ordinary colours in all of `to` (w × h).
    pub fn draw(&self, card: &Card, from: &ID3D11Texture2D, at: (i32, i32), to: &ID3D11Texture2D, (w, h): (u32, u32), white: f32) -> Result<()> {
        let c = &card.ctx;
        let _alone = Alone::on(c);
        unsafe {
            let (mut picture, mut view) = (None, None);
            card.dev.CreateShaderResourceView(from, None, Some(&mut picture))?;
            card.dev.CreateRenderTargetView(to, None, Some(&mut view))?;
            let want = [white.max(0.1), at.0 as f32, at.1 as f32, 0.0];
            c.UpdateSubresource(&self.want, 0, None, want.as_ptr() as _, 0, 0);
            // (nothing an encoder may have left on)
            c.ClearState();
            c.OMSetRenderTargets(Some(&[view]), None);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: w as f32, Height: h as f32, MaxDepth: 1.0, ..Default::default() }]));
            c.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.VSSetShader(&self.corners, None);
            c.PSSetShader(&self.light, None);
            c.PSSetConstantBuffers(0, Some(&[Some(self.want.clone())]));
            c.PSSetShaderResources(0, Some(&[picture]));
            c.Draw(3, 0);
            // (Windows' picture is given back right after: nothing holds it any more)
            c.ClearState();
        }
        Ok(())
    }
}

/// `from`, in ordinary colours, read back.
fn read(card: &Card, pass: &Pass, from: &ID3D11Texture2D, (w, h): (u32, u32), white: f32) -> Result<Bgra> {
    let (to, back) = (card.texture(w, h, false)?, card.texture(w, h, true)?);
    pass.draw(card, from, (0, 0), &to, (w, h), white)?;
    let mut out = Bgra::new(w, h);
    let mut m = D3D11_MAPPED_SUBRESOURCE::default();
    unsafe {
        card.ctx.CopyResource(&back, &to);
        card.ctx.Map(&back, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
        // SAFETY: mapped until Unmap: `h` rows of RowPitch bytes
        let from = std::slice::from_raw_parts(m.pData as *const u8, m.RowPitch as usize * h as usize);
        for (row, line) in out.px.chunks_exact_mut(w as usize * 4).zip(from.chunks_exact(m.RowPitch as usize)) {
            row.copy_from_slice(&line[..w as usize * 4]);
        }
        card.ctx.Unmap(&back, 0);
    }
    Ok(out)
}

/// The card a screen hangs from, and the screen as this card knows it.
fn behind(monitor: isize) -> Option<(Card, IDXGIOutput)> {
    unsafe {
        let all: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        for a in 0.. {
            let adapter = all.EnumAdapters1(a).ok()?;
            for o in 0.. {
                let Ok(out) = adapter.EnumOutputs(o) else { break };
                if out.GetDesc().is_ok_and(|d| d.Monitor.0 as isize == monitor) {
                    return Some((Card::of(&adapter).ok()?, out));
                }
            }
        }
    }
    None
}

/// What a screen in HDR shows now, in ordinary colours and without the pointer. None: Windows does not give it (a turned
/// screen, a remote session, too many programs that copy it already), and GDI's picture is the one that is used.
pub fn still(m: &Monitor, white: f32) -> Option<Bgra> {
    let (card, out) = behind(m.handle)?;
    let size = (m.rect.w as u32, m.rect.h as u32);
    let pass = Pass::new(&card).ok()?;
    unsafe {
        let dup = out.cast::<IDXGIOutput5>().ok()?.DuplicateOutput1(&card.dev, 0, &[LINEAR, DXGI_FORMAT_B8G8R8A8_UNORM]).ok()?;
        // (a turned screen gives its picture unturned)
        if ![DXGI_MODE_ROTATION_IDENTITY, DXGI_MODE_ROTATION_UNSPECIFIED].contains(&dup.GetDesc().Rotation) {
            return None;
        }
        let begin = Instant::now();
        while begin.elapsed() < Duration::from_millis(300) {
            let (mut info, mut res) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
            match dup.AcquireNextFrame(100, &mut info, &mut res) {
                Ok(()) => {}
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => continue,
                Err(_) => return None,
            }
            let tex = res.and_then(|r| r.cast::<ID3D11Texture2D>().ok()).filter(|t| fits(t, size));
            let pic = tex.map(|t| read(&card, &pass, &t, size, white));
            let _ = dup.ReleaseFrame();
            match pic? {
                // (the first one is sometimes empty)
                Ok(p) if p.px.as_chunks::<4>().0.iter().any(|p| p[..3] != [0, 0, 0]) => return Some(p),
                Ok(_) => {}
                Err(_) => return None,
            }
        }
    }
    None
}

fn fits(t: &ID3D11Texture2D, (w, h): (u32, u32)) -> bool {
    let mut d = D3D11_TEXTURE2D_DESC::default();
    unsafe { t.GetDesc(&mut d) };
    (d.Width, d.Height, d.Format) == (w, h, LINEAR)
}

/// A picture as a screen in HDR would give it, `white` being its white. For the tests.
#[cfg(any(test, feature = "test-hook"))]
pub mod made {
    use super::*;

    /// (only what a screen gives: up to 65504, what is nearer to 0 than it can tell being 0)
    pub fn half(v: f32) -> u16 {
        let b = v.to_bits();
        let e = (b >> 23 & 0xff) as i32 - 112;
        let v = if e <= 0 { 0 } else { ((e as u32) << 10 | (b >> 13 & 0x3ff)) as u16 + (b >> 12 & 1) as u16 };
        v | (b >> 16 & 0x8000) as u16
    }

    pub fn linear(v: u8) -> f32 {
        let c = v as f32 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    }

    pub fn texture(card: &Card, px: &[[f32; 3]], (w, h): (u32, u32)) -> Result<ID3D11Texture2D> {
        let px: Vec<[u16; 4]> = px.iter().map(|p| [half(p[0]), half(p[1]), half(p[2]), half(1.0)]).collect();
        let d = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: LINEAR,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        assert!(px.len() == w as usize * h as usize);
        let first = D3D11_SUBRESOURCE_DATA { pSysMem: px.as_ptr() as _, SysMemPitch: w * 8, SysMemSlicePitch: 0 };
        let mut t = None;
        unsafe { card.dev.CreateTexture2D(&d, Some(&first), Some(&mut t))? };
        t.ok_or_else(|| MF_E_UNEXPECTED.into())
    }

    /// What ordinary windows drew, as such a screen gives it.
    pub fn lit(px: &[u8], white: f32) -> Vec<[f32; 3]> {
        let table: Vec<f32> = (0..=255).map(|v| linear(v) * white).collect();
        px.as_chunks::<4>().0.iter().map(|p| [table[p[2] as usize], table[p[1] as usize], table[p[0] as usize]]).collect()
    }

    /// There and back.
    #[cfg(feature = "test-hook")]
    pub fn through(b: &Bgra, white: f32) -> Option<Bgra> {
        let card = Card::new(crate::record::video::Way::Memory).ok()?;
        let from = texture(&card, &lit(&b.px, white), (b.w, b.h)).ok()?;
        read(&card, &Pass::new(&card).ok()?, &from, (b.w, b.h), white).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::video::Way;

    /// By Windows' own program for the cards, without any screen.
    fn shown(px: &[[f32; 3]], size: (u32, u32), white: f32) -> Bgra {
        let card = Card::new(Way::Memory).unwrap();
        let from = made::texture(&card, px, size).unwrap();
        read(&card, &Pass::new(&card).unwrap(), &from, size, white).unwrap()
    }

    #[test]
    fn what_ordinary_windows_drew_comes_out_exactly() {
        // every value of each colour, on screens of three brightnesses
        let drawn: Vec<u8> =
            (0..768u32).flat_map(|i| [[i as u8, 0, 90, 255], [200, i as u8, 7, 255], [i as u8, i as u8, i as u8, 255]][i as usize / 256]).collect();
        for white in [1.0, 2.5, 6.0] {
            assert!(shown(&made::lit(&drawn, white), (256, 3), white).px == drawn, "{white}");
        }
    }

    #[test]
    fn what_shines_more_keeps_its_hue() {
        let p = shown(&[[25.0, 12.5, 0.0], [10000.0, 10000.0, 10000.0], [-0.3, 2.5, f32::MIN_POSITIVE], [2.5, 2.5, 2.5]], (4, 1), 2.5);
        assert_eq!((p.at(0, 0), p.at(1, 0)), (Some((255, 188, 0)), Some((255, 255, 255))), "orange stays orange");
        assert_eq!((p.at(2, 0), p.at(3, 0)), (Some((0, 255, 0)), Some((255, 255, 255))));
    }

    #[test]
    fn a_part_of_the_screen_is_taken_from_its_corner() {
        let card = Card::new(Way::Memory).unwrap();
        let px: Vec<[f32; 3]> = (0..64 * 48).map(|i| if (i % 64, i / 64) == (20, 10) { [1.0; 3] } else { [0.0; 3] }).collect();
        let (from, to, back) = (made::texture(&card, &px, (64, 48)).unwrap(), card.texture(8, 6, false).unwrap(), card.texture(8, 6, true).unwrap());
        Pass::new(&card).unwrap().draw(&card, &from, (18, 7), &to, (8, 6), 1.0).unwrap();
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        let lit: Vec<(usize, usize)> = unsafe {
            card.ctx.CopyResource(&back, &to);
            card.ctx.Map(&back, 0, D3D11_MAP_READ, 0, Some(&mut m)).unwrap();
            let all = std::slice::from_raw_parts(m.pData as *const u8, m.RowPitch as usize * 6);
            (0..48).map(|i| (i % 8, i / 8)).filter(|(x, y)| all[y * m.RowPitch as usize + x * 4] > 0).collect()
        };
        assert_eq!(lit, [(2, 3)]);
    }

    #[test]
    fn which_screens_have_more_light() {
        assert!(hdr(0b0011) && hdr(0b1010));
        assert!(!hdr(0b0001), "it could, but it is off");
        assert!(!hdr(0b0111), "truer colours only");
        assert_eq!(white(0), None, "no such screen");
        // what this PC says of its own, whatever it is (nothing of the screens is looked at)
        for m in crate::screen::monitors() {
            let begin = Instant::now();
            let w = white(m.handle);
            eprintln!("a screen: {w:?}, asked in {:.2} ms", begin.elapsed().as_secs_f32() * 1000.0);
            assert!(w.is_none_or(|w| (0.5..=20.0).contains(&w)));
        }
    }
}
