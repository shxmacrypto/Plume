//! Tables of songs: the CSV files of Exportify, Soundiiz, TuneMyMusic and Google Takeout, the sheets of Deezer's
//! workbook. Nothing says which program made a table and the headers are in the person's language, so the columns are
//! recognised by their names in the languages we know, then by what they hold (a column of YouTube video ids).

use super::{Brought, Heard, List, MAX_LIST, MAX_LISTS, MAX_SONGS, Saved, Song, clean, date, isrc, picture};
use crate::{community::yt_id_ok, yt::fold_words};
use std::collections::HashMap;

const MAX_ROWS: usize = 300_000;
const MAX_COLS: usize = 200;

/// The rows of a CSV file; what separates the columns is the sign found most on its first line.
pub fn csv(s: &str) -> Vec<Vec<String>> {
    let first = s.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let count = |d: char| {
        let mut quoted = false;
        first
            .chars()
            .filter(|c| {
                if *c == '"' {
                    quoted = !quoted;
                    false
                } else {
                    !quoted && *c == d
                }
            })
            .count()
    };
    // (as many of two signs: a tab is never in a title, a comma often is)
    let sep = [',', ';', '\t'].into_iter().filter(|d| count(*d) > 0).max_by_key(|d| count(*d)).unwrap_or(',');
    let (mut rows, mut row, mut cell) = (Vec::new(), Vec::new(), String::new());
    let mut chars = s.chars().peekable();
    let mut quoted = false;
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            // (a quote opens a cell only at its start: "12" vinyl" stays as it is)
            '"' if cell.is_empty() => quoted = true,
            c if quoted => cell.push(c),
            c if c == sep => {
                if row.len() < MAX_COLS {
                    row.push(std::mem::take(&mut cell));
                }
                cell.clear();
            }
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
                if rows.len() >= MAX_ROWS {
                    return rows;
                }
            }
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Col {
    Title,
    Artist,
    Album,
    Dur,
    Ms,
    Isrc,
    Added,
    List,
    Kind,
    Video,
    Cover,
    Explicit,
    /// "Artist - Title" in one cell (Apple's list of favourites).
    Both,
    Verdict,
    At,
    Heard,
    HeardMs,
}

/// A header, in the languages of the interface and as the known programs write it.
fn named(h: &str) -> Option<Col> {
    let w = fold_words(h).join(" ");
    Some(match w.as_str() {
        "track name"
        | "title"
        | "song title"
        | "track title"
        | "name"
        | "track"
        | "song"
        | "song name"
        | "titre"
        | "titre du morceau"
        | "titre de la chanson"
        | "nom du titre"
        | "nom de la piste"
        | "titel"
        | "songtitel"
        | "titel des songs"
        | "titulo"
        | "titulo de la cancion"
        | "nombre de la cancion"
        | "titolo"
        | "titolo del brano"
        | "titulo da musica"
        | "nome da musica"
        | "nome da faixa" => Col::Title,
        "artist" | "artists" | "artist name" | "artist names" | "artist name s" | "artist s" | "track artist" | "artiste" | "artistes" | "nom de l artiste"
        | "kunstler" | "interpret" | "name des kunstlers" | "artista" | "artistas" | "nombre del artista" | "nome do artista" | "nome dell artista" => {
            Col::Artist
        }
        // ("Artist Name 1", "Artist Name 2"...: one column for each)
        w if w.rsplit_once(' ').is_some_and(|(a, n)| n.len() <= 2 && n.bytes().all(|b| b.is_ascii_digit()) && named(a) == Some(Col::Artist)) => Col::Artist,
        "album" | "album name" | "album title" | "titre de l album" | "nom de l album" | "albumtitel" | "albumname" | "titulo del album"
        | "titulo do album" | "titolo dell album" | "nome do album" => Col::Album,
        "track duration ms" | "duration ms" | "duree ms" | "dauer ms" | "track length ms" => Col::Ms,
        "duration" | "track duration" | "length" | "duree" | "dauer" | "duracion" | "duracao" | "durata" => Col::Dur,
        "isrc" | "isrc code" | "code isrc" => Col::Isrc,
        "added at" | "date added" | "added date" | "added" | "time added" | "playlist video creation timestamp" | "date d ajout" | "ajoute le" => Col::Added,
        "playlist name" | "playlist" | "nom de la playlist" | "playlistname" | "nombre de la playlist" | "nome da playlist" | "nome della playlist" => {
            Col::List
        }
        "type" | "favorite type" => Col::Kind,
        "video id" | "videoid" | "youtube id" | "youtube url" | "song url" | "video url" | "id de la video" | "id video" | "id des videos" | "id do video" => {
            Col::Video
        }
        "album image url" | "image url" | "cover" => Col::Cover,
        "explicit" => Col::Explicit,
        "item description" => Col::Both,
        "preference" => Col::Verdict,
        "date" | "end time" | "endtime" | "ts" | "listened at" => Col::At,
        "listening time" | "temps d ecoute" => Col::Heard,
        "ms played" => Col::HeardMs,
        _ => return None,
    })
}

/// What a table is, from the name of its file or of its sheet.
#[derive(Clone, Copy, Debug, PartialEq)]
enum About {
    Liked,
    Albums,
    Artists,
    Heard,
    Other,
}

fn about(name: &str) -> About {
    let w = fold_words(name).concat();
    let has = |l: &[&str]| l.iter().any(|x| w.contains(x));
    let is = |l: &[&str]| l.contains(&w.trim_matches(|c: char| c.is_ascii_digit()));
    if has(&["listeninghistory", "streaminghistory", "historiquedecoute", "playhistory"]) {
        About::Heard
    } else if has(&["favoritealbum", "favouritealbum", "albumsfavoris", "albumspreferes", "savedalbum"]) {
        About::Albums
    } else if has(&["favoriteartist", "favouriteartist", "artistesfavoris", "artistespreferes", "followedartist"]) {
        About::Artists
    } else if has(&[
        "likedsong",
        "likedvideo",
        "likedmusic",
        "likedtrack",
        "favoritesong",
        "favoritetrack",
        "favouritesong",
        "favouritetrack",
        "lovedtrack",
        "lovedsong",
        "titreslikes",
        "titresaimes",
        "titresfavoris",
        "titrespreferes",
        "coupsdecoeur",
        "videosaimees",
        "videosquejaime",
        "morceauxfavoris",
        "lieblingssongs",
        "lieblingstitel",
        "videosichmag",
        "cancionesquetegustan",
        "videosquemegustan",
        "musicascurtidas",
        "videosmarcadoscomogostei",
        "branichetipiacciono",
        "videochetipiacciono",
    ]) || is(&["favorites", "favourites", "likes", "loved", "liked", "favoris", "favoriten", "favoritos", "preferiti"])
    {
        About::Liked
    } else {
        About::Other
    }
}

/// The YouTube video of a cell: its id, or a link to it.
fn video(s: &str) -> Option<String> {
    let s = s.trim();
    if yt_id_ok(s) {
        return Some(s.into());
    }
    let id = s.split_once("watch?v=").or_else(|| s.split_once("youtu.be/")).filter(|_| s.starts_with("http"))?.1.split(['&', '?', '#']).next()?;
    yt_id_ok(id).then(|| id.into())
}

fn seconds(s: &str) -> f64 {
    let s = s.trim();
    if s.contains(':') {
        return crate::yt::parse_clock(s).unwrap_or(0.0);
    }
    match s.replace(',', ".").parse::<f64>() {
        // (longer than 3 hours: these are milliseconds)
        Ok(n) if n > 10_800.0 && n < 1e9 => n / 1000.0,
        Ok(n) if n > 0.0 && n.is_finite() && n <= 10_800.0 => n,
        _ => 0.0,
    }
}

/// A date, also as a sheet keeps it (days since the end of 1899).
fn day(s: &str) -> u64 {
    match s.trim().parse::<f64>() {
        Ok(n) if (20_000.0..80_000.0).contains(&n) => ((n - 25_569.0) * 86_400.0).round() as u64,
        _ => date(s),
    }
}

/// Exportify writes "A,B" or "A;B".
fn people(cells: &[&str]) -> String {
    let mut out: Vec<String> = Vec::new();
    for c in cells.iter().flat_map(|c| c.split(';')).map(clean).filter(|c| !c.is_empty()) {
        let mut spaced = String::new();
        let mut it = c.chars().peekable();
        while let Some(x) = it.next() {
            spaced.push(x);
            // ("1,000 Mona Lisas" stays)
            if x == ',' && it.peek().is_some_and(|n| *n != ' ' && !n.is_ascii_digit()) {
                spaced.push(' ');
            }
        }
        if !out.contains(&spaced) {
            out.push(spaced);
        }
    }
    clean(&out.join(", "))
}

/// Which column is what, and the row after the headers. None: not a table of songs.
fn columns(rows: &[Vec<String>]) -> Option<(Vec<Option<Col>>, usize)> {
    for (i, r) in rows.iter().enumerate().take(12) {
        let cols: Vec<Option<Col>> = r.iter().map(|h| named(h)).collect();
        let has = |c: Col| cols.contains(&Some(c));
        if has(Col::Video) || has(Col::Title) && has(Col::Artist) || has(Col::Album) && has(Col::Artist) || has(Col::Both) && has(Col::Kind) {
            return Some((cols, i + 1));
        }
    }
    // headers in a language we do not know: a column of videos (Takeout: its title, its album, its artists follow)
    let head = rows.iter().position(|r| r.iter().any(|c| !c.trim().is_empty()))?;
    let wide = rows[head].len();
    let body = &rows[head + 1..];
    let v = (0..wide).find(|c| {
        let cells = || body.iter().take(200).filter_map(|r| r.get(*c)).filter(|x| !x.trim().is_empty());
        let n = cells().count();
        n > 0 && cells().filter(|x| video(x).is_some()).count() * 10 >= n * 9
    })?;
    let mut cols = vec![None; wide];
    cols[v] = Some(Col::Video);
    if wide >= v + 4 {
        cols[v + 1] = Some(Col::Title);
        cols[v + 2] = Some(Col::Album);
        cols[v + 3..].fill(Some(Col::Artist));
    }
    Some((cols, head + 1))
}

/// The channels followed (Takeout): their ids, their addresses, their names. The headers say nothing sure.
fn channels(rows: &[Vec<String>]) -> Option<Vec<Saved>> {
    let is = |s: &str| s.len() == 24 && s.starts_with("UC") && s.is_ascii();
    let body = rows.get(1..)?;
    let good: Vec<&Vec<String>> = body.iter().filter(|r| r.len() >= 3 && is(r[0].trim())).collect();
    (!good.is_empty() && good.len() * 10 >= body.iter().filter(|r| r.len() > 1).count() * 9).then(|| {
        let name = |s: &str| clean(s.trim().trim_end_matches(" - Topic"));
        good.into_iter().map(|r| Saved { title: name(&r[2]), ..Default::default() }).filter(|a| !a.title.is_empty()).take(MAX_LISTS).collect()
    })
}

/// A name of a file as the name of a playlist: "Road_trip-videos" is "Road trip".
pub fn list_name(file: &str) -> String {
    let base = file.rsplit('/').next().unwrap_or(file);
    let stem = base.rsplit_once('.').map_or(base, |(s, _)| s);
    let mut n = clean(&stem.replace('_', " "));
    for tail in ["-videos", " videos", "-vidéos", " vidéos", "-Videos"] {
        if let Some(s) = n.strip_suffix(tail).filter(|s| s.trim().chars().count() > 1) {
            n = s.trim().to_string();
            break;
        }
    }
    n
}

/// Reads a table into `out`. `name`: its file or its sheet. False: it is not a table of songs, albums or artists.
pub fn read(name: &str, rows: &[Vec<String>], out: &mut Brought) -> bool {
    if let Some(a) = channels(rows) {
        out.artists.extend(a);
        return true;
    }
    let about = about(name);
    let Some((cols, from)) = columns(rows) else {
        // (a table of artists has their names alone)
        let at = rows.first().and_then(|r| r.iter().position(|h| matches!(named(h), Some(Col::Artist | Col::Title))));
        if let (About::Artists, Some(at)) = (about, at) {
            let names = rows[1..].iter().filter_map(|r| r.get(at)).map(|n| clean(n)).filter(|n| !n.is_empty());
            out.artists.extend(names.map(|title| Saved { title, ..Default::default() }).take(MAX_LISTS));
            return true;
        }
        return false;
    };
    let has = |c: Col| cols.contains(&Some(c));
    let own = list_name(name);
    let mut lists: HashMap<String, usize> = HashMap::new();
    let mut room = MAX_SONGS.saturating_sub(out.songs());
    let named_songs = has(Col::Title) && has(Col::Video);
    for r in &rows[from..] {
        let all = |c: Col| cols.iter().zip(r).filter(move |(k, _)| **k == Some(c)).map(|(_, v)| v.as_str());
        let one = |c: Col| all(c).next().unwrap_or("");
        let mut s = Song {
            title: clean(one(Col::Title)),
            artist: people(&all(Col::Artist).collect::<Vec<_>>()),
            album: clean(one(Col::Album)),
            dur: one(Col::Ms).trim().parse::<f64>().ok().filter(|m| (0.0..1e9).contains(m)).map_or_else(|| seconds(one(Col::Dur)), |m| m / 1000.0),
            // (Takeout's playlists only say "Date")
            added: Some(day(one(Col::Added))).filter(|d| *d > 0).unwrap_or_else(|| day(one(Col::At))),
            yt: video(one(Col::Video)),
            isrc: isrc(one(Col::Isrc)),
            cover: picture(one(Col::Cover)),
            explicit: one(Col::Explicit).eq_ignore_ascii_case("true"),
        };
        let kind = fold_words(one(Col::Kind)).concat();
        let what = match kind.as_str() {
            "album" => About::Albums,
            "artist" => About::Artists,
            "favorite" | "favourite" | "favorites" | "liked" | "favori" => About::Liked,
            // (Apple's favourites: what was liked, or the opposite)
            "song" | "track" if has(Col::Both) => About::Liked,
            "playlist" if has(Col::Both) => continue,
            _ if has(Col::Kind) && !kind.is_empty() => About::Other,
            _ => about,
        };
        if has(Col::Both) {
            if fold_words(one(Col::Verdict)).concat().contains("dislike") {
                continue;
            }
            let t = clean(one(Col::Both));
            (s.artist, s.title) = match t.split_once(" - ") {
                Some((a, b)) => (a.trim().into(), b.trim().into()),
                None => (String::new(), t),
            };
        }
        match what {
            About::Albums => {
                let title = if s.album.is_empty() { std::mem::take(&mut s.title) } else { std::mem::take(&mut s.album) };
                if !title.is_empty() && out.albums.len() < MAX_SONGS {
                    out.albums.push(Saved { title, artist: s.artist, cover: s.cover, ..Default::default() });
                }
                continue;
            }
            About::Artists => {
                let title = if s.artist.is_empty() { s.title } else { s.artist };
                if !title.is_empty() && out.artists.len() < MAX_SONGS {
                    out.artists.push(Saved { title, ..Default::default() });
                }
                continue;
            }
            About::Heard => {
                let at = day(one(Col::At));
                let ms = one(Col::HeardMs).trim().parse::<f64>().ok().map(|m| m / 1000.0);
                let secs = ms.unwrap_or_else(|| seconds(one(Col::Heard))).clamp(0.0, 86_400.0) as u32;
                if s.good() && !s.title.is_empty() && at > 0 {
                    out.heard.push(Heard { at, secs, title: s.title, artist: s.artist });
                }
                continue;
            }
            _ => {}
        }
        if !s.good() {
            continue;
        }
        if room == 0 {
            out.cut = true;
            break;
        }
        room -= 1;
        let list = clean(one(Col::List));
        if what == About::Liked {
            out.liked.push(s);
        } else if list.is_empty() && named_songs && !has(Col::List) {
            // (the songs saved in YouTube Music: the only table of Takeout that has titles)
            out.library.push(s);
        } else {
            let name = if list.is_empty() { own.clone() } else { list };
            let i = *lists.entry(name.clone()).or_insert_with(|| {
                out.lists.push(List { name, ..Default::default() });
                out.lists.len() - 1
            });
            if out.lists[i].songs.len() < MAX_LIST {
                out.lists[i].songs.push(s);
            } else {
                out.cut = true;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn got(name: &str, text: &str) -> Brought {
        let mut b = Brought::default();
        assert!(read(name, &csv(text), &mut b), "{name}: not recognised");
        b
    }

    #[test]
    fn cells() {
        assert_eq!(csv("a;b;\"c;\"\"d\"\"\n2\"\r\n1;;3"), [vec!["a", "b", "c;\"d\"\n2"], vec!["1", "", "3"]]);
        assert_eq!(csv("a,b\n12\" mix,x\n"), [["a", "b"], ["12\" mix", "x"]]);
        assert_eq!(csv("one\ttwo, three"), [["one", "two, three"]]);
        assert!(csv("").is_empty());
        csv("\"never closed, \n a, b");
    }

    #[test]
    fn exportify() {
        let head = "\"Track URI\",\"Track Name\",\"Album Name\",\"Artist Name(s)\",\"Track Duration (ms)\",\"Explicit\",\"ISRC\",\"Added At\"\n";
        let b = got(
            "Road_trip.csv",
            &format!("{head}\"spotify:track:1\",\"Sea, again\",\"Shore\",\"Ana,Ben\",\"201500\",\"true\",\"USRC17607839\",\"2024-02-29T12:30:45Z\"\n,,,,,,,\n"),
        );
        assert_eq!((b.lists.len(), b.lists[0].name.as_str(), b.lists[0].songs.len()), (1, "Road trip", 1));
        let s = &b.lists[0].songs[0];
        assert_eq!((s.title.as_str(), s.artist.as_str(), s.dur, s.isrc.as_str(), s.added), ("Sea, again", "Ana, Ben", 201.5, "USRC17607839", 1_709_209_845));
        assert!(s.explicit);
        let b = got("Liked_Songs.csv", &format!("{head}a,T,Al,1,000,x\n"));
        assert_eq!((b.liked.len(), b.lists.len()), (1, 0));
    }

    #[test]
    fn tunemymusic_soundiiz_and_apple_favourites() {
        let b = got(
            "My Spotify Library.csv",
            "Track name,Artist name,Album,Playlist name,Type,ISRC,Spotify - id\nSea,Ana,Shore,,Favorite,,x\nTide,Ben,,Été,Playlist,,y\nRock,Cy,,Été,Playlist,,z\n,Dee,Peaks,,Album,,\n,Eve,,,Artist,,\n",
        );
        assert_eq!((b.liked.len(), b.lists.len(), b.lists[0].name.as_str(), b.lists[0].songs.len()), (1, 1, "Été", 2));
        assert_eq!(b.albums, [Saved { title: "Peaks".into(), artist: "Dee".into(), ..Default::default() }]);
        assert_eq!(b.artists[0].title, "Eve");
        let b = got("export.csv", "title;artist;album;isrc\nSea;Ana;Shore;USRC17607839\n");
        assert_eq!((b.lists[0].name.as_str(), b.lists[0].songs[0].isrc.as_str()), ("export", "USRC17607839"));
        let b = got(
            "Apple Music - Favorites.csv",
            "Favorite Type,Item Reference,Item Description,Last Modified,Preference\nSONG,1,Ana - Sea - live,2024,LIKE\nSONG,2,Ben - Tide,2024,DISLIKE\nPLAYLIST,3,Mix,2024,LIKE\nARTIST,4,Cy,2024,LIKE\n",
        );
        assert_eq!((b.liked.len(), b.liked[0].artist.as_str(), b.liked[0].title.as_str()), (1, "Ana", "Sea - live"));
        assert_eq!((b.artists.len(), b.lists.len()), (1, 0));
    }

    /// Takeout, in any language: the columns by what they hold.
    #[test]
    fn takeout() {
        let b = got(
            "Takeout/YouTube/playlists/Soirée-videos.csv",
            "ID de la vidéo,Horodatage\ndQw4w9WgXcQ,2024-02-29T12:30:45+00:00\nabcdefghi_1,2024-01-01T00:00:00+00:00\n",
        );
        assert_eq!((b.lists[0].name.as_str(), b.lists[0].songs.len()), ("Soirée", 2));
        assert_eq!(b.lists[0].songs[0].yt.as_deref(), Some("dQw4w9WgXcQ"));
        let b =
            got("音楽ライブラリの曲.csv", "動画 ID,曲名,アルバム名,アーティスト名 1,アーティスト名 2\ndQw4w9WgXcQ,Sea,Shore,Ana,Ben\nabcdefghi_1,Tide,,Cy,\n");
        assert_eq!(b.library.iter().map(|s| (s.title.as_str(), s.artist.as_str())).collect::<Vec<_>>(), [("Sea", "Ana, Ben"), ("Tide", "Cy")]);
        // the old shape: what is known of the playlist first, then its videos
        let b = got("Old.csv", "Playlist Id,Channel Id,Title\nPLx,UCx,Old\n\nVideo Id,Time Added\ndQw4w9WgXcQ,2020-01-01 00:00:00 UTC\n");
        assert_eq!((b.lists.len(), b.lists[0].songs[0].added), (1, 1_577_836_800));
        let b = got("subscriptions.csv", "Channel Id,Channel Url,Channel Title\nUCabcdefghijklmnopqrstuv,http://x,Ana - Topic\n");
        assert_eq!((b.artists[0].title.as_str(), b.songs()), ("Ana", 0));
        let b = got("Liked videos.csv", "Video ID,Playlist Video Creation Timestamp\ndQw4w9WgXcQ,2024-02-29T12:30:45+00:00\n");
        assert_eq!(b.liked.len(), 1);
    }

    #[test]
    fn deezer_sheets() {
        let mut b = Brought::default();
        let rows = |s: &str| csv(s);
        assert!(read("8_favoriteSong", &rows("Song Title\tArtist\tAlbum Title\tISRC\nSea\tAna\tShore\tUSRC17607839"), &mut b));
        assert!(read("6_favoriteAlbum", &rows("Album Title\tArtist\nShore\tAna"), &mut b));
        assert!(read("5_favoriteArtist", &rows("Artist\nBen"), &mut b));
        assert!(read("10_listeningHistory", &rows("Song Title\tArtist\tListening Time\tDate\nTide\tBen\t187\t45351.5"), &mut b));
        assert!(!read("1_basicInfo", &rows("User\tMail\nx\ty"), &mut b));
        assert_eq!((b.liked.len(), b.albums.len(), b.artists.len(), b.heard.len()), (1, 1, 1, 1));
        assert_eq!(b.heard[0], Heard { at: 1_709_208_000, secs: 187, title: "Tide".into(), artist: "Ben".into() });
    }

    #[test]
    fn other_tables_are_left_alone() {
        for t in ["Date,Amount\n2024-01-01,12\n", "", "\n\n", "a\n", "Playlist Id,Playlist Title (Original)\nPL1,My list\n"] {
            let mut b = Brought::default();
            assert!(!read("x.csv", &csv(t), &mut b), "{t:?}");
        }
        assert_eq!(people(&["1,000 Mona Lisas", "Ana;Ben"]), "1,000 Mona Lisas, Ana, Ben");
        assert_eq!((seconds("3:21"), seconds("201500"), seconds("201"), seconds("-4"), seconds("x")), (201.0, 201.5, 201.0, 0.0, 0.0));
    }
}
