//! Spelling, checked by Windows' own dictionaries (nothing is sent anywhere): the language of Plume Notepad, those of
//! Windows and of the keyboards. A word is wrong when no dictionary knows it, so a text in two languages is not all red.

use std::{collections::HashMap, rc::Rc};
use windows::{
    Win32::{
        Globalization::{
            CORRECTIVE_ACTION_DELETE, GetUserPreferredUILanguages, ISpellChecker, ISpellCheckerFactory, LCIDToLocaleName, MUI_LANGUAGE_NAME,
            SpellCheckerFactory,
        },
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IEnumString},
        UI::Input::KeyboardAndMouse::{GetKeyboardLayoutList, HKL},
    },
    core::{HSTRING, PWSTR},
};

/// A longer line (data, not words) is not checked.
const LINE_MAX: usize = 10_000;
const LANGUAGES: usize = 4;
const SUGGESTIONS: usize = 5;

/// The wrong words of a line, in bytes.
pub type Wrong = Rc<Vec<(usize, usize)>>;

/// The letters a word is written with; a word whose letters no dictionary here uses is never called wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Script {
    Latin,
    Greek,
    Cyrillic,
    Hebrew,
    Arabic,
}

impl Script {
    fn of(word: &str) -> Option<Script> {
        let mut all = word.chars().filter(|c| c.is_alphabetic()).map(|c| match c {
            '\0'..='\u{24f}' | '\u{1e00}'..='\u{1eff}' => Some(Script::Latin),
            '\u{370}'..='\u{3ff}' | '\u{1f00}'..='\u{1fff}' => Some(Script::Greek),
            '\u{400}'..='\u{52f}' => Some(Script::Cyrillic),
            '\u{590}'..='\u{5ff}' => Some(Script::Hebrew),
            '\u{600}'..='\u{77f}' => Some(Script::Arabic),
            _ => None,
        });
        let first = all.next()??;
        all.all(|s| s == Some(first)).then_some(first)
    }

    /// The one of a dictionary ("fr-FR", "sr-Latn-RS").
    fn of_language(name: &str) -> Script {
        match name.split('-').next().unwrap_or("").to_ascii_lowercase().as_str() {
            _ if name.contains("Latn") => Script::Latin,
            "el" => Script::Greek,
            "ru" | "uk" | "be" | "bg" | "mk" | "sr" | "kk" | "ky" | "mn" | "tg" | "tt" => Script::Cyrillic,
            "he" | "yi" => Script::Hebrew,
            "ar" | "fa" | "ur" | "ps" | "ug" | "sd" => Script::Arabic,
            _ => Script::Latin,
        }
    }
}

pub struct Speller {
    checkers: Vec<(Script, ISpellChecker)>,
    /// The lines checked: what is on screen is looked up at each image.
    seen: HashMap<String, Wrong>,
}

fn strings(list: windows::core::Result<IEnumString>) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(list) = list else { return out };
    let mut s = [PWSTR::null()];
    unsafe {
        while list.Next(&mut s, None).is_ok() && !s[0].is_null() {
            out.push(s[0].to_string().unwrap_or_default());
            windows::Win32::System::Com::CoTaskMemFree(Some(s[0].0 as _));
            s[0] = PWSTR::null();
        }
    }
    out
}

/// The languages to look for, as Windows names them ("fr-FR"), the first ones first.
fn wanted() -> Vec<String> {
    let mut out = vec![plume_ui::lang::current().code().to_string()];
    unsafe {
        let (mut n, mut len) = (0, 0);
        if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut n, None, &mut len).is_ok() && len > 0 {
            let mut buf = vec![0u16; len as usize];
            if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut n, Some(PWSTR(buf.as_mut_ptr())), &mut len).is_ok() {
                out.extend(buf.split(|&u| u == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy));
            }
        }
        let mut keyboards = [HKL::default(); 16];
        let n = GetKeyboardLayoutList(Some(&mut keyboards)).clamp(0, 16) as usize;
        for k in &keyboards[..n] {
            let mut name = [0u16; 85];
            let len = LCIDToLocaleName(k.0 as usize as u32 & 0xffff, Some(&mut name), 0);
            if len > 1 {
                out.push(String::from_utf16_lossy(&name[..len as usize - 1]));
            }
        }
    }
    out
}

/// Which of the dictionaries `have` serve `want`: the same language and country, else the same language.
fn pick(want: &[String], have: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let of = |s: &str| s.split('-').next().unwrap_or("").to_ascii_lowercase();
    for w in want {
        let exact = have.iter().find(|h| h.eq_ignore_ascii_case(w));
        // (a language without a country: the country Windows itself is in, if it is there)
        let near = || want.iter().find(|x| x.contains('-') && of(x) == of(w)).and_then(|x| have.iter().find(|h| h.eq_ignore_ascii_case(x)));
        if let Some(h) = exact.or_else(near).or_else(|| have.iter().find(|h| of(h) == of(w)))
            && !out.contains(h)
        {
            out.push(h.clone());
        }
    }
    out.truncate(LANGUAGES);
    out
}

/// Whether what stands at `a..b` is a word of a sentence, not a path, an address, a name in some code or a number.
fn is_word(line: &str, a: usize, b: usize) -> bool {
    let w = &line[a..b];
    // (accents typed apart: Windows cuts the word there)
    let apart = |s: &str| s.contains(|c| ('\u{300}'..='\u{36f}').contains(&c));
    if apart(w)
        || line[b..].chars().next().is_some_and(|c| apart(c.encode_utf8(&mut [0; 4])))
        || line[..a].chars().next_back().is_some_and(|c| apart(c.encode_utf8(&mut [0; 4])))
    {
        return false;
    }
    if w.chars().count() < 2 || w.chars().any(|c| c.is_numeric()) || w.chars().skip(1).any(char::is_uppercase) {
        return false;
    }
    let from = line[..a].char_indices().rev().find(|(_, c)| c.is_whitespace()).map_or(0, |(i, c)| i + c.len_utf8());
    let to = line[b..].find(char::is_whitespace).map_or(line.len(), |i| b + i);
    // (the signs around a word: quotes, brackets, Markdown's stars)
    let bare = line[from..to].trim_matches(|c: char| !c.is_alphanumeric());
    !bare.contains(['/', '\\', '@', '_', '=', '<', '>', '{', '}', '[', ']', '|', '~', '$', '%', '^', '*', '+', '&', '`', '.', ':'])
}

impl Speller {
    pub fn new() -> Speller {
        Speller::of(&wanted())
    }

    fn of(want: &[String]) -> Speller {
        let mut checkers = Vec::new();
        unsafe {
            if let Ok(f) = CoCreateInstance::<_, ISpellCheckerFactory>(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER) {
                let have = strings(f.SupportedLanguages());
                checkers
                    .extend(pick(want, &have).iter().filter_map(|l| Some((Script::of_language(l), f.CreateSpellChecker(&HSTRING::from(l.as_str())).ok()?))));
            }
        }
        Speller { checkers, seen: HashMap::new() }
    }

    fn with(&self, script: Script) -> impl Iterator<Item = &ISpellChecker> {
        self.checkers.iter().filter(move |c| c.0 == script).map(|c| &c.1)
    }

    /// The wrong words of a line already checked.
    pub fn known(&self, line: &str) -> Option<Wrong> {
        if self.checkers.is_empty() || line.len() > LINE_MAX || line.is_empty() {
            return Some(Wrong::default());
        }
        self.seen.get(line).cloned()
    }

    pub fn check(&mut self, line: &str) -> Wrong {
        if let Some(w) = self.known(line) {
            return w;
        }
        let mut wrong = Vec::new();
        for script in [Script::Latin, Script::Greek, Script::Cyrillic, Script::Hebrew, Script::Arabic] {
            let mut own = self.with(script);
            let Some(first) = own.next() else { continue };
            let others: Vec<_> = own.collect();
            wrong.extend(errors(first, line).into_iter().filter(|&(a, b)| {
                let w = &line[a..b];
                is_word(line, a, b) && Script::of(w) == Some(script) && others.iter().all(|c| !errors(c, w).is_empty())
            }));
        }
        wrong.sort_unstable();
        let wrong = Rc::new(wrong);
        if self.seen.len() > 4000 {
            self.seen.clear();
        }
        self.seen.insert(line.to_string(), wrong.clone());
        wrong
    }

    /// What could have been meant, the best first.
    pub fn suggest(&self, word: &str) -> Vec<String> {
        let w = HSTRING::from(word);
        let own = Script::of(word).into_iter().flat_map(|s| self.with(s));
        let mut all: Vec<_> = own.map(|c| strings(unsafe { c.Suggest(&w) }).into_iter()).collect();
        let mut out: Vec<String> = Vec::new();
        // (one of each language in turn)
        while out.len() < SUGGESTIONS {
            let round: Vec<String> = all.iter_mut().filter_map(Iterator::next).collect();
            if round.is_empty() {
                break;
            }
            for s in round {
                if s != word && !out.contains(&s) {
                    out.push(s);
                }
            }
        }
        out.truncate(SUGGESTIONS);
        out
    }

    /// The word is right from now on. `keep`: in the person's own dictionary of Windows, for every program; else until
    /// Plume Notepad quits. (A test build never writes in that dictionary.)
    pub fn accept(&mut self, word: &str, keep: bool) {
        let w = HSTRING::from(word);
        for (_, c) in &self.checkers {
            unsafe {
                let _ = if keep && cfg!(not(feature = "test-hook")) { c.Add(&w) } else { c.Ignore(&w) };
            }
        }
        self.seen.clear();
    }
}

/// What a dictionary does not know in `text`, in bytes.
fn errors(c: &ISpellChecker, text: &str) -> Vec<(usize, usize)> {
    let mut at = Vec::with_capacity(text.len() + 1);
    for (i, ch) in text.char_indices() {
        at.extend(std::iter::repeat_n(i, ch.len_utf16()));
    }
    at.push(text.len());
    let mut out = Vec::new();
    unsafe {
        let Ok(list) = c.Check(&HSTRING::from(text)) else { return out };
        loop {
            let mut e = None;
            let _ = list.Next(&mut e);
            let Some(e) = e else { break };
            let (Ok(s), Ok(n)) = (e.StartIndex(), e.Length()) else { break };
            // (a word written twice is no wrong word)
            if e.CorrectiveAction().is_ok_and(|a| a == CORRECTIVE_ACTION_DELETE) {
                continue;
            }
            if let (Some(&a), Some(&b)) = (at.get(s as usize), at.get((s + n) as usize))
                && a < b
            {
                out.push((a, b));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(l: &[&str]) -> Vec<String> {
        l.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn the_dictionaries_of_the_person() {
        let have = s(&["de-DE", "en-GB", "en-US", "fr-CA", "fr-FR"]);
        assert_eq!(pick(&s(&["fr", "fr-FR", "en-US"]), &have), s(&["fr-FR", "en-US"]));
        assert_eq!(pick(&s(&["en", "ja-JP"]), &have), s(&["en-GB"]));
        assert_eq!(pick(&s(&["pl"]), &have), s(&[]));
    }

    #[test]
    fn letters_of_a_language() {
        assert_eq!(
            (Script::of("\u{e9}t\u{e9}"), Script::of("\u{5e9}\u{5dc}"), Script::of("\u{928}\u{92e}"), Script::of("a\u{440}")),
            (Some(Script::Latin), Some(Script::Hebrew), None, None)
        );
        assert_eq!(
            (Script::of_language("sr-Cyrl-RS"), Script::of_language("sr-Latn-RS"), Script::of_language("fr-FR")),
            (Script::Cyrillic, Script::Latin, Script::Latin)
        );
    }

    #[test]
    fn only_words_of_sentences() {
        let ok = |line: &str, w: &str| {
            let a = line.find(w).unwrap();
            is_word(line, a, a + w.len())
        };
        assert!(ok("a (wrod), here", "wrod") && ok("**wrod**", "wrod") && ok("wrod.", "wrod"));
        for (line, w) in [
            ("C:\\temp\\wrod", "wrod"),
            ("me@wrod.com", "wrod"),
            ("my_wrod = 1", "wrod"),
            ("wrod.txt", "wrod"),
            ("getWrod", "getWrod"),
            ("NASAX", "NASAX"),
            ("b2bx", "b2bx"),
            ("x", "x"),
        ] {
            assert!(!ok(line, w), "{line}");
        }
    }

    /// With the dictionaries of this Windows (English is there on nearly all of them).
    #[test]
    fn wrong_words_are_found_by_windows() {
        unsafe {
            let _ = windows::Win32::System::Ole::OleInitialize(None);
        }
        let mut sp = Speller::of(&s(&["en-US"]));
        if sp.checkers.is_empty() {
            println!("no English dictionary here");
            return;
        }
        let line = "\u{1F600} The hosue is \u{e9}norme on my_hosue.";
        assert!(sp.known(line).is_none());
        let words: Vec<&str> = sp.check(line).iter().map(|&(a, b)| &line[a..b]).collect();
        assert!(words.contains(&"hosue") && words.len() <= 2, "{words:?}");
        assert!(sp.known(line).is_some());
        // no dictionary for these letters, accents typed apart, a word written twice: nothing to say
        assert!(sp.check("\u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{43f}\u{440}\u{438}\u{432}\u{435}\u{442} \u{928}\u{92e} e\u{301}te\u{301} the the house").is_empty());
        assert!(sp.suggest("hosue").contains(&"house".to_string()), "{:?}", sp.suggest("hosue"));
        sp.accept("hosue", false);
        assert!(!sp.check("hosue").iter().any(|_| true));
        // a word of another language that has its dictionary is right
        let mut two = Speller::of(&s(&["en-US", "fr-FR"]));
        if two.checkers.len() == 2 {
            assert!(two.check("the maison is hosue").len() == 1);
        }
    }
}
