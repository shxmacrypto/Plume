//! A picture of the screen painted straight into the two planes of the encoder's own (NV12, BT.709): its light, then
//! its colours. Two small programs of the graphics card that read each point as few times as can be. The card's video
//! processor does the same for more: a fifth more of the processor, some 30 MB, and more of the game's pictures where the
//! two share one card's power (measured on Intel). It takes over where a card cannot paint there: [`Planes::new`] paints
//! one of the encoder's pictures first, and looks at what came out.
//!
//! The programs were compiled once from [`SOURCE`] (`plume-replay --shaders`, a test build).

use super::card::Card;
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::{
            Direct3D::D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
            Direct3D11::*,
            Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R8G8_UNORM, DXGI_SAMPLE_DESC},
        },
        Media::MediaFoundation::{MF_E_INVALIDMEDIATYPE, MF_E_UNEXPECTED},
    },
    core::Result,
};

/// All in parts of the whole picture: `from`, `size`: what is kept of it; `next`: one point of the video; `edge`: the
/// first and the last points that may be read. `…4`: for a video smaller than the picture.
#[cfg(any(test, feature = "test-hook"))]
pub const SOURCE: &str = r"
Texture2D<float4> picture : register(t0);
SamplerState smooth : register(s0);
cbuffer Want : register(b0) { float2 from; float2 size; float4 edge; float2 next; float2 none; };

struct Corner { float4 at : SV_Position; float2 p : TEXCOORD0; };

Corner corners(uint n : SV_VertexID) {
    float2 c = float2(n == 1 ? 2 : 0, n == 2 ? 2 : 0);
    Corner o;
    o.at = float4(c.x * 2 - 1, 1 - c.y * 2, 0, 1);
    o.p = from + c * size;
    return o;
}

float3 at(float2 p, float x, float y) {
    return picture.Sample(smooth, clamp(p + next * float2(x, y), edge.xy, edge.zw)).rgb;
}

float light(float3 c) {
    return dot(c, float3(0.2126, 0.7152, 0.0722));
}

float bright(Corner i) : SV_Target {
    return 16.0 / 255 + 219.0 / 255 * light(at(i.p, 0, 0));
}

float bright4(Corner i) : SV_Target {
    float3 c = at(i.p, -0.25, -0.25) + at(i.p, 0.25, -0.25) + at(i.p, -0.25, 0.25) + at(i.p, 0.25, 0.25);
    return 16.0 / 255 + 219.0 / 255 * light(c * 0.25);
}

// (a point of colour stands for four points of the video, and sits on the two of the left)
float2 tint(float3 c) {
    float y = light(c);
    return 128.0 / 255 + 224.0 / 255 * float2((c.b - y) / 1.8556, (c.r - y) / 1.5748);
}

float2 colour(Corner i) : SV_Target {
    return tint(0.5 * (at(i.p, 0, 0) + at(i.p, -1, 0)));
}

float2 colour4(Corner i) : SV_Target {
    return tint(0.25 * (at(i.p, 0, -0.5) + at(i.p, -1, -0.5) + at(i.p, 0, 0.5) + at(i.p, -1, 0.5)));
}
";

/// What to compile: the program, its kind, its file.
#[cfg(feature = "test-hook")]
pub const PROGRAMS: [(&str, &str, &str); 5] = [
    ("corners\0", "vs_4_0\0", "planes.vs.bin"),
    ("bright\0", "ps_4_0\0", "planes.bright.bin"),
    ("colour\0", "ps_4_0\0", "planes.colour.bin"),
    ("bright4\0", "ps_4_0\0", "planes.bright4.bin"),
    ("colour4\0", "ps_4_0\0", "planes.colour4.bin"),
];

const CORNERS: &[u8] = include_bytes!("planes.vs.bin");
const BRIGHT: &[u8] = include_bytes!("planes.bright.bin");
const COLOUR: &[u8] = include_bytes!("planes.colour.bin");
const BRIGHT4: &[u8] = include_bytes!("planes.bright4.bin");
const COLOUR4: &[u8] = include_bytes!("planes.colour4.bin");

pub struct Planes {
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    corners: ID3D11VertexShader,
    /// Light and colours, as many points read as painted; then for a video that is smaller.
    same: [ID3D11PixelShader; 2],
    smaller: [ID3D11PixelShader; 2],
    smooth: ID3D11SamplerState,
    want: ID3D11Buffer,
    /// What `want` holds now.
    held: [f32; 12],
}

/// The two planes of a picture of the encoder: light, colours.
#[derive(Clone)]
pub struct Two([ID3D11RenderTargetView; 2]);

fn none() -> windows::core::Error {
    MF_E_UNEXPECTED.into()
}

impl Planes {
    /// An error: this card cannot, or does it wrong. It is tried on a picture the encoder will really be given (`slice` of
    /// `tex`, for a video of `video` points): some drivers are right on a small plain one and wrong on those.
    pub fn new(card: &Card, tex: &ID3D11Texture2D, slice: u32, video: (u32, u32)) -> Result<Planes> {
        let mut p = Planes::programs(card)?;
        if p.right(tex, slice, video)? { Ok(p) } else { Err(MF_E_INVALIDMEDIATYPE.into()) }
    }

    fn programs(card: &Card) -> Result<Planes> {
        let program = |code: &[u8]| {
            let mut p = None;
            unsafe { card.dev.CreatePixelShader(code, None, Some(&mut p))? };
            p.ok_or_else(none)
        };
        let (mut corners, mut smooth, mut want) = (None, None, None);
        let d = D3D11_BUFFER_DESC { ByteWidth: 48, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() };
        let s = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_LINEAR_MIP_POINT,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            ..Default::default()
        };
        unsafe {
            card.dev.CreateVertexShader(CORNERS, None, Some(&mut corners))?;
            card.dev.CreateSamplerState(&s, Some(&mut smooth))?;
            card.dev.CreateBuffer(&d, None, Some(&mut want))?;
        }
        Ok(Planes {
            dev: card.dev.clone(),
            ctx: card.ctx.clone(),
            corners: corners.ok_or_else(none)?,
            same: [program(BRIGHT)?, program(COLOUR)?],
            smaller: [program(BRIGHT4)?, program(COLOUR4)?],
            smooth: smooth.ok_or_else(none)?,
            want: want.ok_or_else(none)?,
            held: [0.0; 12],
        })
    }

    /// The planes of the picture `slice` of `tex`.
    pub fn planes(&self, tex: &ID3D11Texture2D, slice: u32) -> Result<Two> {
        let one = |f: DXGI_FORMAT| {
            let d = D3D11_RENDER_TARGET_VIEW_DESC {
                Format: f,
                ViewDimension: D3D11_RTV_DIMENSION_TEXTURE2DARRAY,
                Anonymous: D3D11_RENDER_TARGET_VIEW_DESC_0 { Texture2DArray: D3D11_TEX2D_ARRAY_RTV { MipSlice: 0, FirstArraySlice: slice, ArraySize: 1 } },
            };
            let mut v = None;
            unsafe { self.dev.CreateRenderTargetView(tex, Some(&d), Some(&mut v))? };
            v.ok_or_else(none)
        };
        Ok(Two([one(DXGI_FORMAT_R8_UNORM)?, one(DXGI_FORMAT_R8G8_UNORM)?]))
    }

    /// A picture to paint from.
    pub fn source(&self, tex: &ID3D11Texture2D) -> Result<ID3D11ShaderResourceView> {
        let mut v = None;
        unsafe { self.dev.CreateShaderResourceView(tex, None, Some(&mut v))? };
        v.ok_or_else(none)
    }

    /// `part` of a picture of `from` points goes in `to`, in a video of `all` points; black around. (`to`: even numbers.)
    pub fn paint(&mut self, picture: &ID3D11ShaderResourceView, from: (u32, u32), part: &RECT, two: &Two, all: (u32, u32), to: &RECT) {
        let [fw, fh] = [from.0, from.1].map(|v| v.max(1) as f32);
        let [l, t, r, b] = [part.left, part.top, part.right, part.bottom].map(|v| v as f32);
        let [tw, th] = [to.right - to.left, to.bottom - to.top].map(|v| v.max(1) as f32);
        let (w, h) = (r - l, b - t);
        // (nothing is read outside the part: beside the inside of a window, there is its frame)
        let edge = [(l + 0.5) / fw, (t + 0.5) / fh, (r - 0.5) / fw, (b - 0.5) / fh];
        let want = [l / fw, t / fh, w / fw, h / fh, edge[0], edge[1], edge[2], edge[3], w / fw / tw, h / fh / th, 0.0, 0.0];
        let whole = to.left == 0 && to.top == 0 && (to.right, to.bottom) == (all.0 as i32, all.1 as i32);
        let programs = if smaller(w / tw) || smaller(h / th) { &self.smaller } else { &self.same };
        let c = &self.ctx;
        unsafe {
            if self.held != want {
                c.UpdateSubresource(&self.want, 0, None, want.as_ptr() as _, 0, 0);
                self.held = want;
            }
            if !whole {
                c.ClearRenderTargetView(&two.0[0], &[16.0 / 255.0; 4]);
                c.ClearRenderTargetView(&two.0[1], &[128.0 / 255.0; 4]);
            }
            Card::clean(c);
            c.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.VSSetShader(&self.corners, None);
            c.VSSetConstantBuffers(0, Some(&[Some(self.want.clone())]));
            c.PSSetConstantBuffers(0, Some(&[Some(self.want.clone())]));
            c.PSSetSamplers(0, Some(&[Some(self.smooth.clone())]));
            for (n, k) in [(0, 1.0), (1, 0.5)] {
                c.OMSetRenderTargets(Some(&[Some(two.0[n].clone())]), None);
                c.PSSetShaderResources(0, Some(&[Some(picture.clone())]));
                let v =
                    D3D11_VIEWPORT { TopLeftX: to.left as f32 * k, TopLeftY: to.top as f32 * k, Width: tw * k, Height: th * k, MinDepth: 0.0, MaxDepth: 1.0 };
                c.RSSetViewports(Some(&[v]));
                c.PSSetShader(&programs[n], None);
                c.Draw(3, 0);
            }
            // (Windows' picture is given back right after, and the encoder reads the other: nothing may hold them, and the
            // card is asked now, not when the encoder comes: Windows may draw the next picture over this one)
            c.PSSetShaderResources(0, Some(&[None]));
            c.OMSetRenderTargets(None, None);
            c.Flush();
        }
    }

    /// Paints four colours and looks at what came out: a card that does it wrong is not used so.
    fn right(&mut self, on: &ID3D11Texture2D, slice: u32, video: (u32, u32)) -> Result<bool> {
        let near = |a: &[u8; 3], b: &[u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 3);
        let four = |got: &[[u8; 3]; 5]| got[..4].iter().zip(&TRIED).all(|(g, t)| near(g, &t.1));
        // over the whole video; then small, with black around: other programs, and the planes are emptied
        let whole = self.tried(on, slice, video, &RECT { left: 0, top: 0, right: video.0 as i32, bottom: video.1 as i32 })?;
        let part = self.tried(on, slice, video, &RECT { left: 16, top: 8, right: 38, bottom: 30 })?;
        Ok(four(&whole) && near(&whole[4], &TRIED[0].1) && four(&part) && near(&part[4], &[16, 128, 128]))
    }

    /// What is in the middle of each of the four colours, once painted in the part `to` of a video (the picture `slice` of
    /// `on`), and in its corner.
    fn tried(&mut self, on: &ID3D11Texture2D, slice: u32, video: (u32, u32), to: &RECT) -> Result<[[u8; 3]; 5]> {
        let half = SIDE as usize / 2;
        let points: Vec<u32> = (0..(SIDE * SIDE) as usize).map(|i| TRIED[(i / SIDE as usize / half) * 2 + i % SIDE as usize / half].0).collect();
        let d = |(w, h), format, usage: D3D11_USAGE, bind: i32, cpu: i32| D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: usage,
            BindFlags: bind as u32,
            CPUAccessFlags: cpu as u32,
            MiscFlags: 0,
        };
        let make = |d: &D3D11_TEXTURE2D_DESC, data: Option<*const D3D11_SUBRESOURCE_DATA>| {
            let mut t = None;
            unsafe { self.dev.CreateTexture2D(d, data, Some(&mut t))? };
            t.ok_or_else(none)
        };
        let data = D3D11_SUBRESOURCE_DATA { pSysMem: points.as_ptr() as _, SysMemPitch: SIDE * 4, SysMemSlicePitch: 0 };
        let from = make(&d((SIDE, SIDE), DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_USAGE_IMMUTABLE, D3D11_BIND_SHADER_RESOURCE.0, 0), Some(&data))?;
        // (the encoder's pictures may be a little larger than the video)
        let mut size = D3D11_TEXTURE2D_DESC::default();
        unsafe { on.GetDesc(&mut size) };
        let back = make(&d((size.Width, size.Height), DXGI_FORMAT_NV12, D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0), None)?;
        let (picture, two) = (self.source(&from)?, self.planes(on, slice)?);
        self.paint(&picture, (SIDE, SIDE), &RECT { left: 0, top: 0, right: SIDE as i32, bottom: SIDE as i32 }, &two, video, to);
        unsafe {
            self.ctx.CopySubresourceRegion(&back, 0, 0, 0, 0, on, slice, None);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx.Map(&back, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            let (line, w, h) = (m.RowPitch as usize, size.Width as usize, size.Height as usize);
            // SAFETY: the light of the picture, then its colours, half as many lines, each of `line` bytes; ours until Unmap
            let b = std::slice::from_raw_parts(m.pData as *const u8, line * (h + h / 2 - 1) + w);
            let look = |x: usize, y: usize| {
                let c = line * (h + y / 2) + (x & !1);
                [b[y * line + x], b[c], b[c + 1]]
            };
            let (l, t) = (to.left as usize, to.top as usize);
            let (w, h) = (to.right as usize - l, to.bottom as usize - t);
            let got =
                [look(l + w / 4, t + h / 4), look(l + w * 3 / 4, t + h / 4), look(l + w / 4, t + h * 3 / 4), look(l + w * 3 / 4, t + h * 3 / 4), look(1, 1)];
            self.ctx.Unmap(&back, 0);
            Ok(got)
        }
    }
}

/// The picture has clearly more points than the video. (Twice as many each way: one look between four points is enough.)
fn smaller(k: f32) -> bool {
    k > 1.05 && (k - 2.0).abs() > 0.02
}

/// The small picture is a square of so many points.
const SIDE: u32 = 64;
/// Its colours (white, red, blue, grey), and what they are in a video: light, blue, red.
const TRIED: [(u32, [u8; 3]); 4] =
    [(0xFFFF_FFFF, [235, 128, 128]), (0xFFFF_0000, [63, 102, 240]), (0xFF00_00FF, [32, 240, 118]), (0xFF80_8080, [126, 128, 128])];

#[cfg(test)]
mod tests {
    use super::*;

    /// What a video says of a colour (BT.709, the usual range).
    fn said(c: u32) -> [u8; 3] {
        let [b, g, r, _] = c.to_le_bytes().map(|v| v as f64 / 255.0);
        let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        [16.0 + 219.0 * y, 128.0 + 224.0 * (b - y) / 1.8556, 128.0 + 224.0 * (r - y) / 1.5748].map(|v| v.round() as u8)
    }

    #[test]
    fn the_colours_tried_are_those_of_the_standard() {
        assert!(TRIED.iter().all(|(c, v)| said(*c) == *v), "{:?}", TRIED.map(|t| said(t.0)));
    }

    #[test]
    fn this_card_paints_them_right() {
        // (no card here: nothing to try)
        let Ok(card) = Card::of(windows::Win32::Graphics::Gdi::HMONITOR(crate::engine::main_screen() as _)) else { return };
        let Ok(mut p) = Planes::programs(&card) else { return };
        let r = |left, top, right, bottom| RECT { left, top, right, bottom };
        // whole, with black on the sides, half as large, a third as large with black above, larger
        for (video, to, black) in [
            ((64, 64), r(0, 0, 64, 64), false),
            ((128, 64), r(32, 0, 96, 64), true),
            ((32, 32), r(0, 0, 32, 32), false),
            ((64, 48), r(16, 8, 38, 30), true),
            ((160, 160), r(0, 0, 160, 160), false),
        ] {
            let d = D3D11_TEXTURE2D_DESC {
                Width: video.0,
                Height: video.1,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_NV12,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                ..Default::default()
            };
            let mut on = None;
            // (a card that has no such pictures: nothing to try)
            if unsafe { card.dev.CreateTexture2D(&d, None, Some(&mut on)) }.is_err() {
                return;
            }
            let got = p.tried(on.as_ref().unwrap(), 0, video, &to).unwrap();
            for (g, (c, want)) in got.iter().zip(&TRIED) {
                assert!(g.iter().zip(want).all(|(a, b)| a.abs_diff(*b) <= 3), "{video:?} {c:x}: {g:?}, not {want:?}");
            }
            assert_eq!(got[4], if black { [16, 128, 128] } else { got[0] }, "{video:?}");
        }
    }

    #[test]
    fn a_smaller_video_reads_more_points() {
        assert_eq!([1.0, 0.5, 1.333, 2.0, 3.0, 1.02].map(smaller), [false, false, true, false, true, false]);
    }
}
