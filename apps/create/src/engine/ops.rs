//! Changes to the document as a whole: crop and straighten, order of layers, groups, align and distribute, and the
//! snapping of a moved layer to the canvas, the other layers and the grid.

use super::{
    doc::{Doc, Id, Kind, Layer, Xf, norm_deg},
    project::MAX_CANVAS,
};

/// Crops the canvas to a `w` × `h` rectangle centred on (`cx`, `cy`), the picture first turned by `-angle`
/// degrees around that centre (straighten). Layers keep their pixels: nothing is lost outside the frame.
pub fn crop(doc: &mut Doc, cx: f32, cy: f32, w: f32, h: f32, angle: f32) {
    let ((x, nw), (y, nh)) = (crop_side(cx, w, angle), crop_side(cy, h, angle));
    for l in &mut doc.layers {
        if angle != 0.0 {
            l.rotate_about(cx, cy, -angle);
        }
        l.translate(-x, -y);
    }
    doc.w = nw as u32;
    doc.h = nh as u32;
}

/// The size of the canvas once cropped so.
pub fn crop_size(c: (f32, f32), w: f32, h: f32, angle: f32) -> (u32, u32) {
    (crop_side(c.0, w, angle).1 as u32, crop_side(c.1, h, angle).1 as u32)
}

/// One side of a crop frame: where it starts and its length. Not turned, both its ends go to whole pixels: a photo
/// moved by a part of a pixel would be softened all over.
fn crop_side(c: f32, len: f32, angle: f32) -> (f32, f32) {
    let len = len.min(MAX_CANVAS as f32);
    if angle != 0.0 {
        let n = len.round().max(1.0);
        return (c - n / 2.0, n);
    }
    let a = (c - len / 2.0).round();
    (a, ((c + len / 2.0).round() - a).clamp(1.0, MAX_CANVAS as f32))
}

/// Changes the canvas size keeping the layers centred (to the whole pixel: they stay sharp, and the size before puts
/// them back where they were).
pub fn resize_canvas(doc: &mut Doc, w: u32, h: u32) {
    let (dx, dy) = (((w as f32 - doc.w as f32) / 2.0).trunc(), ((h as f32 - doc.h as f32) / 2.0).trunc());
    for l in &mut doc.layers {
        l.translate(dx, dy);
    }
    doc.w = w.max(1);
    doc.h = h.max(1);
}

/// Layers about to be pasted that would fall wholly outside a `w` × `h` canvas: brought together to its middle, by
/// whole pixels. Those that touch it stay where they are.
pub fn onto_canvas(layers: &mut [Layer], w: u32, h: u32) {
    let (w, h) = (w as f32, h as f32);
    let all = layers.iter().map(|l| l.frame().bounds(0.0)).reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)));
    let Some((x0, y0, x1, y1)) = all else { return };
    if x1 > 0.0 && y1 > 0.0 && x0 < w && y0 < h {
        return;
    }
    let (dx, dy) = (((w - x0 - x1) / 2.0).round(), ((h - y0 - y1) / 2.0).round());
    for l in layers {
        l.translate(dx, dy);
    }
}

/// The shift of layers about to move, brought to whole pixels when there is a photo at its own size among them (the
/// first one counts): moved by a part of a pixel, it would be softened all over.
pub fn sharp<'a>(layers: impl IntoIterator<Item = &'a Layer>, dx: f32, dy: f32) -> (f32, f32) {
    fn photo(l: &Layer) -> Option<(f32, f32)> {
        match &l.kind {
            Kind::Group(c) => c.iter().find_map(photo),
            Kind::Image(i) => {
                let own = (l.xf.w - i.px.w as f32).abs() < 0.01 && (l.xf.h - i.px.h as f32).abs() < 0.01;
                let straight = (l.xf.rot / 90.0 - (l.xf.rot / 90.0).round()).abs() < 1e-4;
                let b = l.xf.bounds(0.0);
                (own && straight).then_some((b.0, b.1))
            }
            _ => None,
        }
    }
    match layers.into_iter().find_map(photo) {
        Some((x, y)) => ((x + dx).round() - x, (y + dy).round() - y),
        None => (dx, dy),
    }
}

/// Turns the whole picture by a quarter turn (`right`: clockwise), the canvas with it. Nothing is drawn again: every
/// layer keeps its pixels, and four turns give back the same document.
pub fn quarter_turn(doc: &mut Doc, right: bool) {
    fn turn(l: &mut Layer, w: f32, h: f32, right: bool) {
        (l.xf.cx, l.xf.cy) = turned((l.xf.cx, l.xf.cy), w, h, right);
        l.xf.rot = norm_deg(l.xf.rot + if right { 90.0 } else { -90.0 });
        if let Kind::Group(c) = &mut l.kind {
            for x in c {
                turn(x, w, h, right);
            }
        }
    }
    let (w, h) = (doc.w, doc.h);
    for l in &mut doc.layers {
        turn(l, w as f32, h as f32, right);
    }
    (doc.w, doc.h) = (h, w);
}

/// Where a point of a `w` × `h` canvas goes with a quarter turn.
pub fn turned(p: (f32, f32), w: f32, h: f32, right: bool) -> (f32, f32) {
    if right { (h - p.1, p.0) } else { (p.1, w - p.0) }
}

/// Moves a layer one place up (towards the top, `up`) or down in its list. False if it cannot.
pub fn step(doc: &mut Doc, id: Id, up: bool) -> bool {
    let Some((parent, i)) = doc.parent_of(id) else { return false };
    let Some(list) = doc.list_mut(parent) else { return false };
    let j = if up { i + 1 } else { i.wrapping_sub(1) };
    if j >= list.len() {
        return false;
    }
    list.swap(i, j);
    true
}

/// Puts a layer at a place of a list (`parent` None: the stack), counted bottom first. Into its own group: refused.
pub fn move_to(doc: &mut Doc, id: Id, parent: Option<Id>, index: usize) -> bool {
    if let Some(p) = parent
        && (p == id || doc.find(id).is_some_and(|l| l.is_group() && contains(l, p)))
    {
        return false;
    }
    let Some((old_parent, old_i)) = doc.parent_of(id) else { return false };
    let Some(l) = doc.remove(id) else { return false };
    let mut index = index;
    if old_parent == parent && old_i < index {
        index -= 1;
    }
    match doc.list_mut(parent) {
        Some(list) => {
            let at = index.min(list.len());
            list.insert(at, l);
            true
        }
        None => {
            doc.layers.push(l);
            false
        }
    }
}

fn contains(l: &Layer, id: Id) -> bool {
    l.children().iter().any(|c| c.id == id || contains(c, id))
}

/// Puts layers (in the same list) into a new group, where the top-most of them was. Returns the group's id.
pub fn group(doc: &mut Doc, ids: &[Id], name: &str) -> Option<Id> {
    let first = *ids.first()?;
    let (parent, _) = doc.parent_of(first)?;
    if ids.iter().any(|i| doc.parent_of(*i).map(|p| p.0) != Some(parent)) {
        return None;
    }
    let mut places: Vec<(usize, Id)> = ids.iter().filter_map(|i| doc.parent_of(*i).map(|p| (p.1, *i))).collect();
    places.sort();
    let top = places.last()?.0;
    let gid = doc.id();
    let list = doc.list_mut(parent)?;
    let mut members = vec![];
    for (i, _) in places.iter().rev() {
        members.push(list.remove(*i));
    }
    members.reverse();
    let at = top + 1 - members.len();
    let g = Layer::new(gid, name, Xf::new(0.0, 0.0, 0.0, 0.0), Kind::Group(members));
    list.insert(at.min(list.len()), g);
    Some(gid)
}

/// Takes the children out of a group, in its place. Returns their ids.
pub fn ungroup(doc: &mut Doc, id: Id) -> Vec<Id> {
    let Some((parent, i)) = doc.parent_of(id) else { return vec![] };
    let Some(list) = doc.list_mut(parent) else { return vec![] };
    if !list[i].is_group() {
        return vec![];
    }
    let g = list.remove(i);
    let Kind::Group(children) = g.kind else { return vec![] };
    let ids = children.iter().map(|c| c.id).collect();
    for (k, mut c) in children.into_iter().enumerate() {
        // the group's look passes to its children
        c.opacity *= g.opacity;
        c.visible &= g.visible;
        list.insert(i + k, c);
    }
    ids
}

/// Gives a layer (and the layers inside it) new ids of the document.
pub fn renumber(l: &mut Layer, doc: &mut Doc) {
    l.id = doc.id();
    if let Kind::Group(c) = &mut l.kind {
        for x in c {
            renumber(x, doc);
        }
    }
}

/// A copy of a layer (new ids), just above it. Returns the copy's id.
pub fn duplicate(doc: &mut Doc, id: Id, offset: f32) -> Option<Id> {
    let (parent, i) = doc.parent_of(id)?;
    let mut copy = doc.find(id)?.clone();
    renumber(&mut copy, doc);
    copy.translate(offset, offset);
    let nid = copy.id;
    doc.list_mut(parent)?.insert(i + 1, copy);
    Some(nid)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlignTo {
    Left,
    HCenter,
    Right,
    Top,
    VCenter,
    Bottom,
}

fn bounds_of(doc: &Doc, id: Id) -> Option<(f32, f32, f32, f32)> {
    doc.find(id).and_then(|l| l.frame().bounds(0.0).into())
}

/// Aligns layers: to each other when there are several, to the canvas when there is one. A locked one counts but
/// does not move.
pub fn align(doc: &mut Doc, ids: &[Id], to: AlignTo) {
    let boxes: Vec<(Id, (f32, f32, f32, f32))> = ids.iter().filter_map(|i| bounds_of(doc, *i).map(|b| (*i, b))).collect();
    if boxes.is_empty() {
        return;
    }
    let target = if boxes.len() == 1 {
        (0.0, 0.0, doc.w as f32, doc.h as f32)
    } else {
        boxes.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |a, (_, b)| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
    };
    let across = matches!(to, AlignTo::Left | AlignTo::HCenter | AlignTo::Right);
    for (id, b) in boxes {
        let (dx, dy) = match to {
            AlignTo::Left => (target.0 - b.0, 0.0),
            AlignTo::Right => (target.2 - b.2, 0.0),
            AlignTo::HCenter => ((target.0 + target.2) / 2.0 - (b.0 + b.2) / 2.0, 0.0),
            AlignTo::Top => (0.0, target.1 - b.1),
            AlignTo::Bottom => (0.0, target.3 - b.3),
            AlignTo::VCenter => (0.0, (target.1 + target.3) / 2.0 - (b.1 + b.3) / 2.0),
        };
        if let Some(l) = doc.find_mut(id).filter(|l| !l.locked) {
            let to = sharp([&*l], dx, dy);
            l.translate(if across { to.0 } else { 0.0 }, if across { 0.0 } else { to.1 });
        }
    }
}

/// Spreads three or more layers so the gaps between them are equal, across (`horizontal`) or down. A locked one
/// counts but does not move.
pub fn distribute(doc: &mut Doc, ids: &[Id], horizontal: bool) {
    let mut boxes: Vec<(Id, (f32, f32, f32, f32))> = ids.iter().filter_map(|i| bounds_of(doc, *i).map(|b| (*i, b))).collect();
    if boxes.len() < 3 {
        return;
    }
    let lo = |b: &(f32, f32, f32, f32)| if horizontal { b.0 } else { b.1 };
    let size = |b: &(f32, f32, f32, f32)| if horizontal { b.2 - b.0 } else { b.3 - b.1 };
    boxes.sort_by(|a, b| lo(&a.1).total_cmp(&lo(&b.1)));
    let start = lo(&boxes[0].1);
    let end = boxes.iter().map(|(_, b)| lo(b) + size(b)).fold(f32::MIN, f32::max);
    let total: f32 = boxes.iter().map(|(_, b)| size(b)).sum();
    let gap = (end - start - total) / (boxes.len() - 1) as f32;
    let mut at = start;
    for (id, b) in boxes {
        let d = at - lo(&b);
        if let Some(l) = doc.find_mut(id).filter(|l| !l.locked) {
            if horizontal {
                l.translate(sharp([&*l], d, 0.0).0, 0.0);
            } else {
                l.translate(0.0, sharp([&*l], 0.0, d).1);
            }
        }
        at += size(&b) + gap;
    }
}

/// Where a moved box snaps: the shift to add and the guide lines met (document x and y).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snap {
    pub dx: f32,
    pub dy: f32,
    pub xs: Vec<f32>,
    pub ys: Vec<f32>,
}

/// Snaps a box (x0, y0, x1, y1) to the canvas edges and centre, to the other layers' edges and centres, and to the
/// grid (`grid` > 0), within `within` document pixels.
pub fn snap(doc: &Doc, moving: &[Id], b: (f32, f32, f32, f32), within: f32, grid: f32) -> Snap {
    let mut xs = vec![0.0, doc.w as f32 / 2.0, doc.w as f32];
    let mut ys = vec![0.0, doc.h as f32 / 2.0, doc.h as f32];
    for l in doc.all() {
        if moving.contains(&l.id) || !l.visible || l.is_group() || doc.group_of(l.id).is_some_and(|g| moving.contains(&g)) {
            continue;
        }
        let (x0, y0, x1, y1) = l.xf.bounds(0.0);
        xs.extend([x0, (x0 + x1) / 2.0, x1]);
        ys.extend([y0, (y0 + y1) / 2.0, y1]);
    }
    let best = |edges: [f32; 3], lines: &[f32], grid: f32| -> (f32, Vec<f32>) {
        let mut d = f32::MAX;
        for e in edges {
            for l in lines {
                if (l - e).abs() < d.abs() {
                    d = l - e;
                }
            }
            if grid > 0.0 {
                let g = (e / grid).round() * grid;
                if (g - e).abs() < d.abs() {
                    d = g - e;
                }
            }
        }
        if d.abs() > within {
            return (0.0, vec![]);
        }
        // every line the shifted box now touches
        let mut met: Vec<f32> = lines.iter().copied().filter(|l| edges.iter().any(|e| (e + d - l).abs() < 0.01)).collect();
        met.dedup();
        (d, met)
    };
    let (dx, mx) = best([b.0, (b.0 + b.2) / 2.0, b.2], &xs, grid);
    let (dy, my) = best([b.1, (b.1 + b.3) / 2.0, b.3], &ys, grid);
    Snap { dx, dy, xs: mx, ys: my }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::doc::ShapeL;

    fn sq(d: &mut Doc, x: f32, y: f32, s: f32) -> Id {
        let id = d.id();
        d.layers.push(Layer::new(id, "s", Xf::new(x + s / 2.0, y + s / 2.0, s, s), Kind::Shape(ShapeL::default())));
        id
    }

    #[test]
    fn crop_moves_and_turns_layers() {
        let mut d = Doc::new(200, 100);
        let a = sq(&mut d, 90.0, 40.0, 20.0);
        crop(&mut d, 100.0, 50.0, 60.0, 40.0, 0.0);
        assert_eq!((d.w, d.h), (60, 40));
        let l = d.find(a).unwrap();
        assert_eq!((l.xf.cx, l.xf.cy), (30.0, 20.0));
        // straighten: turned around the crop's centre
        let mut d = Doc::new(200, 100);
        let b = sq(&mut d, 140.0, 40.0, 20.0);
        crop(&mut d, 100.0, 50.0, 100.0, 100.0, 90.0);
        let l = d.find(b).unwrap();
        assert!((l.xf.cx - 50.0).abs() < 1e-3 && (l.xf.cy - 0.0).abs() < 1e-3, "{:?}", l.xf);
        assert!((l.xf.rot + 90.0).abs() < 1e-3);
        resize_canvas(&mut d, 120, 100);
        assert!((d.find(b).unwrap().xf.cx - 60.0).abs() < 1e-3);
    }

    #[test]
    fn order_groups_duplicates() {
        let mut d = Doc::new(100, 100);
        let a = sq(&mut d, 0.0, 0.0, 10.0);
        let b = sq(&mut d, 20.0, 0.0, 10.0);
        let c = sq(&mut d, 40.0, 0.0, 10.0);
        assert!(step(&mut d, a, true));
        assert_eq!(d.layers.iter().map(|l| l.id).collect::<Vec<_>>(), vec![b, a, c]);
        assert!(!step(&mut d, c, true));
        assert!(move_to(&mut d, c, None, 0));
        assert_eq!(d.layers[0].id, c);
        let g = group(&mut d, &[b, a], "g").unwrap();
        assert_eq!(d.layers.len(), 2);
        assert_eq!(d.layers[1].id, g);
        assert_eq!(d.find(g).unwrap().children().iter().map(|l| l.id).collect::<Vec<_>>(), vec![b, a]);
        // a group cannot go into itself
        assert!(!move_to(&mut d, g, Some(g), 0));
        assert!(move_to(&mut d, c, Some(g), 1));
        assert_eq!(d.find(g).unwrap().children().len(), 3);
        let n = duplicate(&mut d, g, 10.0).unwrap();
        assert_eq!(d.find(n).unwrap().children().len(), 3);
        assert_eq!(d.all().len(), 8);
        let ids: std::collections::HashSet<Id> = d.all().iter().map(|l| l.id).collect();
        assert_eq!(ids.len(), 8);
        let out = ungroup(&mut d, g);
        assert_eq!(out.len(), 3);
        assert_eq!(d.layers.len(), 4);
    }

    #[test]
    fn align_distribute_snap() {
        let mut d = Doc::new(200, 100);
        let a = sq(&mut d, 0.0, 0.0, 10.0);
        let b = sq(&mut d, 50.0, 30.0, 20.0);
        let c = sq(&mut d, 150.0, 60.0, 10.0);
        align(&mut d, &[a, b, c], AlignTo::Top);
        assert!(d.layers.iter().all(|l| (l.xf.bounds(0.0).1 - 0.0).abs() < 1e-3));
        align(&mut d, &[b], AlignTo::HCenter);
        assert!((d.find(b).unwrap().xf.cx - 100.0).abs() < 1e-3);
        d.find_mut(b).unwrap().translate(-70.0, 0.0);
        distribute(&mut d, &[a, b, c], true);
        let g1 = d.find(b).unwrap().xf.bounds(0.0).0 - 10.0;
        let g2 = 150.0 - d.find(b).unwrap().xf.bounds(0.0).2;
        assert!((g1 - g2).abs() < 1e-3);
        // a box near the canvas centre snaps onto it
        let s = snap(&d, &[a], (95.5, 40.0, 105.5, 50.0), 2.0, 0.0);
        assert!((s.dx + 0.5).abs() < 1e-3, "{s:?}");
        assert!(s.xs.contains(&100.0));
        let far = snap(&d, &[a], (30.0, 37.0, 33.0, 39.0), 0.5, 0.0);
        assert_eq!((far.dx, far.dy), (0.0, 0.0));
        let grid = snap(&d, &[a], (31.0, 33.0, 37.0, 37.0), 2.0, 16.0);
        assert!((grid.dx - 1.0).abs() < 1e-3 || (grid.dx + 1.0).abs() < 1e-3);
    }

    /// A crop frame ends on any part of a pixel: the photo still moves by whole pixels, sharp, and stays opaque up to
    /// its edge.
    #[test]
    fn a_cropped_photo_keeps_its_exact_pixels() {
        use crate::engine::{
            doc::ImageL,
            img::{IRect, Img},
            render::{NoText, Renderer},
        };
        let mut img = Img::new(4032, 3024);
        let mut seed = 7u32;
        for v in img.data.as_chunks_mut::<4>().0 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            *v = [(seed >> 16) as u8, (seed >> 8) as u8, (seed >> 24) as u8, 255];
        }
        let img = std::sync::Arc::new(img);
        // the frame's ends: 9:16, 4:5, a side dragged by hand
        let ends = [(1165.5, 2866.5, 1701), (806.4, 3225.6, 2420), (100.3, 4032.0, 3932), (100.5, 4032.0, 3931), (100.7, 4032.0, 3931), (0.0, 4032.0, 4032)];
        for (x0, x1, w) in ends {
            let mut d = Doc::new(4032, 3024);
            d.layers.push(Layer::new(1, "photo", Xf::new(2016.0, 1512.0, 4032.0, 3024.0), Kind::Image(ImageL { px: img.clone(), key: 0 })));
            let (c, len) = (((x0 + x1) / 2.0, 1512.0), x1 - x0);
            assert_eq!(crop_size(c, len, 3024.0, 0.0), (w, 3024));
            crop(&mut d, c.0, c.1, len, 3024.0, 0.0);
            assert_eq!((d.w, d.h), (w, 3024));
            let off = x0.round() as u32;
            // (the two ends of a few rows)
            for (x, y) in [(0, 0), (w - 40, 0), (0, 3014), (w - 40, 3014)] {
                let part = Renderer::new(Box::new(NoText)).render(&d, 1.0, IRect::new(x as i32, y as i32, 40, 10)).to_img();
                for j in 0..10 {
                    for i in 0..40 {
                        assert_eq!(part.get(i, j), img.get(off + x + i, y + j), "{x0}..{x1}: {},{}", x + i, y + j);
                    }
                }
            }
        }
        // one pixel more on a side: the photo does not go to half a pixel
        let mut d = Doc::new(4032, 3024);
        sq(&mut d, 10.0, 10.0, 20.0);
        resize_canvas(&mut d, 4033, 3023);
        assert_eq!((d.layers[0].xf.cx, d.layers[0].xf.cy), (20.0, 20.0));
        resize_canvas(&mut d, 5000, 2000);
        assert_eq!((d.layers[0].xf.cx, d.layers[0].xf.cy), (503.0, -491.0));
        resize_canvas(&mut d, 4033, 3023);
        resize_canvas(&mut d, 4032, 3024);
        assert_eq!((d.layers[0].xf.cx, d.layers[0].xf.cy), (20.0, 20.0));
    }

    /// Whatever the frame, the canvas stays one that Create opens again.
    #[test]
    fn a_crop_stays_within_the_largest_canvas() {
        for angle in [0.0, 5.0] {
            let mut d = Doc::new(12_000, 900);
            let a = sq(&mut d, 5990.0, 440.0, 20.0);
            crop(&mut d, 6000.0, 450.0, 20_000.0, 35_000.0, angle);
            assert_eq!((d.w, d.h), (MAX_CANVAS, MAX_CANVAS));
            let l = d.find(a).unwrap();
            assert!((l.xf.cx - 8000.0).abs() < 0.01 && (l.xf.cy - 8000.0).abs() < 0.01, "{:?}", l.xf);
            let back = crate::engine::project::from_str(&crate::engine::project::to_string(&d)).unwrap();
            assert_eq!((back.w, back.h), (MAX_CANVAS, MAX_CANVAS));
        }
    }

    /// A photo at its own size stays on whole pixels, wherever it is moved, centred or spread; the others go anywhere.
    #[test]
    fn a_photo_moves_by_whole_pixels() {
        use crate::engine::{doc::ImageL, img::Img};
        let photo = |x: f32, y: f32, w: f32, rot: f32| {
            let px = std::sync::Arc::new(Img::filled(51, 31, [1, 2, 3, 255]));
            let mut xf = Xf::new(x + w / 2.0, y + 15.5 * w / 51.0, w, 31.0 * w / 51.0);
            xf.rot = rot;
            Layer::new(9, "p", xf, Kind::Image(ImageL { px, key: 0 }))
        };
        assert_eq!(sharp([&photo(10.0, 20.0, 51.0, 0.0)], 3.4, -7.6), (3.0, -8.0));
        // on its side its corner was between two pixels: brought back
        let mut side = photo(10.0, 20.0, 51.0, 90.0);
        let d = sharp([&side], 0.2, 0.0);
        side.translate(d.0, d.1);
        let b = side.xf.bounds(0.0);
        assert!((b.0 - b.0.round()).abs() < 1e-3 && (b.1 - b.1.round()).abs() < 1e-3, "{b:?}");
        // enlarged or leaning: there is nothing to keep
        assert_eq!(sharp([&photo(10.0, 20.0, 80.0, 0.0)], 3.4, 1.2), (3.4, 1.2));
        assert_eq!(sharp([&photo(10.0, 20.0, 51.0, 12.0)], 3.4, 1.2), (3.4, 1.2));
        // in a group, and with other layers beside it
        let mut d = Doc::new(200, 100);
        let s = sq(&mut d, 5.5, 5.5, 10.0);
        d.layers.push(photo(0.0, 0.0, 51.0, 0.0));
        let g = group(&mut d, &[9], "g").unwrap();
        assert_eq!(sharp([d.find(s).unwrap(), d.find(g).unwrap()], 0.4, 0.6), (0.0, 1.0));
        align(&mut d, &[g], AlignTo::HCenter);
        align(&mut d, &[g], AlignTo::VCenter);
        let l = d.find(9).unwrap();
        assert_eq!((l.xf.bounds(0.0).0.fract(), l.xf.bounds(0.0).1.fract()), (0.0, 0.0), "{:?}", l.xf);
        assert!((l.xf.cx - 100.0).abs() <= 0.5 && (l.xf.cy - 50.0).abs() <= 0.5);
    }

    /// A group is lined up by what is in it, not by the room its shadows and smooth edges take.
    #[test]
    fn a_group_touches_the_edge_it_is_lined_up_on() {
        use crate::engine::doc::TextL;
        let mut d = Doc::new(200, 100);
        sq(&mut d, 50.0, 50.0, 20.0);
        let t = TextL { shadow: Some((crate::engine::doc::Rgba::BLACK, 0.0, 8.0, 12.0)), ..TextL::default() };
        d.layers.push(Layer::new(7, "t", Xf::new(100.0, 60.0, 40.0, 20.0), Kind::Text(t)));
        let g = group(&mut d, &[1, 7], "g").unwrap();
        let f = d.find(g).unwrap().frame();
        assert_eq!((f.cx, f.cy, f.w, f.h), (85.0, 60.0, 70.0, 20.0));
        align(&mut d, &[g], AlignTo::Left);
        align(&mut d, &[g], AlignTo::Bottom);
        assert_eq!((d.find(1).unwrap().xf.cx, d.find(1).unwrap().xf.cy, d.find(7).unwrap().xf.cx), (10.0, 90.0, 50.0));
    }

    #[test]
    fn a_quarter_turn_takes_the_canvas_with_it() {
        use crate::engine::{
            doc::ImageL,
            img::{IRect, Img},
            render::{NoText, Renderer},
        };
        let mut img = Img::new(400, 300);
        let mut seed = 3u32;
        for v in img.data.as_chunks_mut::<4>().0 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            *v = [(seed >> 16) as u8, (seed >> 8) as u8, (seed >> 24) as u8, 255];
        }
        let px = std::sync::Arc::new(img.clone());
        let mut d = Doc::new(400, 300);
        d.layers.push(Layer::new(1, "photo", Xf::new(200.0, 150.0, 400.0, 300.0), Kind::Image(ImageL { px, key: 0 })));
        d.next_id = 2;
        let a = sq(&mut d, 0.0, 0.0, 10.0);
        group(&mut d, &[a], "g").unwrap();
        d.find_mut(a).unwrap().visible = false;
        let was = d.clone();
        quarter_turn(&mut d, true);
        assert_eq!((d.w, d.h), (300, 400));
        // the top left corner is now the top right one
        assert_eq!((d.find(a).unwrap().xf.cx, d.find(a).unwrap().xf.cy), (295.0, 5.0));
        let out = Renderer::new(Box::new(NoText)).render(&d, 1.0, IRect::new(0, 0, 300, 400)).to_img();
        for y in 0..400 {
            for x in 0..300 {
                assert_eq!(out.get(x, y), img.get(y, 299 - x), "{x},{y}");
            }
        }
        quarter_turn(&mut d, false);
        assert_eq!((d.w, d.h, &d.layers), (400, 300, &was.layers));
        for _ in 0..4 {
            quarter_turn(&mut d, false);
        }
        assert_eq!((d.w, d.h, &d.layers), (400, 300, &was.layers));
    }

    #[test]
    fn locked_layers_count_but_do_not_move() {
        let mut d = Doc::new(200, 100);
        let a = sq(&mut d, 10.0, 0.0, 10.0);
        let b = sq(&mut d, 50.0, 30.0, 20.0);
        let c = sq(&mut d, 150.0, 60.0, 10.0);
        d.find_mut(a).unwrap().locked = true;
        let locked = d.find(a).unwrap().clone();
        align(&mut d, &[a, b], AlignTo::Left);
        assert_eq!((d.find(a).unwrap(), d.find(b).unwrap().xf.cx), (&locked, 20.0));
        align(&mut d, &[a, b], AlignTo::Right);
        assert_eq!((d.find(a).unwrap(), d.find(b).unwrap().xf.cx), (&locked, 20.0));
        // alone: nothing to do
        align(&mut d, &[a], AlignTo::HCenter);
        assert_eq!(d.find(a).unwrap(), &locked);
        d.find_mut(b).unwrap().locked = true;
        let mid = d.find(b).unwrap().clone();
        distribute(&mut d, &[a, b, c], true);
        assert_eq!((d.find(a).unwrap(), d.find(b).unwrap()), (&locked, &mid));
        d.find_mut(b).unwrap().locked = false;
        distribute(&mut d, &[a, b, c], true);
        assert_eq!(d.find(b).unwrap().xf.cx, 85.0);
    }

    #[test]
    fn pasted_layers_come_onto_the_canvas() {
        let mut from = Doc::new(4000, 3000);
        sq(&mut from, 3400.0, 2600.0, 200.0);
        sq(&mut from, 3700.0, 2650.0, 100.0);
        let mut one = vec![from.layers[0].clone()];
        onto_canvas(&mut one, 1080, 1080);
        assert_eq!((one[0].xf.cx, one[0].xf.cy), (540.0, 540.0));
        // two keep their distance
        let mut two = from.layers.clone();
        onto_canvas(&mut two, 1080, 1080);
        assert_eq!((two[1].xf.cx - two[0].xf.cx, two[1].xf.cy - two[0].xf.cy), (250.0, 0.0));
        assert_eq!((two[0].xf.cx, two[0].xf.cy), (440.0, 540.0));
        // a group goes with what is in it
        let g = group(&mut from, &[1, 2], "g").unwrap();
        let mut whole = vec![from.find(g).unwrap().clone()];
        onto_canvas(&mut whole, 1080, 1080);
        assert_eq!(whole[0].children()[0].xf.cx, 440.0);
        // hanging over the edge, even by most of it: left where it is
        let mut out = vec![from.find(1).unwrap().clone()];
        out[0].translate(-3490.0 + 70.0, 0.0);
        out[0].translate(-100.0 - 70.0, -2600.0);
        let was = out.clone();
        onto_canvas(&mut out, 1080, 1080);
        assert_eq!(out, was);
    }
}
