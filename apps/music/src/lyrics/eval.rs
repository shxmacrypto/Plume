//! How right the word times are, on real songs (numbers only, never words): see `words_against_heard`.

use super::{Lyrics, heard, parse, sound};

fn stats(e: &mut [f64]) -> (f64, f64, usize) {
    if e.is_empty() {
        return (f64::NAN, f64::NAN, 0);
    }
    e.sort_by(f64::total_cmp);
    let q = |p: f64| e[((e.len() - 1) as f64 * p).round() as usize];
    (q(0.5), q(0.9), e.len())
}

/// The reference: for each (line, word), when YouTube's speech recognition heard it in another upload of the same
/// recording (aligned to the song by its sound). Only the same word, at least two letters.
fn reference(l: &Lyrics, heard: &[heard::Heard]) -> Vec<(usize, usize, f64)> {
    let slots = heard::slots(l);
    let plain: Vec<heard::Slot> = slots.iter().map(|s| heard::Slot { text: s.2.text.clone(), lo: s.2.lo, hi: s.2.hi }).collect();
    let pairs = heard::pair(&plain, heard);
    slots.iter().zip(pairs).filter_map(|(s, p)| p.filter(|p| p.1 >= 1.0 && s.2.text.chars().count() >= 2).map(|p| (s.0, s.1, heard[p.0].at))).collect()
}

fn errors(words: &[Vec<super::Word>], l: &Lyrics, refs: &[(usize, usize, f64)]) -> Vec<f64> {
    refs.iter()
        .filter_map(|(i, k, t)| {
            let w = words.get(*i).filter(|w| !w.is_empty()).cloned().unwrap_or_else(|| l.words_of(*i));
            w.get(*k).map(|w| (w.start - t).abs())
        })
        .collect()
}

/// Every song of PLUME_KARAOKE_EVAL (a folder made by the evaluation scripts: <id>.json/.lrc/.m4a, and ref-<id>.*
/// uploads with their automatic captions): the even spread, the sound's placement and the placement by another
/// upload's captions, each against the captions heard in an upload. Run:
/// `PLUME_KARAOKE_EVAL=<dir> cargo test --release -p plume-music words_against_heard -- --ignored --nocapture`
#[test]
#[ignore] // real songs, from a folder prepared by hand
fn words_against_heard() {
    let dir = std::path::PathBuf::from(std::env::var("PLUME_KARAOKE_EVAL").expect("PLUME_KARAOKE_EVAL"));
    let metas: Vec<serde_json::Value> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok())
        .collect();
    let (mut all_even, mut all_sound, mut all_cc, mut all_cc_even, mut all_asr) = (vec![], vec![], vec![], vec![], vec![]);
    let (mut all_span, mut all_first) = (vec![], vec![]);
    println!(
        "{:28} {:>5} | {:>13} | {:>13} | {:>13} | {:>13} | {:>13}",
        "song", "words", "spread med/p90", "sound med/p90", "sound-span", "cc-spread", "captions"
    );
    for m in metas.iter().filter(|m| m.get("ref_of").is_none()) {
        let id = m["id"].as_str().unwrap();
        let title = m["title"].as_str().unwrap_or(id);
        let Ok(text) = std::fs::read_to_string(dir.join(format!("{id}.lrc"))) else { continue };
        let l = parse(&text);
        let song_path = dir.join(format!("{id}.m4a"));
        let song = crate::align::mono(&song_path).unwrap();
        let t0 = std::time::Instant::now();
        let voice = sound::listen(&song_path).unwrap();
        let t_listen = t0.elapsed().as_secs_f64();
        let t0 = std::time::Instant::now();
        let placed = sound::place(&l, &voice);
        let t_place = t0.elapsed().as_secs_f64();
        // every upload with captions, on the song's clock
        let mut heards: Vec<Vec<heard::Heard>> = Vec::new();
        for r in metas.iter().filter(|r| r["ref_of"].as_str() == Some(id)) {
            let rid = r["id"].as_str().unwrap();
            let Ok(other) = crate::align::mono(&dir.join(format!("ref-{rid}.m4a"))) else { continue };
            let Some(offset) = crate::align::offset(&song, &other) else {
                println!("  ({title}: upload {rid} is another recording)");
                continue;
            };
            let caps = std::fs::read_to_string(dir.join(r["caps"].as_str().unwrap())).unwrap_or_default();
            heards.push(heard::json3(&caps).into_iter().map(|h| heard::Heard { at: h.at - offset, text: h.text }).collect());
        }
        let Some(h0) = heards.first() else {
            println!("{title:28} no aligned upload with captions");
            continue;
        };
        let refs = reference(&l, h0);
        if refs.len() < 50 {
            println!("{title:28} only {} words heard (captions in the wrong language?): left out", refs.len());
            continue;
        }
        // the sound's span of each line, its words spread over it
        let span: Vec<Vec<super::Word>> = placed
            .iter()
            .map(|w| {
                let (Some(a), Some(b)) = (w.first(), w.last()) else { return Vec::new() };
                let total: f64 = w.iter().map(|x| super::weight(&x.text)).sum();
                let mut at = a.start;
                w.iter()
                    .map(|x| {
                        let d = (b.end - a.start) * super::weight(&x.text) / total;
                        at += d;
                        super::Word { start: at - d, end: at, text: x.text.clone() }
                    })
                    .collect()
            })
            .collect();
        let mut e_even = errors(&[], &l, &refs);
        let mut e_sound = errors(&placed, &l, &refs);
        let mut e_span = errors(&span, &l, &refs);
        let mut e_first = errors(&[], &l, &refs.iter().filter(|r| r.1 == 0).copied().collect::<Vec<_>>());
        all_even.extend(&e_even);
        all_sound.extend(&e_sound);
        all_span.extend(&e_span);
        all_first.extend(&e_first);
        let (a, b, n) = stats(&mut e_even);
        let (c, d, _) = stats(&mut e_sound);
        let (sp, sq, _) = stats(&mut e_span);
        let (fa, fb, _) = stats(&mut e_first);
        // the captions of a second upload: placed by one, checked against the other
        let mut cc = String::from("            -");
        let mut cce = String::from("            -");
        if let Some(h1) = heards.get(1) {
            let refs1 = reference(&l, h1);
            // how far the two hearings are from each other on the words both heard
            let map: std::collections::HashMap<(usize, usize), f64> = refs1.iter().map(|r| ((r.0, r.1), r.2)).collect();
            all_asr.extend(refs.iter().filter_map(|r| map.get(&(r.0, r.1)).map(|t| (t - r.2).abs())));
            if let Some(w) = heard::anchor(&l, h1, 0.0) {
                let mut e = errors(&w, &l, &refs);
                let mut e2 = errors(&[], &l, &refs.iter().filter(|r| w.get(r.0).is_some_and(|x| !x.is_empty())).copied().collect::<Vec<_>>());
                all_cc.extend(&e);
                all_cc_even.extend(&e2);
                let (x, y, _) = stats(&mut e);
                let (x2, y2, _) = stats(&mut e2);
                cc = format!("{x:6.2} {y:6.2}");
                cce = format!("{x2:6.2} {y2:6.2}");
            }
        }
        println!(
            "{title:28} {n:5} | {a:6.2} {b:6.2} | {c:6.2} {d:6.2} | {sp:6.2} {sq:6.2} | {cce} | {cc}   (first words {fa:.2}/{fb:.2}; listen {t_listen:.1}s, place {t_place:.2}s)"
        );
    }
    let (a, b, n) = stats(&mut all_even);
    let (c, d, _) = stats(&mut all_sound);
    let (sp, sq, _) = stats(&mut all_span);
    let (fa, fb, _) = stats(&mut all_first);
    println!("{:28} {n:5} | {a:6.2} {b:6.2} | {c:6.2} {d:6.2} | {sp:6.2} {sq:6.2}   (first words {fa:.2}/{fb:.2})", "ALL");
    let (x, y, n2) = stats(&mut all_cc);
    let (x2, y2, _) = stats(&mut all_cc_even);
    println!("captions of another upload, {n2} words: spread {x2:.2}/{y2:.2}, captions {x:.2}/{y:.2}");
    let (p, q, n3) = stats(&mut all_asr);
    println!("two hearings of the same recording, {n3} words: median {p:.2} s, p90 {q:.2} s");
}
