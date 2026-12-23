//! Lyrics of YouTube Music for the song that plays (timed when YouTube times them), and the captions people wrote for
//! its video (never the automatic ones).

use super::{
    Found,
    names::{Match, judge},
    to_lrc, usable,
};
use crate::{library::Track, yt};
use serde_json::{Value, json};

/// YouTube Music's lyrics for a song: of its own video, and of the same song under another video.
pub fn music(t: &Track, all: bool) -> Result<Vec<Found>, String> {
    let mut out = Vec::new();
    if let Some(id) = &t.yt {
        out.extend(of_video(id, &t.title, &t.artist, t.dur, Match::Same)?);
    }
    if out.iter().any(|f| f.synced) || (!all && !out.is_empty()) {
        return Ok(out);
    }
    // a song known by its names (a file, a music video): the song of YouTube Music that is surely the same
    let (titles, artists) = super::names::spellings(&t.title, &t.artist);
    let q = format!("{} {}", artists.first().cloned().unwrap_or_default(), titles.first().cloned().unwrap_or_default());
    let mut tried = 0;
    for g in yt::search(q.trim())?.into_iter().take(8) {
        let fit = judge((&t.title, &t.artist, t.dur), (&g.title, &g.artist, g.dur));
        let Some(id) = g.yt.as_deref().filter(|id| fit != Match::No && Some(*id) != t.yt.as_deref()) else { continue };
        tried += 1;
        for f in of_video(id, &g.title, &g.artist, g.dur, fit)? {
            if !out.iter().any(|o: &Found| o.text == f.text) {
                out.push(f);
            }
        }
        if (!all && !out.is_empty()) || tried >= 3 {
            break;
        }
    }
    Ok(out)
}

fn of_video(id: &str, title: &str, artist: &str, dur: f64, fit: Match) -> Result<Vec<Found>, String> {
    let v = yt::innertube("next", json!({ "videoId": id, "isAudioOnly": true }))?;
    let Some(page) = lyrics_page(&v) else { return Ok(Vec::new()) };
    let found = |text: String, synced: bool, by: String| Found {
        source: if by.is_empty() { "YouTube Music".into() } else { format!("YouTube Music ({by})") },
        title: title.into(),
        artist: artist.into(),
        album: String::new(),
        dur,
        synced,
        fit,
        id: format!("ytm:{id}:{}", if synced { "s" } else { "p" }),
        text,
    };
    // the mobile page has the times
    if let Ok(v) = yt::innertube_mobile("browse", json!({ "browseId": page }))
        && let Some((lines, by)) = timed(&v)
    {
        let text = to_lrc(&lines);
        if usable(&text) {
            return Ok(vec![found(text, true, by)]);
        }
    }
    let v = yt::innertube("browse", json!({ "browseId": page }))?;
    Ok(plain(&v).filter(|(text, _)| usable(text)).map(|(text, by)| found(text, false, by)).into_iter().collect())
}

/// The "Lyrics" tab of the player page (absent or grey when YouTube has none).
fn lyrics_page(v: &Value) -> Option<String> {
    v.pointer("/contents/singleColumnMusicWatchNextResultsRenderer/tabbedRenderer/watchNextTabbedResultsRenderer/tabs")?
        .as_array()?
        .iter()
        .map(|t| &t["tabRenderer"])
        .filter(|t| t["unselectable"].as_bool() != Some(true))
        .filter_map(|t| t.pointer("/endpoint/browseEndpoint/browseId").and_then(|b| b.as_str()))
        .find(|b| b.starts_with("MPLY"))
        .map(String::from)
}

fn credit(s: &str) -> String {
    s.trim().trim_start_matches("Source:").trim().to_string()
}

/// (time, line), and who wrote them down. None when a line has no time.
fn timed(v: &Value) -> Option<(Vec<(f64, String)>, String)> {
    let d = v.pointer("/contents/elementRenderer/newElement/type/componentType/model/timedLyricsModel/lyricsData")?;
    let mut lines = Vec::new();
    for l in d["timedLyricsData"].as_array()? {
        let ms: f64 = l.pointer("/cueRange/startTimeMilliseconds").and_then(|x| x.as_str().and_then(|s| s.parse().ok()).or(x.as_f64()))?;
        let text = l["lyricLine"].as_str().unwrap_or("").trim();
        lines.push((ms / 1000.0, if text == "♪" { String::new() } else { text.to_string() }));
    }
    // all at once: not really timed
    lines.iter().any(|l| l.0 > 1.0).then(|| (lines, credit(d["sourceMessage"].as_str().unwrap_or(""))))
}

fn plain(v: &Value) -> Option<(String, String)> {
    let s = v.pointer("/contents/sectionListRenderer/contents/0/musicDescriptionShelfRenderer")?;
    let runs = |v: &Value| v["runs"].as_array().map(|r| r.iter().filter_map(|x| x["text"].as_str()).collect::<String>()).unwrap_or_default();
    Some((runs(&s["description"]).replace("\r\n", "\n"), credit(&runs(&s["footer"]))))
}

// ───────────────────────── captions ─────────────────────────

/// The captions people wrote for the video that plays. Only those in the language of the video are sure to be what is
/// sung; the others can be translations, and wait to be chosen.
pub fn captions(t: &Track, all: bool) -> Result<Vec<Found>, String> {
    let Some(id) = &t.yt else { return Ok(Vec::new()) };
    // asked directly; yt-dlp when YouTube does not answer that way, or does not say which language is sung
    let direct = crate::direct::captions(id).ok().map(|l| {
        let lang = l.iter().find(|c| c.heard).map(|c| primary(&c.lang).to_lowercase());
        (lang, l.into_iter().filter(|c| !c.heard).collect::<Vec<_>>())
    });
    let mut read = Vec::new();
    let (lang, list) = match direct {
        Some((lang, l)) if all || l.is_empty() || lang.is_some() => {
            let named = l.iter().enumerate().map(|(i, c)| {
                let again = l[..i].iter().filter(|o| o.lang == c.lang).count();
                (if again > 0 { format!("{}-{again}", c.lang) } else { c.lang.clone() }, c.name.split(" - ").next().unwrap_or("").to_string())
            });
            let named = named.collect();
            read = l;
            (lang, named)
        }
        _ => human(&yt::video_info(id)?),
    };
    let mut out = Vec::new();
    for (n, (code, name)) in list.into_iter().enumerate().take(if all { 6 } else { 12 }) {
        let sure = lang.as_deref().is_some_and(|l| l == primary(&code));
        if !sure && !all {
            continue;
        }
        let Some(vtt) = (match read.get(n) {
            Some(c) => c.text("vtt").or_else(|| yt::caption(id, &c.lang)),
            None => yt::caption(id, &code),
        }) else {
            continue;
        };
        let lines = cues(&vtt);
        let text = to_lrc(&lines);
        if lines.iter().filter(|l| !l.1.is_empty()).count() < 6 || !usable(&text) {
            continue;
        }
        out.push(Found {
            source: format!("YouTube: {name}"),
            title: t.title.clone(),
            artist: t.artist.clone(),
            album: String::new(),
            dur: t.dur,
            synced: true,
            fit: if sure { Match::Same } else { Match::No },
            id: format!("cc:{id}:{code}"),
            text,
        });
        if !all {
            break;
        }
    }
    Ok(out)
}

fn primary(code: &str) -> &str {
    code.split(['-', '_']).next().unwrap_or(code)
}

/// The language spoken in the video (when YouTube tells), and its human captions (code, name).
fn human(v: &Value) -> (Option<String>, Vec<(String, String)>) {
    let lang = v["language"].as_str().map(|l| primary(l).to_lowercase()).or_else(|| {
        // the automatic captions name the language YouTube heard
        v["automatic_captions"].as_object()?.keys().find_map(|k| k.strip_suffix("-orig")).map(|l| primary(l).to_lowercase())
    });
    let list = v["subtitles"]
        .as_object()
        .map(|m| {
            m.iter()
                .filter(|(k, _)| *k != "live_chat")
                .map(|(k, f)| (k.clone(), f.pointer("/0/name").and_then(|n| n.as_str()).unwrap_or(k).split(" - ").next().unwrap_or(k).to_string()))
                .collect()
        })
        .unwrap_or_default();
    (lang, list)
}

/// The lines of a WebVTT file.
fn cues(vtt: &str) -> Vec<(f64, String)> {
    fn clock(s: &str) -> Option<f64> {
        let mut t = 0.0;
        for p in s.trim().split(':') {
            t = t * 60.0 + p.replace(',', ".").parse::<f64>().ok()?;
        }
        Some(t)
    }
    let mut out: Vec<(f64, String)> = Vec::new();
    let mut end = 0.0;
    let text = vtt.replace("\r\n", "\n");
    for block in text.split("\n\n") {
        let mut lines = block.lines();
        let Some(times) = lines.by_ref().find(|l| l.contains("-->")) else { continue };
        let Some((a, b)) = times.split_once("-->") else { continue };
        let (Some(start), Some(stop)) = (clock(a), b.split_whitespace().next().and_then(clock)) else { continue };
        let said = lines.map(untag).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
        if said.is_empty() {
            continue;
        }
        if out.last().is_some_and(|l| l.1 == said && start - end < 0.2) {
            end = stop;
            continue;
        }
        // a silence between two lines
        if !out.is_empty() && start - end > 5.0 {
            out.push((end, String::new()));
        }
        out.push((start, said));
        end = stop;
    }
    out
}

/// A caption's line without its tags, its notes ("[Music]") and its music signs.
fn untag(l: &str) -> String {
    let mut s = String::new();
    let mut tag = false;
    for c in l.chars() {
        match c {
            '<' => tag = true,
            '>' => tag = false,
            c if !tag => s.push(c),
            _ => {}
        }
    }
    for (a, b) in [("&lt;", "<"), ("&gt;", ">"), ("&nbsp;", " "), ("&#39;", "'"), ("&quot;", "\""), ("\u{200b}", ""), ("&amp;", "&")] {
        s = s.replace(a, b);
    }
    let s = s.trim().trim_matches(|c: char| matches!(c, '♪' | '♫' | '♬') || c.is_whitespace());
    let whole = |a: char, b: char| s.starts_with(a) && s.ends_with(b);
    if whole('[', ']') || whole('(', ')') || whole('【', '】') { String::new() } else { s.split_whitespace().collect::<Vec<_>>().join(" ") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captions_become_lines() {
        let vtt = "WEBVTT\nKind: captions\nLanguage: en\n\n00:00:01.000 --> 00:00:03.000 align:start\n♪ <c>The kettle</c> hums ♪\n\n\
                   00:00:03.000 --> 00:00:05.500\nand the\nlamp &amp; I agree\n\n00:00:05.500 --> 00:00:06.000\n[Music]\n\n\
                   00:01:20.000 --> 00:01:22.000\nGood night, lamp\n";
        assert_eq!(
            cues(vtt),
            vec![(1.0, "The kettle hums".into()), (3.0, "and the lamp & I agree".into()), (5.5, String::new()), (80.0, "Good night, lamp".into())]
        );
        let v = json!({ "language": "fr-FR", "subtitles": { "fr-abc": [{ "name": "French - x", "ext": "vtt" }], "en": [{ "name": "English" }], "live_chat": [{}] } });
        assert_eq!(human(&v).0.as_deref(), Some("fr"));
        assert_eq!(human(&v).1, vec![("en".to_string(), "English".to_string()), ("fr-abc".to_string(), "French".to_string())]);
        let v = json!({ "automatic_captions": { "ko-orig": [], "en": [] } });
        assert_eq!(human(&v).0.as_deref(), Some("ko"));
        assert_eq!(human(&json!({ "subtitles": { "en": [{}] } })).0, None);
    }

    #[test]
    fn timed_and_plain_answers() {
        let line = |t: &str, ms: Value| json!({ "lyricLine": t, "cueRange": { "startTimeMilliseconds": ms } });
        let model = |data: Value| {
            json!({ "contents": { "elementRenderer": { "newElement": { "type": { "componentType": { "model": { "timedLyricsModel":
                { "lyricsData": { "timedLyricsData": data, "sourceMessage": "Source: Nobody" } } } } } } } } })
        };
        let (l, by) = timed(&model(json!([line("The kettle hums", json!("1500")), line("♪", json!("4000"))]))).unwrap();
        assert_eq!((l, by.as_str()), (vec![(1.5, "The kettle hums".to_string()), (4.0, String::new())], "Nobody"));
        // one line without its time: not timed
        assert!(timed(&model(json!([line("a", json!("1500")), { "lyricLine": "b" }]))).is_none());
        let v = json!({ "contents": { "sectionListRenderer": { "contents": [{ "musicDescriptionShelfRenderer":
            { "description": { "runs": [{ "text": "one\r\ntwo" }] }, "footer": { "runs": [{ "text": "Source: Nobody" }] } } }] } } });
        assert_eq!(plain(&v).unwrap(), ("one\ntwo".to_string(), "Nobody".to_string()));
        assert!(plain(&json!({ "contents": { "messageRenderer": {} } })).is_none());
    }
}
