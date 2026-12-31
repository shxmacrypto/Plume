//! A made-up game for the measures: it draws as many pictures as the graphics card can, out of sight, and says how
//! many. Run with and without a capture beside it, it tells what the capture really costs.
//! `plume-replay --load <seconds> [milliseconds of work per picture]`
//!
//! `plume-replay --game <seconds> [width] [height] [resize after] [close after]`: the same with a real window, laid beside
//! all the screens (nobody sees it, it never has the keyboard): what Windows gives of a window can be tried without a game.
//! With `PLUME_GAME_BEEP`, it is white and hums, too low and too soft to be heard, for a tenth of a second at each second.

use windows::{
    Win32::Graphics::{
        Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST, Fxc::D3DCompile},
        Direct3D11::*,
        Dxgi::Common::*,
    },
    core::s,
};

const SHADER: &str = r"
cbuffer P : register(b0) { float t; uint n; float2 pad; };
float4 vs(uint i : SV_VertexID) : SV_Position { return float4(float2(i == 1 ? 3 : -1, i == 2 ? -3 : 1), 0, 1); }
float4 ps(float4 p : SV_Position) : SV_Target {
    float2 z = p.xy / float2(960, 540) - 1, c = float2(0.3 + 0.1 * sin(t), 0.5);
    float a = 0;
    [loop] for (uint i = 0; i < n; i++) { z = float2(z.x * z.x - z.y * z.y, 2 * z.x * z.y) + c; z = frac(z * 0.73); a += z.x * 0.01; }
    return float4(frac(a), z, 1);
}";

pub fn main(secs: f64, work: f64) {
    unsafe {
        let (mut dev, mut ctx) = (None, None);
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            Default::default(),
            D3D11_CREATE_DEVICE_FLAG(0),
            None,
            D3D11_SDK_VERSION,
            Some(&mut dev),
            None,
            Some(&mut ctx),
        )
        .unwrap();
        let (dev, ctx) = (dev.unwrap(), ctx.unwrap());
        let code = |entry, kind| {
            let mut b = None;
            D3DCompile(SHADER.as_ptr() as _, SHADER.len(), None, None, None, entry, kind, 0, 0, &mut b, None).unwrap();
            let b = b.unwrap();
            std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()).to_vec()
        };
        let (mut vs, mut ps) = (None, None);
        dev.CreateVertexShader(&code(s!("vs"), s!("vs_5_0")), None, Some(&mut vs)).unwrap();
        dev.CreatePixelShader(&code(s!("ps"), s!("ps_5_0")), None, Some(&mut ps)).unwrap();
        let d = D3D11_TEXTURE2D_DESC {
            Width: 1920,
            Height: 1080,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            ..Default::default()
        };
        let (mut tex, mut view) = (None, None);
        dev.CreateTexture2D(&d, None, Some(&mut tex)).unwrap();
        dev.CreateRenderTargetView(&tex.unwrap(), None, Some(&mut view)).unwrap();
        let b = D3D11_BUFFER_DESC { ByteWidth: 16, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() };
        let mut cb = None;
        dev.CreateBuffer(&b, None, Some(&mut cb)).unwrap();
        let cb = cb.unwrap();
        let q = D3D11_QUERY_DESC { Query: D3D11_QUERY_EVENT, MiscFlags: 0 };
        let mut wait: Vec<ID3D11Query> = vec![];
        for _ in 0..2 {
            let mut o = None;
            dev.CreateQuery(&q, Some(&mut o)).unwrap();
            wait.push(o.unwrap());
        }
        let mut n = 40u32;
        let mut frame = 0usize;
        let draw = |n: u32, frame: usize| {
            let p = [(frame as f32 * 0.01).to_bits(), n, 0, 0];
            ctx.UpdateSubresource(&cb, 0, None, p.as_ptr() as _, 0, 0);
            ctx.OMSetRenderTargets(Some(&[view.clone()]), None);
            ctx.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: 1920.0, Height: 1080.0, MaxDepth: 1.0, ..Default::default() }]));
            ctx.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(vs.as_ref(), None);
            ctx.PSSetShader(ps.as_ref(), None);
            ctx.PSSetConstantBuffers(0, Some(&[Some(cb.clone())]));
            ctx.Draw(3, 0);
            let q = &wait[frame % 2];
            ctx.End(q);
            ctx.Flush();
            // (the picture before the last one is over: two at most wait for the card, as in a game)
            let old = &wait[(frame + 1) % 2];
            if frame > 0 {
                let mut done = 0u32;
                while ctx.GetData(old, Some(&mut done as *mut u32 as _), 4, 0).is_ok() && done == 0 {
                    std::thread::sleep(std::time::Duration::from_micros(200));
                }
            }
        };
        // the work of a picture, found in the first second
        let begin = std::time::Instant::now();
        if let Ok(v) = std::env::var("PLUME_LOAD_N") {
            n = v.parse().unwrap_or(n);
            while begin.elapsed().as_secs_f64() < 1.0 {
                draw(n, frame);
                frame += 1;
            }
        } else {
            while begin.elapsed().as_secs_f64() < 2.0 {
                let t = std::time::Instant::now();
                for _ in 0..10 {
                    draw(n, frame);
                    frame += 1;
                }
                let ms = t.elapsed().as_secs_f64() * 100.0;
                n = ((n as f64 * (work / ms).clamp(0.5, 2.0)) as u32).clamp(1, 1 << 20);
            }
        }
        let (t0, first) = (std::time::Instant::now(), frame);
        let mut times = vec![];
        let mut last = t0;
        while t0.elapsed().as_secs_f64() < secs {
            draw(n, frame);
            frame += 1;
            let now = std::time::Instant::now();
            times.push((now - last).as_secs_f64() * 1000.0);
            last = now;
        }
        times.sort_by(f64::total_cmp);
        let worst = &times[times.len() * 99 / 100..];
        println!(
            "{:.2} fps, 1% low {:.2}, n {n}",
            (frame - first) as f64 / t0.elapsed().as_secs_f64(),
            1000.0 / (worst.iter().sum::<f64>() / worst.len().max(1) as f64)
        );
    }
}

/// Hums at each second of the PC's clock (50 Hz, a thousandth of the loudest: nobody hears it). Each sample is chosen by
/// the moment the sound card will play it: what a clip makes of it can then be compared with the white picture.
fn hum() -> windows::core::Result<()> {
    use crate::engine::clock::SECOND;
    use windows::Win32::{Media::Audio::*, System::Com::*};
    const RATE: u32 = 48_000;
    let format = WAVEFORMATEX { wFormatTag: 3, nChannels: 2, nSamplesPerSec: RATE, nAvgBytesPerSec: RATE * 8, nBlockAlign: 8, wBitsPerSample: 32, cbSize: 0 };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let client: IAudioClient = all.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?;
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            1_000_000,
            0,
            &format,
            None,
        )?;
        let out: IAudioRenderClient = client.GetService()?;
        let clock: IAudioClock = client.GetService()?;
        let (hz, room, mut given) = (clock.GetFrequency()? as f64, client.GetBufferSize()?, 0u64);
        client.Start()?;
        let mix = client.GetMixFormat()?;
        println!("the card mixes {} channels at {}", { (*mix).nChannels }, { (*mix).nSamplesPerSec });
        CoTaskMemFree(Some(mix as _));
        let (t0, mut said) = (crate::engine::clock::now(), 0);
        loop {
            // (played until now, and when that was)
            let (mut played, mut at) = (0u64, 0u64);
            clock.GetPosition(&mut played, Some(&mut at))?;
            if at as i64 - t0 > said * SECOND {
                said += 1;
                println!(
                    "hum: {:.4} s, played {:.4} s, given {:.4} s, {room} frames of room, {hz} a second",
                    (at as i64 - t0) as f64 / 1e7,
                    played as f64 / hz,
                    given as f64 / RATE as f64
                );
            }
            let n = room - client.GetCurrentPadding()?;
            let to = std::slice::from_raw_parts_mut(out.GetBuffer(n)? as *mut [f32; 2], n as usize);
            let first = at as i64 + ((given as f64 / RATE as f64 - played as f64 / hz) * SECOND as f64) as i64;
            for (i, f) in to.iter_mut().enumerate() {
                let into = (first + i as i64 * SECOND / RATE as i64).rem_euclid(SECOND) as f32 / SECOND as f32;
                *f = [if into < 0.1 { (into * 50.0 * std::f32::consts::TAU).sin() * 0.001 } else { 0.0 }; 2];
            }
            out.ReleaseBuffer(n, 0)?;
            given += n as u64;
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}

/// A window with a moving bar, beside the screens. It prints its handle, for `--bench <seconds> window:<handle>`.
pub fn window(secs: f64, w: i32, h: i32, resize: f64, close: f64) {
    use windows::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        Graphics::Dxgi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            WindowsAndMessaging::*,
        },
    };
    use windows::core::{Interface, w as wide};
    extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(h, m, w, l) }
    }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let me = GetModuleHandleW(None).unwrap();
        let class = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: me.into(), lpszClassName: wide!("PlumeReplayMadeUpGame"), ..Default::default() };
        RegisterClassW(&class);
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN) + 3000;
        // (PLUME_GAME_SEEN: as a real game is made, for the watch to find it)
        let look = if std::env::var_os("PLUME_GAME_SEEN").is_some() { WINDOW_EX_STYLE::default() } else { WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE };
        let hwnd = CreateWindowExW(look, class.lpszClassName, wide!("A made-up game"), WS_POPUP, x, 0, w, h, None, None, Some(me.into()), None).unwrap();
        let (mut dev, mut ctx) = (None, None);
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            Default::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut dev),
            None,
            Some(&mut ctx),
        )
        .unwrap();
        let (dev, ctx) = (dev.unwrap(), ctx.unwrap().cast::<ID3D11DeviceContext1>().unwrap());
        let factory: IDXGIFactory2 = dev.cast::<IDXGIDevice>().unwrap().GetAdapter().unwrap().GetParent().unwrap();
        let d = DXGI_SWAP_CHAIN_DESC1 {
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            ..Default::default()
        };
        let chain = factory.CreateSwapChainForHwnd(&dev, hwnd, &d, None, None).unwrap();
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        println!("window {} at {x}", hwnd.0 as isize);
        let _ = std::io::Write::flush(&mut std::io::stdout());
        // (PLUME_GAME_FPS: at a pace of its own, not the screen's)
        let pace: Option<f64> = std::env::var("PLUME_GAME_FPS").ok().and_then(|v| v.parse().ok());
        let nap = crate::engine::grab::Timer::new().unwrap();
        let beeps = std::env::var_os("PLUME_GAME_BEEP").is_some();
        if beeps {
            std::thread::spawn(|| println!("no hum: {:?}", hum()));
        }
        let mut was = false;
        let (t0, mut n, mut size, mut resized) = (std::time::Instant::now(), 0i32, (w, h), false);
        while t0.elapsed().as_secs_f64() < secs.min(close) {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
            if !resized && t0.elapsed().as_secs_f64() > resize {
                resized = true;
                size = (w * 2 / 3, h * 2 / 3);
                let _ = SetWindowPos(hwnd, None, x, 0, size.0, size.1, SWP_NOACTIVATE | SWP_NOZORDER);
                chain.ResizeBuffers(0, 0, 0, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0)).unwrap();
                println!("resized to {size:?}");
            }
            let into = || crate::engine::clock::now().rem_euclid(crate::engine::clock::SECOND);
            let white = beeps && into() < crate::engine::clock::SECOND / 10;
            {
                let back: ID3D11Texture2D = chain.GetBuffer(0).unwrap();
                let mut view = None;
                dev.CreateRenderTargetView(&back, None, Some(&mut view)).unwrap();
                let view = view.unwrap();
                ctx.ClearRenderTargetView(&view, if white { &[1.0; 4] } else { &[0.14, 0.20, 0.60, 1.0] });
                let bar = n * 8 % size.0;
                ctx.ClearView(&view, &[1.0; 4], Some(&[windows::Win32::Foundation::RECT { left: bar, top: 0, right: (bar + 24).min(size.0), bottom: size.1 }]));
            }
            let _ = chain.Present(pace.is_none() as u32, DXGI_PRESENT(0));
            if white && !was {
                println!("white {:.1} ms after the second", into() as f64 / 1e4);
            }
            was = white;
            n += 1;
            if let Some(p) = pace {
                nap.sleep(((n as f64 / p - t0.elapsed().as_secs_f64()) * 1e7) as i64);
            }
        }
        println!("{n} pictures in {:.2} s", t0.elapsed().as_secs_f64());
        let _ = DestroyWindow(hwnd);
        // (the program goes on a little, as a game that closes its window first)
        std::thread::sleep(std::time::Duration::from_millis(1500));
    }
}
