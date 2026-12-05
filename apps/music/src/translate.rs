//! Translating a song's lyrics, only when the person asks: MyMemory's public API without a key (a few songs a day),
//! or DeepL with the person's own key. Every line keeps its place; a result is kept on disk for good, per lyrics and
//! language, so the same words are never sent twice.

use crate::{library::data_dir, net};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::Duration,
};

/// MyMemory refuses a query longer than 500 characters; counted in bytes here to stay under it whatever the script.
const MYMEMORY_MAX: usize = 480;
/// DeepL takes many texts per request (128 KiB at most): lyrics fit in one, a little room is left.
const DEEPL_MAX_BYTES: usize = 100 * 1024;
const DEEPL_MAX_TEXTS: usize = 50;

/// The language to translate into: the interface's (one of `plume_ui::lang::ALL`), as a two-letter code.
pub fn target() -> &'static str {
    plume_ui::lang::current().code()
}

/// What came of a translation.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// One entry per line of the lyrics ("" where nothing is shown: empty lines, lines already in the language).
    Lines(Vec<String>),
    /// The lyrics are already in the target language.
    Same,
    /// The free allowance is used up (`daily`: MyMemory's day; else the DeepL key's month).
    Limit { daily: bool },
    /// DeepL refused the key.
    BadKey,
    /// No network, or the service answered something else.
    Failed,
}

/// Kept on disk: what a service said once for these lyrics and this language.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Kept {
    lang: String,
    service: String,
    same: bool,
    lines: Vec<String>,
}

/// One number for these lines (and so for this song's lyrics, whatever source they came from).
pub fn text_key(lines: &[String]) -> u64 {
    crate::yt::fnv(&lines.join("\n"))
}

fn kept_file(dir: &Path, lines: &[String], lang: &str) -> PathBuf {
    dir.join("translations").join(format!("{:016x}-{lang}.json", text_key(lines)))
}

/// A translation made earlier for these lines and this language.
fn kept(dir: &Path, lines: &[String], lang: &str) -> Option<Outcome> {
    let b = std::fs::read(kept_file(dir, lines, lang)).ok()?;
    let k: Kept = serde_json::from_slice(&b).ok()?;
    if k.lang != lang {
        return None;
    }
    if k.same {
        return Some(Outcome::Same);
    }
    (k.lines.len() == lines.len()).then_some(Outcome::Lines(k.lines))
}

fn keep(dir: &Path, lines: &[String], lang: &str, service: &str, out: &Outcome) {
    let k = match out {
        Outcome::Lines(l) => Kept { lang: lang.into(), service: service.into(), same: false, lines: l.clone() },
        Outcome::Same => Kept { lang: lang.into(), service: service.into(), same: true, lines: Vec::new() },
        _ => return,
    };
    let f = kept_file(dir, lines, lang);
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let tmp = f.with_extension("tmp");
    if let Ok(b) = serde_json::to_vec(&k)
        && std::fs::write(&tmp, b).is_ok()
    {
        let _ = std::fs::rename(&tmp, &f);
    }
}

/// The lines translated into `lang`: the kept answer, or else one asked of DeepL (with `key`) or MyMemory, then kept.
/// Blocking: on a thread of its own.
pub fn translate(lines: &[String], lang: &str, key: &str) -> Outcome {
    translate_in(&data_dir(), lines, lang, key)
}

fn translate_in(dir: &Path, lines: &[String], lang: &str, key: &str) -> Outcome {
    if let Some(k) = kept(dir, lines, lang) {
        return k;
    }
    if already_in(lines, lang) {
        return Outcome::Same;
    }
    let key = key.trim();
    let (service, out) = if key.is_empty() { ("MyMemory", mymemory(lines, lang)) } else { ("DeepL", deepl(lines, lang, key)) };
    keep(dir, lines, lang, service, &out);
    out
}

// ───────────────────────── already in the language ─────────────────────────

/// Short words found in nearly every song of one language and rarely in others (the Romance languages share many
/// short words: only the French ones they do not are here).
const FRENCH: &[&str] = &[
    "le", "les", "des", "une", "est", "et", "je", "nous", "vous", "ils", "elle", "pas", "qui", "dans", "avec", "mais", "mon", "mes", "ton", "tes", "cette",
    "du", "au", "aux", "suis", "moi", "toi", "c'est", "j'ai", "ça", "sur", "quand", "rien", "jamais", "toujours", "encore", "être",
];
const ENGLISH: &[&str] = &[
    "the", "and", "you", "i", "is", "are", "to", "of", "it", "my", "your", "we", "not", "that", "this", "be", "for", "with", "all", "what", "don't", "i'm",
    "can", "will", "just", "never", "when", "was", "have", "know", "it's", "you're",
];

/// Characters written one way in Simplified Chinese and another in Traditional Chinese (the same words, in order).
const SIMPLIFIED: &str = "们个这来说时会为后无爱见开过还让对应里听梦岁阳风东乐发长头门问间点";
const TRADITIONAL: &str = "們個這來說時會為後無愛見開過還讓對應裡聽夢歲陽風東樂發長頭門問間點";

/// Japanese or Chinese, told from the script: Japanese writes kana between its kanji, Chinese none. (Traditional
/// Chinese is not the interface's Simplified: the service decides.)
fn already_in_script(lines: &[String], lang: &str) -> bool {
    let (mut letters, mut kana, mut han, mut simple, mut trad) = (0usize, 0usize, 0usize, 0usize, 0usize);
    for c in lines.iter().flat_map(|l| l.chars()).filter(|c| c.is_alphabetic()) {
        letters += 1;
        match c {
            '\u{3041}'..='\u{3096}' | '\u{30A1}'..='\u{30FA}' => kana += 1,
            '\u{4E00}'..='\u{9FFF}' | '\u{3400}'..='\u{4DBF}' | '々' => han += 1,
            _ => {}
        }
        if SIMPLIFIED.contains(c) {
            simple += 1;
        } else if TRADITIONAL.contains(c) {
            trad += 1;
        }
    }
    let cjk = kana + han;
    // most of the letters in these scripts, and enough of them to be sure
    if cjk < 12 || cjk * 10 < letters * 7 {
        return false;
    }
    match lang {
        "ja" => kana * 5 >= cjk,
        "zh" => kana * 50 < cjk && trad <= simple,
        _ => false,
    }
}

/// The lyrics are clearly in `lang` (French or English: many of its common words and almost none of the other's;
/// Japanese or Chinese: by their script; never for another language). Unsure: false, and the service decides.
pub fn already_in(lines: &[String], lang: &str) -> bool {
    let (mine, other) = match lang {
        "fr" => (FRENCH, ENGLISH),
        "en" => (ENGLISH, FRENCH),
        "ja" | "zh" => return already_in_script(lines, lang),
        _ => return false,
    };
    let (mut n, mut hits, mut wrong) = (0usize, 0usize, 0usize);
    for l in lines {
        let l = l.to_lowercase().replace('’', "'");
        for w in l.split(|c: char| !(c.is_alphabetic() || c == '\'')).filter(|w| !w.is_empty()) {
            n += 1;
            if mine.contains(&w) {
                hits += 1;
            } else if other.contains(&w) {
                wrong += 1;
            }
        }
    }
    n >= 12 && hits * 5 >= n && wrong * 6 <= hits
}

// ───────────────────────── into requests and back ─────────────────────────

/// The lines worth sending: each different line once (choruses come back), without empty ones or ones with no
/// letter. (index in `unique`, per line: which unique line it is.)
fn unique(lines: &[String]) -> (Vec<String>, Vec<Option<usize>>) {
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut list = Vec::new();
    let which = lines
        .iter()
        .map(|l| {
            let t = l.split_whitespace().collect::<Vec<_>>().join(" ");
            if !t.chars().any(char::is_alphabetic) {
                return None;
            }
            Some(*seen.entry(t.clone()).or_insert_with(|| {
                list.push(t);
                list.len() - 1
            }))
        })
        .collect();
    (list, which)
}

/// Pieces of at most `max` bytes: a line longer than that is cut between words (a word longer still, between
/// characters). (unique line, piece)
pub fn pieces(list: &[String], max: usize) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for (i, l) in list.iter().enumerate() {
        let mut cur = String::new();
        for w in l.split_whitespace() {
            if !cur.is_empty() && cur.len() + 1 + w.len() > max {
                out.push((i, std::mem::take(&mut cur)));
            }
            let mut w = w;
            while w.len() > max {
                let mut cut = max;
                while !w.is_char_boundary(cut) {
                    cut -= 1;
                }
                if !cur.is_empty() {
                    out.push((i, std::mem::take(&mut cur)));
                }
                out.push((i, w[..cut].to_string()));
                w = &w[cut..];
            }
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(w);
        }
        if !cur.is_empty() {
            out.push((i, cur));
        }
    }
    out
}

/// Pieces gathered into requests of at most `max` bytes, one piece per line of the request, in order. (first piece,
/// how many)
pub fn batches(pieces: &[(usize, String)], max: usize, max_count: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let (mut start, mut len, mut bytes) = (0, 0, 0);
    for (k, (_, p)) in pieces.iter().enumerate() {
        let add = p.len() + usize::from(len > 0);
        if len > 0 && (bytes + add > max || len >= max_count) {
            out.push((start, len));
            (start, len, bytes) = (k, 0, 0);
        }
        bytes += p.len() + usize::from(len > 0);
        len += 1;
    }
    if len > 0 {
        out.push((start, len));
    }
    out
}

/// Back into one entry per line of the lyrics: the pieces of a unique line joined again, the same translation under
/// every line that repeats it. `done`: per piece, its translation (None: none, "" shown).
pub fn rejoin(which: &[Option<usize>], pieces: &[(usize, String)], done: &[Option<String>], n_unique: usize) -> Vec<String> {
    let mut per: Vec<String> = vec![String::new(); n_unique];
    for ((u, _), d) in pieces.iter().zip(done) {
        if let Some(d) = d.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
            if !per[*u].is_empty() {
                per[*u].push(' ');
            }
            per[*u].push_str(d);
        }
    }
    which.iter().map(|w| w.map(|u| per[u].clone()).unwrap_or_default()).collect()
}

/// A translation that only repeats the line (a name, a sound, the same language) is not shown under it.
fn worth(original: &str, t: &str) -> bool {
    let norm = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    !t.trim().is_empty() && norm(original) != norm(t)
}

fn finish(lines: &[String], out: Vec<String>) -> Outcome {
    let out: Vec<String> = lines.iter().zip(out).map(|(l, t)| if worth(l, &t) { t } else { String::new() }).collect();
    if out.iter().all(|t| t.is_empty()) { Outcome::Same } else { Outcome::Lines(out) }
}

fn user_agent() -> String {
    // a name of its own, not a browser's
    format!("User-Agent: Plume-Music/{}", plume_update::VERSION)
}

// ───────────────────────── MyMemory ─────────────────────────

fn mymemory_base() -> String {
    #[cfg(any(test, feature = "test-hook"))]
    if let Ok(b) = std::env::var("PLUME_MUSIC_MYMEMORY") {
        return b;
    }
    "https://api.mymemory.translated.net".into()
}

/// How one MyMemory answer reads.
#[derive(Debug, PartialEq)]
pub enum MmAnswer {
    Text(String),
    Same,
    Limit,
    Failed,
}

pub fn read_mymemory(status: u16, body: &[u8]) -> MmAnswer {
    let Ok(v) = serde_json::from_slice::<Value>(body) else { return if status == 429 { MmAnswer::Limit } else { MmAnswer::Failed } };
    // the status comes as a number or as a string
    let code = v["responseStatus"].as_u64().or_else(|| v["responseStatus"].as_str().and_then(|s| s.parse().ok())).unwrap_or(status as u64);
    let text = v["responseData"]["translatedText"].as_str().unwrap_or("");
    let details = v["responseDetails"].as_str().unwrap_or("");
    let upper = format!("{text} {details}").to_uppercase();
    if v["quotaFinished"].as_bool() == Some(true) || code == 429 || upper.contains("MYMEMORY WARNING") {
        MmAnswer::Limit
    } else if upper.contains("DISTINCT LANGUAGES") {
        MmAnswer::Same
    } else if code == 200 && !text.is_empty() {
        MmAnswer::Text(unescape(text))
    } else {
        MmAnswer::Failed
    }
}

/// MyMemory's name for the language: Chinese is asked as Simplified Chinese ("zh-CN").
fn mymemory_lang(lang: &str) -> &str {
    match lang {
        "zh" => "zh-CN",
        l => l,
    }
}

fn mymemory_ask(q: &str, lang: &str) -> MmAnswer {
    let url = format!("{}/get?q={}&langpair={}", mymemory_base(), net::enc(q), net::enc(&format!("autodetect|{}", mymemory_lang(lang))));
    let ua = user_agent();
    match net::request("GET", &url, &["Accept: application/json", &ua], None) {
        Ok((s, b)) => read_mymemory(s, &b),
        Err(_) => MmAnswer::Failed,
    }
}

fn mymemory(lines: &[String], lang: &str) -> Outcome {
    let (list, which) = unique(lines);
    let ps = pieces(&list, MYMEMORY_MAX);
    let mut done: Vec<Option<String>> = vec![None; ps.len()];
    for (asked, (start, len)) in batches(&ps, MYMEMORY_MAX, usize::MAX).into_iter().enumerate() {
        // gently: one request after the other, a short pause between them
        if asked > 0 {
            std::thread::sleep(Duration::from_millis(250));
        }
        let q = ps[start..start + len].iter().map(|p| p.1.as_str()).collect::<Vec<_>>().join("\n");
        match mymemory_ask(&q, lang) {
            MmAnswer::Text(t) => {
                let back: Vec<&str> = t.split('\n').collect();
                if back.len() == len {
                    for (k, b) in back.into_iter().enumerate() {
                        done[start + k] = Some(b.to_string());
                    }
                } else {
                    // the lines came back merged or split: each one alone, so none lands under another
                    for k in start..start + len {
                        std::thread::sleep(Duration::from_millis(250));
                        match mymemory_ask(&ps[k].1, lang) {
                            MmAnswer::Text(t) => done[k] = Some(t.replace('\n', " ")),
                            MmAnswer::Same => {}
                            MmAnswer::Limit => return Outcome::Limit { daily: true },
                            MmAnswer::Failed => return Outcome::Failed,
                        }
                    }
                }
            }
            // these lines are in the language already: nothing under them
            MmAnswer::Same => {}
            MmAnswer::Limit => return Outcome::Limit { daily: true },
            MmAnswer::Failed => return Outcome::Failed,
        }
    }
    finish(lines, rejoin(&which, &ps, &done, list.len()))
}

/// The few HTML escapes MyMemory leaves in its text.
pub fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(a) = rest.find('&') {
        out.push_str(&rest[..a]);
        let tail = &rest[a..];
        let end = tail.find(';').filter(|e| *e <= 10);
        let ent = end.map(|e| &tail[1..e]);
        let ch = match ent {
            Some("amp") => Some('&'),
            Some("lt") => Some('<'),
            Some("gt") => Some('>'),
            Some("quot") => Some('"'),
            Some("apos") => Some('\''),
            Some(e) if e.starts_with("#x") || e.starts_with("#X") => u32::from_str_radix(&e[2..], 16).ok().and_then(char::from_u32),
            Some(e) if e.starts_with('#') => e[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match (ch, end) {
            (Some(c), Some(e)) => {
                out.push(c);
                rest = &tail[e + 1..];
            }
            _ => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

// ───────────────────────── DeepL ─────────────────────────

/// Free keys end in ":fx" and go to the free API; the others to the paid one.
fn deepl_base(key: &str) -> String {
    #[cfg(any(test, feature = "test-hook"))]
    if let Ok(b) = std::env::var("PLUME_MUSIC_DEEPL") {
        return b;
    }
    if key.ends_with(":fx") { "https://api-free.deepl.com".into() } else { "https://api.deepl.com".into() }
}

/// DeepL's name for the language ("EN" alone is an old name: English is asked as American English).
fn deepl_lang(lang: &str) -> String {
    match lang {
        "en" => "EN-US".into(),
        "pt" => "PT-BR".into(),
        "ja" => "JA".into(),
        "zh" => "ZH".into(),
        l => l.to_uppercase(),
    }
}

/// Looks like a DeepL key: letters, digits and dashes, maybe ending in ":fx".
pub fn looks_like_key(k: &str) -> bool {
    let k = k.trim();
    let body = k.strip_suffix(":fx").unwrap_or(k);
    (20..=80).contains(&body.len()) && body.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn deepl(lines: &[String], lang: &str, key: &str) -> Outcome {
    let (list, which) = unique(lines);
    let ps = pieces(&list, 4000);
    let mut done: Vec<Option<String>> = vec![None; ps.len()];
    let auth = format!("Authorization: DeepL-Auth-Key {key}");
    let ua = user_agent();
    let target = deepl_lang(lang);
    for (start, len) in batches(&ps, DEEPL_MAX_BYTES, DEEPL_MAX_TEXTS) {
        let texts: Vec<&str> = ps[start..start + len].iter().map(|p| p.1.as_str()).collect();
        let body = json!({ "text": texts, "target_lang": target }).to_string();
        let mut answer = None;
        for pause in [2, 5, 0] {
            let r = net::request(
                "POST",
                &format!("{}/v2/translate", deepl_base(key)),
                &[&auth, "Content-Type: application/json", "Accept: application/json", &ua],
                Some(body.as_bytes()),
            );
            match r {
                Ok((200, b)) => {
                    answer = serde_json::from_slice::<Value>(&b).ok();
                    break;
                }
                Ok((403 | 401, _)) => return Outcome::BadKey,
                Ok((456, _)) => return Outcome::Limit { daily: false },
                // busy: DeepL asks to wait and try again
                Ok((429 | 500..=599, _)) if pause > 0 => std::thread::sleep(Duration::from_secs(pause)),
                _ => return Outcome::Failed,
            }
        }
        let Some(v) = answer else { return Outcome::Failed };
        let Some(tr) = v["translations"].as_array().filter(|a| a.len() == len) else { return Outcome::Failed };
        let base = lang.to_uppercase();
        for (k, t) in tr.iter().enumerate() {
            // a line DeepL found already in the language: nothing under it
            if t["detected_source_language"].as_str().is_some_and(|d| d.eq_ignore_ascii_case(&base)) {
                continue;
            }
            done[start + k] = t["text"].as_str().map(String::from);
        }
    }
    finish(lines, rejoin(&which, &ps, &done, list.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn choruses_are_sent_once_and_come_back_under_each_line() {
        let lines = v(&["the copper owl", "", "a slow  red bus", "the copper owl", "♪ ♪"]);
        let (list, which) = unique(&lines);
        assert_eq!(list, v(&["the copper owl", "a slow red bus"]));
        assert_eq!(which, vec![Some(0), None, Some(1), Some(0), None]);
        let ps = pieces(&list, 480);
        let done = vec![Some("le hibou de cuivre".to_string()), Some("un lent bus rouge".to_string())];
        assert_eq!(rejoin(&which, &ps, &done, list.len()), v(&["le hibou de cuivre", "", "un lent bus rouge", "le hibou de cuivre", ""]));
    }

    #[test]
    fn long_lines_are_cut_between_words_and_joined_again() {
        let long = "word ".repeat(30);
        let list = vec![long.trim().to_string(), "short".to_string()];
        let ps = pieces(&list, 50);
        assert!(ps.iter().all(|p| p.1.len() <= 50));
        assert_eq!(ps.iter().filter(|p| p.0 == 0).map(|p| p.1.split(' ').count()).sum::<usize>(), 30);
        assert_eq!(ps.last().unwrap(), &(1, "short".to_string()));
        // one word longer than the limit, in a script of several bytes per letter
        let ps = pieces(&["éééééééééé".to_string()], 7);
        assert!(ps.iter().all(|p| p.1.len() <= 7) && ps.iter().map(|p| p.1.as_str()).collect::<String>() == "éééééééééé");
        let done: Vec<Option<String>> = ps.iter().map(|_| Some("x".into())).collect();
        assert_eq!(rejoin(&[Some(0)], &ps, &done, 1), vec![vec!["x"; ps.len()].join(" ")]);
    }

    #[test]
    fn requests_stay_under_the_limit_and_in_order() {
        let list: Vec<String> = (0..40).map(|i| format!("the tin lantern number {i} hums")).collect();
        let ps = pieces(&list, MYMEMORY_MAX);
        let b = batches(&ps, MYMEMORY_MAX, usize::MAX);
        let mut next = 0;
        for (start, len) in &b {
            assert_eq!(*start, next);
            next += len;
            let q = ps[*start..start + len].iter().map(|p| p.1.as_str()).collect::<Vec<_>>().join("\n");
            assert!(q.len() <= MYMEMORY_MAX, "{}", q.len());
        }
        assert_eq!(next, ps.len());
        assert!(b.len() >= 3);
        // a count limit too
        assert!(batches(&ps, usize::MAX, 7).iter().all(|(_, n)| *n <= 7));
        assert!(batches(&[], 100, 10).is_empty());
    }

    #[test]
    fn already_in_the_language_only_when_sure() {
        let fr = v(&[
            "je marche dans la rue avec mon chien",
            "et nous chantons pour les oiseaux",
            "elle est toujours là quand il pleut",
            "c'est la vie qui danse sur le toit",
        ]);
        let en = v(&["the paper kite is flying over the bay", "and you know that I will be there", "it's never what we wanted for the night"]);
        let es = v(&["la casa de mi madre es grande", "que bonita la luna en el mar", "y la noche que no vuelve"]);
        assert!(already_in(&fr, "fr") && !already_in(&fr, "en"));
        assert!(already_in(&en, "en") && !already_in(&en, "fr"));
        // another language: never "already"
        assert!(!already_in(&es, "fr") && !already_in(&es, "en"));
        assert!(!already_in(&fr, "de"));
        // too few words to be sure
        assert!(!already_in(&v(&["the end"]), "en"));
        // half and half: the service decides
        let mixed: Vec<String> = fr.iter().chain(en.iter()).cloned().collect();
        assert!(!already_in(&mixed, "fr"));
    }

    #[test]
    fn mymemory_answers() {
        assert_eq!(read_mymemory(200, br#"{"responseData":{"translatedText":"un chat"},"responseStatus":200}"#), MmAnswer::Text("un chat".into()));
        assert_eq!(
            read_mymemory(200, br#"{"responseData":{"translatedText":"x"},"responseStatus":"403","responseDetails":"PLEASE SELECT TWO DISTINCT LANGUAGES"}"#),
            MmAnswer::Same
        );
        assert_eq!(read_mymemory(200, br#"{"responseData":{"translatedText":"MYMEMORY WARNING: YOU USED ALL AVAILABLE FREE TRANSLATIONS FOR TODAY."},"responseStatus":429,"quotaFinished":true}"#), MmAnswer::Limit);
        assert_eq!(read_mymemory(200, br#"{"responseData":{"translatedText":"QUERY LENGTH LIMIT EXCEEDED"},"responseStatus":"403"}"#), MmAnswer::Failed);
        assert_eq!(read_mymemory(503, b"<html>"), MmAnswer::Failed);
        assert_eq!(unescape("l&#39;eau &amp; le &quot;vent&quot; &#x41; &nope"), "l'eau & le \"vent\" A &nope");
    }

    #[test]
    fn kept_for_good_and_per_language() {
        let dir = std::env::temp_dir().join(format!("plume-translate-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let lines = v(&["the copper owl", "", "a slow red bus"]);
        let fr = v(&["le hibou de cuivre", "", "un lent bus rouge"]);
        assert_eq!(kept(&dir, &lines, "fr"), None);
        keep(&dir, &lines, "fr", "Test", &Outcome::Lines(fr.clone()));
        assert_eq!(kept(&dir, &lines, "fr"), Some(Outcome::Lines(fr.clone())));
        assert_eq!(kept(&dir, &lines, "en"), None);
        keep(&dir, &lines, "en", "Test", &Outcome::Same);
        assert_eq!(kept(&dir, &lines, "en"), Some(Outcome::Same));
        // other lyrics, another file
        assert_eq!(kept(&dir, &v(&["the copper owl"]), "fr"), None);
        // a failure is never kept: it is asked again next time
        let other = v(&["a green spoon"]);
        keep(&dir, &other, "fr", "Test", &Outcome::Limit { daily: true });
        assert_eq!(kept(&dir, &other, "fr"), None);
        // the kept answer comes first: no request
        assert_eq!(translate_in(&dir, &lines, "fr", ""), Outcome::Lines(fr));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nothing_new_is_nothing_shown() {
        let lines = v(&["Oh oh oh", "the copper owl"]);
        assert_eq!(finish(&lines, v(&["oh, oh, oh!", "le hibou"])), Outcome::Lines(v(&["", "le hibou"])));
        assert_eq!(finish(&lines, v(&["Oh oh oh", ""])), Outcome::Same);
    }

    #[test]
    fn keys() {
        assert!(looks_like_key("0a1b2c3d-1111-2222-3333-444455556666:fx"));
        assert!(looks_like_key(" 0a1b2c3d-1111-2222-3333-444455556666 "));
        assert!(!looks_like_key("hello"));
        assert!(!looks_like_key("https://example.com/some/long/address/here"));
        assert_eq!(deepl_lang("en"), "EN-US");
        assert_eq!(deepl_lang("fr"), "FR");
    }

    #[test]
    fn every_language_has_its_name_for_each_service() {
        assert_eq!((deepl_lang("ja"), deepl_lang("zh"), deepl_lang("pt"), deepl_lang("de")), ("JA".into(), "ZH".into(), "PT-BR".into(), "DE".into()));
        assert_eq!((mymemory_lang("zh"), mymemory_lang("ja"), mymemory_lang("fr")), ("zh-CN", "ja", "fr"));
        // every language of the interface: a name each service knows (two letters, or a known region)
        for (_, code, _) in plume_ui::lang::ALL {
            let d = deepl_lang(code);
            assert!(d.len() == 2 || ["EN-US", "PT-BR"].contains(&d.as_str()), "{code}: {d}");
            assert!(d.starts_with(&code.to_uppercase()));
            let m = mymemory_lang(code);
            assert!(m == code || m == "zh-CN", "{code}: {m}");
        }
    }

    #[test]
    fn already_in_japanese_or_chinese_by_the_script() {
        let ja = v(&["しずかな よるに ひかる ほし", "きみの こえが きこえる", "青い 空へ とんで ゆく", "ふねは ゆっくり すすむ"]);
        let ja_kanji = v(&["夜空に光る星を見た", "君の声が遠くで聞こえる", "青い空へ飛んで行く"]);
        let zh = v(&["夜晚的星星在天空闪烁", "我们一起听风的声音", "小船慢慢地走向东方", "这是一个美丽的梦"]);
        let zh_trad = v(&["夜晚的星星在天空閃爍", "我們一起聽風的聲音", "這是一個美麗的夢", "小船慢慢地走向東方"]);
        let ko = v(&["밤하늘에 빛나는 별", "너의 목소리가 들려", "파란 하늘로 날아가"]);
        assert!(already_in(&ja, "ja") && already_in(&ja_kanji, "ja"));
        assert!(!already_in(&ja, "zh") && !already_in(&ja_kanji, "zh"));
        assert!(already_in(&zh, "zh") && !already_in(&zh, "ja"));
        // Traditional Chinese: not the interface's Simplified, the service decides
        assert!(!already_in(&zh_trad, "zh"));
        // other scripts, Latin letters, too few characters: never
        for lang in ["ja", "zh"] {
            assert!(!already_in(&ko, lang), "{lang}");
            assert!(!already_in(&v(&["the paper kite is flying over the bay", "and you know that I will be there"]), lang));
            assert!(!already_in(&v(&["星", "夜"]), lang));
        }
        // a song mostly in English with a few Japanese words: unsure
        let mixed = v(&[
            "the paper kite is flying over the bay tonight",
            "and you know that I will be there for you",
            "ほし ひかる",
            "we fold the fog and keep the keys",
        ]);
        assert!(!already_in(&mixed, "ja"));
        // and the old ones still work the same
        assert!(!already_in(&ja, "en") && !already_in(&zh, "fr"));
    }
}
