//! The project file (.plumecreate): one JSON text holding the document and its pictures (PNG in base64).
//! A picture used by several layers (or several undo steps) is stored once.

use super::{
    doc::{Adjust, Doc, Kind, Layer, ShapeL, TextL},
    img::{Gray, Img},
    ops, png,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::HashMap, io::Write, path::Path, sync::Arc};

pub const EXT: &str = "plumecreate";
/// The largest canvas side.
pub const MAX_CANVAS: u32 = 16_000;

/// The export size of a `dw` × `dh` document from a width `v` (a height when `by_height`): in its proportions and at
/// most [`MAX_CANVAS`] on each side.
pub fn export_size(dw: u32, dh: u32, v: u32, by_height: bool) -> (u32, u32) {
    let (dw, dh) = (dw.max(1) as f64, dh.max(1) as f64);
    let (side, other) = if by_height { (dh, dw) } else { (dw, dh) };
    let most = (MAX_CANVAS as f64 * side / other).round().clamp(1.0, MAX_CANVAS as f64) as u32;
    let a = v.clamp(1, most);
    let b = (a as f64 * other / side).round().clamp(1.0, MAX_CANVAS as f64) as u32;
    if by_height { (b, a) } else { (a, b) }
}

/// What a project needed to open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mended {
    /// The empty numbers of an older project that took their default ([`mend`]).
    pub numbers: usize,
    /// Its canvas was larger than [`MAX_CANVAS`] and was brought down to it.
    pub smaller: bool,
}

#[derive(Serialize, Deserialize)]
struct File {
    app: String,
    version: u32,
    doc: Doc,
    images: Vec<String>,
    masks: Vec<String>,
}

pub fn to_string(doc: &Doc) -> String {
    let mut doc = doc.clone();
    let mut images: Vec<String> = vec![];
    let mut masks: Vec<String> = vec![];
    let mut seen_i: HashMap<usize, u32> = HashMap::new();
    let mut seen_m: HashMap<usize, u32> = HashMap::new();
    fn walk(v: &mut [Layer], images: &mut Vec<String>, masks: &mut Vec<String>, si: &mut HashMap<usize, u32>, sm: &mut HashMap<usize, u32>) {
        for l in v {
            if let Some(m) = &mut l.mask {
                let p = Arc::as_ptr(&m.px) as usize;
                m.key = *sm.entry(p).or_insert_with(|| {
                    masks.push(png::base64(&png::encode_gray(&m.px)));
                    masks.len() as u32 - 1
                });
            }
            match &mut l.kind {
                Kind::Image(im) => {
                    let p = Arc::as_ptr(&im.px) as usize;
                    im.key = *si.entry(p).or_insert_with(|| {
                        images.push(png::base64(&png::encode_rgba(&im.px)));
                        images.len() as u32 - 1
                    });
                }
                Kind::Group(c) => walk(c, images, masks, si, sm),
                _ => {}
            }
        }
    }
    walk(&mut doc.layers, &mut images, &mut masks, &mut seen_i, &mut seen_m);
    serde_json::to_string(&File { app: "plume-create".into(), version: 1, doc, images, masks }).unwrap_or_default()
}

/// Projects saved before 1.9.0 may hold empty numbers (`null`): "nan" typed in a value field got into the document,
/// and JSON has no "not a number". Each one takes the value its field has by default (canvas centre for a place,
/// the canvas size for a box); the count is returned. Nothing else of the document is touched.
fn mend(doc: &mut Value) -> usize {
    fn fill(o: &mut Value, defaults: &Value, n: &mut usize) {
        let (Some(o), Some(d)) = (o.as_object_mut(), defaults.as_object()) else { return };
        for (k, v) in o.iter_mut() {
            // (a None option is a null too: only fields whose default is a number are mended)
            if v.is_null()
                && let Some(dv) = d.get(k).filter(|dv| dv.is_number())
            {
                *v = dv.clone();
                *n += 1;
            }
        }
    }
    fn at(v: &mut Value, i: usize, default: f64, n: &mut usize) {
        if let Some(x) = v.get_mut(i).filter(|x| x.is_null()) {
            *x = default.into();
            *n += 1;
        }
    }
    fn layer(l: &mut Value, xf: &Value, d: &[Value; 3], n: &mut usize) {
        if l.get("opacity").is_some_and(Value::is_null) {
            l["opacity"] = 1.0.into();
            *n += 1;
        }
        if let Some(x) = l.get_mut("xf") {
            fill(x, xf, n);
        }
        if let Some(a) = l.get_mut("adj") {
            fill(a, &d[0], n);
        }
        let Some(kind) = l.get_mut("kind").and_then(Value::as_object_mut) else { return };
        if let Some(t) = kind.get_mut("Text") {
            fill(t, &d[1], n);
            // outline and shadow: what the app gives them when they are switched on, for letters of that size
            let size = t.get("size").and_then(Value::as_f64).unwrap_or(64.0);
            if let Some(o) = t.get_mut("outline") {
                at(o, 1, (size / 16.0).max(1.0).round(), n);
            }
            if let Some(s) = t.get_mut("shadow") {
                at(s, 1, 0.0, n);
                at(s, 2, (size / 14.0).round().max(2.0), n);
                at(s, 3, (size / 8.0).round().max(2.0), n);
            }
        }
        if let Some(s) = kind.get_mut("Shape") {
            fill(s, &d[2], n);
            if let Some(g) = s.get_mut("fill").and_then(|f| f.get_mut("Linear")) {
                at(g, 2, 90.0, n);
            }
        }
        if let Some(c) = kind.get_mut("Group").and_then(Value::as_array_mut) {
            for l in c {
                layer(l, xf, d, n);
            }
        }
    }
    let (w, h) = (doc["w"].as_f64().unwrap_or(0.0), doc["h"].as_f64().unwrap_or(0.0));
    let xf = json!({ "cx": w / 2.0, "cy": h / 2.0, "w": w, "h": h, "rot": 0.0 });
    let defaults = [json!(Adjust::default()), json!(TextL::default()), json!(ShapeL::default())];
    let mut n = 0;
    if let Some(v) = doc.get_mut("layers").and_then(Value::as_array_mut) {
        for l in v {
            layer(l, &xf, &defaults, &mut n);
        }
    }
    n
}

#[cfg(test)]
pub fn from_str(s: &str) -> Result<Doc, String> {
    read(s).map(|(doc, _)| doc)
}

/// The document of a project, and what it needed to open.
pub fn read(s: &str) -> Result<(Doc, Mended), String> {
    let (f, numbers) = match serde_json::from_str::<File>(s) {
        Ok(f) => (f, 0),
        Err(e) => {
            let mut v: Value = serde_json::from_str(s).map_err(|_| e.to_string())?;
            let n = v.get_mut("doc").map_or(0, mend);
            if n == 0 {
                return Err(e.to_string());
            }
            (serde_json::from_value::<File>(v).map_err(|e| e.to_string())?, n)
        }
    };
    if f.app != "plume-create" {
        return Err("not a Plume Create project".into());
    }
    let images: Vec<Arc<Img>> =
        f.images.iter().map(|b| png::unbase64(b).and_then(|d| png::decode_rgba(&d)).map(Arc::new).ok_or("damaged picture")).collect::<Result<_, _>>()?;
    let masks: Vec<Arc<Gray>> =
        f.masks.iter().map(|b| png::unbase64(b).and_then(|d| png::decode_gray(&d)).map(Arc::new).ok_or("damaged mask")).collect::<Result<_, _>>()?;
    let mut doc = f.doc;
    fn walk(v: &mut [Layer], images: &[Arc<Img>], masks: &[Arc<Gray>]) -> Result<(), String> {
        for l in v {
            if let Some(m) = &mut l.mask {
                m.px = masks.get(m.key as usize).cloned().ok_or("missing mask")?;
            }
            match &mut l.kind {
                Kind::Image(im) => im.px = images.get(im.key as usize).cloned().ok_or("missing picture")?,
                Kind::Group(c) => walk(c, images, masks)?,
                _ => {}
            }
        }
        Ok(())
    }
    walk(&mut doc.layers, &images, &masks)?;
    if doc.w == 0 || doc.h == 0 {
        return Err("empty canvas".into());
    }
    // never drawn larger than Create makes them; a crop frame of before 2.3.1 could go past that: the canvas is brought
    // down, the layers stay centred and whole
    let smaller = doc.w > MAX_CANVAS || doc.h > MAX_CANVAS;
    if smaller {
        let (w, h) = (doc.w.min(MAX_CANVAS), doc.h.min(MAX_CANVAS));
        ops::resize_canvas(&mut doc, w, h);
    }
    // ids stay unique whatever the file says
    let max = doc.all().iter().map(|l| l.id).max().unwrap_or(0);
    doc.next_id = doc.next_id.max(max + 1);
    Ok((doc, Mended { numbers, smaller }))
}

/// A new empty file beside `path`, for writing it whole before it takes `path`'s place: "~name.ext.<pid>-<n>.plume-tmp",
/// made with `create_new`, so a file already there (whatever its name) is never written over.
pub fn temp_beside(path: &Path) -> std::io::Result<std::path::PathBuf> {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    for n in 0..100 {
        let t = path.with_file_name(format!("~{name}.{}-{n}.plume-tmp", std::process::id()));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&t) {
            Ok(_) => return Ok(t),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("no free name"))
}

/// Writes a whole file and has it on the disk, not only in Windows' memory, when it returns: a file renamed over
/// another before that can be found empty after a power cut.
pub fn write_through(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut f = std::fs::File::create(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}

/// Writes through a temporary file: a failure leaves the old project as it was, and nothing behind.
pub fn save(doc: &Doc, path: &Path) -> Result<(), String> {
    let tmp = temp_beside(path).map_err(|e| e.to_string())?;
    write_through(&tmp, to_string(doc).as_bytes()).and_then(|_| std::fs::rename(&tmp, path)).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

/// The document of a project file, and what it needed to open.
pub fn load(path: &Path) -> Result<(Doc, Mended), String> {
    read(&std::fs::read_to_string(path).map_err(|e| e.to_string())?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::doc::{Adjust, Blend, ImageL, Look, Mask, Paint, Rgba, ShapeL, TextL, Xf};

    /// A3: an export is never asked past the largest canvas, and keeps the proportions.
    #[test]
    fn export_sizes_stay_within_the_largest_canvas() {
        assert_eq!(export_size(1080, 1350, 2160, false), (2160, 2700));
        assert_eq!(export_size(12000, 9000, 24000, false), (16000, 12000));
        assert_eq!(export_size(1000, 16000, 16000, false), (1000, 16000));
        assert_eq!(export_size(1000, 16000, 16000, true), (1000, 16000));
        assert_eq!(export_size(9000, 2000, 18000, false), (16000, 3556));
        assert_eq!(export_size(9000, 2000, 18000, true), (16000, 3556));
        assert_eq!(export_size(100, 100, 0, false), (1, 1));
        assert_eq!(export_size(16000, 1, 10, false), (10, 1));
    }

    #[test]
    fn save_and_load_keep_everything() {
        let mut d = Doc::new(300, 200);
        let mut img = Img::filled(30, 20, [10, 20, 30, 255]);
        img.set(3, 4, [200, 100, 0, 128]);
        let shared = Arc::new(img);
        let id = d.id();
        let mut a = Layer::new(id, "photo", Xf::new(50.0, 50.0, 60.0, 40.0), Kind::Image(ImageL { px: shared.clone(), key: 0 }));
        a.adj = Adjust { look: Look::Film, exposure: 0.3, ..Adjust::default() };
        a.blend = Blend::Screen;
        a.mask = Some(Mask { px: Arc::new(Gray::new(30, 20, 77)), key: 0, on: true });
        let id = d.id();
        let b = Layer::new(id, "copy", Xf::new(150.0, 50.0, 60.0, 40.0), Kind::Image(ImageL { px: shared, key: 0 }));
        let id = d.id();
        let t = Layer::new(id, "title", Xf::new(100.0, 150.0, 200.0, 50.0), Kind::Text(TextL { text: "Hé là".into(), ..TextL::default() }));
        let id = d.id();
        let g = Layer::new(
            id,
            "group",
            Xf::new(0.0, 0.0, 0.0, 0.0),
            Kind::Group(vec![t, Layer::new(99, "s", Xf::new(1.0, 1.0, 2.0, 2.0), Kind::Shape(ShapeL::default()))]),
        );
        d.layers = vec![a, b, g];
        let s = to_string(&d);
        // the shared picture is stored once
        let f: serde_json::Value = serde_json::from_str(&s).unwrap();
        assert_eq!(f["images"].as_array().unwrap().len(), 1);
        let back = from_str(&s).unwrap();
        assert_eq!((back.w, back.h), (300, 200));
        assert_eq!(back.layers.len(), 3);
        assert_eq!(back.layers[0].adj, d.layers[0].adj);
        assert_eq!(back.layers[0].blend, Blend::Screen);
        assert_eq!(back.layers[0].image().unwrap().get(3, 4), [200, 100, 0, 128]);
        assert!(Arc::ptr_eq(back.layers[0].image().unwrap(), back.layers[1].image().unwrap()));
        assert_eq!(back.layers[0].mask.as_ref().unwrap().px.get(1, 1), 77);
        match &back.find(99).unwrap().kind {
            Kind::Shape(_) => {}
            _ => panic!(),
        }
        assert!(back.next_id > 99);
        assert!(from_str("{}").is_err());
        // on disk
        let dir = std::env::temp_dir().join(format!("plume-create-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.plumecreate");
        save(&d, &p).unwrap();
        assert_eq!(load(&p).unwrap().0.layers.len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// W2a: projects saved before 1.9.0 hold an empty number (`null`) where "nan" was typed in a value field. They open,
    /// each empty number taking the value its field has by default, and everything else as it was saved.
    #[test]
    fn empty_numbers_of_old_projects_take_their_default() {
        let mut d = Doc::new(400, 300);
        let id = d.id();
        let mut a = Layer::new(id, "photo", Xf::new(50.0, 60.0, 60.0, 40.0), Kind::Image(ImageL { px: Arc::new(Img::filled(6, 4, [1, 2, 3, 255])), key: 0 }));
        a.adj = Adjust { exposure: 0.3, gamma: 1.4, ..Adjust::default() };
        a.blend = Blend::Screen;
        a.opacity = 0.5;
        let id = d.id();
        let words =
            TextL { text: "Hé là".into(), size: 40.0, outline: Some((Rgba::BLACK, 6.0)), shadow: Some((Rgba::BLACK, 1.0, 2.0, 3.0)), ..TextL::default() };
        let t = Layer::new(id, "title", Xf::new(100.0, 160.0, 200.0, 50.0), Kind::Text(words));
        let id = d.id();
        let fill = Some(Paint::Linear(Rgba::BLACK, Rgba::WHITE, 30.0));
        let s = Layer::new(id, "box", Xf::new(10.0, 20.0, 30.0, 40.0), Kind::Shape(ShapeL { fill, stroke_w: 5.0, radius: 7.0, ..ShapeL::default() }));
        let id = d.id();
        let g = Layer::new(id, "group", Xf::new(0.0, 0.0, 0.0, 0.0), Kind::Group(vec![t, s]));
        d.layers = vec![a, g];
        let mut f: serde_json::Value = serde_json::from_str(&to_string(&d)).unwrap();
        let n = serde_json::Value::Null;
        let photo = &mut f["doc"]["layers"][0];
        photo["opacity"] = n.clone();
        photo["adj"]["gamma"] = n.clone();
        photo["xf"]["rot"] = n.clone();
        let group = &mut f["doc"]["layers"][1]["kind"]["Group"];
        group[0]["xf"]["cx"] = n.clone();
        group[0]["xf"]["cy"] = n.clone();
        group[0]["kind"]["Text"]["spacing"] = n.clone();
        group[0]["kind"]["Text"]["outline"][1] = n.clone();
        group[0]["kind"]["Text"]["shadow"][2] = n.clone();
        group[0]["kind"]["Text"]["shadow"][3] = n.clone();
        group[1]["kind"]["Shape"]["stroke_w"] = n.clone();
        group[1]["kind"]["Shape"]["fill"]["Linear"][2] = n.clone();
        let (back, mended) = read(&f.to_string()).expect("an old project with empty numbers opens");
        assert_eq!(mended, Mended { numbers: 11, smaller: false });
        let photo = &back.layers[0];
        assert_eq!((photo.opacity, photo.adj.gamma, photo.xf.rot), (1.0, 1.0, 0.0));
        assert_eq!((photo.adj.exposure, photo.blend, photo.xf.cx, photo.xf.w), (0.3, Blend::Screen, 50.0, 60.0));
        let (t, s) = (&back.layers[1].children()[0], &back.layers[1].children()[1]);
        assert_eq!((t.xf.cx, t.xf.cy, t.xf.w, t.xf.h), (200.0, 150.0, 200.0, 50.0));
        let Kind::Text(t) = &t.kind else { panic!() };
        assert_eq!((t.text.as_str(), t.size, t.spacing), ("Hé là", 40.0, 0.0));
        // outline and shadow: what the app gives them when they are switched on, for letters of that size
        assert_eq!(t.outline, Some((Rgba::BLACK, 3.0)));
        assert_eq!(t.shadow, Some((Rgba::BLACK, 1.0, 3.0, 5.0)));
        let Kind::Shape(s) = &s.kind else { panic!() };
        assert_eq!((s.stroke_w, s.radius), (8.0, 7.0));
        assert_eq!(s.fill, Some(Paint::Linear(Rgba::BLACK, Rgba::WHITE, 90.0)));
        // a project damaged some other way is still refused
        let mut bad = f.clone();
        bad["doc"]["layers"][0]["name"] = n.clone();
        assert!(from_str(&bad.to_string()).is_err());
    }

    /// T5: saving goes through a temporary file of its own name: files beside the project are never touched, and a
    /// save that fails leaves the project as it was, with nothing left behind.
    #[test]
    fn saving_touches_no_other_file_and_a_failure_keeps_the_old_project() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("plume-create-save-tmp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.plumecreate");
        let mine = [dir.join("a.plumecreate-tmp"), dir.join(format!("~a.plumecreate.{}-0.plume-tmp", std::process::id()))];
        for f in &mine {
            std::fs::write(f, b"someone's file").unwrap();
        }
        save(&Doc::new(10, 10), &p).unwrap();
        for f in &mine {
            assert_eq!(std::fs::read(f).unwrap(), b"someone's file");
        }
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 3);
        // the project held open by another program (no sharing): the save fails, the old one stays whole
        let old = std::fs::read(&p).unwrap();
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&p).unwrap();
        assert!(save(&Doc::new(20, 20), &p).is_err());
        drop(held);
        assert_eq!(std::fs::read(&p).unwrap(), old);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A canvas bigger than Create makes is never drawn at that size, but the project opens (a crop frame could go past
    /// the largest one before 2.3.1): brought down, all its layers there and centred as they were.
    #[test]
    fn giant_canvas_is_brought_down() {
        let mut d = Doc::new(20_000, 9_000);
        let id = d.id();
        let px = Arc::new(Img::filled(6, 4, [1, 2, 3, 255]));
        d.layers.push(Layer::new(id, "photo", Xf::new(10_000.0, 4_500.0, 600.0, 400.0), Kind::Image(ImageL { px, key: 0 })));
        let id = d.id();
        d.layers.push(Layer::new(id, "far", Xf::new(100.0, 4_500.0, 20.0, 20.0), Kind::Shape(ShapeL::default())));
        let (back, m) = read(&to_string(&d)).unwrap();
        assert_eq!((back.w, back.h, m), (MAX_CANVAS, 9_000, Mended { numbers: 0, smaller: true }));
        assert_eq!((back.layers[0].xf.cx, back.layers[0].xf.cy, back.layers[1].xf.cx), (8_000.0, 4_500.0, -1_900.0));
        assert_eq!(back.layers[0].image().unwrap().get(0, 0), [1, 2, 3, 255]);
        let mut f: serde_json::Value = serde_json::from_str(&to_string(&Doc::new(300, 200))).unwrap();
        for (w, h) in [(100_000, 100_000), (u32::MAX, 1)] {
            f["doc"]["w"] = w.into();
            f["doc"]["h"] = h.into();
            let (d, m) = read(&f.to_string()).unwrap();
            assert_eq!((d.w, d.h, m.smaller), (MAX_CANVAS, h.min(MAX_CANVAS), true));
        }
        f["doc"]["w"] = 16_000.into();
        f["doc"]["h"] = 9_000.into();
        assert_eq!(read(&f.to_string()).unwrap().1, Mended::default());
    }

    /// The new file is on the disk before it takes the place of the old one (no power cut in a test: read in the code).
    #[test]
    fn a_project_is_flushed_before_it_replaces_the_old_one() {
        let body = |src: &'static str, name: &str| {
            let b = &src[src.find(name).unwrap()..];
            &b[..b.find("\n}").unwrap()]
        };
        let src = include_str!("project.rs");
        let through = body(src, "pub fn write_through");
        assert!(through.find("write_all").unwrap() < through.find(".sync_all()").unwrap());
        for b in [body(src, "pub fn save("), body(include_str!("../recovery.rs"), "fn write(")] {
            assert!(b.find("write_through(").unwrap() < b.find("rename(").unwrap() && !b.contains("fs::write("));
        }
    }
}
