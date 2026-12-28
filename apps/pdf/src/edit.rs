//! Changes to a PDF, in pure Rust (lopdf): page order, rotation, deletion, extraction, merging and splitting,
//! annotations written as real /Annot objects (with their own appearance, so every reader shows them), form
//! filling, the outline, and saving (a protected file stays protected as it was: same algorithm, permissions and
//! passwords).
//!
//! Positions on a page are given the way the window shows it: points from the top-left corner of the page as
//! displayed, after its rotation ("view points"). [`PageGeom`] turns them into the PDF's own coordinates.

use lopdf::{
    Dictionary, Document, EncryptionState, EncryptionVersion, LoadOptions, Object, ObjectId, Permissions, Stream, StringFormat,
    content::{Content, Operation},
    decode_text_string, dictionary, text_string,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

use crate::fonts::{ASCENT, Pen};

pub type Res<T> = Result<T, String>;

fn e(x: impl std::fmt::Display) -> String {
    x.to_string()
}

// ───────────────────────── loading and saving ─────────────────────────

/// Why a file could not be read.
#[derive(Clone, Debug, PartialEq)]
pub enum LoadError {
    /// Protected: a (better) password is needed.
    Password,
    Other(String),
}

/// The highest object number readers accept (ISO 32000-1, annex C).
const MAX_NUMBER: u32 = 8_388_607;

/// The numbers the objects of a document have, and those of the objects to come, stay in the range readers accept,
/// whatever the file's table announces. An ordinary file keeps its own.
fn settle_numbers(doc: &mut Document) {
    let last = doc.objects.keys().next_back().map_or(0, |k| k.0);
    if last.max(doc.max_id) <= MAX_NUMBER {
        return;
    }
    doc.max_id = last;
    if last > MAX_NUMBER {
        doc.renumber_objects();
    }
}

/// Reads a PDF from memory. `password`: for a protected file.
pub fn load(bytes: &[u8], password: Option<&str>) -> Result<Document, LoadError> {
    let doc = match password {
        Some(pw) => Document::load_mem_with_options(bytes, LoadOptions::with_password(pw)),
        None => Document::load_mem(bytes),
    };
    match doc {
        Ok(d) if d.is_encrypted() => Err(LoadError::Password),
        Ok(mut d) => {
            settle_numbers(&mut d);
            Ok(d)
        }
        Err(err) => {
            let s = err.to_string();
            let l = s.to_lowercase();
            if l.contains("password") || l.contains("decrypt") || l.contains("encrypt") { Err(LoadError::Password) } else { Err(LoadError::Other(s)) }
        }
    }
}

/// A file ID (needed to protect a file with a password).
fn ensure_id(doc: &mut Document) {
    if doc.trailer.get(b"ID").is_ok() {
        return;
    }
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let mut id = Vec::with_capacity(16);
    let mut x = nanos as u64 ^ 0x9E37_79B9_7F4A_7C15 ^ (doc.objects.len() as u64).rotate_left(17);
    for _ in 0..16 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        id.push((x >> 24) as u8);
    }
    let s = Object::String(id, StringFormat::Hexadecimal);
    doc.trailer.set("ID", vec![s.clone(), s]);
}

/// 256 bits from Windows' generator: the key of a protected file.
fn random_key() -> Res<[u8; 32]> {
    use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
    let mut key = [0u8; 32];
    // SAFETY: the buffer is the whole array.
    unsafe { BCryptGenRandom(None, &mut key, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok().map_err(e)?;
    Ok(key)
}

/// Why the protection the file was opened with cannot be written again (None: it can, or there is none).
/// The file's own protection is written back as it was: the same algorithm and key, the same permissions and the
/// same owner and user passwords (their values, as the file held them: an owner password nobody typed here stays
/// the author's).
pub fn protection_problem(doc: &Document) -> Option<String> {
    let state = doc.encryption_state.as_ref()?;
    // what it says must be a protection this code writes whole: a known version, its key, its two password values
    let key = state.file_encryption_key().len();
    let key_ok = match state.version() {
        1 => key == 5,
        2 => (5..=16).contains(&key),
        4 => key == 16 || key == 5,
        5 => key == 32,
        _ => false,
    };
    let filters_ok = state.version() < 4 || {
        let known = |f: &[u8]| f == b"Identity" || state.crypt_filters().contains_key(f);
        known(state.default_stream_filter()) && known(state.default_string_filter())
    };
    if !key_ok || !filters_ok || state.owner_value().is_empty() || state.user_value().is_empty() {
        return Some(format!("protection version {}, revision {} is not one Plume PDF can write", state.version(), state.revision()));
    }
    let mut probe = Document::with_version("1.7");
    if let Ok(id) = doc.trailer.get(b"ID") {
        probe.trailer.set("ID", id.clone());
    }
    probe.objects.insert((1, 0), Object::String(b"probe".to_vec(), StringFormat::Literal));
    probe.max_id = 1;
    probe.encrypt(state).err().map(e)
}

/// The file's protection may be changed or removed: it keeps nothing back, or `password` is its author's.
pub fn may_unprotect(doc: &Document, password: Option<&str>) -> bool {
    let Some(state) = doc.encryption_state.as_ref() else { return true };
    if state.permissions().contains(Permissions::all()) {
        return true;
    }
    let mut probe = Document::with_version("1.7");
    if let Ok(id) = doc.trailer.get(b"ID") {
        probe.trailer.set("ID", id.clone());
    }
    probe.encrypt(state).is_ok() && password.is_some_and(|p| probe.authenticate_owner_password(p).is_ok())
}

/// Another program signed the file: a signature covers its bytes, and holds only as long as they do not change. (A
/// signature drawn here is a drawing, not one of these.)
pub fn is_signed(doc: &Document) -> bool {
    fn signature(o: &Object) -> bool {
        match o {
            Object::Dictionary(d) => d.has(b"ByteRange") && d.has(b"Contents") || d.iter().any(|(_, x)| signature(x)),
            Object::Array(a) => a.iter().any(signature),
            _ => false,
        }
    }
    doc.objects.values().any(signature)
}

/// Leaves out of a document about to be written what nothing in it leads to any more: the look a text box or a field
/// had before its words changed, an attachment deleted. An object is known by its number alone: some programs call one
/// by another generation than its own, and readers show it all the same.
fn prune(doc: &mut Document) {
    let (mut seen, mut next) = (HashSet::new(), Vec::new());
    doc.trailer.iter().for_each(|(_, o)| crate::annots::refs(o, &mut next));
    while let Some((n, _)) = next.pop() {
        if seen.insert(n) {
            doc.objects.range((n, 0)..=(n, u16::MAX)).for_each(|(_, o)| crate::annots::refs(o, &mut next));
        }
    }
    doc.objects.retain(|id, _| seen.contains(&id.0));
}

/// The file's bytes, protected as the file it comes from was (see `protection_problem`; an error rather than a
/// weaker protection). A document that had none, given a password, is protected with it, everything allowed (there
/// is no author's choice to keep), with the standard AES-256 protection of PDF 2.0 (revision 6): Acrobat, Edge, Chrome
/// and Firefox open it, and `render::open` shows it here.
pub fn to_bytes(doc: &Document, password: Option<&str>) -> Res<Vec<u8>> {
    let mut d = doc.clone();
    prune(&mut d);
    d.compress();
    if let Some(state) = doc.encryption_state.clone() {
        if let Some(why) = protection_problem(doc) {
            return Err(format!("the file's protection could not be written again: {why}"));
        }
        d.encryption_state = None;
        d.encrypt(&state).map_err(|x| format!("the file's protection could not be written again: {x}"))?;
    } else if let Some(pw) = password.filter(|p| !p.is_empty()) {
        use lopdf::encryption::crypt_filters::{Aes256CryptFilter, CryptFilter};
        ensure_id(&mut d);
        let aes: std::sync::Arc<dyn CryptFilter> = std::sync::Arc::new(Aes256CryptFilter);
        let key = random_key()?;
        let state = EncryptionState::try_from(EncryptionVersion::V5 {
            encrypt_metadata: true,
            crypt_filters: std::collections::BTreeMap::from([(b"StdCF".to_vec(), aes)]),
            file_encryption_key: &key,
            stream_filter: b"StdCF".to_vec(),
            string_filter: b"StdCF".to_vec(),
            owner_password: pw,
            user_password: pw,
            permissions: Permissions::all(),
        })
        .map_err(e)?;
        d.encrypt(&state).map_err(e)?;
    }
    let mut out = Vec::new();
    d.save_to(&mut out).map_err(e)?;
    Ok(out)
}

/// The file's bytes without any protection (only when the person chose it: see `protection_problem`).
pub fn to_bytes_unprotected(doc: &Document) -> Res<Vec<u8>> {
    let mut d = doc.clone();
    d.encryption_state = None;
    to_bytes(&d, None)
}

/// Writes the file next to its place first, then puts it in place: a failure never leaves half a file.
pub fn save(doc: &Document, path: &Path, password: Option<&str>) -> Res<()> {
    let bytes = to_bytes(doc, password)?;
    write_file(path, &bytes)
}

/// A file name in `folder` nobody uses: "name.pdf", else "name (2).pdf"… It is created (empty) at once, so two
/// writes never pick the same one; the caller writes over it, or removes it on failure.
pub fn reserve_file(folder: &Path, stem: &str) -> Res<std::path::PathBuf> {
    for n in 1..1000 {
        let p = folder.join(if n == 1 { format!("{stem}.pdf") } else { format!("{stem} ({n}).pdf") });
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(_) => return Ok(p),
            Err(x) if x.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(x) => return Err(e(x)),
        }
    }
    Err(e("no free file name"))
}

pub fn write_file(path: &Path, bytes: &[u8]) -> Res<()> {
    use std::io::Write;
    let tmp = path.with_extension("pdf.plume-tmp");
    let put = || {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        // on the disk before it takes the other's place: a power cut leaves one of the two whole
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    };
    if let Err(err) = put() {
        let _ = std::fs::remove_file(&tmp);
        return Err(e(err));
    }
    Ok(())
}

// ───────────────────────── page geometry ─────────────────────────

/// A page's visible box (in PDF units: points, y going up) and its rotation (clockwise, 0/90/180/270).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PageGeom {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub rotate: i32,
}

impl Default for PageGeom {
    fn default() -> Self {
        PageGeom { x0: 0.0, y0: 0.0, x1: 612.0, y1: 792.0, rotate: 0 }
    }
}

impl PageGeom {
    /// Size as displayed (points), rotation applied.
    pub fn size(self) -> (f32, f32) {
        let (w, h) = (self.x1 - self.x0, self.y1 - self.y0);
        if self.rotate % 180 == 90 { (h, w) } else { (w, h) }
    }

    /// View points (from the displayed top-left corner) → PDF coordinates.
    pub fn pdf_point(self, x: f32, y: f32) -> (f32, f32) {
        match self.rotate {
            90 => (self.x0 + y, self.y0 + x),
            180 => (self.x1 - x, self.y0 + y),
            270 => (self.x1 - y, self.y1 - x),
            _ => (self.x0 + x, self.y1 - y),
        }
    }

    /// PDF coordinates → view points.
    pub fn view_point(self, px: f32, py: f32) -> (f32, f32) {
        match self.rotate {
            90 => (py - self.y0, px - self.x0),
            180 => (self.x1 - px, py - self.y0),
            270 => (self.y1 - py, self.x1 - px),
            _ => (px - self.x0, self.y1 - py),
        }
    }

    /// A view rectangle (x, y, w, h) → PDF rectangle (x0, y0, x1, y1).
    pub fn pdf_rect(self, r: [f32; 4]) -> [f32; 4] {
        let a = self.pdf_point(r[0], r[1]);
        let b = self.pdf_point(r[0] + r[2], r[1] + r[3]);
        [a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)]
    }

    /// A PDF rectangle (x0, y0, x1, y1) → view rectangle (x, y, w, h).
    pub fn view_rect(self, r: [f32; 4]) -> [f32; 4] {
        let a = self.view_point(r[0], r[1]);
        let b = self.view_point(r[2], r[3]);
        let (x, y) = (a.0.min(b.0), a.1.min(b.1));
        [x, y, a.0.max(b.0) - x, a.1.max(b.1) - y]
    }
}

pub fn deref<'a>(doc: &'a Document, o: &'a Object) -> &'a Object {
    doc.dereference(o).map(|x| x.1).unwrap_or(o)
}

/// A page attribute, looked up the page tree (MediaBox, CropBox, Rotate and Resources are inherited).
fn inherited(doc: &Document, page: ObjectId, key: &[u8]) -> Option<Object> {
    let mut id = page;
    for _ in 0..64 {
        let d = doc.get_dictionary(id).ok()?;
        if let Ok(v) = d.get(key) {
            return Some(v.clone());
        }
        id = d.get(b"Parent").and_then(Object::as_reference).ok()?;
    }
    None
}

pub fn num(o: &Object) -> Option<f32> {
    match o {
        Object::Integer(i) => Some(*i as f32),
        Object::Real(r) => Some(*r),
        _ => None,
    }
}

pub fn rect_of(doc: &Document, o: &Object) -> Option<[f32; 4]> {
    let a = deref(doc, o).as_array().ok()?;
    if a.len() != 4 {
        return None;
    }
    let v: Vec<f32> = a.iter().filter_map(|x| num(deref(doc, x))).collect();
    (v.len() == 4).then(|| [v[0].min(v[2]), v[1].min(v[3]), v[0].max(v[2]), v[1].max(v[3])])
}

pub fn page_ids(doc: &Document) -> Vec<ObjectId> {
    doc.page_iter().collect()
}

/// An angle as the nearest quarter turn: 0, 90, 180 or 270.
fn quarter(degrees: i32) -> i32 {
    (degrees.rem_euclid(360) + 45) / 90 * 90 % 360
}

pub fn geometry(doc: &Document, page: ObjectId) -> PageGeom {
    let media = inherited(doc, page, b"MediaBox").and_then(|o| rect_of(doc, &o)).unwrap_or([0.0, 0.0, 612.0, 792.0]);
    let mut b = inherited(doc, page, b"CropBox").and_then(|o| rect_of(doc, &o)).unwrap_or(media);
    // the crop box is cut to the media box
    b = [b[0].max(media[0]), b[1].max(media[1]), b[2].min(media[2]), b[3].min(media[3])];
    if b[2] - b[0] < 1.0 || b[3] - b[1] < 1.0 {
        b = media;
    }
    let r = inherited(doc, page, b"Rotate").and_then(|o| num(deref(doc, &o))).unwrap_or(0.0) as i32;
    let rotate = quarter(r);
    PageGeom { x0: b[0], y0: b[1], x1: b[2], y1: b[3], rotate }
}

pub fn geometries(doc: &Document) -> Vec<PageGeom> {
    page_ids(doc).into_iter().map(|p| geometry(doc, p)).collect()
}

// ───────────────────────── pages ─────────────────────────

fn root_pages(doc: &Document) -> Res<ObjectId> {
    doc.catalog().and_then(|c| c.get(b"Pages")).and_then(Object::as_reference).map_err(e)
}

/// Makes every page a direct child of the root of the page tree, with its inherited attributes copied into it:
/// reordering and deleting are then just changes to one list.
pub fn flatten(doc: &mut Document) -> Res<ObjectId> {
    let root = root_pages(doc)?;
    let pages = page_ids(doc);
    for &p in &pages {
        let mut add = Vec::new();
        for key in [&b"MediaBox"[..], b"CropBox", b"Rotate", b"Resources"] {
            let has = doc.get_dictionary(p).map(|d| d.has(key)).unwrap_or(true);
            if !has && let Some(v) = inherited(doc, p, key) {
                add.push((key.to_vec(), v));
            }
        }
        let d = doc.get_dictionary_mut(p).map_err(e)?;
        for (k, v) in add {
            d.set(k, v);
        }
        d.set("Parent", root);
    }
    set_kids(doc, root, &pages)?;
    Ok(root)
}

fn set_kids(doc: &mut Document, root: ObjectId, pages: &[ObjectId]) -> Res<()> {
    let d = doc.get_dictionary_mut(root).map_err(e)?;
    d.set("Kids", pages.iter().map(|&p| Object::Reference(p)).collect::<Vec<_>>());
    d.set("Count", pages.len() as i64);
    Ok(())
}

/// Keeps the pages `order` (indices of the current pages), in that order.
pub fn set_order(doc: &mut Document, order: &[usize]) -> Res<()> {
    let pages = page_ids(doc);
    if order.is_empty() {
        return Err("A PDF needs at least one page.".into());
    }
    let mut seen = vec![false; pages.len()];
    for &i in order {
        if i >= pages.len() || std::mem::replace(&mut seen[i], true) {
            return Err("Bad page order.".into());
        }
    }
    let root = flatten(doc)?;
    let kept: Vec<ObjectId> = order.iter().map(|&i| pages[i]).collect();
    set_kids(doc, root, &kept)?;
    let still: HashSet<ObjectId> = kept.iter().copied().collect();
    let gone: HashSet<ObjectId> = pages.into_iter().filter(|p| !still.contains(p)).collect();
    if !gone.is_empty() {
        forget_pages(doc, gone);
    }
    Ok(())
}

/// Pages taken out of the page tree leave nothing of themselves in the file: lopdf writes every object it holds,
/// reachable or not, and bookmarks, form fields and links still lead to them. Their annotations go with them;
/// the bookmarks that led to them go (one holding others stays, as a heading); the form fields left with no box
/// go, their values with them; any other reference to them (a link, the structure of a tagged file) becomes null;
/// then every object nothing leads to any more is dropped.
fn forget_pages(doc: &mut Document, mut dead: HashSet<ObjectId>) {
    // the annotations of the pages gone, unless a page kept shows them too
    let annots_of = |doc: &Document, p: ObjectId| -> Vec<ObjectId> {
        doc.get_dictionary(p)
            .ok()
            .and_then(|d| d.get(b"Annots").ok())
            .and_then(|a| deref(doc, a).as_array().ok())
            .map(|a| a.iter().filter_map(|r| r.as_reference().ok()).collect())
            .unwrap_or_default()
    };
    let shown: HashSet<ObjectId> = page_ids(doc).into_iter().flat_map(|p| annots_of(doc, p)).collect();
    let orphans: Vec<ObjectId> = dead.iter().flat_map(|&p| annots_of(doc, p)).filter(|a| !shown.contains(a)).collect();
    dead.extend(orphans);
    // bookmarks
    if let Some(root) = doc.catalog().ok().and_then(|c| c.get(b"Outlines").ok()).and_then(|o| o.as_reference().ok()) {
        let names = named_dests(doc);
        let n = prune_outline(doc, root, &dead, &names, &mut HashSet::new(), 0);
        if n == 0 {
            if let Ok(c) = doc.catalog_mut() {
                c.remove(b"Outlines");
            }
        } else if let Ok(d) = doc.get_dictionary_mut(root) {
            d.set("Count", n);
        }
    }
    // form fields whose boxes are all gone
    let roots = form_roots(doc);
    let mut seen = HashSet::new();
    let mut gone_fields = Vec::new();
    for &f in &roots {
        if field_gone(doc, f, &dead, &mut seen, &mut gone_fields, 0) {
            gone_fields.push(f);
        }
    }
    dead.extend(gone_fields);
    // every other reference to what is gone
    doc.traverse_objects(|o| {
        if let Object::Reference(id) = o
            && dead.contains(id)
        {
            *o = Object::Null;
        }
    });
    // the lists of fields hold no hole
    if doc.catalog().is_ok_and(|c| c.has(b"AcroForm"))
        && let Ok(form) = acroform_id(doc)
    {
        drop_nulls(doc, form, b"Fields");
        drop_nulls(doc, form, b"CO");
        let mut seen = HashSet::new();
        let mut stack: Vec<(ObjectId, u32)> = form_roots(doc).into_iter().map(|f| (f, 0)).collect();
        while let Some((f, depth)) = stack.pop() {
            if depth > 32 || !seen.insert(f) {
                continue;
            }
            drop_nulls(doc, f, b"Kids");
            stack.extend(kids_of(doc, f).into_iter().map(|k| (k, depth + 1)));
        }
    }
    doc.prune_objects();
}

/// The references a dictionary holds in its array `key` (directly or through a reference to the array).
fn refs_in(doc: &Document, id: ObjectId, key: &[u8]) -> Vec<ObjectId> {
    doc.get_dictionary(id)
        .ok()
        .and_then(|d| d.get(key).ok())
        .and_then(|a| deref(doc, a).as_array().ok())
        .map(|a| a.iter().filter_map(|r| r.as_reference().ok()).collect())
        .unwrap_or_default()
}

fn kids_of(doc: &Document, id: ObjectId) -> Vec<ObjectId> {
    refs_in(doc, id, b"Kids")
}

/// The form's top fields (/AcroForm /Fields).
fn form_roots(doc: &Document) -> Vec<ObjectId> {
    doc.catalog()
        .ok()
        .and_then(|c| c.get(b"AcroForm").ok())
        .and_then(|f| deref(doc, f).as_dict().ok())
        .and_then(|f| f.get(b"Fields").ok())
        .and_then(|f| deref(doc, f).as_array().ok())
        .map(|a| a.iter().filter_map(|r| r.as_reference().ok()).collect())
        .unwrap_or_default()
}

/// Whether field `id` is gone: a box on a page gone, or a field whose fields and boxes are all gone (those found
/// below it are added to `gone`).
fn field_gone(doc: &Document, id: ObjectId, dead: &HashSet<ObjectId>, seen: &mut HashSet<ObjectId>, gone: &mut Vec<ObjectId>, depth: u32) -> bool {
    if dead.contains(&id) {
        return true;
    }
    if depth > 32 || !seen.insert(id) {
        return false;
    }
    let kids = kids_of(doc, id);
    if kids.is_empty() {
        return false;
    }
    let mut all = true;
    for k in kids {
        if field_gone(doc, k, dead, seen, gone, depth + 1) {
            gone.push(k);
        } else {
            all = false;
        }
    }
    if all {
        gone.push(id);
    }
    all
}

/// Removes the nulls of the array at `key` of dictionary `id` (directly there, or the array object it refers to).
fn drop_nulls(doc: &mut Document, id: ObjectId, key: &[u8]) {
    let held = doc.get_dictionary(id).ok().and_then(|d| d.get(key).ok()).cloned();
    let arr = match held {
        Some(Object::Reference(r)) => doc.get_object_mut(r).ok().and_then(|o| o.as_array_mut().ok()),
        Some(Object::Array(_)) => doc.get_dictionary_mut(id).ok().and_then(|d| d.get_mut(key).ok()).and_then(|o| o.as_array_mut().ok()),
        _ => None,
    };
    if let Some(a) = arr {
        a.retain(|o| !matches!(o, Object::Null));
    }
}

/// The named destinations (catalog /Dests, and the name tree /Names /Dests): name → destination.
fn named_dests(doc: &Document) -> HashMap<Vec<u8>, Object> {
    let mut out = HashMap::new();
    let Ok(cat) = doc.catalog() else { return out };
    if let Some(d) = cat.get(b"Dests").ok().and_then(|d| deref(doc, d).as_dict().ok()) {
        for (k, v) in d.iter() {
            out.insert(k.clone(), v.clone());
        }
    }
    let tree = cat.get(b"Names").ok().and_then(|n| deref(doc, n).as_dict().ok()).and_then(|n| n.get(b"Dests").ok()).cloned();
    let mut stack: Vec<(Object, u32)> = tree.into_iter().map(|t| (t, 0)).collect();
    let mut seen = HashSet::new();
    while let Some((node, depth)) = stack.pop() {
        if let Object::Reference(r) = node
            && !seen.insert(r)
        {
            continue;
        }
        let Ok(d) = deref(doc, &node).as_dict() else { continue };
        if let Some(names) = d.get(b"Names").ok().and_then(|n| deref(doc, n).as_array().ok()) {
            for pair in names.chunks(2) {
                if let [k, v] = pair
                    && let Ok(k) = deref(doc, k).as_str()
                {
                    out.insert(k.to_vec(), v.clone());
                }
            }
        }
        if depth < 32
            && let Some(kids) = d.get(b"Kids").ok().and_then(|k| deref(doc, k).as_array().ok())
        {
            stack.extend(kids.iter().map(|k| (k.clone(), depth + 1)));
        }
    }
    out
}

/// The page a destination leads to (an explicit one, or a named one).
fn dest_page(doc: &Document, d: &Object, names: &HashMap<Vec<u8>, Object>, depth: u32) -> Option<ObjectId> {
    if depth > 4 {
        return None;
    }
    match deref(doc, d) {
        Object::Array(a) => a.first()?.as_reference().ok(),
        Object::Name(n) | Object::String(n, _) => dest_page(doc, names.get(n)?, names, depth + 1),
        Object::Dictionary(x) => dest_page(doc, x.get(b"D").ok()?, names, depth + 1),
        _ => None,
    }
}

/// The page a bookmark leads to (/Dest, or a GoTo action).
fn outline_target(doc: &Document, item: &Dictionary, names: &HashMap<Vec<u8>, Object>) -> Option<ObjectId> {
    if let Ok(d) = item.get(b"Dest") {
        return dest_page(doc, d, names, 0);
    }
    let a = deref(doc, item.get(b"A").ok()?).as_dict().ok()?;
    if a.get(b"S").and_then(Object::as_name).ok()? != b"GoTo" {
        return None;
    }
    dest_page(doc, a.get(b"D").ok()?, names, 0)
}

/// Removes the bookmarks below outline node `node` that lead to a page in `dead` (one that still holds others
/// stays, leading nowhere, as a heading) and links the rest again. Returns how many items show under `node` when
/// it is open (its /Count).
fn prune_outline(
    doc: &mut Document,
    node: ObjectId,
    dead: &HashSet<ObjectId>,
    names: &HashMap<Vec<u8>, Object>,
    seen: &mut HashSet<ObjectId>,
    depth: u32,
) -> i64 {
    let mut kids = Vec::new();
    let next = |doc: &Document, id: ObjectId, key: &[u8]| doc.get_dictionary(id).ok().and_then(|d| d.get(key).ok()).and_then(|o| o.as_reference().ok());
    let mut cur = next(doc, node, b"First");
    while let Some(k) = cur {
        if depth > 64 || !seen.insert(k) {
            break;
        }
        kids.push(k);
        cur = next(doc, k, b"Next");
    }
    let mut kept = Vec::new();
    let mut visible = 0;
    for k in kids {
        let below = prune_outline(doc, k, dead, names, seen, depth + 1);
        let Ok(d) = doc.get_dictionary(k) else { continue };
        let holds = d.has(b"First");
        let gone = outline_target(doc, d, names).is_some_and(|p| dead.contains(&p));
        let open = d.get(b"Count").and_then(Object::as_i64).is_ok_and(|c| c > 0);
        if gone && !holds {
            continue;
        }
        let Ok(d) = doc.get_dictionary_mut(k) else { continue };
        if gone {
            d.remove(b"Dest");
            d.remove(b"A");
        }
        if holds {
            d.set("Count", if open { below } else { -below });
        } else {
            d.remove(b"Count");
        }
        visible += 1 + if open { below } else { 0 };
        kept.push(k);
    }
    for (i, &k) in kept.iter().enumerate() {
        let (prev, next) = (i.checked_sub(1).and_then(|j| kept.get(j)).copied(), kept.get(i + 1).copied());
        if let Ok(d) = doc.get_dictionary_mut(k) {
            match prev {
                Some(p) => d.set("Prev", p),
                None => {
                    d.remove(b"Prev");
                }
            }
            match next {
                Some(n) => d.set("Next", n),
                None => {
                    d.remove(b"Next");
                }
            }
        }
    }
    if let Ok(d) = doc.get_dictionary_mut(node) {
        match (kept.first(), kept.last()) {
            (Some(&f), Some(&l)) => {
                d.set("First", f);
                d.set("Last", l);
            }
            _ => {
                d.remove(b"First");
                d.remove(b"Last");
            }
        }
    }
    visible
}

/// The new order once the pages `moving` are put before page `to` (0..=n, n: at the end).
pub fn moved_order(n: usize, moving: &[usize], to: usize) -> Vec<usize> {
    let mut mv: Vec<usize> = moving.iter().copied().filter(|&i| i < n).collect();
    mv.sort_unstable();
    mv.dedup();
    let rest: Vec<usize> = (0..n).filter(|i| !mv.contains(i)).collect();
    let at = rest.iter().filter(|&&i| i < to).count();
    let mut out = rest[..at].to_vec();
    out.extend(&mv);
    out.extend(&rest[at..]);
    out
}

#[cfg(test)]
pub fn move_pages(doc: &mut Document, moving: &[usize], to: usize) -> Res<()> {
    let n = page_ids(doc).len();
    set_order(doc, &moved_order(n, moving, to))
}

pub fn delete_pages(doc: &mut Document, del: &[usize]) -> Res<()> {
    let n = page_ids(doc).len();
    let keep: Vec<usize> = (0..n).filter(|i| !del.contains(i)).collect();
    set_order(doc, &keep)
}

/// Turns pages by `delta` degrees (clockwise; a multiple of 90).
pub fn rotate_pages(doc: &mut Document, pages: &[usize], delta: i32) -> Res<()> {
    flatten(doc)?;
    let ids = page_ids(doc);
    for &i in pages {
        let Some(&p) = ids.get(i) else { continue };
        let r = geometry(doc, p).rotate;
        doc.get_dictionary_mut(p).map_err(e)?.set("Rotate", ((r + delta).rem_euclid(360)) as i64);
    }
    Ok(())
}

/// A new document holding only `pages` (in that order).
pub fn extract(doc: &Document, pages: &[usize]) -> Res<Document> {
    let mut d = doc.clone();
    let n = page_ids(&d).len();
    set_order(&mut d, pages)?;
    if pages.len() < n {
        // bookmarks would keep the removed pages alive in the file
        if let Ok(c) = d.catalog_mut() {
            c.remove(b"Outlines");
        }
        d.prune_objects();
    }
    Ok(d)
}

/// "1-3, 5, 8-" (pages from 1) → ranges of page indices (from 0), each (first, last).
pub fn parse_ranges(s: &str, n: usize) -> Res<Vec<(usize, usize)>> {
    let mut out = Vec::new();
    for part in s.split([',', ';']).map(str::trim).filter(|p| !p.is_empty()) {
        let bad = || format!("“{part}”");
        let p = |x: &str| x.trim().parse::<usize>().map_err(|_| bad());
        let (a, b) = match part.split_once('-') {
            Some((a, b)) => (if a.trim().is_empty() { 1 } else { p(a)? }, if b.trim().is_empty() { n } else { p(b)? }),
            None => {
                let v = p(part)?;
                (v, v)
            }
        };
        if a == 0 || b < a || b > n {
            return Err(bad());
        }
        out.push((a - 1, b - 1));
    }
    if out.is_empty() {
        return Err(String::new());
    }
    Ok(out)
}

pub fn split(doc: &Document, ranges: &[(usize, usize)]) -> Res<Vec<Document>> {
    ranges.iter().map(|&(a, b)| extract(doc, &(a..=b).collect::<Vec<_>>())).collect()
}

/// Adds the pages of `other` at the end of `doc` (its form fields too).
pub fn append(doc: &mut Document, mut other: Document) -> Res<()> {
    let root = flatten(doc)?;
    flatten(&mut other)?;
    let start = doc.objects.keys().map(|k| k.0).max().unwrap_or(0).max(doc.max_id) + 1;
    other.renumber_objects_with(start);
    let o_cat = other.trailer.get(b"Root").and_then(Object::as_reference).map_err(e)?;
    let o_root = root_pages(&other)?;
    let o_pages = page_ids(&other);
    let o_form = other.catalog().ok().and_then(|c| c.get(b"AcroForm").ok()).map(|f| deref(&other, f).clone());
    let o_fields: Vec<Object> = o_form
        .as_ref()
        .and_then(|f| f.as_dict().ok())
        .and_then(|f| f.get(b"Fields").ok())
        .map(|f| deref(&other, f).clone())
        .and_then(|f| f.as_array().ok().cloned())
        .unwrap_or_default();
    let o_dr = o_form.as_ref().and_then(|f| f.as_dict().ok()).and_then(|f| f.get(b"DR").ok()).cloned();
    let o_encrypt = other.trailer.get(b"Encrypt").and_then(Object::as_reference).ok();
    for (id, obj) in std::mem::take(&mut other.objects) {
        if id == o_cat || id == o_root || Some(id) == o_encrypt {
            continue;
        }
        doc.objects.insert(id, obj);
    }
    doc.max_id = doc.objects.keys().map(|k| k.0).max().unwrap_or(0);
    let mut pages = page_ids(doc);
    for &p in &o_pages {
        doc.get_dictionary_mut(p).map_err(e)?.set("Parent", root);
        pages.push(p);
    }
    set_kids(doc, root, &pages)?;
    if !o_fields.is_empty() {
        let form_id = acroform_id(doc)?;
        // a field named as one already here would be the same field for other readers (one value for both
        // copies of a form merged): it takes a free name ("name_2"…)
        // (the list may be an object of its own)
        let form = doc.get_dictionary(form_id).map_err(e)?;
        let mut all = form.get(b"Fields").ok().and_then(|a| deref(doc, a).as_array().ok()).cloned().unwrap_or_default();
        let top_name = |doc: &Document, f: &Object| {
            let id = f.as_reference().ok()?;
            let t = doc.get_dictionary(id).ok()?.get(b"T").ok()?;
            Some((id, decode_text_string(deref(doc, t)).ok()?))
        };
        let here: HashSet<String> = all.iter().filter_map(|f| top_name(doc, f)).map(|(_, t)| t).collect();
        let theirs: Vec<(ObjectId, String)> = o_fields.iter().filter_map(|f| top_name(doc, f)).collect();
        let mut taken: HashSet<String> = here.iter().chain(theirs.iter().map(|(_, t)| t)).cloned().collect();
        for (id, t) in theirs {
            if here.contains(&t) {
                let mut k = 2;
                while taken.contains(&format!("{t}_{k}")) {
                    k += 1;
                }
                let new = format!("{t}_{k}");
                doc.get_dictionary_mut(id).map_err(e)?.set("T", text_string(&new));
                taken.insert(new);
            }
        }
        let f = doc.get_dictionary_mut(form_id).map_err(e)?;
        all.extend(o_fields);
        f.set("Fields", all);
        if !f.has(b"DR")
            && let Some(dr) = o_dr
        {
            f.set("DR", dr);
        }
    }
    Ok(())
}

/// Merges documents in order into one.
pub fn merge(mut docs: Vec<Document>) -> Res<Document> {
    if docs.is_empty() {
        return Err("Nothing to merge.".into());
    }
    let mut first = docs.remove(0);
    for d in docs {
        append(&mut first, d)?;
    }
    Ok(first)
}

// ───────────────────────── outline ─────────────────────────

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OutlineItem {
    pub level: usize,
    pub title: String,
    pub page: usize,
}

/// The most bookmarks read, and how deep (a real outline is far below both).
const MAX_OUTLINE: usize = 100_000;
const MAX_OUTLINE_DEPTH: usize = 64;

/// A bookmark's title: UTF-16 (either order, with its mark), UTF-8, or PDFDocEncoding.
fn title_text(o: &Object) -> String {
    let Ok(b) = o.as_str() else { return String::new() };
    let utf16 = |be: bool| {
        let units: Vec<u16> = b[2..].as_chunks::<2>().0.iter().map(|&c| if be { u16::from_be_bytes(c) } else { u16::from_le_bytes(c) }).collect();
        String::from_utf16_lossy(&units)
    };
    if b.starts_with(b"\xFE\xFF") {
        utf16(true)
    } else if b.starts_with(b"\xFF\xFE") {
        utf16(false)
    } else if let (false, Ok(s)) = (b.starts_with(b"\xEF\xBB\xBF"), std::str::from_utf8(b)) {
        s.to_string()
    } else {
        decode_text_string(o).unwrap_or_default()
    }
}

/// The bookmarks leading to a page of this file, in order. Each item is read once: a broken file whose items
/// lead back to one another ends there (lopdf's own reader goes round such a loop for ever).
pub fn outline(doc: &Document) -> Vec<OutlineItem> {
    let index: HashMap<ObjectId, usize> = page_ids(doc).into_iter().enumerate().map(|(i, p)| (p, i)).collect();
    let Some(root) = doc.catalog().ok().and_then(|c| c.get(b"Outlines").ok()).and_then(|o| deref(doc, o).as_dict().ok()) else { return Vec::new() };
    let names = named_dests(doc);
    let first = |d: &Dictionary| d.get(b"First").ok().and_then(|o| o.as_reference().ok());
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    // (item, level): an item's own bookmarks come before its next one
    let mut stack: Vec<(ObjectId, usize)> = first(root).into_iter().map(|f| (f, 0)).collect();
    while let Some((id, level)) = stack.pop() {
        if !seen.insert(id) || seen.len() > MAX_OUTLINE {
            continue;
        }
        let Ok(d) = doc.get_dictionary(id) else { continue };
        if let Some(next) = d.get(b"Next").ok().and_then(|o| o.as_reference().ok()) {
            stack.push((next, level));
        }
        if let Some(kid) = first(d).filter(|_| level + 1 < MAX_OUTLINE_DEPTH) {
            stack.push((kid, level + 1));
        }
        if let Some(&page) = outline_target(doc, d, &names).and_then(|p| index.get(&p)) {
            let title = d.get(b"Title").ok().map(|t| title_text(deref(doc, t))).unwrap_or_default();
            out.push(OutlineItem { level, title: title.trim().to_string(), page });
        }
    }
    out
}

// ───────────────────────── annotations ─────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Highlight,
    Underline,
    StrikeOut,
    Note,
    Ink,
    Text,
    Signature,
}

impl Kind {
    /// The marks made on the text, in the order the window offers them.
    pub const MARKS: [Kind; 3] = [Kind::Highlight, Kind::Underline, Kind::StrikeOut];

    pub fn is_mark(self) -> bool {
        Kind::MARKS.contains(&self)
    }

    /// What a mark draws on a line of text (x, y, w, h in view points): all of it, or a line under it or through it.
    pub fn mark_box(self, [x, y, w, h]: [f32; 4]) -> [f32; 4] {
        let line = (h * 0.07).clamp(0.7, 3.0);
        match self {
            Kind::Underline => [x, y + h - line, w, line],
            Kind::StrikeOut => [x, y + h * 0.56 - line / 2.0, w, line],
            _ => [x, y, w, h],
        }
    }
}

/// An annotation being made in the window, in view points of its page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Annot {
    pub kind: Kind,
    pub page: usize,
    /// x, y, w, h.
    pub rect: [f32; 4],
    /// A mark: the lines of text marked (x, y, w, h).
    #[serde(default)]
    pub boxes: Vec<[f32; 4]>,
    /// Ink and signature: strokes as fractions of `rect` (0..1, y down), so moving or resizing keeps the drawing.
    #[serde(default)]
    pub strokes: Vec<Vec<[f32; 2]>>,
    #[serde(default)]
    pub text: String,
    pub color: [f32; 3],
    /// Line width (ink, signature) or font size (text box), in points.
    pub width: f32,
}

/// "D:20261111093000Z" for now.
pub fn pdf_date() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    // days since 1970-01-01 → civil date
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("D:{y:04}{m:02}{d:02}{:02}{:02}{:02}Z", rem / 3600, rem / 60 % 60, rem % 60)
}

pub fn real(v: f32) -> Object {
    Object::Real((v * 1000.0).round() / 1000.0)
}

pub fn op(name: &str, args: &[f32]) -> Operation {
    Operation::new(name, args.iter().map(|&v| real(v)).collect())
}

pub fn op_o(name: &str, args: Vec<Object>) -> Operation {
    Operation::new(name, args)
}

pub fn rect_obj(r: [f32; 4]) -> Vec<Object> {
    r.iter().map(|&v| real(v)).collect()
}

pub fn helv() -> Dictionary {
    dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding" }
}

/// Helvetica's advance widths (thousandths of the font size) for the characters typed most.
pub fn helv_width(ch: char) -> f32 {
    const W: [u16; 95] = [
        278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584,
        584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278,
        278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500,
        500, 334, 260, 334, 584,
    ];
    let c = ch as u32;
    if (32..127).contains(&c) { W[(c - 32) as usize] as f32 } else { latin_width(ch) }
}

/// Helvetica-Bold's advance widths (thousandths of the font size).
pub fn helv_bold_width(ch: char) -> f32 {
    const W: [u16; 95] = [
        278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 333, 333, 584, 584,
        584, 611, 975, 722, 722, 722, 722, 667, 611, 778, 722, 278, 556, 722, 611, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 333,
        278, 333, 584, 556, 333, 556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556, 278, 889, 611, 611, 611, 611, 389, 556, 333, 611, 556, 778, 556, 556,
        500, 389, 280, 389, 584,
    ];
    let c = ch as u32;
    if (32..127).contains(&c) { W[(c - 32) as usize] as f32 } else { latin_width(ch) }
}

/// Widths of the Windows Latin characters beyond ASCII that text often holds (same in both weights).
fn latin_width(ch: char) -> f32 {
    match ch {
        '\u{2014}' | '\u{2026}' | '\u{2030}' => 1000.0,
        '\u{2022}' => 350.0,
        '\u{b7}' | '\u{a0}' => 278.0,
        '\u{2018}' | '\u{2019}' | '\u{201a}' => 222.0,
        '\u{201c}' | '\u{201d}' | '\u{201e}' => 333.0,
        _ => 556.0,
    }
}

pub fn text_width_pt(s: &str, size: f32) -> f32 {
    s.chars().map(helv_width).sum::<f32>() * size / 1000.0
}

/// Text cut into lines that fit `width` points.
pub fn wrap(text: &str, width: f32, size: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        for word in para.split(' ') {
            let cand = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if !line.is_empty() && text_width_pt(&cand, size) > width {
                lines.push(std::mem::replace(&mut line, word.to_string()));
            } else {
                line = cand;
            }
            // a word longer than the line (an address) goes on on the next one, as in the window
            while text_width_pt(&line, size) > width {
                let mut w = 0.0;
                let cut = line.char_indices().position(|(_, c)| {
                    w += helv_width(c) * size / 1000.0;
                    w > width
                });
                let Some(at) = line.char_indices().nth(cut.unwrap_or(0).max(1)).map(|(at, _)| at) else { break };
                let rest = line.split_off(at);
                lines.push(std::mem::replace(&mut line, rest));
            }
        }
        lines.push(line);
    }
    lines
}

/// `s` holds only what Helvetica shows (Windows' Latin encoding, and line breaks).
pub fn latin(s: &str) -> bool {
    s.chars().all(|c| matches!(c, '\n' | '?') || winansi(c.encode_utf8(&mut [0; 4]))[0] != b'?')
}

/// The height a text box needs for `text` (points): its lines, 1.2 times the size apart, and its margins.
pub fn text_box_height(text: &str, width: f32, size: f32) -> f32 {
    let size = size.clamp(4.0, 96.0);
    crate::fonts::line_count(text, text_box_width(width, size), size) as f32 * size * 1.2 + 4.0
}

/// The width of the lines of a text box `w` points wide.
pub fn text_box_width(w: f32, size: f32) -> f32 {
    (w - 4.0).max(size)
}

/// Text in Windows' Latin encoding (what Helvetica with /WinAnsiEncoding shows); other characters become "?": see
/// [`latin`], and `fonts` for the others.
pub fn winansi(s: &str) -> Vec<u8> {
    s.chars()
        .map(|ch| match ch as u32 {
            c @ (0x20..=0x7e | 0xa0..=0xff) => c as u8,
            _ => match ch {
                '\t' | '\r' => b' ',
                '€' => 0x80,
                '‚' => 0x82,
                'ƒ' => 0x83,
                '„' => 0x84,
                '…' => 0x85,
                '†' => 0x86,
                '‡' => 0x87,
                'ˆ' => 0x88,
                '‰' => 0x89,
                'Š' => 0x8a,
                '‹' => 0x8b,
                'Œ' => 0x8c,
                'Ž' => 0x8e,
                '‘' => 0x91,
                '’' => 0x92,
                '“' => 0x93,
                '”' => 0x94,
                '•' => 0x95,
                '–' => 0x96,
                '—' => 0x97,
                '˜' => 0x98,
                '™' => 0x99,
                'š' => 0x9a,
                '›' => 0x9b,
                'œ' => 0x9c,
                'ž' => 0x9e,
                'Ÿ' => 0x9f,
                _ => b'?',
            },
        })
        .collect()
}

/// An appearance (form XObject) for an annotation.
fn appearance(doc: &mut Document, bbox: [f32; 4], matrix: Option<[f32; 6]>, resources: Dictionary, ops: Vec<Operation>) -> Res<ObjectId> {
    let content = Content { operations: ops }.encode().map_err(e)?;
    let mut d = dictionary! { "Type" => "XObject", "Subtype" => "Form", "FormType" => 1, "BBox" => rect_obj(bbox), "Resources" => resources };
    if let Some(m) = matrix {
        d.set("Matrix", m.iter().map(|&v| real(v)).collect::<Vec<_>>());
    }
    Ok(doc.add_object(Stream::new(d, content)))
}

/// Matrix turning a drawing made upright (as the page is displayed) back into the page's own direction.
fn upright(rotate: i32) -> Option<[f32; 6]> {
    match rotate {
        90 => Some([0.0, 1.0, -1.0, 0.0, 0.0, 0.0]),
        180 => Some([-1.0, 0.0, 0.0, -1.0, 0.0, 0.0]),
        270 => Some([0.0, -1.0, 1.0, 0.0, 0.0, 0.0]),
        _ => None,
    }
}

fn add_to_page(doc: &mut Document, page: ObjectId, annot: ObjectId) -> Res<()> {
    let annots = doc.get_dictionary(page).map_err(e)?.get(b"Annots").ok().cloned();
    match annots {
        Some(Object::Reference(r)) => {
            if let Ok(Object::Array(a)) = doc.get_object_mut(r) {
                a.push(Object::Reference(annot));
            } else {
                doc.get_dictionary_mut(page).map_err(e)?.set("Annots", vec![Object::Reference(annot)]);
            }
        }
        Some(Object::Array(mut a)) => {
            a.push(Object::Reference(annot));
            doc.get_dictionary_mut(page).map_err(e)?.set("Annots", a);
        }
        _ => doc.get_dictionary_mut(page).map_err(e)?.set("Annots", vec![Object::Reference(annot)]),
    }
    Ok(())
}

fn union(rs: &[[f32; 4]]) -> [f32; 4] {
    let mut u = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for r in rs {
        u = [u[0].min(r[0]), u[1].min(r[1]), u[2].max(r[2]), u[3].max(r[3])];
    }
    u
}

/// Strokes of an ink drawing or a signature, in PDF coordinates.
fn strokes_pdf(a: &Annot, g: &PageGeom) -> Vec<Vec<(f32, f32)>> {
    a.strokes
        .iter()
        .map(|s| s.iter().map(|p| g.pdf_point(a.rect[0] + p[0] * a.rect[2], a.rect[1] + p[1] * a.rect[3])).collect())
        .filter(|s: &Vec<(f32, f32)>| !s.is_empty())
        .collect()
}

fn stroke_ops(strokes: &[Vec<(f32, f32)>], color: [f32; 3], width: f32) -> Vec<Operation> {
    let mut ops = vec![op("q", &[]), op("RG", &color), op("w", &[width]), op("J", &[1.0]), op("j", &[1.0])];
    for s in strokes {
        ops.push(op("m", &[s[0].0, s[0].1]));
        if s.len() == 1 {
            ops.push(op("l", &[s[0].0 + 0.01, s[0].1]));
        }
        for p in &s[1..] {
            ops.push(op("l", &[p.0, p.1]));
        }
        ops.push(op("S", &[]));
    }
    ops.push(op("Q", &[]));
    ops
}

/// A name for a new annotation (/NM) no other one has: the time, this process and a counter of this process.
pub fn next_nm(date: &str) -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    format!("plume-{}-{}-{}", &date[2..16], std::process::id(), N.fetch_add(1, Ordering::Relaxed))
}

/// How a text box says its size and colour (/DA).
pub fn text_da(size: f32, c: [f32; 3]) -> String {
    format!("/Helv {size} Tf {} {} {} rg", c[0], c[1], c[2])
}

/// The look of a text box of `w` × `h`, upright on a page turned by `rotate`, on a `ground` and in a `line` (its width)
/// if it has them.
#[allow(clippy::too_many_arguments)]
pub fn text_box_look(
    doc: &mut Document,
    (w, h): (f32, f32),
    text: &str,
    size: f32,
    color: [f32; 3],
    rotate: i32,
    ground: Option<[f32; 3]>,
    line: f32,
) -> Res<ObjectId> {
    let mut pen = Pen::default();
    let mut ops = vec![op("q", &[])];
    if let Some(g) = ground {
        ops.extend([op("rg", &g), op("re", &[0.0, 0.0, w, h]), op("f", &[])]);
    }
    if line > 0.0 {
        ops.extend([op("RG", &color), op("w", &[line]), op("re", &[line / 2.0, line / 2.0, (w - line).max(0.1), (h - line).max(0.1)]), op("S", &[])]);
    }
    ops.push(op("rg", &color));
    pen.text(&mut ops, text, Some(text_box_width(w, size)), size, size * 1.2, (2.0, h - 2.0 - size * ASCENT))?;
    ops.push(op("Q", &[]));
    let res = dictionary! { "Font" => pen.fonts(doc)? };
    appearance(doc, [0.0, 0.0, w, h], upright(rotate), res, ops)
}

/// Writes annotations into the document, as /Annot objects each with its appearance.
pub fn add_annots(doc: &mut Document, annots: &[Annot]) -> Res<()> {
    let pages = page_ids(doc);
    let date = pdf_date();
    for a in annots {
        let Some(&page) = pages.get(a.page) else { continue };
        let g = geometry(doc, page);
        let c = a.color;
        let mut d = dictionary! {
            "Type" => "Annot",
            "P" => page,
            "F" => 4,
            "C" => c.iter().map(|&v| real(v)).collect::<Vec<_>>(),
            "M" => Object::string_literal(date.clone()),
            "NM" => Object::string_literal(next_nm(&date)),
        };
        let (rect, ap) = match a.kind {
            Kind::Highlight | Kind::Underline | Kind::StrikeOut => {
                let boxes: Vec<[f32; 4]> = if a.boxes.is_empty() { vec![a.rect] } else { a.boxes.clone() };
                let pdf: Vec<[f32; 4]> = boxes.iter().map(|b| g.pdf_rect(*b)).collect();
                let rect = union(&pdf);
                let mut quads = Vec::new();
                for r in &pdf {
                    quads.extend([r[0], r[3], r[2], r[3], r[0], r[1], r[2], r[1]].map(real));
                }
                let whole = a.kind == Kind::Highlight;
                d.set("Subtype", format!("{:?}", a.kind).as_str());
                d.set("QuadPoints", quads);
                if whole {
                    d.set("CA", real(0.45));
                }
                if !a.text.is_empty() {
                    d.set("Contents", text_string(&a.text));
                }
                let (mut res, mut ops) = (Dictionary::new(), vec![op("q", &[])]);
                if whole {
                    let gs = dictionary! { "Type" => "ExtGState", "BM" => "Multiply", "ca" => real(0.45), "CA" => real(0.45) };
                    res.set("ExtGState", dictionary! { "GS0" => gs });
                    ops.push(op_o("gs", vec![Object::Name(b"GS0".to_vec())]));
                }
                ops.push(op("rg", &c));
                for r in boxes.iter().map(|b| g.pdf_rect(a.kind.mark_box(*b))) {
                    ops.push(op("re", &[r[0], r[1], r[2] - r[0], r[3] - r[1]]));
                }
                ops.extend([op("f", &[]), op("Q", &[])]);
                let ap = appearance(doc, rect, None, res, ops)?;
                (rect, ap)
            }
            Kind::Note => {
                let rect = g.pdf_rect(a.rect);
                let (w, h) = (a.rect[2], a.rect[3]);
                d.set("Subtype", "Text");
                d.set("Name", "Comment");
                d.set("Open", false);
                d.set("Contents", text_string(&a.text));
                let ops = vec![
                    op("q", &[]),
                    op("rg", &c),
                    op("RG", &[c[0] * 0.55, c[1] * 0.55, c[2] * 0.55]),
                    op("w", &[1.0]),
                    op("re", &[0.5, 0.5, w - 1.0, h - 1.0]),
                    op("B", &[]),
                    op("w", &[1.2]),
                    op("m", &[w * 0.22, h * 0.68]),
                    op("l", &[w * 0.78, h * 0.68]),
                    op("m", &[w * 0.22, h * 0.5]),
                    op("l", &[w * 0.78, h * 0.5]),
                    op("m", &[w * 0.22, h * 0.32]),
                    op("l", &[w * 0.6, h * 0.32]),
                    op("S", &[]),
                    op("Q", &[]),
                ];
                let ap = appearance(doc, [0.0, 0.0, w, h], upright(g.rotate), Dictionary::new(), ops)?;
                (rect, ap)
            }
            Kind::Ink | Kind::Signature => {
                let strokes = strokes_pdf(a, &g);
                if strokes.is_empty() {
                    continue;
                }
                let pts: Vec<[f32; 4]> = strokes.iter().flatten().map(|p| [p.0, p.1, p.0, p.1]).collect();
                let u = union(&pts);
                let pad = a.width;
                let rect = [u[0] - pad, u[1] - pad, u[2] + pad, u[3] + pad];
                if a.kind == Kind::Ink {
                    d.set("Subtype", "Ink");
                    d.set("InkList", strokes.iter().map(|s| Object::Array(s.iter().flat_map(|p| [real(p.0), real(p.1)]).collect())).collect::<Vec<_>>());
                    d.set("BS", dictionary! { "W" => real(a.width) });
                } else {
                    d.set("Subtype", "Stamp");
                    d.set("Name", "PlumeSignature");
                    d.set("Contents", text_string("Signature"));
                }
                let ap = appearance(doc, rect, None, Dictionary::new(), stroke_ops(&strokes, c, a.width))?;
                (rect, ap)
            }
            Kind::Text => {
                let size = a.width.clamp(4.0, 96.0);
                // (what does not fit in the box would be cut off: it is as high as its text)
                let (w, h) = (a.rect[2], a.rect[3].max(text_box_height(&a.text, a.rect[2], size)));
                let rect = g.pdf_rect([a.rect[0], a.rect[1], w, h]);
                d.set("Subtype", "FreeText");
                d.set("Contents", text_string(&a.text));
                // (/C would be the colour of the ground)
                d.remove(b"C");
                d.set("DA", Object::string_literal(text_da(size, c)));
                d.set("BS", dictionary! { "W" => 0 });
                let ap = text_box_look(doc, (w, h), &a.text, size, c, g.rotate, None, 0.0)?;
                (rect, ap)
            }
        };
        d.set("Rect", rect_obj(rect));
        d.set("AP", dictionary! { "N" => ap });
        let id = doc.add_object(d);
        add_to_page(doc, page, id)?;
    }
    Ok(())
}

/// An annotation found in a file.
#[cfg(any(test, feature = "test-hook"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FileAnnot {
    pub page: usize,
    pub subtype: String,
    /// PDF coordinates (x0, y0, x1, y1).
    pub rect: [f32; 4],
    pub contents: String,
    pub has_appearance: bool,
}

#[cfg(any(test, feature = "test-hook"))]
pub fn read_annots(doc: &Document) -> Vec<FileAnnot> {
    let mut out = Vec::new();
    for (i, p) in page_ids(doc).into_iter().enumerate() {
        let Ok(list) = doc.get_page_annotations(p) else { continue };
        for a in list {
            out.push(FileAnnot {
                page: i,
                subtype: a.get(b"Subtype").and_then(Object::as_name).map(|n| String::from_utf8_lossy(n).into_owned()).unwrap_or_default(),
                rect: a.get(b"Rect").ok().and_then(|r| rect_of(doc, r)).unwrap_or_default(),
                contents: a.get(b"Contents").ok().and_then(|c| decode_text_string(deref(doc, c)).ok()).unwrap_or_default(),
                has_appearance: a.has(b"AP"),
            });
        }
    }
    out
}

// ───────────────────────── forms ─────────────────────────

// Field flags (/Ff) of the PDF specification (ISO 32000-1, 12.7.3.1 and 12.7.4): its bit n is 1 << (n - 1).
const FF_READ_ONLY: i64 = 1;
const FF_MULTILINE: i64 = 1 << 12;
const FF_PASSWORD: i64 = 1 << 13;
const FF_NO_TOGGLE_TO_OFF: i64 = 1 << 14;
const FF_RADIO: i64 = 1 << 15;
const FF_PUSHBUTTON: i64 = 1 << 16;
const FF_COMBO: i64 = 1 << 17;
const FF_EDIT: i64 = 1 << 18;
const FF_MULTI_SELECT: i64 = 1 << 21;
// Annotation flags (/F) of a box that is not shown: Hidden, NoView.
const F_HIDDEN: i64 = 1 << 1;
const F_NO_VIEW: i64 = 1 << 5;

/// What a form field is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum FieldKind {
    Text,
    Check,
    /// One button of a group of which one is chosen.
    Radio,
    /// A drop-down list (combo box).
    Combo,
    /// A list box.
    List,
}

/// A form field's place on a page (one per widget).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Field {
    /// The field (holds the value).
    pub id: ObjectId,
    /// The box drawn on the page.
    pub widget: ObjectId,
    pub name: String,
    pub kind: FieldKind,
    pub page: usize,
    /// PDF coordinates (x0, y0, x1, y1).
    pub rect: [f32; 4],
    /// Text field: its text. Drop-down list one can type in: the text typed (when it is none of the options).
    pub value: String,
    /// Checkbox, radio button: this box is on.
    pub on: bool,
    /// Checkbox, radio button: the name of this box's "on" state (the field's value when it is chosen).
    pub state: Vec<u8>,
    /// Checkbox: the boxes of its field have different states ("Yes", "No"): ticking one unticks the others.
    pub apart: bool,
    /// Drop-down list and list box: the options (the value written in the file, the text shown)…
    pub options: Vec<(String, String)>,
    /// …and the ones chosen (their places in `options`).
    pub chosen: Vec<usize>,
    /// List box: the first option shown (/TI).
    pub top: usize,
    /// The field's flags (/Ff, inherited).
    pub flags: i64,
    /// The box is not shown (annotation flags Hidden or NoView).
    pub hidden: bool,
}

impl Field {
    pub fn multiline(&self) -> bool {
        self.kind == FieldKind::Text && self.flags & FF_MULTILINE != 0
    }

    /// A password field: what is typed is never shown, nor written in the file (12.7.4.3).
    pub fn password(&self) -> bool {
        self.kind == FieldKind::Text && self.flags & FF_PASSWORD != 0
    }

    /// A list box where several options may be chosen.
    pub fn multi(&self) -> bool {
        self.kind == FieldKind::List && self.flags & FF_MULTI_SELECT != 0
    }

    /// A drop-down list one may also type a value in.
    pub fn typed(&self) -> bool {
        self.kind == FieldKind::Combo && self.flags & FF_EDIT != 0
    }

    /// Nothing can be changed here: a read-only field, or a box that is not shown.
    pub fn locked(&self) -> bool {
        self.flags & FF_READ_ONLY != 0 || self.hidden
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum FieldValue {
    Text(String),
    Check(bool),
    /// A group of radio buttons, or of boxes told apart: the "on" state of the one chosen (None: none is).
    Radio(Option<Vec<u8>>),
    /// A drop-down list or a list box: the options chosen (their places in the field's options).
    Choice(Vec<usize>),
}

/// The value field `i` of `all` (as [`fields`] gives them) has in the file.
pub fn current(all: &[Field], i: usize) -> Option<FieldValue> {
    let f = all.get(i)?;
    Some(match f.kind {
        FieldKind::Text => FieldValue::Text(f.value.clone()),
        FieldKind::Check if !f.apart => FieldValue::Check(f.on),
        // the group's value: the state of whichever of its buttons is on
        FieldKind::Check | FieldKind::Radio => FieldValue::Radio(all.iter().find(|g| g.id == f.id && g.on).map(|g| g.state.clone())),
        FieldKind::Combo | FieldKind::List if f.chosen.is_empty() && !f.value.is_empty() => FieldValue::Text(f.value.clone()),
        FieldKind::Combo | FieldKind::List => FieldValue::Choice(f.chosen.clone()),
    })
}

/// A click on radio button `f` while its group's value is `cur`: the group's new value, or None when nothing
/// changes (the button chosen, clicked again, stays chosen when the group says one must always be).
pub fn radio_click(f: &Field, cur: &FieldValue) -> Option<FieldValue> {
    let on = matches!(cur, FieldValue::Radio(Some(s)) if *s == f.state);
    match (on, f.kind == FieldKind::Radio && f.flags & FF_NO_TOGGLE_TO_OFF != 0) {
        (false, _) => Some(FieldValue::Radio(Some(f.state.clone()))),
        (true, false) => Some(FieldValue::Radio(None)),
        (true, true) => None,
    }
}

/// A click on a box to tick or a radio button `f` while its field's value is `cur`: the new value (None: nothing changes).
pub fn click_box(f: &Field, cur: &FieldValue) -> Option<FieldValue> {
    match cur {
        FieldValue::Check(on) => Some(FieldValue::Check(!on)),
        cur => radio_click(f, cur),
    }
}

/// Option `k` picked in the options of field `f` whose value is `cur`: the new value. In a list box that allows
/// several choices it is turned on or off; otherwise it becomes the only one.
pub fn choice_pick(f: &Field, cur: &FieldValue, k: usize) -> FieldValue {
    if !f.multi() {
        return FieldValue::Choice(vec![k]);
    }
    let mut v = match cur {
        FieldValue::Choice(v) => v.clone(),
        _ => Vec::new(),
    };
    match v.iter().position(|&x| x == k) {
        Some(p) => {
            v.remove(p);
        }
        None => {
            v.push(k);
            v.sort_unstable();
        }
    }
    FieldValue::Choice(v)
}

/// A list box `h` points high: its font size, the height of a row and how many rows show.
pub fn list_rows(h: f32) -> (f32, f32, usize) {
    let size = ((h - 2.0) / 1.2).clamp(4.0, 10.0);
    let row = size * 1.2;
    (size, row, (((h - 2.0) / row).floor().max(1.0)) as usize)
}

/// The first of `n` options a list box of `rows` rows shows: `top` (the file's), moved only when the first option
/// chosen would not be seen.
pub fn list_top(n: usize, chosen: &[usize], top: usize, rows: usize) -> usize {
    let last = n.saturating_sub(rows.max(1));
    let top = top.min(last);
    match chosen.first() {
        Some(&c) if c < top || c >= top + rows.max(1) => c.min(last),
        _ => top,
    }
}

fn acroform_id(doc: &mut Document) -> Res<ObjectId> {
    let cur = doc.catalog().map_err(e)?.get(b"AcroForm").ok().cloned();
    match cur {
        Some(Object::Reference(r)) => Ok(r),
        Some(Object::Dictionary(d)) => {
            let id = doc.add_object(d);
            doc.catalog_mut().map_err(e)?.set("AcroForm", id);
            Ok(id)
        }
        _ => {
            let id = doc.add_object(dictionary! { "Fields" => Vec::<Object>::new(), "DA" => Object::string_literal("/Helv 0 Tf 0 g") });
            doc.catalog_mut().map_err(e)?.set("AcroForm", id);
            Ok(id)
        }
    }
}

fn name_of(o: Option<&Object>) -> Option<Vec<u8>> {
    o.and_then(|o| o.as_name().ok()).map(<[u8]>::to_vec)
}

/// The name of a checkbox's or radio button's "on" state, from its appearances (often "Yes" for a checkbox).
fn on_name(doc: &Document, widget: &Dictionary) -> Option<Vec<u8>> {
    widget
        .get(b"AP")
        .ok()
        .and_then(|ap| deref(doc, ap).as_dict().ok())
        .and_then(|ap| ap.get(b"N").ok())
        .and_then(|n| deref(doc, n).as_dict().ok())
        .and_then(|n| n.iter().map(|(k, _)| k.clone()).find(|k| k != b"Off"))
}

/// The options of a choice field (/Opt): each a text, or a pair [value written in the file, text shown]. An entry
/// that cannot be read stays, empty: the places in the list are what /I counts.
fn choice_options(doc: &Document, d: &Dictionary) -> Vec<(String, String)> {
    let Some(opt) = d.get(b"Opt").ok().and_then(|o| deref(doc, o).as_array().ok()) else { return Vec::new() };
    let text = |o: &Object| decode_text_string(deref(doc, o)).ok();
    opt.iter()
        .map(|o| match deref(doc, o) {
            Object::Array(pair) => {
                let export = pair.first().and_then(text).unwrap_or_default();
                let shown = pair.get(1).and_then(text).unwrap_or_else(|| export.clone());
                (export, shown)
            }
            o => {
                let s = text(o).unwrap_or_default();
                (s.clone(), s)
            }
        })
        .collect()
}

/// The options chosen in a choice field, and the text typed when its value is none of them. /V holds the values
/// chosen; /I, when it agrees with /V, tells apart options that share a value (12.7.4.4: /V decides otherwise).
fn choice_chosen(doc: &Document, d: &Dictionary, options: &[(String, String)]) -> (Vec<usize>, String) {
    let text = |o: &Object| decode_text_string(deref(doc, o)).ok();
    let values: Vec<String> = match d.get(b"V").ok().map(|v| deref(doc, v)) {
        Some(Object::Array(a)) => a.iter().filter_map(text).collect(),
        Some(v) => text(v).into_iter().collect(),
        None => Vec::new(),
    };
    let mut by_index: Vec<usize> = d
        .get(b"I")
        .ok()
        .and_then(|i| deref(doc, i).as_array().ok())
        .map(|a| a.iter().filter_map(|k| deref(doc, k).as_i64().ok()).filter_map(|k| usize::try_from(k).ok()).filter(|&k| k < options.len()).collect())
        .unwrap_or_default();
    by_index.sort_unstable();
    by_index.dedup();
    let value_of = |k: usize| options.get(k).map(|o| o.0.as_str());
    let agree = !by_index.is_empty()
        && by_index.iter().all(|&k| value_of(k).is_some_and(|v| values.iter().any(|x| x == v)))
        && values.iter().all(|v| by_index.iter().any(|&k| value_of(k) == Some(v.as_str())));
    if agree {
        return (by_index, String::new());
    }
    let mut chosen = Vec::new();
    let mut typed = String::new();
    for v in &values {
        // the value written; a program that wrote the text shown instead is understood too
        match options.iter().position(|o| o.0 == *v).or_else(|| options.iter().position(|o| o.1 == *v)) {
            Some(k) if !chosen.contains(&k) => chosen.push(k),
            Some(_) => {}
            None => typed = v.clone(),
        }
    }
    chosen.sort_unstable();
    (chosen, typed)
}

pub fn fields(doc: &Document) -> Vec<Field> {
    let pages = page_ids(doc);
    let index: HashMap<ObjectId, usize> = pages.iter().enumerate().map(|(i, p)| (*p, i)).collect();
    // widget → page, from the pages' annotation lists
    let mut on_page: HashMap<ObjectId, usize> = HashMap::new();
    for (i, p) in pages.iter().enumerate() {
        if let Ok(d) = doc.get_dictionary(*p)
            && let Ok(a) = d.get(b"Annots")
            && let Ok(a) = deref(doc, a).as_array()
        {
            for r in a {
                if let Ok(id) = r.as_reference() {
                    on_page.insert(id, i);
                }
            }
        }
    }
    let Some(roots) = doc
        .catalog()
        .ok()
        .and_then(|c| c.get(b"AcroForm").ok())
        .and_then(|f| deref(doc, f).as_dict().ok())
        .and_then(|f| f.get(b"Fields").ok())
        .and_then(|f| deref(doc, f).as_array().ok())
        .cloned()
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    // (field, parent's name, inherited type, inherited flags, depth)
    type Node = (ObjectId, String, Option<Vec<u8>>, i64, u32);
    let mut stack: Vec<Node> = roots.iter().rev().filter_map(|r| r.as_reference().ok()).map(|id| (id, String::new(), None, 0, 0)).collect();
    // each field and each box once: a broken file whose fields hold themselves ends there
    let (mut seen, mut boxes) = (HashSet::new(), HashSet::new());
    while let Some((id, parent, ft, ff, depth)) = stack.pop() {
        let Ok(d) = doc.get_dictionary(id) else { continue };
        if depth > 32 || !seen.insert(id) {
            continue;
        }
        let t = d.get(b"T").ok().and_then(|t| decode_text_string(deref(doc, t)).ok());
        let name = match (&t, parent.is_empty()) {
            (Some(t), true) => t.clone(),
            (Some(t), false) => format!("{parent}.{t}"),
            (None, _) => parent.clone(),
        };
        let ft = name_of(d.get(b"FT").ok()).or(ft);
        let ff = d.get(b"Ff").and_then(Object::as_i64).unwrap_or(ff);
        let kids: Vec<ObjectId> = d
            .get(b"Kids")
            .ok()
            .and_then(|k| deref(doc, k).as_array().ok())
            .map(|k| k.iter().filter_map(|r| r.as_reference().ok()).collect())
            .unwrap_or_default();
        let kid_fields = kids.iter().any(|k| doc.get_dictionary(*k).is_ok_and(|kd| kd.has(b"T")));
        if kid_fields {
            for k in kids.into_iter().rev() {
                stack.push((k, name.clone(), ft.clone(), ff, depth + 1));
            }
            continue;
        }
        let kind = match ft.as_deref() {
            Some(b"Tx") => FieldKind::Text,
            // push buttons hold no value
            Some(b"Btn") if ff & FF_PUSHBUTTON != 0 => continue,
            Some(b"Btn") if ff & FF_RADIO != 0 => FieldKind::Radio,
            Some(b"Btn") => FieldKind::Check,
            Some(b"Ch") if ff & FF_COMBO != 0 => FieldKind::Combo,
            Some(b"Ch") => FieldKind::List,
            _ => continue,
        };
        let widgets = if kids.is_empty() { vec![id] } else { kids };
        let value = d.get(b"V").ok().map(|v| deref(doc, v));
        let v_name = value.and_then(|v| v.as_name().ok()).map(<[u8]>::to_vec);
        let choice = matches!(kind, FieldKind::Combo | FieldKind::List);
        let options = if choice { choice_options(doc, d) } else { Vec::new() };
        let (chosen, typed) = if choice { choice_chosen(doc, d, &options) } else { (Vec::new(), String::new()) };
        let text = match kind {
            FieldKind::Text => value.and_then(|v| decode_text_string(v).ok()).unwrap_or_default(),
            _ => typed,
        };
        let top = d.get(b"TI").and_then(Object::as_i64).ok().and_then(|t| usize::try_from(t).ok()).unwrap_or(0);
        let first = out.len();
        for (k, w) in widgets.into_iter().enumerate() {
            let Ok(wd) = doc.get_dictionary(w) else { continue };
            if !boxes.insert(w) {
                continue;
            }
            let Some(rect) = wd.get(b"Rect").ok().and_then(|r| rect_of(doc, r)) else { continue };
            let page = wd.get(b"P").and_then(Object::as_reference).ok().and_then(|p| index.get(&p).copied()).or_else(|| on_page.get(&w).copied());
            let Some(page) = page else { continue };
            // a box with no look of its own is given one under this name; a radio button's must differ from
            // the others' of its group: its place among them (the names the specification uses with /Opt)
            let state = match kind {
                FieldKind::Check => on_name(doc, wd).unwrap_or_else(|| b"Yes".to_vec()),
                FieldKind::Radio => on_name(doc, wd).unwrap_or_else(|| k.to_string().into_bytes()),
                _ => Vec::new(),
            };
            let shown = name_of(wd.get(b"AS").ok());
            let on = match kind {
                FieldKind::Check => v_name.clone().or(shown).is_some_and(|v| v != b"Off"),
                FieldKind::Radio => match &v_name {
                    Some(v) => *v == state,
                    None => shown.is_some_and(|s| s == state),
                },
                _ => false,
            };
            let hidden = wd.get(b"F").and_then(Object::as_i64).is_ok_and(|f| f & (F_HIDDEN | F_NO_VIEW) != 0);
            out.push(Field {
                id,
                widget: w,
                name: name.clone(),
                kind,
                page,
                rect,
                value: text.clone(),
                on,
                state,
                apart: false,
                options: options.clone(),
                chosen: chosen.clone(),
                top,
                flags: ff,
                hidden,
            });
        }
        // boxes to tick with different states: the value says which one is ticked
        let these = out.get_mut(first..).unwrap_or_default();
        if kind == FieldKind::Check && these.windows(2).any(|w| w[0].state != w[1].state) {
            for f in these {
                f.apart = true;
                f.on = v_name.as_ref().map_or(f.on, |v| *v == f.state);
            }
        }
    }
    out
}

/// A field's box: its size in the direction of its text, and the matrix that turns it (/MK /R, for a form made on
/// turned pages).
struct Face {
    w: f32,
    h: f32,
    turn: Option<[f32; 6]>,
}

impl Face {
    fn of(doc: &Document, f: &Field) -> Face {
        let turn = doc
            .get_dictionary(f.widget)
            .ok()
            .and_then(|w| w.get(b"MK").ok())
            .and_then(|mk| deref(doc, mk).as_dict().ok())
            .and_then(|mk| mk.get(b"R").ok())
            .and_then(|r| num(deref(doc, r)))
            .map_or(0, |r| quarter(r as i32));
        let (w, h) = (f.rect[2] - f.rect[0], f.rect[3] - f.rect[1]);
        let (w, h) = if turn % 180 == 90 { (h, w) } else { (w, h) };
        Face { w, h, turn: upright(turn) }
    }

    fn look(&self, doc: &mut Document, resources: Dictionary, ops: Vec<Operation>) -> Res<ObjectId> {
        appearance(doc, [0.0, 0.0, self.w, self.h], self.turn, resources, ops)
    }
}

/// The size of a field's text, for its height (points).
pub fn field_size(h: f32, multiline: bool) -> f32 {
    if multiline { 10.0f32.min(h * 0.8) } else { (h * 0.62).clamp(4.0, 12.0) }
}

/// Where that text starts, from the top of the field.
pub fn field_top(h: f32, multiline: bool) -> f32 {
    let size = field_size(h, multiline);
    if multiline { 2.0 } else { h - (h - size * 0.7) / 2.0 - size * ASCENT }
}

/// The look of a text field, or of a drop-down list showing `text`: a form XObject.
fn text_look(doc: &mut Document, f: &Face, text: &str, multiline: bool) -> Res<ObjectId> {
    let (w, h) = (f.w, f.h);
    let size = field_size(h, multiline);
    let mut ops = vec![
        op_o("BMC", vec![Object::Name(b"Tx".to_vec())]),
        op("q", &[]),
        op("re", &[1.0, 1.0, w - 2.0, h - 2.0]),
        op("W", &[]),
        op("n", &[]),
        op("g", &[0.0]),
    ];
    let y0 = h - field_top(h, multiline) - size * ASCENT;
    let mut pen = Pen::default();
    pen.text(&mut ops, text, multiline.then_some(w - 4.0), size, size * 1.15, (2.0, y0))?;
    ops.extend([op("Q", &[]), op("EMC", &[])]);
    let res = dictionary! { "Font" => pen.fonts(doc)? };
    f.look(doc, res, ops)
}

/// The look of a list box: its rows from option `top`, the chosen ones marked.
fn list_look(doc: &mut Document, f: &Face, options: &[(String, String)], chosen: &[usize], top: usize) -> Res<ObjectId> {
    let (w, h) = (f.w, f.h);
    let (size, row, rows) = list_rows(h);
    let mut ops = vec![op_o("BMC", vec![Object::Name(b"Tx".to_vec())]), op("q", &[]), op("re", &[1.0, 1.0, w - 2.0, h - 2.0]), op("W", &[]), op("n", &[])];
    let shown: Vec<(usize, &(String, String))> = options.iter().enumerate().skip(top).take(rows).collect();
    for (r, (k, _)) in shown.iter().enumerate() {
        if chosen.contains(k) {
            // the color other readers mark a chosen row with
            ops.extend([op("rg", &[0.6, 0.75, 0.85]), op("re", &[1.0, h - 1.0 - (r + 1) as f32 * row, w - 2.0, row]), op("f", &[])]);
        }
    }
    ops.push(op("g", &[0.0]));
    let mut pen = Pen::default();
    for (r, (_, o)) in shown.iter().enumerate() {
        pen.text(&mut ops, &o.1, None, size, row, (2.0, h - 1.0 - (r + 1) as f32 * row + (row - size) / 2.0 + size * 0.22))?;
    }
    ops.extend([op("Q", &[]), op("EMC", &[])]);
    let res = dictionary! { "Font" => pen.fonts(doc)? };
    f.look(doc, res, ops)
}

/// A filled circle (four Bézier curves).
fn disc(cx: f32, cy: f32, r: f32) -> Vec<Operation> {
    let k = 0.5523 * r;
    vec![
        op("m", &[cx + r, cy]),
        op("c", &[cx + r, cy + k, cx + k, cy + r, cx, cy + r]),
        op("c", &[cx - k, cy + r, cx - r, cy + k, cx - r, cy]),
        op("c", &[cx - r, cy - k, cx - k, cy - r, cx, cy - r]),
        op("c", &[cx + k, cy - r, cx + r, cy - k, cx + r, cy]),
        op("f", &[]),
    ]
}

/// A check mark.
fn tick(w: f32, h: f32) -> Vec<Operation> {
    vec![
        op("q", &[]),
        op("w", &[(w.min(h) * 0.12).max(1.0)]),
        op("J", &[1.0]),
        op("j", &[1.0]),
        op("RG", &[0.0, 0.0, 0.0]),
        op("m", &[w * 0.2, h * 0.52]),
        op("l", &[w * 0.42, h * 0.28]),
        op("l", &[w * 0.8, h * 0.76]),
        op("S", &[]),
        op("Q", &[]),
    ]
}

/// Fills form fields (`id`: the field, as [`fields`] gives it) and draws their new look.
pub fn fill(doc: &mut Document, values: &[(ObjectId, FieldValue)]) -> Res<()> {
    let all = fields(doc);
    for (id, v) in values {
        let id: ObjectId = *id;
        let widgets: Vec<&Field> = all.iter().filter(|f| f.id == id).collect();
        match v {
            FieldValue::Text(text) => {
                // a password field keeps no value, and its box shows one star per character (12.7.4.3)
                let secret = widgets.iter().any(|f| f.password());
                let shown = if secret { "*".repeat(text.chars().count()) } else { text.clone() };
                let fd = doc.get_dictionary_mut(id).map_err(e)?;
                if secret {
                    fd.remove(b"V");
                } else {
                    fd.set("V", text_string(text));
                }
                if widgets.iter().any(|f| matches!(f.kind, FieldKind::Combo | FieldKind::List)) {
                    // a value typed in a drop-down list: none of its options is chosen
                    fd.remove(b"I");
                }
                for f in widgets {
                    let face = Face::of(doc, f);
                    let ap = text_look(doc, &face, &shown, f.multiline())?;
                    doc.get_dictionary_mut(f.widget).map_err(e)?.set("AP", dictionary! { "N" => ap });
                }
            }
            FieldValue::Check(on) => {
                let mut first_on = None;
                for f in widgets {
                    let wd = doc.get_dictionary(f.widget).map_err(e)?;
                    let name = f.state.clone();
                    // a box with no look of its own gets one: a check mark
                    let has_ap = wd.get(b"AP").ok().and_then(|ap| deref(doc, ap).as_dict().ok()).is_some_and(|ap| ap.has(b"N"));
                    if !has_ap {
                        let face = Face::of(doc, f);
                        let yes = face.look(doc, Dictionary::new(), tick(face.w, face.h))?;
                        let off = face.look(doc, Dictionary::new(), vec![])?;
                        doc.get_dictionary_mut(f.widget).map_err(e)?.set("AP", dictionary! { "N" => dictionary! { name.clone() => yes, "Off" => off } });
                    }
                    let state = if *on { name.clone() } else { b"Off".to_vec() };
                    doc.get_dictionary_mut(f.widget).map_err(e)?.set("AS", Object::Name(state));
                    first_on.get_or_insert(name);
                }
                let v = if *on { first_on.unwrap_or_else(|| b"Yes".to_vec()) } else { b"Off".to_vec() };
                doc.get_dictionary_mut(id).map_err(e)?.set("V", Object::Name(v));
            }
            FieldValue::Radio(chosen) => {
                // the field's value is the chosen button's state; each button shows "on" only when it is its own
                // (buttons sharing a state turn on together, as the specification says)
                for f in widgets {
                    let wd = doc.get_dictionary(f.widget).map_err(e)?;
                    let has_ap = wd.get(b"AP").ok().and_then(|ap| deref(doc, ap).as_dict().ok()).is_some_and(|ap| ap.has(b"N"));
                    if !has_ap {
                        let face = Face::of(doc, f);
                        let (w, h) = (face.w, face.h);
                        let ops = if f.kind == FieldKind::Check {
                            tick(w, h)
                        } else {
                            let mut ops = vec![op("q", &[]), op("g", &[0.0])];
                            ops.extend(disc(w / 2.0, h / 2.0, w.min(h) * 0.25));
                            ops.push(op("Q", &[]));
                            ops
                        };
                        let dot = face.look(doc, Dictionary::new(), ops)?;
                        let off = face.look(doc, Dictionary::new(), vec![])?;
                        doc.get_dictionary_mut(f.widget).map_err(e)?.set("AP", dictionary! { "N" => dictionary! { f.state.clone() => dot, "Off" => off } });
                    }
                    let state = if chosen.as_deref() == Some(f.state.as_slice()) { f.state.clone() } else { b"Off".to_vec() };
                    doc.get_dictionary_mut(f.widget).map_err(e)?.set("AS", Object::Name(state));
                }
                doc.get_dictionary_mut(id).map_err(e)?.set("V", Object::Name(chosen.clone().unwrap_or_else(|| b"Off".to_vec())));
            }
            FieldValue::Choice(list) => {
                // the options are the field's own: a value for a field with no box on a page cannot come from here
                let Some(first) = widgets.first() else { continue };
                let options = first.options.clone();
                let mut chosen: Vec<usize> = list.iter().copied().filter(|&k| k < options.len()).collect();
                chosen.sort_unstable();
                chosen.dedup();
                if !first.multi() {
                    chosen.truncate(1);
                }
                let list_box = first.kind == FieldKind::List;
                let top = list_top(options.len(), &chosen, first.top, list_rows(Face::of(doc, first).h).2);
                let mut values: Vec<Object> = chosen.iter().filter_map(|&k| options.get(k)).map(|o| text_string(&o.0)).collect();
                let fd = doc.get_dictionary_mut(id).map_err(e)?;
                // /V: the value written of the option chosen, or an array of them when there are several
                match values.len() {
                    0 => {
                        fd.remove(b"V");
                    }
                    1 => fd.set("V", values.remove(0)),
                    _ => fd.set("V", values),
                }
                // /I: which options exactly (several may share a value), for a list box
                if list_box && !chosen.is_empty() {
                    fd.set("I", chosen.iter().map(|&k| Object::Integer(k as i64)).collect::<Vec<_>>());
                } else {
                    fd.remove(b"I");
                }
                if list_box {
                    if top > 0 {
                        fd.set("TI", top as i64);
                    } else {
                        fd.remove(b"TI");
                    }
                }
                for f in widgets {
                    let face = Face::of(doc, f);
                    let ap = if f.kind == FieldKind::List {
                        list_look(doc, &face, &options, &chosen, top)?
                    } else {
                        let shown = chosen.first().and_then(|&k| options.get(k)).map_or("", |o| o.1.as_str());
                        text_look(doc, &face, shown, false)?
                    };
                    doc.get_dictionary_mut(f.widget).map_err(e)?.set("AP", dictionary! { "N" => ap });
                }
            }
        }
    }
    if !values.is_empty() {
        let form = acroform_id(doc)?;
        let f = doc.get_dictionary_mut(form).map_err(e)?;
        f.set("NeedAppearances", true);
        if !f.has(b"DR") {
            f.set("DR", dictionary! { "Font" => dictionary! { "Helv" => helv() } });
        }
        // the same form described a second time (XFA) still has the former values, and some readers show that one
        f.remove(b"XFA");
        doc.catalog_mut().map_err(e)?.remove(b"NeedsRendering");
    }
    Ok(())
}

// ───────────────────────── sample documents (tests) ─────────────────────────

/// A document with one page of text per entry (A4, Helvetica 14, one line per "\n"), for the tests.
#[cfg(any(test, feature = "test-hook"))]
pub fn sample(pages: &[&str]) -> Document {
    let mut doc = Document::with_version("1.7");
    let pages_id = doc.new_object_id();
    let widths: Vec<Object> = (32..127u8).map(|c| Object::Integer(helv_width(c as char) as i64)).collect();
    let font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding",
        "FirstChar" => 32, "LastChar" => 126, "Widths" => widths,
    });
    let resources = doc.add_object(dictionary! { "Font" => dictionary! { "F1" => font } });
    let mut kids = Vec::new();
    for text in pages {
        let mut ops = vec![Operation::new("BT", vec![]), Operation::new("Tf", vec!["F1".into(), 14.into()]), Operation::new("Td", vec![60.into(), 760.into()])];
        for (k, line) in text.split('\n').enumerate() {
            if k > 0 {
                ops.push(Operation::new("Td", vec![0.into(), (-22).into()]));
            }
            ops.push(Operation::new("Tj", vec![Object::String(winansi(line), StringFormat::Literal)]));
        }
        ops.push(Operation::new("ET", vec![]));
        let content = doc.add_object(Stream::new(dictionary! {}, Content { operations: ops }.encode().unwrap()));
        let page = doc.add_object(dictionary! { "Type" => "Page", "Parent" => pages_id, "Contents" => content });
        kids.push(Object::Reference(page));
    }
    let n = kids.len() as i64;
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages", "Kids" => kids, "Count" => n, "Resources" => resources,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        }),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog);
    doc
}

/// A one-page form: a text field "name" and a checkbox "agree".
#[cfg(any(test, feature = "test-hook"))]
pub fn sample_form() -> Document {
    let mut doc = sample(&["Name:\n\nI agree:"]);
    let page = page_ids(&doc)[0];
    let tx = doc.add_object(dictionary! {
        "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "T" => Object::string_literal("name"),
        "Rect" => vec![120.into(), 752.into(), 360.into(), 776.into()], "P" => page, "F" => 4,
        "DA" => Object::string_literal("/Helv 12 Tf 0 g"), "MK" => dictionary! { "BC" => vec![0.into()] },
    });
    let cb = doc.add_object(dictionary! {
        "Type" => "Annot", "Subtype" => "Widget", "FT" => "Btn", "T" => Object::string_literal("agree"),
        "Rect" => vec![120.into(), 708.into(), 136.into(), 724.into()], "P" => page, "F" => 4, "V" => "Off", "AS" => "Off",
        "MK" => dictionary! { "BC" => vec![0.into()] },
    });
    doc.get_dictionary_mut(page).unwrap().set("Annots", vec![Object::Reference(tx), Object::Reference(cb)]);
    let form = doc.add_object(dictionary! { "Fields" => vec![Object::Reference(tx), Object::Reference(cb)], "DA" => Object::string_literal("/Helv 0 Tf 0 g") });
    doc.catalog_mut().unwrap().set("AcroForm", form);
    doc
}

/// A document whose bookmarks point to its pages ("Part 1" → page 1…).
#[cfg(any(test, feature = "test-hook"))]
pub fn with_outline(mut doc: Document) -> Document {
    for (i, p) in page_ids(&doc).into_iter().enumerate() {
        doc.add_bookmark(lopdf::Bookmark::new(format!("Part {}", i + 1), [0.0, 0.0, 0.0], 0, p), None);
    }
    if let Some(o) = doc.build_outline() {
        doc.catalog_mut().unwrap().set("Outlines", o);
    }
    doc
}

/// The form of the tests written byte by byte (`tests::crafted_form`).
#[cfg(test)]
pub fn tests_crafted_form() -> Vec<u8> {
    tests::crafted_form()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// P3: a split part never takes the name of a file already in the folder.
    #[test]
    fn split_parts_take_free_names() {
        let dir = std::env::temp_dir().join(format!("plume-pdf-test-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Report (pages 1-2).pdf"), b"the user's own file").unwrap();
        let a = reserve_file(&dir, "Report (pages 1-2)").unwrap();
        assert_eq!(a, dir.join("Report (pages 1-2) (2).pdf"));
        let b = reserve_file(&dir, "Report (pages 1-2)").unwrap();
        assert_eq!(b, dir.join("Report (pages 1-2) (3).pdf"));
        assert_eq!(reserve_file(&dir, "Other").unwrap(), dir.join("Other.pdf"));
        assert_eq!(std::fs::read(dir.join("Report (pages 1-2).pdf")).unwrap(), b"the user's own file");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn texts(doc: &Document) -> Vec<String> {
        let n = page_ids(doc).len() as u32;
        (1..=n).map(|i| doc.extract_text(&[i]).unwrap_or_default().trim().to_string()).collect()
    }

    fn reload(doc: &Document) -> Document {
        load(&to_bytes(doc, None).unwrap(), None).unwrap()
    }

    fn five() -> Document {
        sample(&["one", "two", "three", "four", "five"])
    }

    #[test]
    fn geometry_round_trips_every_rotation() {
        for rotate in [0, 90, 180, 270] {
            let g = PageGeom { x0: 10.0, y0: 20.0, x1: 610.0, y1: 820.0, rotate };
            let (w, h) = g.size();
            assert_eq!((w, h), if rotate % 180 == 0 { (600.0, 800.0) } else { (800.0, 600.0) });
            for (x, y) in [(0.0, 0.0), (w, h), (12.5, 40.0)] {
                let (px, py) = g.pdf_point(x, y);
                assert!((10.0 - 1e-3..=610.0 + 1e-3).contains(&px) && (20.0 - 1e-3..=820.0 + 1e-3).contains(&py));
                let (bx, by) = g.view_point(px, py);
                assert!((bx - x).abs() < 1e-3 && (by - y).abs() < 1e-3, "{rotate}: {x},{y} → {bx},{by}");
            }
            let r = g.view_rect(g.pdf_rect([5.0, 6.0, 30.0, 40.0]));
            assert!((r[0] - 5.0).abs() < 1e-3 && (r[3] - 40.0).abs() < 1e-3);
        }
        // the top-left corner of an upright page is the top of the PDF box
        assert_eq!(PageGeom::default().pdf_point(0.0, 0.0), (0.0, 792.0));
        // turned a quarter clockwise, the displayed top-left is the PDF's bottom-left
        assert_eq!(PageGeom { rotate: 90, ..Default::default() }.pdf_point(0.0, 0.0), (0.0, 0.0));
    }

    #[test]
    fn geometry_is_inherited_from_the_page_tree() {
        let doc = five();
        let g = geometry(&doc, page_ids(&doc)[0]);
        assert_eq!((g.x1, g.y1, g.rotate), (595.0, 842.0, 0));
    }

    #[test]
    fn order_move_delete() {
        assert_eq!(moved_order(5, &[3], 0), vec![3, 0, 1, 2, 4]);
        assert_eq!(moved_order(5, &[0], 5), vec![1, 2, 3, 4, 0]);
        assert_eq!(moved_order(5, &[1, 2], 4), vec![0, 3, 1, 2, 4]);
        assert_eq!(moved_order(5, &[2], 2), vec![0, 1, 2, 3, 4]);
        let mut doc = five();
        move_pages(&mut doc, &[4], 0).unwrap();
        assert_eq!(texts(&reload(&doc)), ["five", "one", "two", "three", "four"]);
        delete_pages(&mut doc, &[0, 2]).unwrap();
        let back = reload(&doc);
        assert_eq!(texts(&back), ["one", "three", "four"]);
        // geometry survives the flattening (MediaBox was on the tree's root)
        assert_eq!(geometry(&back, page_ids(&back)[0]).x1, 595.0);
        assert!(delete_pages(&mut doc, &[0, 1, 2]).is_err());
        assert!(set_order(&mut doc, &[0, 0]).is_err());
    }

    #[test]
    fn rotate_turns_and_wraps() {
        let mut doc = five();
        rotate_pages(&mut doc, &[1], 90).unwrap();
        rotate_pages(&mut doc, &[1, 2], -90).unwrap();
        let back = reload(&doc);
        let g = geometries(&back);
        assert_eq!(g.iter().map(|g| g.rotate).collect::<Vec<_>>(), [0, 0, 270, 0, 0]);
        assert_eq!(g[2].size(), (842.0, 595.0));
    }

    #[test]
    fn extract_and_split() {
        let doc = with_outline(five());
        let x = extract(&doc, &[3, 1]).unwrap();
        assert_eq!(texts(&reload(&x)), ["four", "two"]);
        assert!(x.catalog().unwrap().get(b"Outlines").is_err());
        assert_eq!(parse_ranges("1-2, 4, 5-", 5).unwrap(), vec![(0, 1), (3, 3), (4, 4)]);
        assert_eq!(parse_ranges("-2", 5).unwrap(), vec![(0, 1)]);
        assert!(parse_ranges("0-2", 5).is_err() && parse_ranges("3-9", 5).is_err() && parse_ranges("x", 5).is_err() && parse_ranges(" ", 5).is_err());
        let parts = split(&doc, &parse_ranges("1-2,3-5", 5).unwrap()).unwrap();
        assert_eq!(parts.len(), 2);
        assert_eq!(texts(&reload(&parts[0])), ["one", "two"]);
        assert_eq!(texts(&reload(&parts[1])), ["three", "four", "five"]);
        // the original is untouched
        assert_eq!(page_ids(&doc).len(), 5);
    }

    /// Whether `needle` can be read anywhere in a file: in any string or any stream (inflated) of any object.
    fn leaks(bytes: &[u8], needle: &str) -> bool {
        fn has(o: &Object, n: &[u8]) -> bool {
            match o {
                Object::String(s, _) => s.windows(n.len()).any(|w| w == n),
                Object::Array(a) => a.iter().any(|x| has(x, n)),
                Object::Dictionary(d) => d.iter().any(|(_, x)| has(x, n)),
                Object::Stream(s) => {
                    let data = s.decompressed_content().unwrap_or_else(|_| s.content.clone());
                    data.windows(n.len()).any(|w| w == n) || s.dict.iter().any(|(_, x)| has(x, n))
                }
                _ => false,
            }
        }
        let doc = load(bytes, None).unwrap();
        doc.objects.values().any(|o| has(o, needle.as_bytes()))
    }

    /// Three pages, the second private: its text, a form field filled on it, a note on it, a bookmark to it.
    fn with_private_page() -> Document {
        let mut doc = with_outline(sample(&["Public page one", "Private salary 98765", "Public page three"]));
        let page = page_ids(&doc)[1];
        let tx = doc.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "T" => Object::string_literal("ssn"),
            "Rect" => vec![120.into(), 700.into(), 360.into(), 724.into()], "P" => page, "F" => 4, "V" => Object::string_literal("SSN 123-45-6789"),
        });
        doc.get_dictionary_mut(page).unwrap().set("Annots", vec![Object::Reference(tx)]);
        let form = doc.add_object(dictionary! { "Fields" => vec![Object::Reference(tx)] });
        doc.catalog_mut().unwrap().set("AcroForm", form);
        let note = Annot {
            kind: Kind::Note,
            page: 1,
            rect: [300.0, 100.0, 22.0, 20.0],
            boxes: vec![],
            strokes: vec![],
            text: "Private remark".into(),
            color: [1.0, 0.8, 0.2],
            width: 1.0,
        };
        add_annots(&mut doc, &[note]).unwrap();
        doc
    }

    /// C: a page deleted, or left out of the pages saved as a new file, leaves nothing of itself in the file
    /// (its text, a value filled on it, a note on it could be read with any tool), and no bookmark to it.
    #[test]
    fn removed_pages_leave_nothing_in_the_file() {
        let doc = with_private_page();
        let all = to_bytes(&doc, None).unwrap();
        for secret in ["98765", "123-45-6789", "Private remark"] {
            assert!(leaks(&all, secret), "the test document holds {secret}");
        }
        let mut deleted = doc.clone();
        delete_pages(&mut deleted, &[1]).unwrap();
        let parts = [("delete", to_bytes(&deleted, None).unwrap()), ("extract", to_bytes(&extract(&doc, &[0, 2]).unwrap(), None).unwrap())];
        for (how, bytes) in parts {
            for secret in ["98765", "123-45-6789", "Private remark"] {
                assert!(!leaks(&bytes, secret), "{how}: {secret} is still in the file");
            }
            let back = load(&bytes, None).unwrap();
            assert_eq!(texts(&back), ["Public page one", "Public page three"], "{how}");
            assert!(fields(&back).is_empty(), "{how}: the field of the removed page");
            // pages deleted: the bookmarks of the pages kept still lead to them (pages saved as a new file have no
            // bookmarks: `extract_and_split`)
            let o = outline(&back);
            let want: &[(&str, usize)] = if how == "delete" { &[("Part 1", 0), ("Part 3", 1)] } else { &[] };
            assert_eq!(o.iter().map(|o| (o.title.as_str(), o.page)).collect::<Vec<_>>(), want, "{how}");
        }
    }

    /// C: deleting a page takes away the bookmarks that led to it (direct, through a GoTo action, through a named
    /// destination), keeps one that holds others as a heading, and leaves the outline linked and counted right.
    #[test]
    fn bookmarks_of_deleted_pages_go_the_rest_stay_linked() {
        let page = |n: i32| format!("<< /Type /Page /Parent 2 0 R /Contents {} 0 R >>", 15 + n);
        let item = |rest: &str| format!("<< /Parent 7 0 R {rest} >>");
        let mut objs = vec![
            "<< /Type /Catalog /Pages 2 0 R /Outlines 7 0 R /Dests << /gone [4 0 R /Fit] >> /Names << /Dests << /Names [(chap4) [6 0 R /Fit]] >> >> >>"
                .to_string(),
            "<< /Type /Pages /Kids [3 0 R 4 0 R 5 0 R 6 0 R] /Count 4 /MediaBox [0 0 612 792] >>".to_string(),
        ];
        objs.extend((1..=4).map(page));
        objs.extend([
            "<< /Type /Outlines /First 8 0 R /Last 14 0 R /Count 6 >>".to_string(),
            item("/Title (Intro) /Next 9 0 R /Dest [3 0 R /Fit]"),
            item("/Title (Secret chapter) /Prev 8 0 R /Next 12 0 R /Dest [4 0 R /Fit] /First 10 0 R /Last 11 0 R /Count 2"),
            "<< /Parent 9 0 R /Title (Secret detail) /Next 11 0 R /Dest [4 0 R /XYZ 0 0 0] >>".to_string(),
            "<< /Parent 9 0 R /Title (Kept detail) /Prev 10 0 R /A << /S /GoTo /D [5 0 R /Fit] >> >>".to_string(),
            item("/Title (Named kept) /Prev 9 0 R /Next 13 0 R /Dest (chap4)"),
            item("/Title (Named gone) /Prev 12 0 R /Next 14 0 R /Dest /gone"),
            item("/Title (Closed gone) /Prev 13 0 R /Dest [4 0 R /Fit] /First 15 0 R /Last 15 0 R /Count -1"),
            "<< /Parent 14 0 R /Title (Closed child gone) /Dest [4 0 R /Fit] >>".to_string(),
        ]);
        objs.extend((1..=4).map(|n| raw_stream("", &format!("BT /F1 12 Tf 60 700 Td (page {n}) Tj ET"))));
        let doc = load(&raw_pdf(&objs), None).unwrap();
        let o = |d: &Document| outline(d).into_iter().map(|o| (o.title, o.level, o.page)).collect::<Vec<_>>();
        assert_eq!(o(&doc).len(), 8, "{:?}", o(&doc));
        // (lopdf's own reader, used before, leaves out the two bookmarks whose destination is given by a name)
        let old: Vec<String> = doc.get_toc().map(|t| t.toc.into_iter().map(|i| i.title).collect()).unwrap_or_default();
        assert!(old.len() == 6 && !old.iter().any(|t| t.starts_with("Named")), "{old:?}");
        let mut doc = doc;
        delete_pages(&mut doc, &[1]).unwrap();
        let bytes = to_bytes(&doc, None).unwrap();
        let back = load(&bytes, None).unwrap();
        let s = |t: &str, l: usize, p: usize| (t.to_string(), l, p);
        assert_eq!(o(&back), [s("Intro", 0, 0), s("Kept detail", 1, 1), s("Named kept", 0, 2)]);
        for gone in ["Secret detail", "Named gone", "Closed gone", "Closed child gone"] {
            assert!(!leaks(&bytes, gone), "{gone} is still in the file");
        }
        // the heading that holds a bookmark kept stays, leading nowhere
        let root = back.catalog().unwrap().get(b"Outlines").unwrap().as_reference().unwrap();
        let d = |id: ObjectId| back.get_dictionary(id).unwrap();
        let r = |d: &Dictionary, k: &[u8]| d.get(k).ok().and_then(|o| o.as_reference().ok());
        let title = |id: ObjectId| title_text(d(id).get(b"Title").unwrap());
        let tops: Vec<ObjectId> = std::iter::successors(r(d(root), b"First"), |&i| r(d(i), b"Next")).collect();
        assert_eq!(tops.iter().map(|&i| title(i)).collect::<Vec<_>>(), ["Intro", "Secret chapter", "Named kept"]);
        assert_eq!(r(d(root), b"Last"), tops.last().copied());
        assert!(tops.windows(2).all(|w| r(d(w[1]), b"Prev") == Some(w[0])) && r(d(tops[0]), b"Prev").is_none());
        let heading = d(tops[1]);
        assert!(heading.get(b"Dest").is_err() && heading.get(b"A").is_err());
        assert_eq!(r(heading, b"First"), r(heading, b"Last"));
        assert_eq!(heading.get(b"Count").unwrap().as_i64().unwrap(), 1);
        let kid = d(r(heading, b"First").unwrap());
        assert!(kid.get(b"Prev").is_err() && kid.get(b"Next").is_err());
        // three items at the top, one open below: four show
        assert_eq!(d(root).get(b"Count").unwrap().as_i64().unwrap(), 4);
    }

    /// C, each way of leaving the private page out, alone (the test above stops at the first that fails).
    #[test]
    fn removed_pages_leave_nothing_in_the_file_each_way() {
        let doc = with_private_page();
        let mut deleted = doc.clone();
        delete_pages(&mut deleted, &[1]).unwrap();
        let mut report = Vec::new();
        for (how, bytes) in [("delete", to_bytes(&deleted, None).unwrap()), ("extract", to_bytes(&extract(&doc, &[0, 2]).unwrap(), None).unwrap())] {
            let back = load(&bytes, None).unwrap();
            let left: Vec<&str> = ["98765", "123-45-6789", "Private remark"].into_iter().filter(|s| leaks(&bytes, s)).collect();
            let o: Vec<(String, usize)> = outline(&back).into_iter().map(|o| (o.title, o.page)).collect();
            report.push(format!("{how}: still in the file {left:?}; fields {}; bookmarks {o:?}", fields(&back).len()));
        }
        assert_eq!(
            report,
            ["delete: still in the file []; fields 0; bookmarks [(\"Part 1\", 0), (\"Part 3\", 1)]", "extract: still in the file []; fields 0; bookmarks []"]
        );
    }

    /// Every annotation written gets a name (/NM) of its own, also when two are written apart in the same second.
    #[test]
    fn annotation_names_are_unique() {
        let note = |x: f32| Annot {
            kind: Kind::Note,
            page: 0,
            rect: [x, 100.0, 22.0, 20.0],
            boxes: vec![],
            strokes: vec![],
            text: "n".into(),
            color: [1.0, 0.8, 0.2],
            width: 1.0,
        };
        let mut doc = sample(&["one"]);
        add_annots(&mut doc, &[note(10.0), note(40.0)]).unwrap();
        add_annots(&mut doc, &[note(70.0)]).unwrap();
        add_annots(&mut doc, &[note(100.0)]).unwrap();
        let back = reload(&doc);
        let names: Vec<Vec<u8>> =
            back.get_page_annotations(page_ids(&back)[0]).unwrap().iter().map(|a| a.get(b"NM").unwrap().as_str().unwrap().to_vec()).collect();
        let mut unique = names.clone();
        unique.sort();
        unique.dedup();
        assert_eq!((names.len(), unique.len()), (4, 4), "{names:?}");
    }

    #[test]
    fn merge_keeps_every_page_and_form() {
        let a = sample(&["a1", "a2"]);
        let b = sample(&["b1"]);
        let f = sample_form();
        let m = merge(vec![a, b, f]).unwrap();
        let back = reload(&m);
        let t = texts(&back);
        assert_eq!(&t[..3], ["a1", "a2", "b1"]);
        assert!(t[3].starts_with("Name"));
        let fl = fields(&back);
        assert_eq!(fl.len(), 2);
        assert!(fl.iter().all(|f| f.page == 3));
    }

    /// H: two copies of one form, merged, stay two forms: a field of the same name would be one field for other
    /// readers (typing in one copy fills the other).
    #[test]
    fn merged_copies_of_a_form_keep_their_own_fields() {
        let m = merge(vec![sample_form(), sample_form(), sample_form()]).unwrap();
        let back = reload(&m);
        let fl = fields(&back);
        assert_eq!(fl.len(), 6);
        let mut names: Vec<&str> = fl.iter().map(|f| f.name.as_str()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 6, "names: {:?}", fl.iter().map(|f| &f.name).collect::<Vec<_>>());
        // the first copy keeps its names
        assert!(fl.iter().any(|f| f.name == "name" && f.page == 0) && fl.iter().any(|f| f.name == "agree" && f.page == 0));
    }

    #[test]
    fn outline_is_read() {
        let doc = reload(&with_outline(sample(&["x", "y", "z"])));
        let o = outline(&doc);
        assert_eq!(o.len(), 3);
        assert_eq!((o[2].title.as_str(), o[2].page, o[2].level), ("Part 3", 2, 0));
    }

    fn all_kinds() -> Vec<Annot> {
        let base =
            Annot { kind: Kind::Highlight, page: 0, rect: [0.0; 4], boxes: vec![], strokes: vec![], text: String::new(), color: [1.0, 0.85, 0.2], width: 2.0 };
        vec![
            Annot { boxes: vec![[60.0, 66.0, 40.0, 18.0], [60.0, 88.0, 30.0, 18.0]], ..base.clone() },
            Annot { kind: Kind::Note, rect: [300.0, 100.0, 22.0, 20.0], text: "Check this — été".into(), ..base.clone() },
            Annot {
                kind: Kind::Ink,
                rect: [100.0, 200.0, 50.0, 30.0],
                strokes: vec![vec![[0.0, 0.0], [0.5, 1.0], [1.0, 0.2]]],
                color: [0.0, 0.3, 0.9],
                ..base.clone()
            },
            Annot {
                kind: Kind::Text,
                page: 1,
                rect: [80.0, 300.0, 160.0, 60.0],
                text: "Hello (world) \\ café".into(),
                color: [0.0, 0.0, 0.0],
                width: 12.0,
                ..base.clone()
            },
            Annot {
                kind: Kind::Signature,
                page: 1,
                rect: [300.0, 600.0, 120.0, 40.0],
                strokes: vec![vec![[0.0, 0.8], [0.3, 0.1], [0.6, 0.9], [1.0, 0.3]]],
                color: [0.05, 0.1, 0.4],
                width: 1.6,
                ..base
            },
        ]
    }

    /// A line under the words, a line through them: drawn by Windows where they should be, and nowhere else.
    #[test]
    fn words_are_underlined_and_struck_out() {
        use windows::Win32::{
            Graphics::Imaging::{CLSID_WICImagingFactory, IWICImagingFactory},
            System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
        };
        // SAFETY: COM is started on this thread first.
        let wic: IWICImagingFactory = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap()
        };
        for turn in [0i64, 90] {
            for (kind, name) in [(Kind::Underline, "Underline"), (Kind::StrikeOut, "StrikeOut")] {
                let mut doc = sample(&[""]);
                let page = page_ids(&doc)[0];
                doc.get_dictionary_mut(page).unwrap().set("Rotate", turn);
                let line = [100.0, 300.0, 200.0, 20.0];
                let mark = Annot { kind, page: 0, rect: line, boxes: vec![line], strokes: vec![], text: "words".into(), color: [1.0, 0.0, 0.0], width: 1.0 };
                add_annots(&mut doc, &[mark]).unwrap();
                assert_eq!(read_annots(&doc)[0].subtype, name);
                let shown = crate::render::open(&to_bytes(&doc, None).unwrap(), None).unwrap();
                let (pw, ph) = geometry(&doc, page).size();
                let px = crate::render::draw(&shown, &wic, 0, pw as u32, ph as u32, false, &mut true).unwrap();
                let red: Vec<(u32, u32)> = px
                    .data
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p[2] > 150 && p[0] < 160)
                    .map(|(n, _)| (n as u32 % px.w, n as u32 / px.w))
                    .collect();
                let (y0, y1) = if kind == Kind::Underline { (317, 321) } else { (309, 313) };
                assert!(red.len() >= 190 && red.iter().all(|(x, y)| (99..=301).contains(x) && (y0..=y1).contains(y)), "{name} {turn}: {:?}", red.first());
            }
        }
    }

    #[test]
    fn annotations_are_written_and_read_back() {
        let mut doc = sample(&["first page", "second page"]);
        add_annots(&mut doc, &all_kinds()).unwrap();
        let back = reload(&doc);
        let a = read_annots(&back);
        let kinds: Vec<(usize, &str)> = a.iter().map(|a| (a.page, a.subtype.as_str())).collect();
        assert_eq!(kinds, [(0, "Highlight"), (0, "Text"), (0, "Ink"), (1, "FreeText"), (1, "Stamp")]);
        assert!(a.iter().all(|a| a.has_appearance));
        assert_eq!(a[1].contents, "Check this — été");
        assert_eq!(a[3].contents, "Hello (world) \\ café");
        // the highlight covers both lines: x 60..100, y from 842-106 to 842-66
        let r = a[0].rect;
        assert!((r[0] - 60.0).abs() < 0.01 && (r[2] - 100.0).abs() < 0.01 && (r[1] - 736.0).abs() < 0.01 && (r[3] - 776.0).abs() < 0.01);
        // the signature is where it was placed: strokes from y 604 to 636 (view), so 206..238 in PDF, padded by 1.6
        let s = a[4].rect;
        assert!((s[1] - 204.4).abs() < 0.01 && (s[3] - 239.6).abs() < 0.01, "{s:?}");
        assert!((s[0] - (300.0 - 1.6)).abs() < 0.01 && (s[2] - (420.0 + 1.6)).abs() < 0.01);
        // a second save keeps them (and adds)
        let mut again = back.clone();
        add_annots(&mut again, &all_kinds()[..1]).unwrap();
        assert_eq!(read_annots(&reload(&again)).len(), 6);
    }

    #[test]
    fn annotations_on_a_turned_page() {
        let mut doc = sample(&["x"]);
        rotate_pages(&mut doc, &[0], 90).unwrap();
        let note = Annot {
            kind: Kind::Note,
            page: 0,
            rect: [10.0, 20.0, 22.0, 20.0],
            boxes: vec![],
            strokes: vec![],
            text: "n".into(),
            color: [1.0, 0.8, 0.2],
            width: 1.0,
        };
        add_annots(&mut doc, &[note]).unwrap();
        let a = read_annots(&reload(&doc));
        // view (10, 20) on a page turned 90°: PDF x = 20, y = 10
        assert_eq!(a[0].rect, [20.0, 10.0, 40.0, 32.0]);
    }

    #[test]
    fn forms_are_found_and_filled() {
        let mut doc = sample_form();
        let f = fields(&doc);
        assert_eq!(f.len(), 2);
        let name = f.iter().find(|f| f.name == "name").unwrap().clone();
        let agree = f.iter().find(|f| f.name == "agree").unwrap().clone();
        assert!(name.kind == FieldKind::Text && agree.kind == FieldKind::Check && !agree.on && name.value.is_empty());
        fill(&mut doc, &[(name.id, FieldValue::Text("Ada Lovelace".into())), (agree.id, FieldValue::Check(true))]).unwrap();
        let back = reload(&doc);
        let f = fields(&back);
        assert_eq!(f.iter().find(|f| f.name == "name").unwrap().value, "Ada Lovelace");
        assert!(f.iter().find(|f| f.name == "agree").unwrap().on);
        // unchecking writes "Off"
        let mut doc = back;
        fill(&mut doc, &[(agree.id, FieldValue::Check(false))]).unwrap();
        assert!(!fields(&reload(&doc)).iter().find(|f| f.name == "agree").unwrap().on);
    }

    // ---- forms as other programs write them: radio buttons, drop-down lists, list boxes ----

    /// A PDF file written by hand, byte by byte, as another program would: `objs[k]` is object k + 1, object 1 is
    /// the catalog. The cross-reference table is exact.
    fn raw_pdf(objs: &[String]) -> Vec<u8> {
        let mut out = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
        let mut at = Vec::new();
        for (k, o) in objs.iter().enumerate() {
            at.push(out.len());
            out.extend(format!("{} 0 obj\n{o}\nendobj\n", k + 1).as_bytes());
        }
        let xref = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
        for o in at {
            out.extend(format!("{o:010} 00000 n \n").as_bytes());
        }
        out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).as_bytes());
        out
    }

    /// A stream object: its dictionary entries and its content (the length is counted).
    fn raw_stream(dict: &str, content: &str) -> String {
        format!("<< {dict} /Length {} >>\nstream\n{content}\nendstream", content.len())
    }

    /// One page with a group of three radio buttons ("size", one must stay chosen), a drop-down list ("country",
    /// an option whose value differs from its text), a list box allowing several choices ("toppings"), a drop-down
    /// one can type in ("city", holding a typed value), a read-only text field ("ref"), a list whose options share
    /// a value ("answer", told apart by /I), and two radio buttons with no look of their own ("pay").
    pub(super) fn crafted_form() -> Vec<u8> {
        let w = |rest: &str| format!("<< /Type /Annot /Subtype /Widget /P 3 0 R /F 4 {rest} >>");
        let radio = |state: &str, x: i32| {
            w(&format!("/Parent 4 0 R /Rect [{x} 700 {} 714] /AS /Off /MK << /CA (l) >> /AP << /N << /{state} 13 0 R /Off 14 0 R >> >>", x + 14))
        };
        let objs = vec![
            "<< /Type /Catalog /Pages 2 0 R /AcroForm << /Fields [4 0 R 8 0 R 9 0 R 10 0 R 15 0 R 16 0 R 17 0 R] /DA (/Helv 0 Tf 0 g) /DR << /Font << /Helv 11 0 R >> >> >> >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 612 792] >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /Contents 12 0 R /Annots [5 0 R 6 0 R 7 0 R 8 0 R 9 0 R 10 0 R 15 0 R 16 0 R 18 0 R 19 0 R] >>".to_string(),
            "<< /FT /Btn /Ff 49152 /T (size) /V /Off /Kids [5 0 R 6 0 R 7 0 R] >>".to_string(),
            radio("Small", 100),
            radio("Medium", 140),
            radio("Large", 180),
            w("/FT /Ch /Ff 131072 /T (country) /Rect [100 640 260 660] /DA (/Helv 10 Tf 0 g) /Opt [(France) [(DE) (Germany)] (Italy)] /V (Italy)"),
            w("/FT /Ch /Ff 2097152 /T (toppings) /Rect [100 520 260 620] /DA (/Helv 10 Tf 0 g) /Opt [(Cheese) (Olives) (Basil) (Garlic)] /V [(Olives)] /I [1]"),
            w("/FT /Ch /Ff 393216 /T (city) /Rect [100 480 260 500] /DA (/Helv 10 Tf 0 g) /Opt [(Paris) (Lyon)] /V (Nantes)"),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_string(),
            raw_stream("", "q Q"),
            raw_stream("/Type /XObject /Subtype /Form /BBox [0 0 14 14]", "0 g 4 4 6 6 re f"),
            raw_stream("/Type /XObject /Subtype /Form /BBox [0 0 14 14]", ""),
            w("/FT /Tx /Ff 1 /T (ref) /Rect [300 700 400 720] /V (A-17)"),
            w("/FT /Ch /T (answer) /Rect [300 520 400 620] /Opt [[(1) (One)] [(1) (Uno)] [(2) (Two)]] /V (1) /I [1]"),
            "<< /FT /Btn /Ff 32768 /T (pay) /Kids [18 0 R 19 0 R] >>".to_string(),
            w("/Parent 17 0 R /Rect [300 640 312 652]"),
            w("/Parent 17 0 R /Rect [340 640 352 652]"),
        ];
        raw_pdf(&objs)
    }

    /// Runs `f` on a thread of its own: its result, or None when it takes longer than `secs` (it is left running).
    fn within<T: Send + 'static>(secs: f32, f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(f());
        });
        rx.recv_timeout(std::time::Duration::from_secs_f32(secs)).ok()
    }

    /// One page whose two bookmarks loop: the second's next is the first (`holds_itself`: the first also holds
    /// itself). A broken file must not make the bookmarks endless.
    fn looping_outline(holds_itself: bool) -> Vec<u8> {
        let inside = if holds_itself { "/First 5 0 R /Last 5 0 R" } else { "" };
        raw_pdf(&[
            "<< /Type /Catalog /Pages 2 0 R /Outlines 4 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 612 792] >>".to_string(),
            "<< /Type /Page /Parent 2 0 R >>".to_string(),
            "<< /Type /Outlines /First 5 0 R /Last 6 0 R /Count 2 >>".to_string(),
            format!("<< /Title (One) /Parent 4 0 R /Next 6 0 R {inside} /Dest [3 0 R /Fit] >>"),
            "<< /Title (Two) /Parent 4 0 R /Prev 5 0 R /Next 5 0 R /Dest [3 0 R /Fit] >>".to_string(),
        ])
    }

    /// I: bookmarks that loop are read once each, at once.
    #[test]
    fn looping_bookmarks_end() {
        for holds_itself in [false, true] {
            let doc = load(&looping_outline(holds_itself), None).unwrap();
            // (short: an endless list grows by hundreds of megabytes a second)
            let o = within(0.3, move || outline(&doc)).unwrap_or_else(|| panic!("the bookmarks never end (holds itself: {holds_itself})"));
            assert_eq!(o.iter().map(|o| o.title.as_str()).collect::<Vec<_>>(), ["One", "Two"], "holds itself: {holds_itself}");
        }
    }

    /// J: form fields that hold themselves are read once each, at once.
    #[test]
    fn looping_fields_end() {
        let bytes = raw_pdf(&[
            "<< /Type /Catalog /Pages 2 0 R /AcroForm << /Fields [4 0 R] >> >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 612 792] >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /Annots [5 0 R] >>".to_string(),
            "<< /T (loop) /FT /Tx /Kids [4 0 R 4 0 R 5 0 R] >>".to_string(),
            "<< /Type /Annot /Subtype /Widget /T (box) /Parent 4 0 R /Rect [10 10 100 30] /P 3 0 R >>".to_string(),
        ]);
        let doc = load(&bytes, None).unwrap();
        let f = within(5.0, move || fields(&doc)).expect("the fields never end");
        assert_eq!(f.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["loop.box"]);
        let mut doc = load(&bytes, None).unwrap();
        let id = f[0].id;
        within(5.0, move || fill(&mut doc, &[(id, FieldValue::Text("x".into()))])).expect("filling never ends").unwrap();
    }

    #[test]
    fn every_kind_of_form_field_is_offered() {
        let doc = load(&crafted_form(), None).unwrap();
        let names: Vec<String> = fields(&doc).iter().map(|f| f.name.clone()).collect();
        for want in ["size", "country", "toppings", "city", "ref", "answer", "pay"] {
            assert!(names.iter().any(|n| n == want), "{want} is not offered: {names:?}");
        }
    }

    fn named<'a>(all: &'a [Field], name: &str) -> Vec<&'a Field> {
        all.iter().filter(|f| f.name == name).collect()
    }

    fn place(all: &[Field], f: &Field) -> usize {
        all.iter().position(|g| g.widget == f.widget).unwrap()
    }

    /// The texts a widget's look draws (its Tj strings, in Windows' Latin encoding), and how many rectangles it
    /// fills in color (the rows marked in a list box).
    fn drawn(doc: &Document, widget: ObjectId) -> (Vec<Vec<u8>>, usize) {
        let ap = doc.get_dictionary(widget).unwrap().get(b"AP").unwrap();
        let n = deref(doc, ap).as_dict().unwrap().get(b"N").unwrap();
        let s = deref(doc, n).as_stream().unwrap();
        let data = s.decompressed_content().unwrap_or_else(|_| s.content.clone());
        let ops = Content::decode(&data).unwrap().operations;
        let texts = ops.iter().filter(|o| o.operator == "Tj").filter_map(|o| o.operands.first().and_then(|x| x.as_str().ok()).map(<[u8]>::to_vec)).collect();
        (texts, ops.iter().filter(|o| o.operator == "rg").count())
    }

    fn value_text(doc: &Document, id: ObjectId) -> Option<String> {
        doc.get_dictionary(id).unwrap().get(b"V").ok().and_then(|v| decode_text_string(v).ok())
    }

    #[test]
    fn crafted_form_is_read_as_the_specification_says() {
        let doc = load(&crafted_form(), None).unwrap();
        let all = fields(&doc);
        // three radio buttons, each with its own state; none chosen yet
        let size = named(&all, "size");
        let states: Vec<(FieldKind, &[u8], bool)> = size.iter().map(|f| (f.kind, f.state.as_slice(), f.on)).collect();
        assert_eq!(states, [(FieldKind::Radio, &b"Small"[..], false), (FieldKind::Radio, &b"Medium"[..], false), (FieldKind::Radio, &b"Large"[..], false)]);
        assert!(size.iter().all(|f| f.id == size[0].id && f.page == 0));
        assert_eq!(current(&all, place(&all, size[0])), Some(FieldValue::Radio(None)));
        // a drop-down list: each option's value and text; "Italy" chosen
        let country = named(&all, "country")[0];
        assert_eq!(country.kind, FieldKind::Combo);
        let opts: Vec<(&str, &str)> = country.options.iter().map(|o| (o.0.as_str(), o.1.as_str())).collect();
        assert_eq!(opts, [("France", "France"), ("DE", "Germany"), ("Italy", "Italy")]);
        assert_eq!(current(&all, place(&all, country)), Some(FieldValue::Choice(vec![2])));
        assert!(!country.typed() && !country.multi());
        // a list box allowing several choices: "Olives"
        let toppings = named(&all, "toppings")[0];
        assert!(toppings.kind == FieldKind::List && toppings.multi());
        assert_eq!(toppings.chosen, [1]);
        // a drop-down one types in, holding a value that is none of its options
        let city = named(&all, "city")[0];
        assert!(city.typed() && city.chosen.is_empty());
        assert_eq!(current(&all, place(&all, city)), Some(FieldValue::Text("Nantes".into())));
        // read-only: shown, never changed
        let r = named(&all, "ref")[0];
        assert!(r.locked() && r.value == "A-17");
        assert!(!country.locked());
        // two options share the value "1": /I says the second one ("Uno") is chosen
        assert_eq!(named(&all, "answer")[0].chosen, [1]);
        // radio buttons with no look of their own: their places as states
        let pay: Vec<&[u8]> = named(&all, "pay").iter().map(|f| f.state.as_slice()).collect();
        assert_eq!(pay, [&b"0"[..], &b"1"[..]]);
    }

    #[test]
    fn radio_buttons_are_chosen_one_at_a_time() {
        let mut doc = load(&crafted_form(), None).unwrap();
        let all = fields(&doc);
        let id = named(&all, "size")[0].id;
        fill(&mut doc, &[(id, FieldValue::Radio(Some(b"Medium".to_vec())))]).unwrap();
        let back = reload(&doc);
        let all = fields(&back);
        let size = named(&all, "size");
        assert_eq!(size.iter().map(|f| f.on).collect::<Vec<_>>(), [false, true, false]);
        // the value is on the field (/V), each button shows its own state or Off (/AS)
        assert_eq!(back.get_dictionary(id).unwrap().get(b"V").unwrap().as_name().unwrap(), b"Medium");
        let shown: Vec<&[u8]> = size.iter().map(|f| back.get_dictionary(f.widget).unwrap().get(b"AS").unwrap().as_name().unwrap()).collect();
        assert_eq!(shown, [&b"Off"[..], &b"Medium"[..], &b"Off"[..]]);
        // the file's own looks are kept
        let ap = back.get_dictionary(size[1].widget).unwrap().get(b"AP").unwrap();
        let n = deref(&back, deref(&back, ap).as_dict().unwrap().get(b"N").unwrap()).as_dict().unwrap();
        assert!(n.has(b"Medium") && n.has(b"Off") && n.len() == 2);
        // another button: it alone is chosen; the chosen one clicked again stays chosen (NoToggleToOff)
        let cur = current(&all, place(&all, size[2])).unwrap();
        assert_eq!(cur, FieldValue::Radio(Some(b"Medium".to_vec())));
        assert_eq!(radio_click(size[2], &cur), Some(FieldValue::Radio(Some(b"Large".to_vec()))));
        assert_eq!(radio_click(size[1], &cur), None);
        // a group that may be emptied, whose buttons have no look: one is drawn, and a second click empties it
        let pay = named(&all, "pay");
        let v = radio_click(pay[1], &FieldValue::Radio(None)).unwrap();
        let mut doc = back.clone();
        fill(&mut doc, &[(pay[1].id, v.clone())]).unwrap();
        let again = reload(&doc);
        let all = fields(&again);
        assert_eq!(named(&all, "pay").iter().map(|f| f.on).collect::<Vec<_>>(), [false, true]);
        let ap = again.get_dictionary(pay[1].widget).unwrap().get(b"AP").unwrap();
        assert!(deref(&again, deref(&again, ap).as_dict().unwrap().get(b"N").unwrap()).as_dict().unwrap().has(b"1"));
        let none = radio_click(pay[1], &v).unwrap();
        assert_eq!(none, FieldValue::Radio(None));
        let mut doc = again.clone();
        fill(&mut doc, &[(pay[1].id, none)]).unwrap();
        let empty = reload(&doc);
        assert_eq!(empty.get_dictionary(pay[1].id).unwrap().get(b"V").unwrap().as_name().unwrap(), b"Off");
        assert!(named(&fields(&empty), "pay").iter().all(|f| !f.on));
        // the other group is untouched
        assert!(named(&fields(&empty), "size")[1].on);
    }

    #[test]
    fn choices_are_written_with_their_values() {
        let mut doc = load(&crafted_form(), None).unwrap();
        let all = fields(&doc);
        let [country, toppings, answer, city] = ["country", "toppings", "answer", "city"].map(|n| named(&all, n)[0].clone());
        // a list allowing several: a pick adds an option, a second pick removes it
        let cur = current(&all, place(&all, &toppings)).unwrap();
        let more = choice_pick(&toppings, &cur, 2);
        assert_eq!(more, FieldValue::Choice(vec![1, 2]));
        assert_eq!(choice_pick(&toppings, &more, 1), FieldValue::Choice(vec![2]));
        // a drop-down: the option picked replaces the other
        let de = choice_pick(&country, &current(&all, place(&all, &country)).unwrap(), 1);
        assert_eq!(de, FieldValue::Choice(vec![1]));
        fill(
            &mut doc,
            &[
                (country.id, de),
                (toppings.id, FieldValue::Choice(vec![2, 0])),
                (answer.id, FieldValue::Choice(vec![1])),
                (city.id, FieldValue::Text("Rennes".into())),
            ],
        )
        .unwrap();
        let back = reload(&doc);
        // the value written is the option's value; its text is what the box shows
        assert_eq!(value_text(&back, country.id).as_deref(), Some("DE"));
        assert!(back.get_dictionary(country.id).unwrap().get(b"I").is_err());
        assert_eq!(drawn(&back, country.widget).0, [winansi("Germany")]);
        // several chosen: an array of values, and /I with their places in order
        let v = back.get_dictionary(toppings.id).unwrap().get(b"V").unwrap().as_array().unwrap();
        assert_eq!(v.iter().map(|s| decode_text_string(s).unwrap()).collect::<Vec<_>>(), ["Cheese", "Basil"]);
        let i: Vec<i64> = back.get_dictionary(toppings.id).unwrap().get(b"I").unwrap().as_array().unwrap().iter().map(|k| k.as_i64().unwrap()).collect();
        assert_eq!(i, [0, 2]);
        // the list box shows its four rows, two of them marked
        let (rows, marked) = drawn(&back, toppings.widget);
        assert_eq!(rows, ["Cheese", "Olives", "Basil", "Garlic"].map(winansi));
        assert_eq!(marked, 2);
        // options sharing a value: /I keeps which one
        assert_eq!(value_text(&back, answer.id).as_deref(), Some("1"));
        // a typed value: written as typed, no option chosen
        assert_eq!(value_text(&back, city.id).as_deref(), Some("Rennes"));
        assert!(back.get_dictionary(city.id).unwrap().get(b"I").is_err());
        assert_eq!(drawn(&back, city.widget).0, [winansi("Rennes")]);
        // read back as chosen
        let all = fields(&back);
        assert_eq!(named(&all, "country")[0].chosen, [1]);
        assert_eq!(named(&all, "toppings")[0].chosen, [0, 2]);
        assert_eq!(named(&all, "answer")[0].chosen, [1]);
        assert_eq!(named(&all, "city")[0].value, "Rennes");
        // nothing chosen in a list box: no value at all
        let mut doc = back.clone();
        fill(&mut doc, &[(toppings.id, FieldValue::Choice(vec![]))]).unwrap();
        let none = reload(&doc);
        let d = none.get_dictionary(toppings.id).unwrap();
        assert!(d.get(b"V").is_err() && d.get(b"I").is_err());
        assert!(fields(&none).iter().find(|f| f.name == "toppings").unwrap().chosen.is_empty());
        // the form asks other readers to draw the fields again, as they like
        let form = deref(&none, none.catalog().unwrap().get(b"AcroForm").unwrap()).as_dict().unwrap();
        assert!(form.get(b"NeedAppearances").unwrap().as_bool().unwrap());
    }

    /// Windows' engine, which draws the pages here, shows the values filled: the radio button chosen, the
    /// option picked, the rows marked.
    #[test]
    fn filled_choices_show_in_windows_engine() {
        use windows::Win32::{
            Graphics::Imaging::{CLSID_WICImagingFactory, IWICImagingFactory},
            System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
        };
        let wic: IWICImagingFactory = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap()
        };
        // dark pixels in a PDF rectangle (x0, y0, x1, y1) of the 612 × 792 page drawn at one pixel per point
        let ink = |bytes: &[u8], r: [u32; 4]| {
            let d = crate::render::open(bytes, None).unwrap();
            let px = crate::render::draw(&d, &wic, 0, 612, 792, false, &mut true).unwrap();
            let mut n = 0;
            for y in (792 - r[3])..(792 - r[1]) {
                for x in r[0]..r[2] {
                    let k = ((y * px.w + x) * 4) as usize;
                    n += usize::from(px.data[k] < 100 && px.data[k + 3] > 200);
                }
            }
            n
        };
        let before = crafted_form();
        let (small, medium, country, garlic) = ([101, 701, 113, 713], [141, 701, 153, 713], [101, 641, 259, 659], [101, 520, 259, 584]);
        assert_eq!(ink(&before, medium), 0, "no button chosen yet");
        let mut doc = load(&before, None).unwrap();
        let all = fields(&doc);
        let [size, country_f, toppings] = ["size", "country", "toppings"].map(|n| named(&all, n)[0].id);
        fill(
            &mut doc,
            &[(size, FieldValue::Radio(Some(b"Medium".to_vec()))), (country_f, FieldValue::Choice(vec![1])), (toppings, FieldValue::Choice(vec![3]))],
        )
        .unwrap();
        let after = to_bytes(&doc, None).unwrap();
        assert!(ink(&after, medium) > 10, "the chosen button shows");
        assert_eq!(ink(&after, small), 0);
        assert!(ink(&after, country) > 40, "the option's text shows");
        // rows 2 to 4 of the list ("Basil", "Garlic"…) are below its first two
        assert!(ink(&after, garlic) > 20, "the list's rows show");
    }

    /// D: what is typed in a password field is never written in the file (12.7.4.3): no value, and the box shows
    /// only stars.
    /// A form made on a page shown turned: what is typed reads along its box, for each turn, not across it.
    #[test]
    fn a_field_on_a_turned_page_is_filled_the_right_way() {
        use windows::Win32::{
            Graphics::Imaging::{CLSID_WICImagingFactory, IWICImagingFactory},
            System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
        };
        // SAFETY: COM is started on this thread first.
        let wic: IWICImagingFactory = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap()
        };
        for turn in [0i64, 90, 180, 270] {
            let mut doc = sample_form();
            let page = page_ids(&doc)[0];
            doc.get_dictionary_mut(page).unwrap().set("Rotate", turn);
            let field = fields(&doc).into_iter().find(|f| f.name == "name").unwrap();
            // 200 wide and 24 high as the page is shown
            let g = geometry(&doc, page);
            let r = g.pdf_rect([100.0, 300.0, 200.0, 24.0]);
            let w = doc.get_dictionary_mut(field.widget).unwrap();
            w.set("Rect", Object::Array(rect_obj(r)));
            w.set("MK", dictionary! { "R" => turn });
            fill(&mut doc, &[(field.id, FieldValue::Text("written along".into()))]).unwrap();
            let shown = crate::render::open(&to_bytes(&doc, None).unwrap(), None).unwrap();
            let (pw, ph) = g.size();
            let px = crate::render::draw(&shown, &wic, 0, pw as u32, ph as u32, false, &mut true).unwrap();
            let (mut x, mut y) = ((u32::MAX, 0), (u32::MAX, 0));
            for (n, p) in px.data.as_chunks::<4>().0.iter().enumerate() {
                let (cx, cy) = (n as u32 % px.w, n as u32 / px.w);
                if p[0] < 120 && (102..298).contains(&cx) && (302..322).contains(&cy) {
                    x = (x.0.min(cx), x.1.max(cx));
                    y = (y.0.min(cy), y.1.max(cy));
                }
            }
            assert!(x.0 < 115 && x.1 > x.0 + 50 && x.1 < 220 && y.1 > y.0 + 5, "/R {turn}: {x:?} {y:?}");
        }
    }

    #[test]
    fn a_password_typed_is_never_written() {
        let bytes = raw_pdf(&[
            "<< /Type /Catalog /Pages 2 0 R /AcroForm << /Fields [4 0 R] >> >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 612 792] >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /Annots [4 0 R] >>".to_string(),
            "<< /Type /Annot /Subtype /Widget /P 3 0 R /FT /Tx /Ff 8192 /T (pin) /Rect [100 700 300 720] >>".to_string(),
        ]);
        let mut doc = load(&bytes, None).unwrap();
        let f = fields(&doc);
        assert!(f[0].password());
        fill(&mut doc, &[(f[0].id, FieldValue::Text("hunter2".into()))]).unwrap();
        let out = to_bytes(&doc, None).unwrap();
        assert!(!leaks(&out, "hunter2"), "the password is in the file");
        let back = load(&out, None).unwrap();
        assert!(back.get_dictionary(f[0].id).unwrap().get(b"V").is_err());
        assert_eq!(drawn(&back, f[0].widget).0, [b"*******".to_vec()]);
    }

    #[test]
    fn a_list_box_shows_the_option_chosen() {
        // ten options, four rows: the first chosen is scrolled into view, a visible one moves nothing
        assert_eq!(list_top(10, &[7], 0, 4), 6);
        assert_eq!(list_top(10, &[2], 0, 4), 0);
        assert_eq!(list_top(10, &[5], 3, 4), 3);
        assert_eq!(list_top(10, &[1], 5, 4), 1);
        assert_eq!(list_top(3, &[], 5, 4), 0);
        assert_eq!(list_rows(100.0), (10.0, 12.0, 8));
        assert_eq!(list_rows(1.0).2, 1);
    }

    #[test]
    fn protected_files_need_their_password_and_stay_protected() {
        let doc = sample(&["secret page"]);
        let bytes = to_bytes(&doc, Some("hunter2")).unwrap();
        assert_eq!(load(&bytes, None).unwrap_err(), LoadError::Password);
        assert_eq!(load(&bytes, Some("wrong")).unwrap_err(), LoadError::Password);
        let open = load(&bytes, Some("hunter2")).unwrap();
        assert_eq!(texts(&open), ["secret page"]);
        // saved again with the password: still protected
        let again = to_bytes(&open, Some("hunter2")).unwrap();
        assert_eq!(load(&again, None).unwrap_err(), LoadError::Password);
    }

    // ---- P2: a protected file saved again keeps its protection as it was ----

    /// "No printing, no copying": what an author restricting a file usually sets.
    fn restricted() -> Permissions {
        Permissions::all() - Permissions::PRINTABLE - Permissions::PRINTABLE_IN_HIGH_QUALITY - Permissions::COPYABLE
    }

    /// A one-page file protected as another program would: `kind` "rc4" (V2, 128-bit), "aes128" (V4) or "aes256"
    /// (V5, revision 6), with its own owner password.
    fn protected(kind: &str, user: &str, owner: &str, perms: Permissions) -> Vec<u8> {
        use lopdf::encryption::crypt_filters::{Aes128CryptFilter, Aes256CryptFilter, CryptFilter};
        use std::{collections::BTreeMap, sync::Arc};
        let mut d = sample(&["secret page"]);
        ensure_id(&mut d);
        let key = [0x5Au8; 32];
        let filters = |f: Arc<dyn CryptFilter>| BTreeMap::from([(b"StdCF".to_vec(), f)]);
        let version = match kind {
            "rc4" => EncryptionVersion::V2 { document: &d, owner_password: owner, user_password: user, key_length: 128, permissions: perms },
            "aes128" => EncryptionVersion::V4 {
                document: &d,
                encrypt_metadata: true,
                crypt_filters: filters(Arc::new(Aes128CryptFilter)),
                stream_filter: b"StdCF".to_vec(),
                string_filter: b"StdCF".to_vec(),
                owner_password: owner,
                user_password: user,
                permissions: perms,
            },
            _ => EncryptionVersion::V5 {
                encrypt_metadata: true,
                crypt_filters: filters(Arc::new(Aes256CryptFilter)),
                file_encryption_key: &key,
                stream_filter: b"StdCF".to_vec(),
                string_filter: b"StdCF".to_vec(),
                owner_password: owner,
                user_password: user,
                permissions: perms,
            },
        };
        let state = EncryptionState::try_from(version).unwrap();
        d.encrypt(&state).unwrap();
        let mut out = Vec::new();
        d.save_to(&mut out).unwrap();
        out
    }

    /// The protection a file was opened with.
    fn protection(doc: &Document) -> (i64, i64, Option<usize>, Permissions, Vec<u8>) {
        let s = doc.encryption_state.as_ref().expect("protected");
        (s.version(), s.revision(), s.key_length(), s.permissions(), s.owner_value().to_vec())
    }

    #[test]
    fn p2_saving_keeps_algorithm_permissions_and_owner_password() {
        for (kind, version) in [("rc4", 2), ("aes128", 4), ("aes256", 5)] {
            let bytes = protected(kind, "user", "owner-secret", restricted());
            let open = load(&bytes, Some("user")).unwrap();
            let was = protection(&open);
            assert_eq!(was.0, version, "{kind}: the test file itself");
            // an edit, then a save with the password the person typed
            let mut edited = open.clone();
            rotate_pages(&mut edited, &[0], 90).unwrap();
            let again = to_bytes(&edited, Some("user")).unwrap();
            assert_eq!(load(&again, None).unwrap_err(), LoadError::Password, "{kind}: still protected");
            let back = load(&again, Some("user")).unwrap();
            assert_eq!(texts(&back), ["secret page"], "{kind}");
            let now = protection(&back);
            assert_eq!((now.0, now.1, now.2), (was.0, was.1, was.2), "{kind}: same algorithm, never weaker");
            assert_eq!(now.3, was.3, "{kind}: the author's permissions (no printing, no copying)");
            assert!(!now.3.contains(Permissions::PRINTABLE), "{kind}");
            assert_eq!(now.4, was.4, "{kind}: the owner password is the author's, not the user password");
            assert!(load(&again, Some("owner-secret")).is_ok(), "{kind}: the owner password still opens it");
        }
    }

    #[test]
    fn p2_a_file_that_opens_without_a_password_keeps_its_restrictions() {
        // empty user password: anyone opens it, only the author may print or copy
        let bytes = protected("aes256", "", "owner-secret", restricted());
        let open = load(&bytes, None).unwrap();
        let was = protection(&open);
        let again = to_bytes(&open, None).unwrap();
        let back = load(&again, None).unwrap();
        assert!(back.encryption_state.is_some(), "the restrictions are not dropped");
        assert_eq!(protection(&back), was);
    }

    #[test]
    fn p2_a_protection_that_cannot_be_written_again_is_never_weakened() {
        let mut doc = sample(&["secret page"]);
        assert_eq!(protection_problem(&doc), None);
        // a protection lopdf cannot write (no version): said, and no file comes out weaker
        doc.encryption_state = Some(EncryptionState::default());
        assert!(protection_problem(&doc).is_some());
        assert!(to_bytes(&doc, Some("pw")).is_err());
        // only when the person chooses it: a copy without protection
        let plain = to_bytes_unprotected(&doc).unwrap();
        let back = load(&plain, None).unwrap();
        assert!(back.encryption_state.is_none());
        assert_eq!(texts(&back), ["secret page"]);
        // a real protected file: nothing to say
        let open = load(&protected("aes256", "user", "owner-secret", restricted()), Some("user")).unwrap();
        assert_eq!(protection_problem(&open), None);
    }

    /// A file protected here (it had no protection) is AES-256 of PDF 2.0, a key of its own each time, and is shown here
    /// with its password. So are those of other programs, which Windows' engine alone refuses.
    #[test]
    fn p2_a_new_protection_opens_here() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        use crate::render::{LoadFail, open};
        // (letters of every alphabet can be typed)
        for pw in ["hunter2", "zażółć gęślą", "パスワード"] {
            let bytes = to_bytes(&sample(&["secret page"]), Some(pw)).unwrap();
            let back = load(&bytes, Some(pw)).unwrap();
            assert_eq!((protection(&back).0, protection(&back).1), (5, 6), "AES-256, revision 6");
            assert!(back.encryption_state.as_ref().unwrap().crypt_filters().values().all(|f| f.method() == b"AESV3"));
            assert_eq!(open(&bytes, Some(pw)).unwrap().PageCount().unwrap(), 1);
            assert!(matches!(open(&bytes, None), Err(LoadFail::Password)));
            assert!(matches!(open(&bytes, Some("wrong")), Err(LoadFail::Password)));
            assert!(!bytes.windows(11).any(|w| w == b"secret page"));
        }
        let key = |b: &[u8]| load(b, Some("a")).unwrap().encryption_state.unwrap().file_encryption_key().to_vec();
        let one = || to_bytes(&sample(&["x"]), Some("a")).unwrap();
        assert_ne!(key(&one()), key(&one()));
        for kind in ["rc4", "aes128", "aes256"] {
            let b = protected(kind, "user", "owner-secret", restricted());
            assert!(open(&b, Some("user")).is_ok() && open(&b, Some("owner-secret")).is_ok(), "{kind}");
        }
        // a file that opens without a password but keeps its author's limits
        assert!(open(&protected("aes256", "", "owner-secret", restricted()), None).is_ok());
    }

    #[test]
    fn text_helpers() {
        assert_eq!(winansi("a€é—✓"), vec![b'a', 0x80, 0xe9, 0x97, b'?']);
        assert_eq!(wrap("aaa bbb ccc", text_width_pt("aaa bbb", 10.0) + 0.1, 10.0), vec!["aaa bbb", "ccc"]);
        assert_eq!(wrap("one\ntwo", 1000.0, 10.0), vec!["one", "two"]);
        assert!(pdf_date().starts_with("D:20") && pdf_date().len() == 17);
    }

    #[test]
    fn saving_goes_through_a_temporary_file() {
        let dir = std::env::temp_dir().join(format!("plume-pdf-edit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("out.pdf");
        save(&five(), &p, None).unwrap();
        assert_eq!(texts(&load(&std::fs::read(&p).unwrap(), None).unwrap()).len(), 5);
        assert!(!dir.join("out.pdf.plume-tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Two forms put together, the list of fields of the open one kept in an object of its own (many programs write
    /// it so): every field stays, those of the same name are told apart.
    #[test]
    fn a_form_whose_list_is_an_object_keeps_its_fields_when_merged() {
        let apart = || {
            let mut d = sample_form();
            let form = d.catalog().unwrap().get(b"AcroForm").unwrap().as_reference().unwrap();
            let list = d.get_dictionary(form).unwrap().get(b"Fields").unwrap().clone();
            let list = d.add_object(list);
            d.get_dictionary_mut(form).unwrap().set("Fields", list);
            d
        };
        for (first, second) in [(apart(), sample_form()), (apart(), apart()), (sample_form(), apart())] {
            let m = merge(vec![first, second]).unwrap();
            for doc in [&m, &reload(&m)] {
                let mut names: Vec<String> = fields(doc).into_iter().map(|f| f.name).collect();
                names.sort();
                assert_eq!(names, ["agree", "agree_2", "name", "name_2"]);
            }
        }
    }

    /// The words a text box or a field had before, and a deleted attachment, are not in the file saved.
    #[test]
    fn replaced_words_and_deleted_attachments_leave_the_file() {
        let mut doc = sample_form();
        let boxed = Annot {
            kind: Kind::Text,
            page: 0,
            rect: [100.0, 300.0, 200.0, 40.0],
            boxes: vec![],
            strokes: vec![],
            text: "Salary 4200".into(),
            color: [0.0; 3],
            width: 12.0,
        };
        add_annots(&mut doc, &[boxed]).unwrap();
        let file = doc.add_object(Stream::new(dictionary! { "Type" => "EmbeddedFile" }, b"plan of the vault".to_vec()));
        let spec = doc.add_object(dictionary! { "Type" => "Filespec", "F" => Object::string_literal("plan.txt"), "EF" => dictionary! { "F" => file } });
        let page = page_ids(&doc)[0];
        let clip = doc.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "FileAttachment", "FS" => spec, "Rect" => vec![10.into(), 10.into(), 30.into(), 30.into()],
        });
        let mut all = doc.get_dictionary(page).unwrap().get(b"Annots").unwrap().as_array().unwrap().clone();
        all.push(clip.into());
        doc.get_dictionary_mut(page).unwrap().set("Annots", all);
        let name = fields(&doc).iter().find(|f| f.name == "name").unwrap().id;
        fill(&mut doc, &[(name, FieldValue::Text("Account 7788".into()))]).unwrap();
        let mut doc = reload(&doc);
        let bytes = to_bytes(&doc, None).unwrap();
        assert!(["4200", "7788", "plan of the vault"].iter().all(|w| leaks(&bytes, w)), "what is there now stays");
        let at = |doc: &Document, kind: &str| crate::annots::list(doc).iter().find(|o| o.kind == kind).unwrap().at;
        let k = at(&doc, "FreeText");
        crate::annots::set_text(&mut doc, 0, k, "Salary: ask").unwrap();
        fill(&mut doc, &[(name, FieldValue::Text("Nothing".into()))]).unwrap();
        let k = at(&doc, "FileAttachment");
        crate::annots::delete(&mut doc, 0, k).unwrap();
        for bytes in [to_bytes(&doc, None).unwrap(), to_bytes_unprotected(&doc).unwrap()] {
            for gone in ["4200", "7788", "plan of the vault"] {
                assert!(!leaks(&bytes, gone), "{gone} is still in the file");
            }
            assert!(leaks(&bytes, "Salary: ask") && leaks(&bytes, "Nothing"));
        }
    }

    /// What a file holds is still all there after a save, protected or not: only what nothing leads to is left out.
    /// An object called by another generation than its own (some programs write it so) is not taken for lost.
    #[test]
    fn a_save_keeps_everything_the_file_uses() {
        let mut doc = append_all(with_outline(five()), sample_form());
        let info = doc.add_object(dictionary! { "Title" => Object::string_literal("A title") });
        doc.trailer.set("Info", info);
        let lost = doc.add_object(Object::string_literal("nobody"));
        let old = page_ids(&doc)[1];
        let content = doc.get_dictionary(old).unwrap().get(b"Contents").unwrap().as_reference().unwrap();
        doc.get_dictionary_mut(old).unwrap().set("Contents", Object::Reference((content.0, 3)));
        for pw in [None, Some("pw")] {
            let back = load(&to_bytes(&doc, pw).unwrap(), pw).unwrap();
            assert_eq!(page_ids(&back).len(), 6);
            assert_eq!(texts(&back)[4], "five");
            assert_eq!(outline(&back).len(), 5);
            assert_eq!(fields(&back).len(), 2);
            assert!(back.objects.contains_key(&content) && !back.objects.contains_key(&lost));
            let info = back.trailer.get(b"Info").map(|i| deref(&back, i).as_dict().unwrap().clone()).unwrap();
            assert_eq!(info.get(b"Title").unwrap().as_str().unwrap(), b"A title");
        }
        // the document in the window is as it was
        assert!(doc.objects.contains_key(&lost));
    }

    fn append_all(mut doc: Document, other: Document) -> Document {
        append(&mut doc, other).unwrap();
        doc
    }

    /// The form also described in the XML of another form technology: once filled here, only the values written here
    /// count. A file only looked at or annotated keeps both.
    #[test]
    fn a_form_filled_here_has_one_set_of_values() {
        let mut doc = sample_form();
        let form = doc.catalog().unwrap().get(b"AcroForm").unwrap().as_reference().unwrap();
        let data = doc.add_object(Stream::new(dictionary! {}, b"<name>old</name>".to_vec()));
        doc.get_dictionary_mut(form).unwrap().set("XFA", vec![Object::string_literal("datasets"), data.into()]);
        doc.catalog_mut().unwrap().set("NeedsRendering", true);
        fill(&mut doc, &[]).unwrap();
        let back = reload(&doc);
        assert!(back.get_dictionary(form).unwrap().has(b"XFA") && back.catalog().unwrap().has(b"NeedsRendering"));
        let name = fields(&doc).iter().find(|f| f.name == "name").unwrap().id;
        fill(&mut doc, &[(name, FieldValue::Text("Ada".into()))]).unwrap();
        let back = reload(&doc);
        assert!(!back.get_dictionary(form).unwrap().has(b"XFA") && !back.catalog().unwrap().has(b"NeedsRendering"));
        assert_eq!(fields(&back).iter().find(|f| f.name == "name").unwrap().value, "Ada");
    }

    /// One page and a text field; the table of objects says that there are numbers up to 4294967294: a free one, or
    /// (`real`) an object of that number, on the page.
    fn far_numbers(real: bool) -> Vec<u8> {
        let objs = [
            "<< /Type /Catalog /Pages 2 0 R /AcroForm << /Fields [5 0 R] >> >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 612 792] >>".to_string(),
            format!("<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Annots [5 0 R {}] >>", if real { "4294967294 0 R" } else { "" }),
            raw_stream("", "q Q"),
            "<< /Type /Annot /Subtype /Widget /P 3 0 R /F 4 /FT /Tx /T (name) /Rect [100 700 200 720] >>".to_string(),
        ];
        let text = String::from_utf8_lossy(&raw_pdf(&objs)[15..]).into_owned();
        let mut out = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
        let (body, end) = text.split_at(text.find("xref\n").unwrap());
        out.extend(body.as_bytes());
        let at = out.len();
        let mut entry = "0000000000 65535 f ".to_string();
        if real {
            out.extend(b"4294967294 0 obj\n<< /Type /Annot /Subtype /Text /Contents (far) /Rect [300 700 320 720] >>\nendobj\n");
            entry = format!("{at:010} 00000 n ");
        }
        let xref = out.len();
        let (table, trailer) = end.split_at(end.find("trailer\n").unwrap());
        out.extend(format!("{table}4294967294 1\n{entry}\n").as_bytes());
        out.extend(format!("{}startxref\n{xref}\n%%EOF\n", trailer.split_once("startxref").unwrap().0).as_bytes());
        out
    }

    /// A file that counts its objects up to the last number there is can still be annotated, filled and completed.
    #[test]
    fn a_file_with_far_object_numbers_can_be_changed() {
        for real in [false, true] {
            let mut doc = load(&far_numbers(real), None).unwrap();
            assert!(doc.max_id <= MAX_NUMBER && doc.objects.keys().all(|k| k.0 <= doc.max_id), "{real}: {}", doc.max_id);
            let note = Annot {
                kind: Kind::Note,
                page: 0,
                rect: [300.0, 100.0, 22.0, 20.0],
                boxes: vec![],
                strokes: vec![],
                text: "a remark".into(),
                color: [1.0, 0.8, 0.2],
                width: 1.0,
            };
            add_annots(&mut doc, &[note]).unwrap();
            let id = fields(&doc)[0].id;
            fill(&mut doc, &[(id, FieldValue::Text("Ada".into()))]).unwrap();
            append(&mut doc, sample(&["more", "pages"])).unwrap();
            let back = reload(&doc);
            assert_eq!(page_ids(&back).len(), 3);
            assert_eq!(texts(&back)[1..], ["more", "pages"]);
            assert_eq!(fields(&back)[0].value, "Ada");
            let said: Vec<String> = crate::annots::list(&back).into_iter().map(|o| o.text).collect();
            assert_eq!(said, if real { vec!["far", "a remark"] } else { vec!["a remark"] });
        }
        // an ordinary file keeps its numbers
        let form = load(&crafted_form(), None).unwrap();
        assert_eq!((form.max_id, form.objects.len()), (19, 19));
    }

    /// Two boxes of one field, "Yes" and "No", are told apart: one at most is ticked, and the value says which.
    #[test]
    fn check_boxes_that_exclude_each_other() {
        let w = |rest: &str| format!("<< /Type /Annot /Subtype /Widget /P 3 0 R /F 4 {rest} >>");
        let tick = |parent: u32, state: &str, x: i32| {
            w(&format!("/Parent {parent} 0 R /Rect [{x} 700 {} 714] /AS /Off /AP << /N << /{state} 5 0 R /Off 6 0 R >> >>", x + 14))
        };
        let objs = vec![
            "<< /Type /Catalog /Pages 2 0 R /AcroForm << /Fields [7 0 R 10 0 R] >> >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 612 792] >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Annots [8 0 R 9 0 R 11 0 R 12 0 R] >>".to_string(),
            raw_stream("", "q Q"),
            raw_stream("/Type /XObject /Subtype /Form /BBox [0 0 14 14]", "0 g 4 4 6 6 re f"),
            raw_stream("/Type /XObject /Subtype /Form /BBox [0 0 14 14]", ""),
            "<< /FT /Btn /T (married) /V /Off /Kids [8 0 R 9 0 R] >>".to_string(),
            tick(7, "Yes", 100),
            tick(7, "No", 140),
            "<< /FT /Btn /T (agree) /V /Off /Kids [11 0 R 12 0 R] >>".to_string(),
            tick(10, "On", 200),
            tick(10, "On", 240),
        ];
        let mut doc = load(&raw_pdf(&objs), None).unwrap();
        // a click on box `k` of field `name`, as the window does it, then a save and what is read again
        let mut click = |name: &str, k: usize| {
            let all = fields(&doc);
            let f = named(&all, name)[k];
            let v = click_box(f, &current(&all, place(&all, f)).unwrap()).unwrap();
            fill(&mut doc, &[(f.id, v)]).unwrap();
            doc = reload(&doc);
            let all = fields(&doc);
            let boxes = named(&all, name);
            let shown = |f: &Field| name_of(doc.get_dictionary(f.widget).unwrap().get(b"AS").ok()).unwrap();
            assert!(boxes.iter().all(|f| f.on == (shown(f) != b"Off")), "read as it is shown");
            let v = name_of(doc.get_dictionary(boxes[0].id).unwrap().get(b"V").ok()).unwrap();
            (String::from_utf8(v).unwrap(), boxes.iter().map(|f| f.on).collect::<Vec<_>>())
        };
        assert_eq!(click("married", 1), ("No".to_string(), vec![false, true]));
        assert_eq!(click("married", 0), ("Yes".to_string(), vec![true, false]));
        assert_eq!(click("married", 1), ("No".to_string(), vec![false, true]));
        assert_eq!(click("married", 1), ("Off".to_string(), vec![false, false]));
        // the same name on both: one box shown twice
        assert_eq!(click("agree", 1), ("On".to_string(), vec![true, true]));
        assert_eq!(click("agree", 0), ("Off".to_string(), vec![false, false]));
        // only one of the two has a look of its own: the other is given a tick, not a dot
        let bare = objs[..8].iter().cloned().chain([w("/Parent 7 0 R /Rect [140 700 154 714]")]).chain(objs[9..].iter().cloned()).collect::<Vec<_>>();
        let bare: Vec<String> = bare.into_iter().map(|o| o.replace("/Yes 5 0 R", "/Oui 5 0 R")).collect();
        let mut doc = load(&raw_pdf(&bare), None).unwrap();
        let all = fields(&doc);
        let f = named(&all, "married")[1].clone();
        assert_eq!(f.state, b"Yes");
        fill(&mut doc, &[(f.id, FieldValue::Radio(Some(f.state.clone())))]).unwrap();
        let ap = doc.get_dictionary(f.widget).unwrap().get(b"AP").unwrap().as_dict().unwrap().get(b"N").unwrap().as_dict().unwrap().clone();
        let look = deref(&doc, ap.get(b"Yes").unwrap()).as_stream().unwrap().content.clone();
        assert!(String::from_utf8(look).unwrap().contains(" l\n") && !fields(&doc).iter().any(|g| g.id == f.id && g.widget != f.widget && g.on));
    }

    /// A signature of another program is known by the bytes it covers; an empty place for one, or one drawn here, is none.
    #[test]
    fn a_signed_file_is_known() {
        let mut doc = sample_form();
        let page = page_ids(&doc)[0];
        let sig = doc.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Widget", "FT" => "Sig", "T" => Object::string_literal("sign here"), "P" => page,
            "Rect" => vec![100.into(), 100.into(), 200.into(), 130.into()],
        });
        let drawn = Annot {
            kind: Kind::Signature,
            page: 0,
            rect: [100.0, 100.0, 80.0, 30.0],
            boxes: vec![],
            strokes: vec![vec![[0.0, 0.0], [1.0, 1.0]]],
            text: String::new(),
            color: [0.0; 3],
            width: 1.0,
        };
        add_annots(&mut doc, &[drawn]).unwrap();
        assert!(!is_signed(&doc) && !is_signed(&reload(&doc)));
        let value = dictionary! { "Type" => "Sig", "ByteRange" => vec![0.into(), 10.into(), 20.into(), 30.into()], "Contents" => Object::string_literal("x") };
        let mut inside = doc.clone();
        inside.get_dictionary_mut(sig).unwrap().set("V", value.clone());
        let value = doc.add_object(value);
        doc.get_dictionary_mut(sig).unwrap().set("V", value);
        assert!(is_signed(&doc) && is_signed(&inside));
    }

    /// On the disk before it takes the place of the file: Windows writes the new name down before the content.
    #[test]
    fn a_file_is_flushed_before_it_replaces_the_other() {
        let src = include_str!("edit.rs");
        let body = src.split("pub fn write_file(").nth(1).unwrap().split("\n}\n").next().unwrap();
        assert!(body.find(".sync_all()").expect("sync_all") < body.find("rename(").unwrap());
        // a place that cannot be written: the error is given, the file there and its folder stay as they were
        let dir = std::env::temp_dir().join(format!("plume-pdf-flush-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("taken.pdf")).unwrap();
        assert!(write_file(&dir.join("taken.pdf"), b"x").is_err());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
