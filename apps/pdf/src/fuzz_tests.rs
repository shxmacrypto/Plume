//! Broken files: PDFs of the tests, damaged at random (bytes changed, cut, repeated), go through everything the
//! window does with a file it opens and edits. None may panic (the release build stops at the first panic) nor
//! take long. `PLUME_PDF_FUZZ=<n>` runs n damaged files (a few hundred by default), `PLUME_PDF_FUZZ_SEED` another
//! series.

use crate::{annots, edit, text};
use lopdf::Document;
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    time::{Duration, Instant},
};

/// The files damaged: written without compression, so the damage falls on the structure as much as on the text.
fn corpus() -> Vec<Vec<u8>> {
    let plain = |mut d: Document| {
        let mut out = Vec::new();
        d.save_to(&mut out).unwrap();
        out
    };
    let mut form = edit::sample_form();
    edit::fill(&mut form, &[]).unwrap();
    vec![
        plain(edit::with_outline(edit::sample(&["one\ntwo", "three", "four (five)"]))),
        plain(form),
        plain(crate::samples::report()),
        plain(crate::samples::form()),
        edit::tests_crafted_form(),
        edit::to_bytes(&edit::sample(&["secret"]), Some("pw")).unwrap(),
        plain(marked()),
    ]
}

/// A page with one annotation of each kind.
fn marked() -> Document {
    let mut d = edit::sample(&["marked"]);
    let one = |kind| edit::Annot {
        kind,
        page: 0,
        rect: [60.0, 60.0, 80.0, 40.0],
        boxes: vec![],
        strokes: vec![vec![[0.0, 0.0], [1.0, 1.0]]],
        text: "a note".into(),
        color: [1.0, 0.8, 0.2],
        width: 9.0,
    };
    let all = [edit::Kind::Highlight, edit::Kind::Underline, edit::Kind::StrikeOut, edit::Kind::Note, edit::Kind::Ink, edit::Kind::Text, edit::Kind::Signature]
        .map(one);
    edit::add_annots(&mut d, &all).unwrap();
    d
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// One damage: bytes changed (often to what PDF syntax is made of), a cut, a piece repeated or dropped.
fn damage(src: &[u8], r: &mut Rng) -> Vec<u8> {
    const SYNTAX: &[u8] = b"0123456789-.[]<>()/R \nobjendstreamxref";
    let mut b = src.to_vec();
    for _ in 0..1 + r.below(4) {
        if b.is_empty() {
            break;
        }
        let at = r.below(b.len());
        match r.below(6) {
            0 | 1 => {
                for k in 0..1 + r.below(6) {
                    if let Some(x) = b.get_mut(at + k) {
                        *x = SYNTAX[r.below(SYNTAX.len())];
                    }
                }
            }
            2 => b[at] = r.next() as u8,
            3 => b.truncate(at),
            4 => {
                let n = r.below(64).min(b.len() - at);
                let piece = b[at..at + n].to_vec();
                let to = r.below(b.len());
                b.splice(to..to, piece);
            }
            _ => {
                let n = r.below(32).min(b.len() - at);
                b.drain(at..at + n);
            }
        }
    }
    b
}

/// What the window does with a file: open it, read its text, pages, bookmarks and fields, show it again, then
/// edit it every way and save.
fn everything(bytes: &[u8]) {
    let doc = match edit::load(bytes, None).or_else(|_| edit::load(bytes, Some("pw"))) {
        Ok(d) => d,
        Err(_) => return,
    };
    let _ = text::all(&doc);
    let geoms = edit::geometries(&doc);
    let _ = edit::outline(&doc);
    let fields = edit::fields(&doc);
    let _ = edit::to_bytes_unprotected(&doc);
    let n = geoms.len();
    if n == 0 {
        return;
    }
    let mut d = doc.clone();
    let values: Vec<(lopdf::ObjectId, edit::FieldValue)> = fields
        .iter()
        .map(|f| {
            let v = match f.kind {
                edit::FieldKind::Text => edit::FieldValue::Text("Ada".into()),
                edit::FieldKind::Check => edit::FieldValue::Check(true),
                edit::FieldKind::Radio => edit::FieldValue::Radio(Some(f.state.clone())),
                _ => edit::FieldValue::Choice(vec![0]),
            };
            (f.id, v)
        })
        .collect();
    let note = edit::Annot {
        kind: edit::Kind::Note,
        page: 0,
        rect: [10.0, 10.0, 22.0, 20.0],
        boxes: vec![],
        strokes: vec![],
        text: "n".into(),
        color: [1.0, 0.8, 0.2],
        width: 1.0,
    };
    let _ = edit::add_annots(&mut d, &[note]);
    let _ = edit::fill(&mut d, &values);
    let _ = edit::rotate_pages(&mut d, &[0], 90);
    let _ = edit::to_bytes(&d, None);
    // the annotations it holds: other words, moved, deleted (the last one first: the places before it stay)
    for o in annots::list(&d).iter().rev().take(8) {
        let _ = annots::set_text(&mut d, o.page, o.at, "Łódź");
        let _ = annots::shift(&mut d, o.page, o.at, (5.0, 5.0));
        let _ = annots::delete(&mut d, o.page, o.at);
    }
    let _ = edit::may_unprotect(&doc, Some("pw"));
    let _ = edit::to_bytes(&d, None);
    let _ = edit::extract(&doc, &[n - 1]);
    let mut d = doc.clone();
    let _ = edit::delete_pages(&mut d, &[0]);
    let _ = edit::to_bytes(&d, None);
    let mut d = doc.clone();
    let _ = edit::set_order(&mut d, &(0..n).rev().collect::<Vec<_>>());
    let _ = edit::append(&mut d, doc.clone());
    let _ = edit::to_bytes(&d, None);
}

#[test]
fn damaged_files_never_panic_nor_hang() {
    let n: usize = std::env::var("PLUME_PDF_FUZZ").ok().and_then(|s| s.parse().ok()).unwrap_or(300);
    let seed: u64 = std::env::var("PLUME_PDF_FUZZ_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(0x5EED_CAFE_F00D);
    let corpus = corpus();
    let mut r = Rng(seed | 1);
    let mut bad = Vec::new();
    for i in 0..n {
        let src = &corpus[i % corpus.len()];
        let bytes = damage(src, &mut r);
        let t = Instant::now();
        let result = catch_unwind(AssertUnwindSafe(|| everything(&bytes)));
        let took = t.elapsed();
        if let Err(p) = result {
            let msg = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
            let path = std::env::temp_dir().join(format!("plume-pdf-fuzz-{i}.pdf"));
            let _ = std::fs::write(&path, &bytes);
            bad.push(format!("#{i} panicked: {msg} ({})", path.display()));
        } else if took > Duration::from_secs(30) {
            // (well under a second alone; a protected file, in a debug build, while the PC compiles something else: 10 s)
            let path = std::env::temp_dir().join(format!("plume-pdf-fuzz-{i}.pdf"));
            let _ = std::fs::write(&path, &bytes);
            bad.push(format!("#{i} took {took:?} ({})", path.display()));
        }
    }
    assert!(bad.is_empty(), "{} of {n} damaged files:\n{}", bad.len(), bad.join("\n"));
}
