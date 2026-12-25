//! A game on a screen that shows more light than an ordinary one (HDR): its picture is brought to the light of an
//! ordinary video, or the clip would be pale and burnt out everywhere else. One pass of the graphics card, only there.
//!
//! What such a screen shows is linear, 1.0 being 80 nits; the white of ordinary windows is `white` times that. Colours
//! up to 80 % of that white stay as they are; past it the brightest of red, green and blue is pressed under the top and
//! the two others follow, so that a flame stays orange.
//!
//! The two small programs of the card were compiled once from [`SOURCE`] (`plume-replay --shaders`, a test build).

use super::{card::Card, grab::Shot};
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::{
            Direct3D::D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
            Direct3D11::*,
            Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
        },
        Media::MediaFoundation::MF_E_UNEXPECTED,
    },
    core::Result,
};

#[cfg(any(test, feature = "test-hook"))]
pub const SOURCE: &str = r"
Texture2D<float4> picture : register(t0);
cbuffer Want : register(b0) { float white; float x; float y; float none; };

float4 corners(uint n : SV_VertexID) : SV_Position {
    return float4(n == 2 ? 3 : -1, n == 1 ? 3 : -1, 0, 1);
}

float4 tone(float4 at : SV_Position) : SV_Target {
    float3 c = clamp(picture.Load(int3(at.xy + float2(x, y), 0)).rgb, 0, 10000) / white;
    float most = max(c.r, max(c.g, c.b));
    if (most > 0.8) {
        float over = (most - 0.8) / 0.2;
        c *= (0.8 + 0.2 * over / (1 + over)) / most;
    }
    float3 low = c * 12.92;
    float3 high = 1.055 * pow(abs(c), 1 / 2.4) - 0.055;
    return float4(c <= 0.0031308 ? low : high, 1);
}
";

const CORNERS: &[u8] = include_bytes!("tone.vs.bin");
const TONE: &[u8] = include_bytes!("tone.ps.bin");

pub struct Tone {
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    corners: ID3D11VertexShader,
    tone: ID3D11PixelShader,
    want: ID3D11Buffer,
    white: f32,
    /// The finished picture, of the size of what is recorded.
    out: Option<(ID3D11Texture2D, ID3D11RenderTargetView, (u32, u32))>,
}

fn none() -> windows::core::Error {
    MF_E_UNEXPECTED.into()
}

impl Tone {
    /// `white`: how bright the white of ordinary windows is on this screen (1: 80 nits).
    pub fn new(card: &Card, white: f32) -> Result<Tone> {
        let (mut corners, mut tone, mut want) = (None, None, None);
        let d = D3D11_BUFFER_DESC { ByteWidth: 16, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() };
        unsafe {
            card.dev.CreateVertexShader(CORNERS, None, Some(&mut corners))?;
            card.dev.CreatePixelShader(TONE, None, Some(&mut tone))?;
            card.dev.CreateBuffer(&d, None, Some(&mut want))?;
        }
        Ok(Tone {
            dev: card.dev.clone(),
            ctx: card.ctx.clone(),
            corners: corners.ok_or_else(none)?,
            tone: tone.ok_or_else(none)?,
            want: want.ok_or_else(none)?,
            white: white.max(0.5),
            out: None,
        })
    }

    /// The recorded part of this picture, in the light of an ordinary video.
    pub fn apply(&mut self, shot: &Shot) -> Result<(ID3D11Texture2D, RECT)> {
        let (w, h) = shot.size();
        if self.out.as_ref().is_none_or(|o| o.2 != (w, h)) {
            let d = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                ..Default::default()
            };
            let (mut tex, mut view) = (None, None);
            unsafe {
                self.dev.CreateTexture2D(&d, None, Some(&mut tex))?;
                let tex: ID3D11Texture2D = tex.ok_or_else(none)?;
                self.dev.CreateRenderTargetView(&tex, None, Some(&mut view))?;
                self.out = Some((tex, view.ok_or_else(none)?, (w, h)));
            }
        }
        let Some((tex, view, _)) = &self.out else { return Err(none()) };
        unsafe {
            let mut picture = None;
            self.dev.CreateShaderResourceView(&shot.tex, None, Some(&mut picture))?;
            let want = [self.white, shot.part.left as f32, shot.part.top as f32, 0.0];
            let c = &self.ctx;
            c.UpdateSubresource(&self.want, 0, None, want.as_ptr() as _, 0, 0);
            Card::clean(c);
            c.OMSetRenderTargets(Some(&[Some(view.clone())]), None);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: w as f32, Height: h as f32, MaxDepth: 1.0, ..Default::default() }]));
            c.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.VSSetShader(&self.corners, None);
            c.PSSetShader(&self.tone, None);
            c.PSSetConstantBuffers(0, Some(&[Some(self.want.clone())]));
            c.PSSetShaderResources(0, Some(&[picture]));
            c.Draw(3, 0);
            // (Windows' picture is given back right after: nothing may still hold it)
            c.PSSetShaderResources(0, Some(&[None]));
            c.OMSetRenderTargets(None, None);
        }
        Ok((tex.clone(), RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 }))
    }
}

#[cfg(feature = "test-hook")]
pub const PROGRAMS: [(&str, &str, &str); 2] = [("corners\0", "vs_4_0\0", "tone.vs.bin"), ("tone\0", "ps_4_0\0", "tone.ps.bin")];

/// Compiles programs of the card (their name, kind and file) and puts them in `folder`.
#[cfg(feature = "test-hook")]
pub fn compile(source: &str, programs: &[(&str, &str, &str)], folder: &std::path::Path) -> Result<()> {
    use windows::{
        Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile},
        core::PCSTR,
    };
    for (entry, kind, file) in programs {
        let (mut code, mut said) = (None, None);
        unsafe {
            let r = D3DCompile(
                source.as_ptr() as _,
                source.len(),
                PCSTR::null(),
                None,
                None,
                PCSTR(entry.as_ptr()),
                PCSTR(kind.as_ptr()),
                D3DCOMPILE_OPTIMIZATION_LEVEL3,
                0,
                &mut code,
                Some(&mut said),
            );
            let bytes =
                |b: &windows::Win32::Graphics::Direct3D::ID3DBlob| std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()).to_vec();
            if let Some(s) = &said {
                eprintln!("{}", String::from_utf8_lossy(&bytes(s)));
            }
            r?;
            let code = code.ok_or_else(none)?;
            let _ = std::fs::write(folder.join(file), bytes(&code));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    /// The same curve as the card's program, to know what it is worth.
    fn curve(c: f64) -> f64 {
        if c <= 0.8 { c } else { 0.8 + 0.2 * ((c - 0.8) / 0.2) / (1.0 + (c - 0.8) / 0.2) }
    }

    #[test]
    fn the_brightest_stays_under_the_top_and_in_order() {
        let mut last = 0.0;
        for i in 0..2000 {
            let v = curve(i as f64 / 100.0);
            assert!(v >= last && v < 1.0, "{i}");
            last = v;
        }
        assert!((curve(1.0) - 0.9).abs() < 1e-9, "the white of a window stays nearly white");
        assert!(super::SOURCE.contains("0.8 + 0.2 * over / (1 + over)"));
    }
}
