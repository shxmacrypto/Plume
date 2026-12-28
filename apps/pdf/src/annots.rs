//! The annotations already in a file (made here before, or by another program): what they are, and deleting one, moving
//! it, or changing its words. Each keeps its own appearance; only a text box whose words change is drawn again.

use crate::edit::{self, Annot, PageGeom, Res, deref, num, real, rect_obj, rect_of};
use lopdf::{Dictionary, Document, Object, ObjectId, decode_text_string, text_string};
use std::collections::HashSet;

/// An annotation of the file. It is found again by its page and its place in the page's list.
#[derive(Clone, Debug, PartialEq)]
pub struct Old {
    pub page: usize,
    pub at: usize,
    pub kind: String,
    /// x, y, w, h in view points.
    pub rect: [f32; 4],
    /// What a click must touch: the marked lines of a highlight, else `rect`.
    pub boxes: Vec<[f32; 4]>,
    pub text: String,
    pub author: String,
    /// What its author's locks and its kind allow.
    pub can_delete: bool,
    pub can_move: bool,
    pub can_edit: bool,
}

/// The kinds a person puts on a page (links, form fields and what a page is made with are not among them).
const KINDS: [&str; 15] = [
    "Text",
    "FreeText",
    "Line",
    "Square",
    "Circle",
    "Polygon",
    "PolyLine",
    "Highlight",
    "Underline",
    "Squiggly",
    "StrikeOut",
    "Stamp",
    "Caret",
    "Ink",
    "FileAttachment",
];
/// Those that follow the text of the page: they stay on it.
const ON_TEXT: [&str; 4] = ["Highlight", "Underline", "Squiggly", "StrikeOut"];

// Annotation flags (/F): ISO 32000-1, 12.5.3.
const HIDDEN: i64 = 1 << 1;
const NO_VIEW: i64 = 1 << 5;
const READ_ONLY: i64 = 1 << 6;
const LOCKED: i64 = 1 << 7;
const LOCKED_CONTENTS: i64 = 1 << 9;

fn list_of(doc: &Document, page: ObjectId) -> Vec<Object> {
    doc.get_dictionary(page).ok().and_then(|p| p.get(b"Annots").ok()).and_then(|a| deref(doc, a).as_array().ok()).cloned().unwrap_or_default()
}

fn name(d: &Dictionary, key: &[u8]) -> String {
    d.get(key).and_then(Object::as_name).map(|n| String::from_utf8_lossy(n).into_owned()).unwrap_or_default()
}

fn words(doc: &Document, d: &Dictionary, key: &[u8]) -> String {
    d.get(key).ok().and_then(|c| decode_text_string(deref(doc, c)).ok()).map(|s| s.replace("\r\n", "\n").replace('\r', "\n")).unwrap_or_default()
}

/// Made by Plume PDF: a mark on the text then holds the words it marks, which are not a comment.
fn ours(d: &Dictionary) -> bool {
    d.get(b"NM").and_then(Object::as_str).is_ok_and(|n| n.starts_with(b"plume-"))
}

/// A text box this code can draw again as it was: words from the left, upright, no arrow.
fn plain_box(d: &Dictionary) -> bool {
    !d.has(b"CL") && !d.has(b"Rotate") && name(d, b"IT") != "FreeTextCallout" && d.get(b"Q").ok().and_then(num).unwrap_or(0.0) == 0.0
}

/// The annotations of every page.
pub fn list(doc: &Document) -> Vec<Old> {
    let mut out = Vec::new();
    for (page, id) in edit::page_ids(doc).into_iter().enumerate() {
        let g = edit::geometry(doc, id);
        for (at, o) in list_of(doc, id).iter().enumerate() {
            let Ok(d) = deref(doc, o).as_dict() else { continue };
            let kind = name(d, b"Subtype");
            let flags = d.get(b"F").ok().and_then(num).unwrap_or(0.0) as i64;
            if !KINDS.contains(&kind.as_str()) || flags & (HIDDEN | NO_VIEW) != 0 {
                continue;
            }
            let Some(r) = d.get(b"Rect").ok().and_then(|r| rect_of(doc, r)) else { continue };
            let rect = g.view_rect(r);
            if !rect.iter().all(|v| v.is_finite()) {
                continue;
            }
            let quads = if ON_TEXT.contains(&kind.as_str()) { quads(doc, d, &g) } else { Vec::new() };
            let mark = ours(d) && ON_TEXT.contains(&kind.as_str());
            let free = flags & (READ_ONLY | LOCKED) == 0;
            out.push(Old {
                page,
                at,
                rect,
                boxes: if quads.is_empty() { vec![rect] } else { quads },
                text: if mark { String::new() } else { words(doc, d, b"Contents") },
                author: words(doc, d, b"T"),
                can_delete: free,
                can_move: free && !ON_TEXT.contains(&kind.as_str()),
                can_edit: flags & (READ_ONLY | LOCKED_CONTENTS) == 0 && (kind != "FreeText" || plain_box(d)),
                kind,
            });
        }
    }
    out
}

/// The boxes of the lines marked, in view points.
fn quads(doc: &Document, d: &Dictionary, g: &PageGeom) -> Vec<[f32; 4]> {
    let Some(q) = d.get(b"QuadPoints").ok().and_then(|q| deref(doc, q).as_array().ok()) else { return Vec::new() };
    let v: Vec<f32> = q.iter().filter_map(num).collect();
    v.as_chunks::<8>()
        .0
        .iter()
        .map(|c| {
            let (xs, ys) = ([c[0], c[2], c[4], c[6]], [c[1], c[3], c[5], c[7]]);
            let lo = |v: [f32; 4]| v.into_iter().fold(f32::MAX, f32::min);
            let hi = |v: [f32; 4]| v.into_iter().fold(f32::MIN, f32::max);
            g.view_rect([lo(xs), lo(ys), hi(xs), hi(ys)])
        })
        .filter(|b| b.iter().all(|v| v.is_finite()))
        .collect()
}

fn gone() -> String {
    crate::i18n::tr("This annotation can't be changed.").to_string()
}

/// The annotation as an object of its own (some files write it inside the page's list), and its page.
fn own(doc: &mut Document, page: usize, at: usize) -> Res<(ObjectId, ObjectId)> {
    let p = *edit::page_ids(doc).get(page).ok_or_else(gone)?;
    let mut all = list_of(doc, p);
    let o = all.get(at).cloned().ok_or_else(gone)?;
    if let Object::Reference(id) = o {
        doc.get_dictionary(id).map_err(|_| gone())?;
        return Ok((p, id));
    }
    let id = doc.add_object(o);
    all[at] = Object::Reference(id);
    set_list(doc, p, all)?;
    Ok((p, id))
}

fn set_list(doc: &mut Document, page: ObjectId, all: Vec<Object>) -> Res<()> {
    let shared = doc.get_dictionary(page).ok().and_then(|p| p.get(b"Annots").ok()).and_then(|a| a.as_reference().ok());
    if let Some(Object::Array(a)) = shared.and_then(|r| doc.get_object_mut(r).ok()) {
        *a = all;
        return Ok(());
    }
    doc.get_dictionary_mut(page).map_err(|e| e.to_string())?.set("Annots", all);
    Ok(())
}

/// The objects `o` points to directly.
pub fn refs(o: &Object, out: &mut Vec<ObjectId>) {
    match o {
        Object::Reference(r) => out.push(*r),
        Object::Array(a) => a.iter().for_each(|x| refs(x, out)),
        Object::Dictionary(d) => d.iter().for_each(|(_, x)| refs(x, out)),
        Object::Stream(s) => s.dict.iter().for_each(|(_, x)| refs(x, out)),
        _ => {}
    }
}

/// Takes the references to `dead` out of an object.
fn forget(o: &mut Object, dead: &HashSet<ObjectId>) {
    let is_dead = |x: &Object| x.as_reference().is_ok_and(|r| dead.contains(&r));
    let clean = |d: &mut Dictionary| {
        let keys: Vec<Vec<u8>> = d.iter().filter(|(_, v)| is_dead(v)).map(|(k, _)| k.clone()).collect();
        for k in keys {
            d.remove(&k);
        }
        d.iter_mut().for_each(|(_, v)| forget(v, dead));
    };
    match o {
        Object::Array(a) => {
            a.retain(|x| !is_dead(x));
            a.iter_mut().for_each(|x| forget(x, dead));
        }
        Object::Dictionary(d) => clean(d),
        Object::Stream(s) => clean(&mut s.dict),
        _ => {}
    }
}

/// Deletes an annotation, the window its comment opens in and the answers to it. Their words and drawings leave the file.
pub fn delete(doc: &mut Document, page: usize, at: usize) -> Res<()> {
    let (p, id) = own(doc, page, at)?;
    let all = list_of(doc, p);
    let mut dead: HashSet<ObjectId> = HashSet::from([id]);
    // answers to answers: again until nothing more is found
    loop {
        let more: Vec<ObjectId> = all
            .iter()
            .filter_map(|o| o.as_reference().ok())
            .filter(|r| !dead.contains(r))
            .filter(|r| {
                let Ok(d) = doc.get_dictionary(*r) else { return false };
                let to = |key: &[u8]| d.get(key).and_then(Object::as_reference).is_ok_and(|x| dead.contains(&x));
                to(b"IRT") || (name(d, b"Subtype") == "Popup" && to(b"Parent"))
            })
            .collect();
        if more.is_empty() {
            break;
        }
        dead.extend(more);
    }
    let popups: Vec<ObjectId> = dead.iter().filter_map(|r| doc.get_dictionary(*r).ok()?.get(b"Popup").and_then(Object::as_reference).ok()).collect();
    dead.extend(popups);
    let mut drawings = Vec::new();
    for r in &dead {
        if let Some(ap) = doc.get_dictionary(*r).ok().and_then(|d| d.get(b"AP").ok()) {
            refs(ap, &mut drawings);
        }
    }
    for r in &dead {
        doc.objects.remove(r);
    }
    doc.objects.values_mut().for_each(|o| forget(o, &dead));
    // a drawing nothing else shows
    let mut kept = Vec::new();
    doc.objects.values().for_each(|o| refs(o, &mut kept));
    let kept: HashSet<ObjectId> = kept.into_iter().collect();
    for r in drawings {
        if !kept.contains(&r) {
            doc.objects.remove(&r);
        }
    }
    Ok(())
}

/// Moves an annotation by view points.
pub fn shift(doc: &mut Document, page: usize, at: usize, by: (f32, f32)) -> Res<()> {
    let (p, id) = own(doc, page, at)?;
    let g = edit::geometry(doc, p);
    let (a, b) = (g.pdf_point(0.0, 0.0), g.pdf_point(by.0, by.1));
    let by = [b.0 - a.0, b.1 - a.1];
    let d = doc.get_dictionary(id).map_err(|_| gone())?.clone();
    let mut moved = Vec::new();
    let r = d.get(b"Rect").ok().and_then(|r| rect_of(doc, r)).ok_or_else(gone)?;
    moved.push((&b"Rect"[..], Object::Array(rect_obj([r[0] + by[0], r[1] + by[1], r[2] + by[0], r[3] + by[1]]))));
    for key in [&b"QuadPoints"[..], b"Vertices", b"L", b"CL", b"InkList"] {
        if let Ok(v) = d.get(key) {
            moved.push((key, shifted(doc, v, by, 0)));
        }
    }
    let d = doc.get_dictionary_mut(id).map_err(|_| gone())?;
    for (key, v) in moved {
        d.set(key, v);
    }
    d.set("M", Object::string_literal(edit::pdf_date()));
    Ok(())
}

/// A list of points (x, y, x, y…), or a list of such lists, moved.
fn shifted(doc: &Document, o: &Object, by: [f32; 2], depth: u8) -> Object {
    match deref(doc, o) {
        Object::Array(a) if depth < 3 => Object::Array(
            a.iter()
                .enumerate()
                .map(|(i, x)| match num(deref(doc, x)) {
                    Some(v) => real(v + by[i % 2]),
                    None => shifted(doc, x, by, depth + 1),
                })
                .collect(),
        ),
        other => other.clone(),
    }
}

/// The size and the colour of a text box's words, from its /DA ("/Helv 12 Tf 0 0 0 rg").
fn text_style(da: &str) -> (f32, [f32; 3]) {
    let (mut size, mut color, mut args) = (12.0, [0.0; 3], Vec::<f32>::new());
    for w in da.split_whitespace() {
        if let Ok(v) = w.parse::<f32>() {
            args.push(v);
            continue;
        }
        match (w, args.as_slice()) {
            ("Tf", [.., s]) if *s > 0.0 => size = *s,
            ("g", [.., v]) => color = [*v; 3],
            ("rg", [.., r, g, b]) => color = [*r, *g, *b],
            ("k", [.., c, m, y, k]) => color = [c, m, y].map(|v| (1.0 - v) * (1.0 - k)),
            _ => {}
        }
        args.clear();
    }
    (size.clamp(4.0, 96.0), color.map(|v| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 }))
}

/// Gives an annotation other words: a comment, or the text of a text box (drawn again, higher when it needs to be).
pub fn set_text(doc: &mut Document, page: usize, at: usize, text: &str) -> Res<()> {
    let (p, id) = own(doc, page, at)?;
    let old = doc.get_dictionary(id).map_err(|_| gone())?.clone();
    let kind = name(&old, b"Subtype");
    let mut set: Vec<(&str, Object)> = vec![("Contents", text_string(text)), ("M", Object::string_literal(edit::pdf_date()))];
    if kind == "FreeText" {
        let g = edit::geometry(doc, p);
        let r = g.view_rect(old.get(b"Rect").ok().and_then(|r| rect_of(doc, r)).ok_or_else(gone)?);
        let da = old.get(b"DA").ok().and_then(|o| deref(doc, o).as_str().ok()).map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
        let (size, color) = text_style(&da);
        // /C is the ground's colour (older versions of Plume PDF wrote the words' there)
        let ground = if ours(&old) { None } else { old.get(b"C").ok().and_then(|c| color_of(doc, c)) };
        let line = old
            .get(b"BS")
            .ok()
            .and_then(|b| deref(doc, b).as_dict().ok()?.get(b"W").ok())
            .or_else(|| old.get(b"Border").ok().and_then(|b| deref(doc, b).as_array().ok()?.get(2)))
            .and_then(num)
            .unwrap_or(0.0)
            .clamp(0.0, 12.0);
        let h = r[3].max(edit::text_box_height(text, r[2], size));
        let ap = edit::text_box_look(doc, (r[2], h), text, size, color, g.rotate, ground, line)?;
        set.push(("Rect", Object::Array(rect_obj(g.pdf_rect([r[0], r[1], r[2], h])))));
        set.push(("AP", Object::Dictionary(lopdf::dictionary! { "N" => ap })));
        set.push(("DA", Object::string_literal(edit::text_da(size, color))));
    }
    let d = doc.get_dictionary_mut(id).map_err(|_| gone())?;
    // (the same words with a layout of their own, which other readers would show instead)
    for key in [&b"RC"[..], b"DS"] {
        d.remove(key);
    }
    if kind == "FreeText" {
        d.remove(b"RD");
        if ours(&old) {
            d.remove(b"C");
        }
    } else if ON_TEXT.contains(&kind.as_str()) && ours(&old) {
        // from now on its words are a comment, not the text it marks
        d.set("NM", Object::string_literal(edit::next_nm(&edit::pdf_date()).replacen("plume-", "comment-", 1)));
    }
    for (k, v) in set {
        d.set(k, v);
    }
    Ok(())
}

fn color_of(doc: &Document, o: &Object) -> Option<[f32; 3]> {
    let v: Vec<f32> = deref(doc, o).as_array().ok()?.iter().filter_map(num).collect();
    match v[..] {
        [g] => Some([g; 3]),
        [r, g, b] => Some([r, g, b]),
        [c, m, y, k] => Some([c, m, y].map(|v| (1.0 - v) * (1.0 - k))),
        _ => None,
    }
}

/// `a`'s words were typed or its box changed size: it is as high as its text (what does not fit would not show).
pub fn grow(a: &mut Annot) {
    if a.kind == edit::Kind::Text {
        a.rect[3] = a.rect[3].max(edit::text_box_height(&a.text, a.rect[2], a.width));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::Kind;
    use lopdf::dictionary;

    fn reload(doc: &Document) -> Document {
        edit::load(&edit::to_bytes(doc, None).unwrap(), None).unwrap()
    }

    fn mark(kind: Kind, rect: [f32; 4], text: &str) -> Annot {
        let strokes = if kind == Kind::Ink { vec![vec![[0.0, 0.0], [1.0, 1.0]]] } else { vec![] };
        let boxes = if kind == Kind::Highlight { vec![rect] } else { vec![] };
        Annot { kind, page: 0, rect, boxes, strokes, text: text.into(), color: [1.0, 0.8, 0.2], width: 12.0 }
    }

    fn sample() -> Document {
        let mut d = edit::sample(&["one", "two"]);
        let all = [
            mark(Kind::Highlight, [60.0, 60.0, 100.0, 18.0], "marked words"),
            mark(Kind::Note, [300.0, 100.0, 22.0, 20.0], "secret remark"),
            mark(Kind::Ink, [100.0, 200.0, 50.0, 30.0], ""),
            mark(Kind::Text, [80.0, 300.0, 160.0, 20.0], "Hello"),
        ];
        edit::add_annots(&mut d, &all).unwrap();
        reload(&d)
    }

    fn near(a: [f32; 4], b: [f32; 4]) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.05)
    }

    fn holds(doc: &Document, words: &str) -> bool {
        fn has(o: &Object, w: &[u8]) -> bool {
            match o {
                Object::String(s, _) => s.windows(w.len()).any(|x| x == w),
                Object::Array(a) => a.iter().any(|x| has(x, w)),
                Object::Dictionary(d) => d.iter().any(|(_, x)| has(x, w)),
                Object::Stream(s) => s.dict.iter().any(|(_, x)| has(x, w)),
                _ => false,
            }
        }
        doc.objects.values().any(|o| has(o, words.as_bytes()))
    }

    #[test]
    fn annotations_of_the_file_are_listed() {
        let l = list(&sample());
        assert_eq!(
            l.iter().map(|o| (o.kind.as_str(), o.text.as_str())).collect::<Vec<_>>(),
            [("Highlight", ""), ("Text", "secret remark"), ("Ink", ""), ("FreeText", "Hello")]
        );
        assert!(near(l[0].boxes[0], [60.0, 60.0, 100.0, 18.0]) && near(l[1].rect, [300.0, 100.0, 22.0, 20.0]));
        assert_eq!(l.iter().map(|o| o.can_move).collect::<Vec<_>>(), [false, true, true, true]);
        assert!(l.iter().all(|o| o.can_edit && o.can_delete));
        // form fields and links are not annotations a person put there
        assert!(list(&edit::sample_form()).is_empty());
    }

    #[test]
    fn deleting_takes_the_words_the_window_and_the_answers_away() {
        let mut d = sample();
        let p = edit::page_ids(&d)[0];
        let note = list_of(&d, p)[1].as_reference().unwrap();
        let popup =
            d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Popup", "Parent" => note, "Rect" => vec![0.into(), 0.into(), 9.into(), 9.into()] });
        d.get_dictionary_mut(note).unwrap().set("Popup", popup);
        let answer = |to: ObjectId, words: &str| {
            dictionary! { "Type" => "Annot", "Subtype" => "Text", "IRT" => to, "Contents" => Object::string_literal(words), "Rect" => vec![0.into(), 0.into(), 9.into(), 9.into()] }
        };
        let first = d.add_object(answer(note, "first answer"));
        let second = d.add_object(answer(first, "second answer"));
        let mut all = list_of(&d, p);
        all.extend([popup, second, first].map(Object::Reference));
        set_list(&mut d, p, all).unwrap();
        let mut d = reload(&d);
        let before = d.objects.len();
        assert!(holds(&d, "secret remark") && holds(&d, "second answer"));
        delete(&mut d, 0, 1).unwrap();
        let back = reload(&d);
        assert_eq!(list(&back).iter().map(|o| o.kind.as_str()).collect::<Vec<_>>(), ["Highlight", "Ink", "FreeText"]);
        assert_eq!(list_of(&back, edit::page_ids(&back)[0]).len(), 3);
        for w in ["secret remark", "first answer", "second answer"] {
            assert!(!holds(&back, w), "{w}");
        }
        // the note, its drawing, its window and two answers
        assert_eq!(before - d.objects.len(), 5);
    }

    /// A drawing two annotations share stays for the other one.
    #[test]
    fn a_shared_drawing_stays() {
        let mut d = sample();
        let p = edit::page_ids(&d)[0];
        let ids: Vec<ObjectId> = list_of(&d, p).iter().map(|o| o.as_reference().unwrap()).collect();
        let ap = d.get_dictionary(ids[1]).unwrap().get(b"AP").unwrap().clone();
        d.get_dictionary_mut(ids[2]).unwrap().set("AP", ap);
        delete(&mut d, 0, 1).unwrap();
        let ap = d.get_dictionary(ids[2]).unwrap().get(b"AP").unwrap().as_dict().unwrap().get(b"N").unwrap().as_reference().unwrap();
        assert!(d.get_object(ap).is_ok());
    }

    #[test]
    fn moving_takes_every_point_along_on_a_turned_page_too() {
        for turn in [0, 90, 180, 270] {
            let mut d = edit::sample(&["one"]);
            edit::rotate_pages(&mut d, &[0], turn).unwrap();
            edit::add_annots(&mut d, &[mark(Kind::Ink, [100.0, 200.0, 50.0, 30.0], "")]).unwrap();
            let was = list(&d)[0].rect;
            shift(&mut d, 0, 0, (30.0, -12.0)).unwrap();
            let back = reload(&d);
            let now = &list(&back)[0];
            assert!(near(now.rect, [was[0] + 30.0, was[1] - 12.0, was[2], was[3]]), "{turn}: {was:?} {:?}", now.rect);
            // the points of the line too (other readers draw it again from them)
            let p = edit::page_ids(&back)[0];
            let g = edit::geometry(&back, p);
            let ink = deref(&back, &list_of(&back, p)[0]).as_dict().unwrap().get(b"InkList").unwrap().as_array().unwrap()[0].clone();
            let v: Vec<f32> = ink.as_array().unwrap().iter().filter_map(num).collect();
            let at = g.view_point(v[0], v[1]);
            assert!((at.0 - 130.0).abs() < 0.05 && (at.1 - 188.0).abs() < 0.05, "{turn}: {at:?}");
        }
    }

    #[test]
    fn words_change_in_a_note_a_highlight_and_a_text_box() {
        let mut d = sample();
        set_text(&mut d, 0, 0, "why this?").unwrap();
        set_text(&mut d, 0, 1, "Zażółć").unwrap();
        let long = "Hello again, with words enough for several lines of this narrow box, żółw";
        set_text(&mut d, 0, 3, long).unwrap();
        let l = list(&reload(&d));
        assert_eq!((l[0].text.as_str(), l[1].text.as_str(), l[3].text.as_str()), ("why this?", "Zażółć", long));
        // the box keeps its top left corner and its width, and grows with its text
        assert!((l[3].rect[0] - 80.0).abs() < 0.05 && (l[3].rect[1] - 300.0).abs() < 0.05 && (l[3].rect[2] - 160.0).abs() < 0.05);
        assert!((l[3].rect[3] - edit::text_box_height(long, 160.0, 12.0)).abs() < 0.05 && l[3].rect[3] > 45.0);
    }

    /// A file of another program: annotations written inside the page's list, locks, other fields.
    #[test]
    fn annotations_of_other_programs() {
        let mut d = edit::sample(&["one"]);
        let p = edit::page_ids(&d)[0];
        let r = |x: i32| vec![x.into(), 700.into(), (x + 50).into(), 720.into()];
        let kid = |kind: &str, x: i32| dictionary! { "Type" => "Annot", "Subtype" => Object::Name(kind.into()), "Rect" => r(x) };
        let mut locked = kid("Square", 10);
        locked.set("F", 128);
        let mut hidden = kid("Square", 70);
        hidden.set("F", 2);
        let mut free = kid("FreeText", 130);
        free.set("DA", Object::string_literal("0 0 1 rg /TiRo 10 Tf"));
        free.set("C", vec![1.into(), real(0.9), real(0.5)]);
        free.set("RC", Object::string_literal("<body>old</body>"));
        free.set("T", Object::string_literal("Ada"));
        let mut arrow = kid("FreeText", 190);
        arrow.set("CL", vec![0.into(), 0.into(), 9.into(), 9.into()]);
        let all = vec![kid("Link", 5), locked, hidden, free, arrow].into_iter().map(Object::Dictionary).collect::<Vec<_>>();
        d.get_dictionary_mut(p).unwrap().set("Annots", all);
        let l = list(&d);
        assert_eq!(
            l.iter().map(|o| (o.at, o.can_delete, o.can_move, o.can_edit)).collect::<Vec<_>>(),
            [(1, false, false, true), (3, true, true, true), (4, true, true, false)]
        );
        assert_eq!(l[1].author, "Ada");
        set_text(&mut d, 0, 3, "new words").unwrap();
        let back = reload(&d);
        let all = list_of(&back, p);
        let a = deref(&back, &all[3]).as_dict().unwrap();
        assert!(!a.has(b"RC") && a.has(b"C"));
        let look = deref(&back, a.get(b"AP").unwrap().as_dict().unwrap().get(b"N").unwrap()).as_stream().unwrap();
        let ops = String::from_utf8(look.decompressed_content().unwrap_or(look.content.clone())).unwrap();
        // its ground, then its words in blue
        assert!(ops.contains("1.0 0.9 0.5 rg") && ops.contains("0.0 0.0 1.0 rg") && ops.contains("/Helv 10.0 Tf"), "{ops}");
        assert!(shift(&mut d, 0, 99, (1.0, 1.0)).is_err() && delete(&mut d, 7, 0).is_err());
        assert_eq!(text_style("/F1 0 Tf 0.5 g"), (12.0, [0.5; 3]));
    }
}
