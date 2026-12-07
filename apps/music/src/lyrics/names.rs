//! Is this the same song? Titles and artists are written in many ways ("Song (feat. X) [Official Video]", a channel's
//! name, accents, two scripts side by side): the spellings worth asking for, and a strict comparison of what comes
//! back. Wrong lyrics are worse than none.

use windows::{
    Win32::Globalization::{FoldStringW, LCMAP_SIMPLIFIED_CHINESE, LCMapStringEx, MAP_COMPOSITE, MAP_EXPAND_LIGATURES, MAP_FOLDCZONE},
    core::w,
};

/// Lower case, no accents, full-width letters made normal, traditional Chinese made simplified: to compare only.
pub fn fold(s: &str) -> String {
    let src: Vec<u16> = s.encode_utf16().collect();
    if src.is_empty() {
        return String::new();
    }
    let mut out = src.clone();
    unsafe {
        for flags in [MAP_FOLDCZONE, MAP_EXPAND_LIGATURES, MAP_COMPOSITE] {
            let n = FoldStringW(flags, &out, None);
            if n > 0 {
                let mut b = vec![0u16; n as usize];
                if FoldStringW(flags, &out, Some(&mut b)) > 0 {
                    out = b;
                }
            }
        }
        let n = LCMapStringEx(w!("zh-CN"), LCMAP_SIMPLIFIED_CHINESE, &out, None, None, None, Default::default());
        if n > 0 {
            let mut b = vec![0u16; n as usize];
            if LCMapStringEx(w!("zh-CN"), LCMAP_SIMPLIFIED_CHINESE, &out, Some(&mut b), None, None, Default::default()) > 0 {
                out = b;
            }
        }
    }
    String::from_utf16_lossy(&out)
        .chars()
        // the accents, set apart by the composite form
        .filter(|c| !matches!(*c as u32, 0x300..=0x36f | 0x3099 | 0x309a | 0))
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'ı' => 'i',
            'ø' => 'o',
            'đ' => 'd',
            'ł' => 'l',
            '’' | '‘' | '`' => '\'',
            c => c,
        })
        .filter(|c| !matches!(*c as u32, 0x300..=0x36f))
        .collect()
}

/// Only the letters and digits: "Do I Wanna Know?" and "do i wanna know" are the same.
pub fn compact(s: &str) -> String {
    fold(s).replace('&', "and").chars().filter(|c| c.is_alphanumeric()).collect()
}

fn words(s: &str) -> Vec<String> {
    fold(s).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect()
}

/// Letters that are not Latin: another script.
fn foreign(s: &str) -> bool {
    s.chars().any(|c| c.is_alphabetic() && c as u32 > 0x24f)
}

/// The parts between brackets, and the text without them.
fn brackets(s: &str) -> (String, Vec<String>) {
    let (mut out, mut inside, mut parts, mut depth) = (String::new(), String::new(), Vec::new(), 0);
    for c in s.chars() {
        match c {
            '(' | '[' | '{' | '（' | '【' | '〔' => {
                depth += 1;
                if depth > 1 {
                    inside.push(' ');
                }
            }
            ')' | ']' | '}' | '）' | '】' | '〕' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    parts.push(std::mem::take(&mut inside).trim().to_string());
                    out.push(' ');
                }
            }
            c if depth > 0 => inside.push(c),
            c => out.push(c),
        }
    }
    (tidy(&out), parts)
}

fn tidy(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").trim_matches(|c: char| c == '-' || c == '|' || c == '–' || c == '—' || c.is_whitespace()).to_string()
}

/// "… feat. X", "… ft. X": without it.
fn without_feat(s: &str) -> String {
    // (found on `s` itself: a lower-cased copy can be longer or shorter in bytes)
    let mut end = s.len();
    for cut in [" feat. ", " feat ", " ft. ", " ft ", " featuring "] {
        if let Some((i, _)) = crate::nocase::find(s, cut) {
            end = end.min(i);
        }
    }
    s.get(..end).unwrap_or(s).trim().to_string()
}

/// Words of a video's name that are not of the song.
const NOISE: &[&str] = &[
    "official",
    "officiel",
    "officielle",
    "oficial",
    "ufficiale",
    "video",
    "videoclip",
    "audio",
    "lyric",
    "lyrics",
    "paroles",
    "letra",
    "testo",
    "music",
    "clip",
    "visualizer",
    "visualiser",
    "mv",
    "hd",
    "hq",
    "4k",
    "remaster",
    "remastered",
    "remasterise",
    "remasterizado",
    "remasterizada",
    "explicit",
    "clean",
    "mono",
    "stereo",
    "radio",
    "edit",
    "version",
    "album",
    "single",
    "original",
    "mix",
    "bonus",
    "track",
    "deluxe",
    "anniversary",
    "가사",
    "뮤직비디오",
    "歌詞",
    "歌词",
    "клип",
    "текст",
];

/// "Song Official Music Video": "Song" (two such words at least, or "official").
fn without_tail(s: &str) -> String {
    let list: Vec<String> = NOISE.iter().map(|n| fold(n)).collect();
    let parts: Vec<&str> = s.split_whitespace().collect();
    let keep = parts.iter().rposition(|w| !list.contains(&compact(w)) && !compact(w).is_empty()).map(|i| i + 1).unwrap_or(0);
    let tail = &parts[keep..];
    let sure = tail.iter().filter(|w| !compact(w).is_empty()).count() >= 2 || tail.iter().any(|w| compact(w).starts_with("offici"));
    if keep > 0 && sure { parts[..keep].join(" ") } else { s.to_string() }
}

/// Words of a bracket or of a dash that say nothing about which song it is.
fn noise(part: &str) -> bool {
    let w = words(part);
    if w.is_empty() {
        return true;
    }
    if matches!(w[0].as_str(), "feat" | "ft" | "featuring" | "with" | "prod" | "from") {
        return true;
    }
    let list: Vec<String> = NOISE.iter().map(|n| fold(n)).collect();
    w.iter().any(|x| list.contains(x))
}

/// Versions that are another recording (live, remix, karaoke…), read in the title.
pub fn versions(title: &str) -> Vec<&'static str> {
    const V: [(&str, &str); 22] = [
        ("live", "live"),
        ("unplugged", "live"),
        ("remix", "remix"),
        ("rmx", "remix"),
        ("acoustic", "acoustic"),
        ("acoustique", "acoustic"),
        ("acustico", "acoustic"),
        ("acustica", "acoustic"),
        ("instrumental", "instrumental"),
        ("karaoke", "instrumental"),
        ("sped", "speed"),
        ("slowed", "speed"),
        ("nightcore", "speed"),
        ("demo", "demo"),
        ("cover", "cover"),
        ("tribute", "cover"),
        ("medley", "medley"),
        ("mashup", "medley"),
        ("reprise", "reprise"),
        ("orchestral", "acoustic"),
        ("extended", "extended"),
        ("commentary", "speech"),
    ];
    let (_, inside) = brackets(title);
    // only where a version is written: between brackets, or after a dash ("Live and Let Die" is a title)
    let after = title.split(" - ").skip(1).map(String::from);
    let mut out: Vec<&'static str> = Vec::new();
    for part in inside.into_iter().chain(after) {
        for w in words(&part) {
            if let Some((_, v)) = V.iter().find(|(k, _)| *k == w)
                && !out.contains(v)
            {
                out.push(v);
            }
        }
    }
    out.sort();
    out
}

fn push(list: &mut Vec<String>, s: String) {
    let s = tidy(&s);
    let c = compact(&s);
    if !c.is_empty() && !list.iter().any(|x| compact(x) == c) {
        list.push(s);
    }
}

/// The spellings of a title and of its artists worth asking for, the likeliest first.
pub fn spellings(title: &str, artist: &str) -> (Vec<String>, Vec<String>) {
    let mut artists = Vec::new();
    let channel = channel_name(artist);
    let list: Vec<String> = split_artists(&channel);
    if let Some(a) = list.first() {
        push(&mut artists, a.clone());
    }
    push(&mut artists, channel.clone());
    let (core, inside) = brackets(title);
    let core = without_tail(&without_feat(&core));
    let mut titles: Vec<String> = Vec::new();
    // "Artist - Title", as videos are named
    let dashes: Vec<String> = core.replace(['–', '—', '|', '│'], "-").split(" - ").map(tidy).filter(|s| !s.is_empty()).collect();
    if dashes.len() > 1 {
        let known: Vec<String> = list.iter().chain([&channel]).map(|a| compact(a)).filter(|a| a.len() > 1).collect();
        let is_artist = |p: &str| {
            let c = compact(p);
            known.iter().any(|k| c == *k || (k.len() > 3 && c.contains(k.as_str())) || (c.chars().count() > 3 && k.contains(c.as_str())))
        };
        let part_artist = dashes.iter().position(|p| is_artist(p));
        match part_artist {
            Some(i) => {
                // written as a name there, not as a channel
                for a in split_artists(&dashes[i]).into_iter().rev() {
                    artists.retain(|x| compact(x) != compact(&a));
                    artists.insert(0, a);
                }
                for (j, p) in dashes.iter().enumerate() {
                    if j != i && !noise(p) {
                        push(&mut titles, without_feat(p));
                    }
                }
            }
            None => {
                // a title in two scripts, or with a version after the dash
                push(&mut titles, dashes[0].clone());
                for p in &dashes[1..] {
                    if !noise(p) {
                        push(&mut titles, p.clone());
                    }
                }
                // or the song of an artist on a label's channel: each side can be the artist
                for p in &dashes {
                    if !noise(p) {
                        for a in split_artists(p) {
                            push(&mut artists, a);
                        }
                    }
                }
            }
        }
    } else {
        push(&mut titles, core.clone());
    }
    // "Artist [Title] Official Video": the title is in the brackets
    let known: Vec<String> = artists.iter().map(|a| compact(a)).filter(|a| a.chars().count() > 1).collect();
    let bare = compact(&core);
    if known.iter().any(|k| bare == *k || (k.chars().count() > 2 && (bare.contains(k.as_str()) || (bare.chars().count() > 2 && k.contains(bare.as_str()))))) {
        for p in inside.iter().rev() {
            if !noise(p) && versions(&format!("({p})")).is_empty() {
                titles.retain(|t| compact(t) != bare);
                titles.insert(0, p.clone());
            }
        }
    }
    // a quoted title in a video's name: 'PSY - "Title" M/V'
    for (open, close) in [('"', '"'), ('“', '”'), ('「', '」'), ('『', '』'), ('\u{2018}', '\u{2019}')] {
        if let Some(i) = core.find(open)
            && let Some(n) = core[i + open.len_utf8()..].find(close)
        {
            push(&mut titles, core[i + open.len_utf8()..i + open.len_utf8() + n].to_string());
        }
    }
    // the trailing "M/V", "MV"
    for t in titles.clone() {
        for end in [" M/V", " MV", " m/v"] {
            if let Some(x) = t.strip_suffix(end) {
                push(&mut titles, x.to_string());
            }
        }
    }
    // "One / Two" and "One, two": the first part
    for t in titles.clone() {
        if let Some((a, _)) = t.split_once(" / ") {
            push(&mut titles, a.to_string());
        }
    }
    // the whole title (a bracket can be a part of it), and a bracket in another script
    push(&mut titles, without_feat(title));
    for p in &inside {
        if !noise(p) && versions(&format!("({p})")).is_empty() && foreign(p) != foreign(&core) {
            push(&mut titles, p.clone());
        }
    }
    for a in &list {
        push(&mut artists, a.clone());
    }
    // "G.E.M. 鄧紫棋": each script alone
    for a in artists.clone() {
        if foreign(&a) && a.chars().any(|c| c.is_ascii_alphabetic()) {
            push(&mut artists, a.split_whitespace().filter(|w| foreign(w)).collect::<Vec<_>>().join(" "));
            push(&mut artists, a.split_whitespace().filter(|w| !foreign(w)).collect::<Vec<_>>().join(" "));
        }
    }
    for p in &inside {
        let low = p.to_lowercase();
        for start in ["feat. ", "feat ", "ft. ", "ft ", "with "] {
            if low.starts_with(start) && low.len() == p.len() {
                for a in split_artists(&p[start.len()..]) {
                    push(&mut artists, a);
                }
            }
        }
    }
    artists.truncate(8);
    titles.truncate(8);
    (titles, artists)
}

/// "QueenVEVO", "Queen - Topic", "Queen Official": Queen.
fn channel_name(a: &str) -> String {
    let mut s = a.trim().to_string();
    for end in [" - Topic", " VEVO", "VEVO", "Vevo", " Official", " officiel", " Officiel", " TV", " Music", " Channel"] {
        if let Some(x) = s.strip_suffix(end)
            && !x.trim().is_empty()
        {
            s = x.trim().to_string();
        }
    }
    if let Some(x) = s.strip_prefix("official")
        && !x.trim().is_empty()
    {
        s = x.trim().to_string();
    }
    s
}

fn split_artists(a: &str) -> Vec<String> {
    let mut s = a.to_string();
    for sep in
        [" feat. ", " feat ", " ft. ", " ft ", " Feat. ", " Ft. ", " featuring ", " x ", " X ", " × ", " & ", " et ", " and ", " y ", " with ", " vs ", " / "]
    {
        s = s.replace(sep, "\u{1}");
    }
    s.split([',', ';', '\u{1}', '、']).map(tidy).filter(|x| !x.is_empty()).collect()
}

/// What a song found elsewhere is worth for the one wanted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Match {
    /// Another song, or too unsure.
    No,
    /// The same song in another recording (longer, shorter): its words, not its timing.
    Words,
    /// The same recording.
    Same,
}

/// Compares the song wanted with one found (title, artist, seconds; 0: unknown).
pub fn judge(want: (&str, &str, f64), got: (&str, &str, f64)) -> Match {
    let (wt, wa) = spellings(want.0, want.1);
    let (gt, ga) = spellings(got.0, got.1);
    let same_title = wt.iter().any(|a| gt.iter().any(|b| title_eq(a, b)));
    if !same_title {
        return Match::No;
    }
    // a song named like its artist: one side of "Artist - Title" would pass for both
    if compact(got.0) == compact(got.1) && compact(want.1) != compact(got.1) {
        return Match::No;
    }
    let (v1, v2) = (versions(want.0), versions(got.0));
    let muted = |v: &[&str]| v.contains(&"instrumental") || v.contains(&"speech");
    if muted(&v1) != muted(&v2) {
        return Match::No;
    }
    let known = want.2 > 0.0 && got.2 > 0.0;
    let d = (want.2 - got.2).abs();
    let same_artist = wa.iter().any(|a| ga.iter().any(|b| artist_eq(a, b)));
    if !same_artist {
        // the same name in two scripts ("宇多田ヒカル", "Hikaru Utada"): only with the very same title, long enough to be
        // its own, and the same length
        let scripts = wa.iter().any(|a| foreign(a)) != ga.iter().any(|a| foreign(a));
        let long = wt.iter().any(|a| {
            let n = compact(a).chars().count();
            (n >= 8 || (foreign(a) && n >= 4)) && gt.iter().any(|b| compact(a) == compact(b))
        });
        if !(scripts && long && known && d <= 1.5) {
            return Match::No;
        }
    }
    if !known {
        return if v1 == v2 { Match::Words } else { Match::No };
    }
    if v1 != v2 {
        // a live or a remix passes for the song only if it lasts exactly as long
        return if d <= 2.0 { Match::Words } else { Match::No };
    }
    if d <= 3.5 {
        Match::Same
    } else if d <= 15.0 && d <= want.2 * 0.09 {
        Match::Words
    } else {
        Match::No
    }
}

/// The same names (title and artist), whatever the version or the length.
pub fn same_name(want: (&str, &str), got: (&str, &str)) -> bool {
    let (wt, wa) = spellings(want.0, want.1);
    let (gt, ga) = spellings(got.0, got.1);
    wt.iter().any(|a| gt.iter().any(|b| title_eq(a, b))) && wa.iter().any(|a| ga.iter().any(|b| artist_eq(a, b)))
}

fn title_eq(a: &str, b: &str) -> bool {
    let (ca, cb) = (compact(a), compact(b));
    if ca == cb {
        return !ca.is_empty();
    }
    // nearly the same words ("Song of the Wind" / "Song of Wind"), long titles only
    let (x, y) = (words(a), words(b));
    if x.len() < 4 || y.len() < 4 {
        return false;
    }
    let common = x.iter().filter(|w| y.contains(w)).count();
    common * 100 >= x.len().max(y.len()) * 80
}

fn artist_eq(a: &str, b: &str) -> bool {
    let strip = |s: &str| {
        let c = compact(s);
        c.strip_prefix("the").filter(|r| r.chars().count() > 2).map(String::from).unwrap_or(c)
    };
    let (ca, cb) = (strip(a), strip(b));
    if ca.is_empty() || cb.is_empty() {
        return false;
    }
    if ca == cb {
        return true;
    }
    // "Utada Hikaru" / "Hikaru Utada"; "Beyoncé Knowles" holds "Beyoncé"
    let (mut x, mut y) = (words(a), words(b));
    if x.len() > y.len() {
        std::mem::swap(&mut x, &mut y);
    }
    let long = x.iter().map(|w| w.chars().count()).sum::<usize>() >= 4;
    long && x.iter().all(|w| y.contains(w)) && (x.len() > 1 || y.len() <= 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A title whose lower case has another length in bytes still loses its "feat." part (it was kept whole).
    #[test]
    fn without_feat_letters_that_change_length() {
        assert_eq!(without_feat("İLKİNİŞ feat. Ezhel"), "İLKİNİŞ");
        assert_eq!(without_feat("ȺȺȺ Ft. x"), "ȺȺȺ");
        assert_eq!(without_feat("é\u{212A} featuring Zoë"), "é\u{212A}");
        assert_eq!(without_feat("Plain feat. X"), "Plain");
    }

    #[test]
    fn folding() {
        assert_eq!(compact("Çà & Là!"), "caandla");
        assert_eq!(compact("Ｆｕｌｌ　Ｗｉｄｔｈ"), "fullwidth");
        assert_eq!(compact("Şımarık"), "simarik");
        assert_eq!(compact("周杰倫"), compact("周杰伦"));
        assert_eq!(compact("Måneskin"), "maneskin");
        assert_eq!(compact(""), "");
    }

    #[test]
    fn spelling_lists() {
        let (t, a) = spellings("Blue Lantern (feat. Nobody) [Official Video]", "The Paper Boats, Nobody");
        assert_eq!(t[0], "Blue Lantern");
        assert_eq!(a[0], "The Paper Boats");
        assert!(a.contains(&"Nobody".to_string()));
        // as a video is named
        let (t, a) = spellings("Paper Boats - Blue Lantern (Official Audio)", "PaperBoatsVEVO");
        assert_eq!(t[0], "Blue Lantern", "{t:?} {a:?}");
        assert!(a.iter().any(|x| x == "Paper Boats"));
        // a remaster after a dash
        let (t, _) = spellings("Blue Lantern - Remastered 2011", "Paper Boats");
        assert_eq!(t[0], "Blue Lantern");
        // two scripts
        let (t, _) = spellings("青い灯 - Aoi Akari", "Boats");
        assert!(t.contains(&"青い灯".to_string()) && t.contains(&"Aoi Akari".to_string()));
        let (_, a) = spellings("X", "B.O.A.T. 紙船");
        assert!(a.contains(&"紙船".to_string()) && a.contains(&"B.O.A.T.".to_string()));
        // on a label's channel, and with the title between brackets
        let (t, a) = spellings("Paper Boats - Blue Lantern [가사/Lyrics]", "Some Label");
        assert!(t.contains(&"Blue Lantern".to_string()) && a.contains(&"Paper Boats".to_string()), "{t:?} {a:?}");
        let (t, _) = spellings("紙船 PaperBoats 【青い灯】Official Music Video", "紙船PaperBoats");
        assert_eq!(t[0], "青い灯", "{t:?}");
        assert_eq!(without_tail("Video Games"), "Video Games");
        assert_eq!(without_tail("Radio"), "Radio");
        assert_eq!(without_tail("Blue Radio"), "Blue Radio");
        assert_eq!(without_tail("Blue Lantern -Music Video-"), "Blue Lantern");
        assert_eq!(versions("Live and Let Go"), Vec::<&str>::new());
        assert_eq!(versions("Blue Lantern (Live at Home)"), vec!["live"]);
        assert_eq!(versions("Blue Lantern - Acoustic"), vec!["acoustic"]);
    }

    #[test]
    fn judging() {
        let want = ("Blue Lantern (Remastered)", "The Paper Boats, Nobody", 200.0);
        assert_eq!(judge(want, ("Blue Lantern", "Paper Boats", 201.0)), Match::Same);
        assert_eq!(judge(want, ("blue lantern", "Nobody & The Paper Boats", 198.0)), Match::Same);
        // another length: the words only; far from it: no
        assert_eq!(judge(want, ("Blue Lantern", "Paper Boats", 210.0)), Match::Words);
        assert_eq!(judge(want, ("Blue Lantern", "Paper Boats", 260.0)), Match::No);
        assert_eq!(judge(("Short", "Paper Boats", 60.0), ("Short", "Paper Boats", 70.0)), Match::No);
        // another song, another artist
        assert_eq!(judge(want, ("Blue Lanterns", "Paper Boats", 200.0)), Match::No);
        assert_eq!(judge(want, ("Blue Lantern", "Stone Ships", 200.0)), Match::No);
        assert_eq!(judge(want, ("Red Lantern", "Paper Boats", 200.0)), Match::No);
        // versions
        assert_eq!(judge(want, ("Blue Lantern (Karaoke Version)", "Paper Boats", 200.0)), Match::No);
        assert_eq!(judge(want, ("Blue Lantern (Live)", "Paper Boats", 207.0)), Match::No);
        assert_eq!(judge(want, ("Blue Lantern (Live)", "Paper Boats", 200.5)), Match::Words);
        // unknown length: never its timing
        assert_eq!(judge(("Blue Lantern", "Paper Boats", 0.0), ("Blue Lantern", "Paper Boats", 200.0)), Match::Words);
        // a video's names
        assert_eq!(judge(("Paper Boats - Blue Lantern (Official Video)", "PaperBoatsVEVO", 200.0), ("Blue Lantern", "Paper Boats", 200.0)), Match::Same);
        // the same artist in two scripts: the same title and length only
        assert_eq!(judge(("青い灯の歌", "紙の船", 180.0), ("青い灯の歌", "Kami no Fune", 180.5)), Match::Same);
        assert_eq!(judge(("青い灯の歌", "紙の船", 180.0), ("青い灯の歌", "Kami no Fune", 186.0)), Match::No);
        assert_eq!(judge(("Rain", "紙の船", 180.0), ("Rain", "Kami no Fune", 180.0)), Match::No);
        // names the other way round
        assert_eq!(judge(("First Rain", "Hikaru Boat", 180.0), ("First Rain", "Boat Hikaru", 180.0)), Match::Same);
        assert_eq!(judge(("Paper Boats - Blue Lantern (Lyrics)", "Some Label", 200.0), ("Blue Lantern", "Paper Boats", 200.0)), Match::Same);
        assert_eq!(judge(("Paper Boats - Blue Lantern (Lyrics)", "Some Label", 200.0), ("Blue Lantern", "Stone Ships", 200.0)), Match::No);
        assert_eq!(judge(("Paper Boats - Blue Lantern (Lyrics)", "Some Label", 200.0), ("Paper Boats", "Paper Boats", 200.0)), Match::No);
        assert_eq!(judge(("Queenly (Remastered)", "Queenly", 200.0), ("Queenly", "Queenly", 200.0)), Match::Same);
        // the artist's own name is not a title
        assert_eq!(judge(("Queenly - Night Opera", "Queenly Official", 200.0), ("Queenly", "Queenly", 200.0)), Match::No);
    }
}
