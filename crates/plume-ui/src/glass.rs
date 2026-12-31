//! Liquid glass: a pane that bends the picture behind it at its rounded edge, frosts it and catches the light.
//!
//! How: the app draws what is behind, then `Canvas::glass_source` copies it (on the graphics card) and frosts the copy
//! once, into a picture of half its size: clamped at the window's edges, blurred, made a little more vivid. Each pane then takes that
//! frosted picture moved pixel by pixel by a map of its edge's slope (the "bevel": flat in the middle, steeper toward
//! the rim, so the rim shows what lies just outside it, bent in), with Direct2D 1.1's built-in displacement effect. A
//! second, round map can swell it under the pointer; on "strong" glass red and blue go a little further than green at
//! the rim (the split of a prism). Over that: a tint, a sheen, a soft light, a bright rim and a shadow.
//!
//! The edge maps are made once per pane size, placed by the graphics card and kept there while the pane stays put.
//! Nothing here runs unless an app calls it: the other apps draw exactly as before. Without Direct2D 1.1 a pane is a
//! frosted color with the same rim and light.

mod shape;
pub use shape::{Maps, Shape, ShapeLook, shape_maps};

use super::{
    canvas::Canvas,
    geom::{Color, Pt, Rect, pt},
};
use std::collections::HashMap;
use windows::{
    Win32::Graphics::{
        Direct2D::{
            CLSID_D2D1Border, CLSID_D2D1ColorMatrix, CLSID_D2D1Composite, CLSID_D2D1DisplacementMap, CLSID_D2D1GaussianBlur, CLSID_D2D12DAffineTransform,
            Common::{
                D2D_RECT_F, D2D_SIZE_U, D2D1_2DAFFINETRANSFORM_INTERPOLATION_MODE_LINEAR, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BORDER_MODE_HARD, D2D1_COLOR_F,
                D2D1_COLORMATRIX_ALPHA_MODE_STRAIGHT, D2D1_COMPOSITE_MODE_PLUS, D2D1_COMPOSITE_MODE_SOURCE_COPY, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
            },
            D2D1_2DAFFINETRANSFORM_PROP_BORDER_MODE, D2D1_2DAFFINETRANSFORM_PROP_INTERPOLATION_MODE, D2D1_2DAFFINETRANSFORM_PROP_TRANSFORM_MATRIX,
            D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES, D2D1_BITMAP_PROPERTIES1, D2D1_BORDER_EDGE_MODE_CLAMP, D2D1_BORDER_PROP_EDGE_MODE_X,
            D2D1_BORDER_PROP_EDGE_MODE_Y, D2D1_BRUSH_PROPERTIES, D2D1_CHANNEL_SELECTOR_G, D2D1_CHANNEL_SELECTOR_R, D2D1_COLORMATRIX_PROP_ALPHA_MODE,
            D2D1_COLORMATRIX_PROP_COLOR_MATRIX, D2D1_COMPOSITE_PROP_MODE, D2D1_DISPLACEMENTMAP_PROP_SCALE, D2D1_DISPLACEMENTMAP_PROP_X_CHANNEL_SELECT,
            D2D1_DISPLACEMENTMAP_PROP_Y_CHANNEL_SELECT, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED,
            D2D1_GAUSSIANBLUR_PROP_BORDER_MODE, D2D1_GAUSSIANBLUR_PROP_OPTIMIZATION, D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION, D2D1_IMAGE_BRUSH_PROPERTIES,
            D2D1_INTERPOLATION_MODE_LINEAR, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_PROPERTY_CACHED, D2D1_PROPERTY_TYPE, D2D1_PROPERTY_TYPE_BOOL,
            D2D1_PROPERTY_TYPE_ENUM, D2D1_PROPERTY_TYPE_FLOAT, D2D1_PROPERTY_TYPE_MATRIX_3X2, D2D1_PROPERTY_TYPE_MATRIX_5X4,
            D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT, ID2D1Bitmap, ID2D1Bitmap1, ID2D1Brush, ID2D1DeviceContext, ID2D1Effect,
            ID2D1GradientStopCollection, ID2D1Image, ID2D1RenderTarget,
        },
        Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
    },
    core::{BOOL, Interface},
};
use windows_numerics::{Matrix3x2, Vector2};

/// The frost of a copy, the same for every pane over it: how blurred and how vivid what is seen through is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frost {
    /// Standard deviation of the blur (DIP).
    pub blur: f32,
    /// 1: colors as they are; more: more vivid behind the glass.
    pub vibrance: f32,
    /// A little light added to what is seen through (0..0.3).
    pub lift: f32,
}

impl Default for Frost {
    fn default() -> Frost {
        Frost { blur: 16.0, vibrance: 1.3, lift: 0.04 }
    }
}

/// How a pane looks. Lengths in DIP.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    /// How far the rim pulls the picture from outside, at most.
    pub refract: f32,
    /// Width of the rounded edge that bends the light.
    pub bevel: f32,
    /// 0..1: red and blue bent further than green at the rim.
    pub chroma: f32,
    /// Laid over the frosted picture.
    pub tint: Color,
    /// The pane when there is no picture to bend (Direct2D 1.1 missing): a frosted color.
    pub frost: Color,
    /// 0..1: how bright the rim and the sheen are.
    pub rim: f32,
    /// A soft light: where, its radius and how strong (0..1).
    pub light: Option<(Pt, f32, f32)>,
    /// A lens under the pointer: where, its radius and how far it pulls (DIP).
    pub lens: Option<(Pt, f32, f32)>,
    /// 0..1: the soft shadow under it.
    pub shadow: f32,
    /// The whole pane (appearing, going).
    pub opacity: f32,
    /// The size the edge map is made for, when the pane is stretched by an animation (the map is stretched with it
    /// instead of being made again at every image).
    pub map_for: Option<(f32, f32)>,
}

impl Default for Look {
    fn default() -> Look {
        Look {
            refract: 12.0,
            bevel: 16.0,
            chroma: 0.0,
            tint: Color::hexa(0x000000, 0.2),
            frost: Color::hexa(0x202024, 0.86),
            rim: 0.6,
            light: None,
            lens: None,
            shadow: 0.5,
            opacity: 1.0,
            map_for: None,
        }
    }
}

// ───────────────────────── the maps (pure) ─────────────────────────

/// How much the rim bends at `t` (0 where the bevel starts inside the pane, 1 at its edge): nothing at first, then
/// faster and faster toward the rim, like the slope of a rounded edge.
pub fn bevel_profile(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (1.6 - 0.6 * t)
}

/// Where a pixel center is in a rounded rectangle of `w` × `h` (radius `radius`): its distance inside from the edge
/// (negative outside) and the direction out of the pane at the closest edge. `round` is the radius used for that
/// direction (at least `radius`): around corners the direction turns smoothly over the whole bevel.
pub fn edge_at(x: f32, y: f32, w: f32, h: f32, radius: f32, round: f32) -> (f32, (f32, f32)) {
    let (dx, dy) = (x - w / 2.0, y - h / 2.0);
    let (sx, sy) = (if dx < 0.0 { -1.0 } else { 1.0 }, if dy < 0.0 { -1.0 } else { 1.0 });
    // the distance, from the shape itself
    let (qx, qy) = (dx.abs() - (w / 2.0 - radius), dy.abs() - (h / 2.0 - radius));
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    let inside = qx.max(qy).min(0.0);
    let dist = radius - (outside + inside);
    // the direction, from the rounder shape
    let (rx, ry) = (dx.abs() - (w / 2.0 - round), dy.abs() - (h / 2.0 - round));
    let dir = if rx > 0.0 && ry > 0.0 {
        let l = (rx * rx + ry * ry).sqrt().max(1e-6);
        (sx * rx / l, sy * ry / l)
    } else if rx > ry {
        (sx, 0.0)
    } else {
        (0.0, sy)
    };
    (dist, dir)
}

fn encode(v: f32) -> u8 {
    (128.0 + 127.0 * v.clamp(-1.0, 1.0)).round() as u8
}

/// The edge map of a pane `w` × `h` pixels: blue, green, red, alpha per pixel. Red and green hold how far the picture
/// is taken from, across and down (128: from right there). Flat inside; at the rim, from outside the pane.
pub fn bevel_map(w: usize, h: usize, radius: f32, bevel: f32) -> Vec<u8> {
    let (fw, fh) = (w as f32, h as f32);
    let radius = radius.clamp(0.0, fw.min(fh) / 2.0);
    let bevel = bevel.max(1.0);
    let round = radius.max(bevel).min(fw.min(fh) / 2.0);
    let mut px = [128u8, 128, 128, 255].repeat(w * h);
    // only the band along the edge bends: in the rows between the corners, only its two sides
    let band = (bevel.max(round).ceil() as usize).min(h);
    let side = (bevel.ceil() as usize + 1).min(w);
    for y in 0..h {
        let middle = y >= band && y + band + 1 < h;
        let xs = (0..w).filter(|x| !middle || *x < side || *x + side >= w);
        for x in xs {
            let i = (y * w + x) * 4;
            let (dist, (nx, ny)) = edge_at(x as f32 + 0.5, y as f32 + 0.5, fw, fh, radius, round);
            let m = if dist >= bevel { 0.0 } else { bevel_profile(1.0 - dist.max(0.0) / bevel) };
            px[i] = 128;
            px[i + 1] = encode(ny * m);
            px[i + 2] = encode(nx * m);
            px[i + 3] = 255;
        }
    }
    px
}

/// A round lens of `n` × `n` pixels: inside the circle the picture is taken nearer its middle (it swells); its border
/// and outside are neutral.
pub fn lens_map(n: usize) -> Vec<u8> {
    let mut px = vec![0u8; n * n * 4];
    let r = n as f32 / 2.0;
    for y in 0..n {
        for x in 0..n {
            let i = (y * n + x) * 4;
            let (dx, dy) = ((x as f32 + 0.5 - r) / r, (y as f32 + 0.5 - r) / r);
            let u = (dx * dx + dy * dy).sqrt();
            // toward the middle, most at half the radius, none at the center or the border
            let k = if u < 1.0 { (1.0 - u * u).powi(2) * 1.6 } else { 0.0 };
            px[i] = 128;
            px[i + 1] = encode(-dy * k);
            px[i + 2] = encode(-dx * k);
            px[i + 3] = 255;
        }
    }
    px
}

/// A color matrix (5 rows of 4, as Direct2D reads them) that makes colors `s` times as vivid around their own
/// lightness and adds `lift` of light.
pub fn vivid_matrix(s: f32, lift: f32) -> [f32; 20] {
    let (lr, lg, lb) = (0.2126, 0.7152, 0.0722);
    let k = 1.0 - s;
    [lr * k + s, lr * k, lr * k, 0.0, lg * k, lg * k + s, lg * k, 0.0, lb * k, lb * k, lb * k + s, 0.0, 0.0, 0.0, 0.0, 1.0, lift, lift, lift, 0.0]
}

/// One channel kept (0 red, 1 green, 2 blue), with a third of the alpha: three of them added make the picture again.
fn channel_matrix(ch: usize) -> [f32; 20] {
    let mut m = [0.0; 20];
    m[ch * 4 + ch] = 1.0;
    m[19] = 1.0 / 3.0;
    m
}

// ───────────────────────── Direct2D ─────────────────────────

fn set<T: Copy>(e: &ID2D1Effect, index: u32, ty: D2D1_PROPERTY_TYPE, v: T) {
    let bytes = unsafe { std::slice::from_raw_parts(&v as *const T as *const u8, size_of::<T>()) };
    unsafe {
        let _ = e.SetValue(index, ty, bytes);
    }
}

fn set_enum(e: &ID2D1Effect, index: i32, v: i32) {
    set(e, index as u32, D2D1_PROPERTY_TYPE_ENUM, v as u32);
}

fn set_float(e: &ID2D1Effect, index: i32, v: f32) {
    set(e, index as u32, D2D1_PROPERTY_TYPE_FLOAT, v);
}

fn input(e: &ID2D1Effect, index: u32, from: &ID2D1Effect) {
    unsafe {
        if let Ok(out) = from.GetOutput() {
            e.SetInput(index, &out, false);
        }
    }
}

fn input_image(e: &ID2D1Effect, index: u32, img: &ID2D1Image) {
    unsafe { e.SetInput(index, img, false) };
}

fn clamped(dc: &ID2D1DeviceContext) -> Option<ID2D1Effect> {
    let b = unsafe { dc.CreateEffect(&CLSID_D2D1Border) }.ok()?;
    set_enum(&b, D2D1_BORDER_PROP_EDGE_MODE_X.0, D2D1_BORDER_EDGE_MODE_CLAMP.0);
    set_enum(&b, D2D1_BORDER_PROP_EDGE_MODE_Y.0, D2D1_BORDER_EDGE_MODE_CLAMP.0);
    Some(b)
}

fn col(c: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: c.a }
}

fn rf(q: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: q.x, top: q.y, right: q.x + q.w, bottom: q.y + q.h }
}

fn translate_scale(x: f32, y: f32, sx: f32, sy: f32) -> Matrix3x2 {
    Matrix3x2 { M11: sx, M12: 0.0, M21: 0.0, M22: sy, M31: x, M32: y }
}

/// The frosting of a copy, once for all its panes: clamped, made half as big, blurred, vivid (drawn into a picture of
/// half the pixels); then, for the panes, made big again and clamped. The sizes are changed by effects, at the
/// surface's own DPI: a picture of another DPI read by an effect is resized by Direct2D, which smears its edges.
struct Stage {
    border: ID2D1Effect,
    shrink: ID2D1Effect,
    blur: ID2D1Effect,
    vivid: ID2D1Effect,
    grow: ID2D1Effect,
    edge: ID2D1Effect,
}

impl Stage {
    fn new(dc: &ID2D1DeviceContext) -> Option<Stage> {
        let make = |id| unsafe { dc.CreateEffect(id) }.ok();
        let s = Stage {
            border: clamped(dc)?,
            shrink: make(&CLSID_D2D12DAffineTransform)?,
            blur: make(&CLSID_D2D1GaussianBlur)?,
            vivid: make(&CLSID_D2D1ColorMatrix)?,
            grow: make(&CLSID_D2D12DAffineTransform)?,
            edge: clamped(dc)?,
        };
        set_enum(&s.blur, D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0, D2D1_BORDER_MODE_HARD.0);
        set_enum(&s.blur, D2D1_GAUSSIANBLUR_PROP_OPTIMIZATION.0, D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED.0);
        for t in [&s.shrink, &s.grow] {
            set_enum(t, D2D1_2DAFFINETRANSFORM_PROP_INTERPOLATION_MODE.0, D2D1_2DAFFINETRANSFORM_INTERPOLATION_MODE_LINEAR.0);
            set_enum(t, D2D1_2DAFFINETRANSFORM_PROP_BORDER_MODE.0, D2D1_BORDER_MODE_HARD.0);
        }
        input(&s.shrink, 0, &s.border);
        input(&s.blur, 0, &s.shrink);
        input(&s.vivid, 0, &s.blur);
        input(&s.edge, 0, &s.grow);
        Some(s)
    }
}

/// The effects of one pane (one set per pane of an image: an effect may be read when the image is finished).
struct Chain {
    place: ID2D1Effect,
    place_border: ID2D1Effect,
    disp: ID2D1Effect,
    lens_place: ID2D1Effect,
    lens_border: ID2D1Effect,
    lens_disp: ID2D1Effect,
    /// The red and the blue bent further, then the three channels added.
    disp_r: ID2D1Effect,
    disp_b: ID2D1Effect,
    pick: [ID2D1Effect; 3],
    sum: ID2D1Effect,
}

impl Chain {
    fn new(dc: &ID2D1DeviceContext) -> Option<Chain> {
        let make = |id| unsafe { dc.CreateEffect(id) }.ok();
        let c = Chain {
            place: make(&CLSID_D2D12DAffineTransform)?,
            place_border: clamped(dc)?,
            disp: make(&CLSID_D2D1DisplacementMap)?,
            lens_place: make(&CLSID_D2D12DAffineTransform)?,
            lens_border: clamped(dc)?,
            lens_disp: make(&CLSID_D2D1DisplacementMap)?,
            disp_r: make(&CLSID_D2D1DisplacementMap)?,
            disp_b: make(&CLSID_D2D1DisplacementMap)?,
            pick: [make(&CLSID_D2D1ColorMatrix)?, make(&CLSID_D2D1ColorMatrix)?, make(&CLSID_D2D1ColorMatrix)?],
            sum: make(&CLSID_D2D1Composite)?,
        };
        for p in [&c.place, &c.lens_place] {
            set_enum(p, D2D1_2DAFFINETRANSFORM_PROP_INTERPOLATION_MODE.0, D2D1_2DAFFINETRANSFORM_INTERPOLATION_MODE_LINEAR.0);
            set_enum(p, D2D1_2DAFFINETRANSFORM_PROP_BORDER_MODE.0, D2D1_BORDER_MODE_HARD.0);
        }
        // the placed map stays on the graphics card while the pane stays put
        for e in [&c.place_border, &c.lens_border] {
            set(e, D2D1_PROPERTY_CACHED.0 as u32, D2D1_PROPERTY_TYPE_BOOL, BOOL(1));
        }
        for d in [&c.disp, &c.lens_disp, &c.disp_r, &c.disp_b] {
            set_enum(d, D2D1_DISPLACEMENTMAP_PROP_X_CHANNEL_SELECT.0, D2D1_CHANNEL_SELECTOR_R.0);
            set_enum(d, D2D1_DISPLACEMENTMAP_PROP_Y_CHANNEL_SELECT.0, D2D1_CHANNEL_SELECTOR_G.0);
        }
        for (i, p) in c.pick.iter().enumerate() {
            set_enum(p, D2D1_COLORMATRIX_PROP_ALPHA_MODE.0, D2D1_COLORMATRIX_ALPHA_MODE_STRAIGHT.0);
            set(p, D2D1_COLORMATRIX_PROP_COLOR_MATRIX.0 as u32, D2D1_PROPERTY_TYPE_MATRIX_5X4, channel_matrix(i));
        }
        set_enum(&c.sum, D2D1_COMPOSITE_PROP_MODE.0, D2D1_COMPOSITE_MODE_PLUS.0);
        unsafe {
            let _ = c.sum.SetInputCount(3);
        }
        input(&c.place_border, 0, &c.place);
        input(&c.disp, 1, &c.place_border);
        input(&c.lens_border, 0, &c.lens_place);
        input(&c.lens_disp, 1, &c.lens_border);
        for d in [&c.disp_r, &c.disp_b] {
            input(d, 1, &c.place_border);
        }
        input(&c.pick[0], 0, &c.disp_r);
        input(&c.pick[2], 0, &c.disp_b);
        for i in 0..3 {
            input(&c.sum, i as u32, &c.pick[i]);
        }
        Some(c)
    }
}

/// What a canvas keeps for its glass (made the first time a pane is asked for; gone with the graphics card's surface).
pub(crate) struct State {
    dc: Option<ID2D1DeviceContext>,
    /// The copy of what was drawn, the same frosted at half its size, and whether they are of this image.
    src: Option<ID2D1Bitmap>,
    soft: Option<ID2D1Bitmap1>,
    stage: Option<Stage>,
    fresh: bool,
    maps: HashMap<(u32, u32, u32, u32), ID2D1Bitmap>,
    lens: Option<ID2D1Bitmap>,
    chains: Vec<Chain>,
    used: usize,
    /// Gradient stops, by their colors (the same few at every image).
    stops: HashMap<Vec<u32>, ID2D1GradientStopCollection>,
    /// Shared glass: what the kept copy shows (size in pixels, dark, the colour), to draw it again as it is.
    ambient: Option<(u32, u32, bool, [u32; 3])>,
    /// Shared glass: a small bitmap the processor can read, to know the colour under a text field (`shared_under`).
    probe: Option<(u32, u32, ID2D1Bitmap1)>,
}

impl State {
    fn new(rt: &ID2D1RenderTarget) -> State {
        // a surface made by a Direct2D 1.1 factory is also a device context (Windows 8 and later)
        let dc: Option<ID2D1DeviceContext> = rt.cast().ok();
        let stage = dc.as_ref().and_then(Stage::new);
        State {
            dc: if stage.is_some() { dc } else { None },
            src: None,
            soft: None,
            stage,
            fresh: false,
            maps: HashMap::new(),
            lens: None,
            chains: Vec::new(),
            used: 0,
            stops: HashMap::new(),
            ambient: None,
            probe: None,
        }
    }

    /// Given back, with the pictures Direct2D keeps between two images for the effects (a hundred megabytes and more).
    pub(crate) fn rest(self) {
        let device = self.dc.as_ref().and_then(|dc| unsafe { dc.GetDevice() }.ok());
        drop(self);
        if let Some(d) = device {
            unsafe { d.ClearResources(0) };
        }
    }

    /// A new image begins: the copy of the last one is old, the effects can be used again.
    pub(crate) fn new_frame(&mut self) {
        self.fresh = false;
        self.used = 0;
    }

    fn capture(&mut self, rt: &ID2D1RenderTarget, frost: &Frost) -> bool {
        self.fresh = false;
        let (Some(dc), Some(stage)) = (self.dc.clone(), self.stage.as_ref()) else { return false };
        unsafe {
            let size = rt.GetPixelSize();
            let (mut dx, mut dy) = (96.0f32, 96.0f32);
            rt.GetDpi(&mut dx, &mut dy);
            let same = |b: &ID2D1Bitmap, w: u32, h: u32, dpi: f32| {
                let (s, (mut bx, mut by)) = (b.GetPixelSize(), (0.0f32, 0.0f32));
                b.GetDpi(&mut bx, &mut by);
                s.width == w && s.height == h && bx == dpi
            };
            if self.src.as_ref().is_none_or(|b| !same(b, size.width, size.height, dx)) {
                let props = D2D1_BITMAP_PROPERTIES { pixelFormat: rt.GetPixelFormat(), dpiX: dx, dpiY: dy };
                self.src = rt.CreateBitmap(size, None, 0, &props).ok();
            }
            // the frosted copy: half the pixels (it is blurred anyway)
            let half = D2D_SIZE_U { width: size.width.div_ceil(2), height: size.height.div_ceil(2) };
            let (kx, ky) = (half.width as f32 / size.width as f32, half.height as f32 / size.height as f32);
            if self.soft.as_ref().is_none_or(|b| !same(&b.cast().expect("bitmap"), half.width, half.height, dx)) {
                let props = D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                    dpiX: dx,
                    dpiY: dy,
                    bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
                    colorContext: std::mem::ManuallyDrop::new(None),
                };
                self.soft = dc.CreateBitmap(half, None, 0, &props).ok();
            }
            let (Some(src), Some(soft)) = (&self.src, &self.soft) else { return false };
            // (the copy waits for what is drawn so far: the panes drawn before over an older copy are done first)
            if src.CopyFromRenderTarget(None, rt, None).is_err() {
                return false;
            }
            let Ok(target) = dc.GetTarget() else { return false };
            let Ok(img) = src.cast::<ID2D1Image>() else { return false };
            input_image(&stage.border, 0, &img);
            set(&stage.shrink, D2D1_2DAFFINETRANSFORM_PROP_TRANSFORM_MATRIX.0 as u32, D2D1_PROPERTY_TYPE_MATRIX_3X2, translate_scale(0.0, 0.0, kx, ky));
            set_float(&stage.blur, D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0, (frost.blur * kx).max(0.0));
            set(&stage.vivid, D2D1_COLORMATRIX_PROP_COLOR_MATRIX.0 as u32, D2D1_PROPERTY_TYPE_MATRIX_5X4, vivid_matrix(frost.vibrance, frost.lift));
            let Ok(out) = stage.vivid.GetOutput() else { return false };
            let mut m = Matrix3x2::default();
            dc.GetTransform(&mut m);
            dc.SetTarget(soft);
            dc.SetTransform(&translate_scale(0.0, 0.0, 1.0, 1.0));
            dc.DrawImage(&out, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_COPY);
            dc.SetTarget(&target);
            dc.SetTransform(&m);
            let Ok(soft_img) = soft.cast::<ID2D1Image>() else { return false };
            input_image(&stage.grow, 0, &soft_img);
            set(
                &stage.grow,
                D2D1_2DAFFINETRANSFORM_PROP_TRANSFORM_MATRIX.0 as u32,
                D2D1_PROPERTY_TYPE_MATRIX_3X2,
                translate_scale(0.0, 0.0, 1.0 / kx, 1.0 / ky),
            );
        }
        self.fresh = true;
        true
    }

    fn bitmap(rt: &ID2D1RenderTarget, w: u32, h: u32, dpi: f32, px: &[u8]) -> Option<ID2D1Bitmap> {
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: dpi,
            dpiY: dpi,
        };
        unsafe { rt.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(px.as_ptr() as *const _), w * 4, &props) }.ok()
    }

    /// The edge map for a pane of this size (pixels), made once.
    fn map(&mut self, rt: &ID2D1RenderTarget, w: u32, h: u32, radius: f32, bevel: f32, dpi: f32) -> Option<ID2D1Bitmap> {
        let key = (w, h, (radius * 4.0) as u32, (bevel * 4.0) as u32);
        if let Some(m) = self.maps.get(&key) {
            return Some(m.clone());
        }
        if self.maps.len() > 40 {
            self.maps.clear();
        }
        let px = bevel_map(w as usize, h as usize, radius, bevel);
        let m = Self::bitmap(rt, w, h, dpi, &px)?;
        self.maps.insert(key, m.clone());
        Some(m)
    }

    /// The picture of a pane at `q` (window DIP), bent and frosted; None without Direct2D 1.1 or a copy.
    fn picture(&mut self, rt: &ID2D1RenderTarget, q: Rect, radius: f32, look: &Look, scale: f32) -> Option<ID2D1Image> {
        if !self.fresh {
            return None;
        }
        let dc = self.dc.clone()?;
        if self.used == self.chains.len() {
            self.chains.push(Chain::new(&dc)?);
        }
        let (mw, mh) = look.map_for.unwrap_or((q.w, q.h));
        let (pw, ph) = ((mw * scale).ceil().max(2.0) as u32, (mh * scale).ceil().max(2.0) as u32);
        let map = self.map(rt, pw, ph, radius * scale, look.bevel * scale, scale * 96.0)?;
        if look.lens.is_some() && self.lens.is_none() {
            self.lens = Self::bitmap(rt, 128, 128, 96.0, &lens_map(128));
        }
        let lens = self.lens.clone();
        let soft = unsafe { self.stage.as_ref()?.edge.GetOutput() }.ok()?;
        let ch = &self.chains[self.used];
        self.used += 1;
        unsafe {
            // the map (made in pixels) placed on the pane, stretched when the pane is
            let m: ID2D1Image = map.cast().ok()?;
            input_image(&ch.place, 0, &m);
            let (sx, sy) = (q.w / (pw as f32 / scale), q.h / (ph as f32 / scale));
            set(&ch.place, D2D1_2DAFFINETRANSFORM_PROP_TRANSFORM_MATRIX.0 as u32, D2D1_PROPERTY_TYPE_MATRIX_3X2, translate_scale(q.x, q.y, sx, sy));
            // the map gives ±0.5 of the scale
            input_image(&ch.disp, 0, &soft);
            set_float(&ch.disp, D2D1_DISPLACEMENTMAP_PROP_SCALE.0, look.refract * 2.0);
            let mut out: ID2D1Image = ch.disp.GetOutput().ok()?;
            if look.chroma > 0.01 {
                for (d, k) in [(&ch.disp_r, 1.0 + look.chroma), (&ch.disp_b, 1.0 - look.chroma * 0.6)] {
                    input_image(d, 0, &soft);
                    set_float(d, D2D1_DISPLACEMENTMAP_PROP_SCALE.0, look.refract * 2.0 * k);
                }
                input_image(&ch.pick[1], 0, &out);
                out = ch.sum.GetOutput().ok()?;
            }
            if let (Some((at, r, k)), Some(lens)) = (look.lens, lens) {
                let l: ID2D1Image = lens.cast().ok()?;
                input_image(&ch.lens_place, 0, &l);
                let s = r * 2.0 / 128.0;
                set(
                    &ch.lens_place,
                    D2D1_2DAFFINETRANSFORM_PROP_TRANSFORM_MATRIX.0 as u32,
                    D2D1_PROPERTY_TYPE_MATRIX_3X2,
                    translate_scale(at.x - r, at.y - r, s, s),
                );
                set_float(&ch.lens_disp, D2D1_DISPLACEMENTMAP_PROP_SCALE.0, k * 2.0);
                input_image(&ch.lens_disp, 0, &out);
                out = ch.lens_disp.GetOutput().ok()?;
            }
            Some(out)
        }
    }

    /// Gradient stops, kept (the same colors come back at every image).
    fn stops(&mut self, rt: &ID2D1RenderTarget, list: &[(f32, Color)]) -> Option<ID2D1GradientStopCollection> {
        let key: Vec<u32> = list.iter().flat_map(|(p, c)| [p.to_bits(), c.r.to_bits(), c.g.to_bits(), c.b.to_bits(), c.a.to_bits()]).collect();
        if let Some(s) = self.stops.get(&key) {
            return Some(s.clone());
        }
        if self.stops.len() > 200 {
            self.stops.clear();
        }
        let s: Vec<D2D1_GRADIENT_STOP> = list.iter().map(|(p, c)| D2D1_GRADIENT_STOP { position: *p, color: col(*c) }).collect();
        let coll = unsafe { rt.CreateGradientStopCollection(&s, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) }.ok()?;
        self.stops.insert(key, coll.clone());
        Some(coll)
    }
}

impl Canvas {
    fn glass_state(&mut self) -> (&mut State, ID2D1RenderTarget) {
        let rt: ID2D1RenderTarget = self.rt().cast().expect("cible Direct2D");
        let st = self.glass.get_or_insert_with(|| Box::new(State::new(&rt)));
        (st, rt)
    }

    /// Copies what is drawn so far and frosts it: the panes drawn after this bend that picture. False when this
    /// computer cannot (the panes are then a frosted color). No clip nor layer may be open.
    pub fn glass_source(&mut self, frost: &Frost) -> bool {
        let (st, rt) = self.glass_state();
        // (the copy now holds what the app drew: the shared glass's soft background must be made again from it)
        st.ambient = None;
        st.capture(&rt, frost)
    }

    /// Direct2D 1.1 is there: panes can bend what is behind them.
    pub fn glass_capable(&mut self) -> bool {
        self.glass_state().0.dc.is_some()
    }

    /// A glass pane at `q` with round corners, over what the last `glass_source` copied.
    pub fn glass(&mut self, q: Rect, radius: f32, look: &Look) {
        if q.w < 2.0 || q.h < 2.0 || look.opacity <= 0.003 {
            return;
        }
        let radius = radius.min(q.w / 2.0).min(q.h / 2.0).max(0.0);
        let scale = self.scale();
        let op = look.opacity.clamp(0.0, 1.0);
        // the shadow, soft and a little below
        if look.shadow > 0.0 {
            for i in 0..6 {
                let d = i as f32 * 2.6;
                let s = Rect { x: q.x - d, y: q.y - d + 3.0 + i as f32 * 0.9, w: q.w + 2.0 * d, h: q.h + 2.0 * d };
                self.fill_round(s, radius + d, Color::hexa(0, 0.04 * look.shadow * op));
            }
        }
        let (st, rt) = self.glass_state();
        let picture = st.picture(&rt, q, radius, look, scale);
        let dc = st.dc.clone();
        let rr = D2D1_ROUNDED_RECT { rect: rf(q), radiusX: radius, radiusY: radius };
        // fills the pane with a gradient (its colors as transparent as the pane)
        let fill = |st: &mut State, list: &[(f32, Color)], brush: &dyn Fn(&ID2D1GradientStopCollection) -> Option<ID2D1Brush>| {
            let list: Vec<(f32, Color)> = list.iter().map(|(p, c)| (*p, c.fade(op))).collect();
            if let Some(coll) = st.stops(&rt, &list)
                && let Some(b) = brush(&coll)
            {
                unsafe { rt.FillRoundedRectangle(&rr, &b) };
            }
        };
        unsafe {
            // the bent, frosted picture, by an image brush in the shape of the pane (no layer)
            let drawn = match (&picture, &dc) {
                (Some(img), Some(dc)) => {
                    let props = D2D1_IMAGE_BRUSH_PROPERTIES {
                        sourceRectangle: rf(Rect { x: q.x - 1.0, y: q.y - 1.0, w: q.w + 2.0, h: q.h + 2.0 }),
                        extendModeX: D2D1_EXTEND_MODE_CLAMP,
                        extendModeY: D2D1_EXTEND_MODE_CLAMP,
                        interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR,
                    };
                    let bp = D2D1_BRUSH_PROPERTIES { opacity: op, transform: translate_scale(0.0, 0.0, 1.0, 1.0) };
                    match dc.CreateImageBrush(img, &props, Some(&bp)) {
                        Ok(b) => {
                            rt.FillRoundedRectangle(&rr, &b);
                            true
                        }
                        Err(_) => false,
                    }
                }
                _ => false,
            };
            if !drawn {
                fill(st, &[(0.0, look.frost), (1.0, look.frost)], &|c| linear(&rt, (q.x, q.y), (q.x, q.y + q.h), c));
            }
            fill(st, &[(0.0, look.tint), (1.0, look.tint)], &|c| linear(&rt, (q.x, q.y), (q.x, q.y + q.h), c));
            // a sheen at the top, fading by the middle; light gathered at the bottom
            let k = look.rim;
            fill(
                st,
                &[
                    (0.0, Color::hexa(0xffffff, 0.16 * k)),
                    (0.55, Color::hexa(0xffffff, 0.0)),
                    (0.7, Color::hexa(0xffffff, 0.0)),
                    (1.0, Color::hexa(0xffffff, 0.06 * k)),
                ],
                &|c| linear(&rt, (q.x, q.y), (q.x, q.y + q.h), c),
            );
            if let Some((at, r, s)) = look.light {
                fill(st, &[(0.0, Color::hexa(0xffffff, 0.26 * s)), (0.45, Color::hexa(0xffffff, 0.09 * s)), (1.0, Color::hexa(0xffffff, 0.0))], &|c| {
                    radial(&rt, at, r, c)
                });
            }
            // the rim: bright where the light comes from (top left), its reflection at the bottom right, quiet between
            let px = 1.0 / scale;
            let rim = q.inset(0.5 + px * 0.5);
            let ring = D2D1_ROUNDED_RECT { rect: rf(rim), radiusX: (radius - 0.5).max(0.0), radiusY: (radius - 0.5).max(0.0) };
            let lights = [
                (0.0, Color::hexa(0xffffff, 0.95 * k * op)),
                (0.22, Color::hexa(0xffffff, 0.28 * k * op)),
                (0.5, Color::hexa(0xffffff, 0.08 * k * op)),
                (0.78, Color::hexa(0xffffff, 0.22 * k * op)),
                (1.0, Color::hexa(0xffffff, 0.62 * k * op)),
            ];
            if let Some(coll) = st.stops(&rt, &lights)
                && let Some(b) = linear(&rt, (q.x, q.y), (q.x + q.w.min(q.h * 3.0), q.y + q.h), &coll)
            {
                rt.DrawRoundedRectangle(&ring, &b, 1.2, None);
            }
            // a darker line just inside: the thickness of the glass
            let inner = q.inset(1.8);
            let ir = D2D1_ROUNDED_RECT { rect: rf(inner), radiusX: (radius - 1.8).max(0.0), radiusY: (radius - 1.8).max(0.0) };
            if let Some(coll) = st.stops(&rt, &[(0.0, Color::hexa(0, 0.0)), (1.0, Color::hexa(0, 0.10 * op))])
                && let Some(b) = linear(&rt, (q.x, q.y), (q.x, q.y + q.h), &coll)
            {
                rt.DrawRoundedRectangle(&ir, &b, 1.0, None);
            }
        }
    }
}

// ───────────────────────── shared glass (Plume Suite > Appearance > Glass) ─────────────────────────
//
// Every app at once, without touching how it draws: before an app paints, the window draws a soft background in the
// app's colour and copies it (`shared_begin`). The app then paints as always with the glass theme (`Theme::glass`),
// whose background and surface colours are marks: `Canvas::fill`, `fill_round`, `clear` and `gradient_v` put the
// soft background back where a background colour is asked, and a pane of glass where a surface colour is.

use std::sync::atomic::{AtomicU32, Ordering};

/// The soft background of this app: dark or not, and its colour (set where the app builds its theme).
static AMBIENT: [AtomicU32; 4] = [AtomicU32::new(1), AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0)];

pub(crate) fn set_ambient(dark: bool, accent: Color) {
    AMBIENT[0].store(dark as u32, Ordering::Relaxed);
    for (slot, v) in AMBIENT[1..].iter().zip([accent.r, accent.g, accent.b]) {
        slot.store(v.to_bits(), Ordering::Relaxed);
    }
}

fn ambient() -> (bool, Color) {
    let v = |i: usize| f32::from_bits(AMBIENT[i].load(Ordering::Relaxed));
    let unset = AMBIENT[1..].iter().all(|a| a.load(Ordering::Relaxed) == 0);
    let accent = if unset { Color::hex(0x0a84ff) } else { Color { r: v(1), g: v(2), b: v(3), a: 1.0 } };
    (AMBIENT[0].load(Ordering::Relaxed) != 0, accent)
}

/// `c` with its hue turned by `deg` degrees, at most as light as `top` (0..1).
pub fn turn_hue(c: Color, deg: f32, top: f32) -> Color {
    let (max, min) = (c.r.max(c.g).max(c.b), c.r.min(c.g).min(c.b));
    let (l, d) = ((max + min) / 2.0, max - min);
    let s = if d < 1e-4 { 0.0 } else { d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-4) };
    let h = if d < 1e-4 {
        0.0
    } else if max == c.r {
        60.0 * ((c.g - c.b) / d).rem_euclid(6.0)
    } else if max == c.g {
        60.0 * ((c.b - c.r) / d + 2.0)
    } else {
        60.0 * ((c.r - c.g) / d + 4.0)
    };
    let (h, l) = ((h + deg).rem_euclid(360.0), l.min(top));
    let k = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = k * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (k, x, 0.0),
        1 => (x, k, 0.0),
        2 => (0.0, k, x),
        3 => (0.0, x, k),
        4 => (x, 0.0, k),
        _ => (k, 0.0, x),
    };
    let m = l - k / 2.0;
    Color { r: (r + m).clamp(0.0, 1.0), g: (g + m).clamp(0.0, 1.0), b: (b + m).clamp(0.0, 1.0), a: c.a }
}

impl Canvas {
    /// Shared glass is chosen: draws the soft background of this image and copies it for the panes. Called by the
    /// window before the app paints. The picture is made once for a window size and a colour, then drawn again as
    /// it is at every image.
    pub(crate) fn shared_begin(&mut self) {
        self.shared = false;
        if !super::look::glass() {
            return;
        }
        let (dark, accent) = ambient();
        let (w, h) = self.size();
        let (st, rt) = self.glass_state();
        let px = unsafe { rt.GetPixelSize() };
        let key = (px.width, px.height, dark, [accent.r.to_bits(), accent.g.to_bits(), accent.b.to_bits()]);
        let full = D2D_RECT_F { left: 0.0, top: 0.0, right: w, bottom: h };
        if st.ambient == Some(key)
            && st.soft.is_some()
            && let Some(src) = st.src.clone()
        {
            unsafe { rt.DrawBitmap(&src, Some(&full), 1.0, windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, Some(&full)) };
            st.fresh = true;
            self.shared = true;
            return;
        }
        #[cfg(feature = "test-hook")]
        super::window::paint_note("ambient");
        // the background: a deep (or pale) base, and four soft lights in the app's colour and its neighbours
        let base = if dark { Color::hex(0x0b0b10) } else { Color::hex(0xeef0f6) };
        let top = if dark { 0.46 } else { 0.72 };
        let k = if dark { 1.0 } else { 0.62 };
        // (close neighbours of the app's colour, so a window keeps one mood: its colour, a warmer and a cooler one)
        let lights = [
            (pt(w * 0.10, h * 0.06), w.max(h) * 0.64, turn_hue(accent, 0.0, top), 0.60 * k),
            (pt(w * 0.96, h * 0.14), w.max(h) * 0.50, turn_hue(accent, 26.0, top), 0.40 * k),
            (pt(w * 0.80, h * 1.04), w.max(h) * 0.62, turn_hue(accent, -22.0, top * 0.9), 0.44 * k),
            (pt(w * 0.04, h * 1.00), w.max(h) * 0.44, turn_hue(accent, 12.0, top * 0.6), 0.30 * k),
        ];
        unsafe { rt.Clear(Some(&col(base))) };
        for (at, r, c, a) in lights {
            let stops = [(0.0, c.fade(a)), (0.5, c.fade(a * 0.42)), (1.0, c.fade(0.0))];
            if let Some(coll) = st.stops(&rt, &stops)
                && let Some(b) = radial(&rt, at, r, &coll)
            {
                unsafe { rt.FillRectangle(&full, &b) };
            }
        }
        let frost = Frost { blur: 26.0, vibrance: if dark { 1.18 } else { 1.08 }, lift: if dark { 0.0 } else { 0.03 } };
        let ok = st.capture(&rt, &frost);
        st.ambient = ok.then_some(key);
        // (without Direct2D 1.1 there is no copy: the surfaces are then the theme's own translucent colours)
        self.shared = ok;
    }

    /// Shared glass: the colours drawn so far in `px` (pixels of the surface), one per column of pixels (the mean
    /// of a band through the middle), for a text field of Windows that sits there and paints its own background.
    /// None without shared glass or Direct2D 1.1.
    pub(crate) fn shared_under(&mut self, px: (u32, u32, u32, u32)) -> Option<Vec<Color>> {
        use windows::Win32::Graphics::Direct2D::{
            Common::{D2D_POINT_2U, D2D_RECT_U},
            D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_CPU_READ, D2D1_MAP_OPTIONS_READ,
        };
        if !self.shared {
            return None;
        }
        let (x, y, w, h) = px;
        // (a band through the middle of the field is enough: the glass under a field is soft)
        let (h, y) = if h > 6 { (6, y + (h - 6) / 2) } else { (h, y) };
        if w == 0 || h == 0 {
            return None;
        }
        let (st, rt) = self.glass_state();
        let dc = st.dc.clone()?;
        unsafe {
            let size = rt.GetPixelSize();
            if x + w > size.width || y + h > size.height {
                return None;
            }
            if st.probe.as_ref().is_none_or(|(pw, ph, _)| *pw < w || *ph < h) {
                let props = D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: rt.GetPixelFormat(),
                    dpiX: 96.0,
                    dpiY: 96.0,
                    bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                    colorContext: std::mem::ManuallyDrop::new(None),
                };
                let (pw, ph) = (w.max(256), h.max(8));
                st.probe = dc.CreateBitmap(D2D_SIZE_U { width: pw, height: ph }, None, 0, &props).ok().map(|b| (pw, ph, b));
            }
            let (_, _, bmp) = st.probe.as_ref()?;
            bmp.CopyFromRenderTarget(Some(&D2D_POINT_2U { x: 0, y: 0 }), &rt, Some(&D2D_RECT_U { left: x, top: y, right: x + w, bottom: y + h })).ok()?;
            let map = bmp.Map(D2D1_MAP_OPTIONS_READ).ok()?;
            let mut sums = vec![[0u32; 3]; w as usize];
            for row in 0..h as usize {
                let line = std::slice::from_raw_parts(map.bits.add(row * map.pitch as usize), w as usize * 4);
                for (s, p) in sums.iter_mut().zip(line.as_chunks::<4>().0) {
                    s[0] += p[2] as u32;
                    s[1] += p[1] as u32;
                    s[2] += p[0] as u32;
                }
            }
            let _ = bmp.Unmap();
            let k = 1.0 / (h as f32 * 255.0);
            Some(sums.iter().map(|s| Color { r: s[0] as f32 * k, g: s[1] as f32 * k, b: s[2] as f32 * k, a: 1.0 }).collect())
        }
    }

    /// The soft background put back in `q` (what a background colour asks for under shared glass).
    pub(crate) fn shared_back(&mut self, q: Rect, radius: f32) {
        let (st, rt) = self.glass_state();
        let Some(src) = st.src.clone() else { return };
        unsafe {
            if radius <= 0.01 {
                rt.DrawBitmap(&src, Some(&rf(q)), 1.0, windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, Some(&rf(q)));
            } else if let Ok(b) = rt.CreateBitmapBrush(&src, None, None) {
                rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rf(q), radiusX: radius, radiusY: radius }, &b);
            }
        }
    }

    /// A pane of shared glass in `q`: the soft background frosted, the theme's surface colour (`tint`) over it, a
    /// sheen and a rim lit from the top left; `raised` (a menu, a dialog, a field): a shadow under it when big.
    ///
    /// No pane bends what is under it here (`glass` does, for Plume Music): under a pane there is only the soft
    /// background, already blurred, and a bend of it cannot be seen, while each bent pane keeps a chain of effects
    /// on the graphics card (measured in Plume Suite: about 60 MB more for its cards, notes-1.7.0/perf.py).
    pub(crate) fn shared_pane(&mut self, q: Rect, radius: f32, tint: Color, raised: bool) {
        let radius = radius.min(q.w / 2.0).min(q.h / 2.0).max(0.0);
        let dark = ambient().0;
        let big = q.w.min(q.h) >= 44.0 && q.w * q.h >= 9000.0;
        // the shadow, soft and a little below (a dialog, a menu)
        if raised && big {
            for i in 0..6 {
                let d = i as f32 * 2.6;
                let s = Rect { x: q.x - d, y: q.y - d + 3.0 + i as f32 * 0.9, w: q.w + 2.0 * d, h: q.h + 2.0 * d };
                self.shared = false;
                self.fill_round(s, radius + d, Color::hexa(0, 0.04 * 0.42));
                self.shared = true;
            }
        }
        let scale = self.scale();
        let (st, rt) = self.glass_state();
        let rr = D2D1_ROUNDED_RECT { rect: rf(q), radiusX: radius, radiusY: radius };
        let fill = |st: &mut State, list: &[(f32, Color)], from: (f32, f32), to: (f32, f32)| {
            if let Some(coll) = st.stops(&rt, list)
                && let Some(b) = linear(&rt, from, to, &coll)
            {
                unsafe { rt.FillRoundedRectangle(&rr, &b) };
            }
        };
        let (top, bottom) = ((q.x, q.y), (q.x, q.y + q.h));
        unsafe {
            if let (Some(dc), Some(stage)) = (st.dc.clone(), st.stage.as_ref())
                && st.fresh
                && let Ok(soft) = stage.edge.GetOutput()
            {
                let props = D2D1_IMAGE_BRUSH_PROPERTIES {
                    sourceRectangle: rf(q),
                    extendModeX: D2D1_EXTEND_MODE_CLAMP,
                    extendModeY: D2D1_EXTEND_MODE_CLAMP,
                    interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR,
                };
                let bp = D2D1_BRUSH_PROPERTIES { opacity: 1.0, transform: translate_scale(0.0, 0.0, 1.0, 1.0) };
                if let Ok(b) = dc.CreateImageBrush(&soft, &props, Some(&bp)) {
                    rt.FillRoundedRectangle(&rr, &b);
                }
            }
        }
        fill(st, &[(0.0, tint), (1.0, tint)], top, bottom);
        // (only where there is room for them: a sheen at the top fading by the middle, light gathered at the bottom,
        // a rim bright at the top left and at its reflection bottom right, the glass's thickness just inside)
        if q.w.min(q.h) < 14.0 {
            return;
        }
        let k = if dark { 0.34 } else { 0.9 };
        if big {
            let sheen = [
                (0.0, Color::hexa(0xffffff, 0.16 * k)),
                (0.55, Color::hexa(0xffffff, 0.0)),
                (0.7, Color::hexa(0xffffff, 0.0)),
                (1.0, Color::hexa(0xffffff, 0.06 * k)),
            ];
            fill(st, &sheen, top, bottom);
        }
        let px = 1.0 / scale;
        let width = if big { 1.2 } else { px };
        let rim = q.inset(width * 0.5);
        let ring = D2D1_ROUNDED_RECT { rect: rf(rim), radiusX: (radius - width * 0.5).max(0.0), radiusY: (radius - width * 0.5).max(0.0) };
        let lights = [
            (0.0, Color::hexa(0xffffff, 0.95 * k)),
            (0.22, Color::hexa(0xffffff, 0.28 * k)),
            (0.5, Color::hexa(0xffffff, 0.08 * k)),
            (0.78, Color::hexa(0xffffff, 0.22 * k)),
            (1.0, Color::hexa(0xffffff, 0.62 * k)),
        ];
        unsafe {
            if let Some(coll) = st.stops(&rt, &lights)
                && let Some(b) = linear(&rt, (q.x, q.y), (q.x + q.w.min(q.h * 3.0), q.y + q.h), &coll)
            {
                rt.DrawRoundedRectangle(&ring, &b, width, None);
            }
            if big {
                let inner = q.inset(1.8);
                let ir = D2D1_ROUNDED_RECT { rect: rf(inner), radiusX: (radius - 1.8).max(0.0), radiusY: (radius - 1.8).max(0.0) };
                if let Some(coll) = st.stops(&rt, &[(0.0, Color::hexa(0, 0.0)), (1.0, Color::hexa(0, 0.10))])
                    && let Some(b) = linear(&rt, top, bottom, &coll)
                {
                    rt.DrawRoundedRectangle(&ir, &b, 1.0, None);
                }
            }
        }
    }
}

/// A linear gradient brush from `a` to `b`.
fn linear(rt: &ID2D1RenderTarget, a: (f32, f32), b: (f32, f32), coll: &ID2D1GradientStopCollection) -> Option<ID2D1Brush> {
    let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: a.0, Y: a.1 }, endPoint: Vector2 { X: b.0, Y: b.1 } };
    unsafe { rt.CreateLinearGradientBrush(&props, None, coll) }.ok().and_then(|b| b.cast().ok())
}

/// A round gradient brush around `at`.
fn radial(rt: &ID2D1RenderTarget, at: Pt, r: f32, coll: &ID2D1GradientStopCollection) -> Option<ID2D1Brush> {
    let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
        center: Vector2 { X: at.x, Y: at.y },
        gradientOriginOffset: Vector2 { X: 0.0, Y: 0.0 },
        radiusX: r,
        radiusY: r,
    };
    unsafe { rt.CreateRadialGradientBrush(&props, None, coll) }.ok().and_then(|b| b.cast().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(px: &[u8], w: usize, x: usize, y: usize) -> (i32, i32) {
        let i = (y * w + x) * 4;
        (px[i + 2] as i32 - 128, px[i + 1] as i32 - 128)
    }

    #[test]
    fn flat_inside_bent_toward_the_outside_at_the_rim() {
        let (w, h) = (200, 80);
        let px = bevel_map(w, h, 20.0, 16.0);
        assert_eq!(at(&px, w, 100, 40), (0, 0), "the middle does not move");
        assert_eq!(at(&px, w, 60, 40), (0, 0), "past the bevel, flat");
        let (lx, ly) = at(&px, w, 0, 40);
        let (rx, ry) = at(&px, w, w - 1, 40);
        let (tx, ty) = at(&px, w, 100, 0);
        let (bx, by) = at(&px, w, 100, h - 1);
        assert!(lx < -100 && ly == 0, "left edge points left: {lx} {ly}");
        assert!(rx > 100 && ry == 0, "right edge points right: {rx} {ry}");
        assert!(tx == 0 && ty < -100, "top edge points up: {tx} {ty}");
        assert!(bx == 0 && by > 100, "bottom edge points down: {bx} {by}");
        // a corner points out diagonally
        let (cx, cy) = at(&px, w, w - 4, h - 4);
        assert!(cx > 40 && cy > 40, "corner: {cx} {cy}");
        // every pixel is opaque and the blue is neutral
        assert!(px.chunks(4).all(|p| p[3] == 255 && p[0] == 128));
    }

    #[test]
    fn grows_toward_the_rim() {
        let (w, h) = (120, 120);
        let px = bevel_map(w, h, 10.0, 20.0);
        let mut last = 0;
        for x in (0..20).rev() {
            let (v, _) = at(&px, w, x, 60);
            assert!(-v >= last, "steeper toward the rim at {x}");
            last = -v;
        }
        assert!(last >= 120);
    }

    #[test]
    fn mirrored_sides_are_opposite() {
        let (w, h) = (90, 50);
        let px = bevel_map(w, h, 25.0, 14.0);
        for y in 0..h {
            for x in 0..w {
                let (a, b) = (at(&px, w, x, y), at(&px, w, w - 1 - x, y));
                assert!((a.0 + b.0).abs() <= 1 && (a.1 - b.1).abs() <= 1, "{x},{y}: {a:?} {b:?}");
            }
        }
    }

    #[test]
    fn no_seam_in_the_corners() {
        // neighbours never jump: the direction turns smoothly around a corner
        let (w, h) = (100, 100);
        let px = bevel_map(w, h, 12.0, 24.0);
        for y in 0..h {
            for x in 1..w {
                let (a, b) = (at(&px, w, x - 1, y), at(&px, w, x, y));
                assert!((a.0 - b.0).abs() <= 40 && (a.1 - b.1).abs() <= 40, "{x},{y}: {a:?} {b:?}");
            }
        }
    }

    #[test]
    fn only_the_band_is_worked_out_but_every_pixel_is_right() {
        for (w, h, radius, bevel) in [(240usize, 90usize, 22.0f32, 15.0f32), (60, 60, 30.0, 24.0), (500, 40, 20.0, 11.0), (33, 200, 4.0, 9.5)] {
            let px = bevel_map(w, h, radius, bevel);
            let round = radius.max(bevel).min(w.min(h) as f32 / 2.0);
            for y in 0..h {
                for x in 0..w {
                    let (dist, (nx, ny)) = edge_at(x as f32 + 0.5, y as f32 + 0.5, w as f32, h as f32, radius, round);
                    let m = if dist >= bevel { 0.0 } else { bevel_profile(1.0 - dist.max(0.0) / bevel) };
                    let i = (y * w + x) * 4;
                    assert_eq!((px[i + 2], px[i + 1]), (encode(nx * m), encode(ny * m)), "{w}x{h} at {x},{y}");
                }
            }
        }
    }

    #[test]
    fn a_pill_is_fine() {
        // radius = half the height, bevel bigger than the radius
        let px = bevel_map(160, 36, 18.0, 30.0);
        assert_eq!(px.len(), 160 * 36 * 4);
        let (x, _) = at(&px, 160, 0, 18);
        assert!(x < -100);
    }

    #[test]
    fn the_lens_swells_and_stays_neutral_outside() {
        let n = 64;
        let px = lens_map(n);
        assert_eq!(at(&px, n, 0, 0), (0, 0));
        assert_eq!(at(&px, n, n - 1, 0), (0, 0));
        let (x, y) = at(&px, n, 48, 32);
        assert!(x < -20 && y.abs() <= 3, "right of the middle: taken from nearer the middle ({x},{y})");
        let (x, y) = at(&px, n, 32, 12);
        assert!(y > 20 && x.abs() <= 3, "above: taken from below ({x},{y})");
    }

    #[test]
    fn vivid_matrix_keeps_colors_at_one() {
        let m = vivid_matrix(1.0, 0.0);
        let id = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0];
        for (a, b) in m.iter().zip(id) {
            assert!((a - b).abs() < 1e-6);
        }
        // a grey stays grey however vivid
        let m = vivid_matrix(1.6, 0.0);
        for col in 0..3 {
            let out: f32 = (0..3).map(|row| 0.5 * m[row * 4 + col]).sum();
            assert!((out - 0.5).abs() < 1e-5);
        }
    }

    #[test]
    fn three_channels_make_the_picture_again() {
        let px = [0.2f32, 0.5, 0.9, 1.0];
        let mut sum = [0.0f32; 4];
        for ch in 0..3 {
            let m = channel_matrix(ch);
            for col in 0..4 {
                sum[col] += (0..4).map(|row| px[row] * m[row * 4 + col]).sum::<f32>() + m[16 + col];
            }
        }
        for i in 0..3 {
            assert!((sum[i] - px[i]).abs() < 1e-6);
        }
        assert!((sum[3] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn the_default_look_is_quiet() {
        let l = Look::default();
        assert!(l.lens.is_none() && l.light.is_none() && l.chroma == 0.0 && l.opacity == 1.0);
        assert!(Frost::default().vibrance >= 1.0);
    }
}
