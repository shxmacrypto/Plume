//! What a copy made in a web page says besides its text: the site it comes from, and its HTML. Of the page's address only
//! the site is kept ("github.com"), never the rest: an address can hold a search, a name or a key.

/// The site of an address, as people know it: "https://www.github.com/a?b" → "github.com". Only web pages have one.
pub fn site_of(address: &str) -> Option<String> {
    let a = address.trim();
    let a = a.strip_prefix("blob:").or_else(|| a.strip_prefix("view-source:")).unwrap_or(a);
    let (scheme, rest) = a.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    host(rest)
}

/// The name of the computer at the start of what follows "://" (without a user's name nor a port).
fn host(rest: &str) -> Option<String> {
    let h = rest.split(['/', '?', '#', '\\']).next()?;
    let h = h.rsplit('@').next()?;
    let h = match h.strip_prefix('[') {
        // (an IPv6 address)
        Some(v6) => v6.split(']').next()?,
        None => h.split(':').next()?,
    };
    let h = h.trim_end_matches('.').to_lowercase();
    let h = h.strip_prefix("www.").filter(|r| r.contains('.')).unwrap_or(&h);
    let good = !h.is_empty() && h.len() <= 253 && h.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ':'));
    good.then(|| h.to_string())
}

/// A site as it is kept in the list of those that are ignored: typed ("GitHub.com") or pasted (its whole address).
pub fn clean_site(typed: &str) -> Option<String> {
    let t = typed.trim();
    let rest = t.split_once("://").map_or(t, |(_, r)| r);
    host(rest.strip_prefix("*.").unwrap_or(rest)).filter(|h| h.contains('.') || h == "localhost")
}

/// `site` is one of `list`, or a part of one ("gist.github.com" of "github.com").
pub fn listed(site: &str, list: &[String]) -> bool {
    !site.is_empty() && list.iter().any(|l| site.strip_suffix(l.as_str()).is_some_and(|before| before.is_empty() || before.ends_with('.')))
}

/// The lines before the HTML itself, in the "HTML Format" of Windows ("Version:0.9", "StartHTML:…", "SourceURL:…").
fn header(html: &str) -> &str {
    &html[..html.find('<').unwrap_or(html.len())]
}

const SOURCE: &str = "SourceURL:";

/// The address of the page, which browsers write in the header.
pub fn source_in_html(html: &str) -> Option<&str> {
    header(html).lines().find_map(|l| l.strip_prefix(SOURCE)).map(str::trim)
}

/// The same "HTML Format" with only the site of its page: the places written in its header follow. None if its header is
/// not understood (the formatting is then not kept).
pub fn without_address(html: &str) -> Option<String> {
    let Some(address) = source_in_html(html) else { return Some(html.to_string()) };
    let short = site_of(address).map(|s| if s.contains(':') { format!("https://[{s}]/") } else { format!("https://{s}/") }).unwrap_or_default();
    if short == address {
        return Some(html.to_string());
    }
    let head = header(html);
    let old = head.split_inclusive('\n').find(|l| l.starts_with(SOURCE))?;
    let new = format!("{SOURCE}{short}{}", &old[old.trim_end_matches(['\r', '\n']).len()..]);
    let gone = old.len() as i64 - new.len() as i64;
    let mut out = String::with_capacity(html.len() + new.len());
    for line in head.split_inclusive('\n') {
        let words = line.trim_end_matches(['\r', '\n']);
        match words.split_once(':') {
            Some(("SourceURL", _)) => out.push_str(&new),
            Some((name @ ("StartHTML" | "EndHTML" | "StartFragment" | "EndFragment" | "StartSelection" | "EndSelection"), at)) => {
                let wide = at.len();
                let n: i64 = at.trim().parse().ok()?;
                // (-1: not said)
                let n = if n < 0 { n } else { n - gone };
                out.push_str(&format!("{name}:{n:0wide$}{}", &line[words.len()..]));
            }
            _ => out.push_str(line),
        }
    }
    // (a place that takes one more digit moves all the others)
    if out.len() as i64 != head.len() as i64 - gone {
        return None;
    }
    out.push_str(&html[head.len()..]);
    Some(out)
}

/// The text of an "HTML Format", for a page that copies nothing else: what a person reads, a line for each paragraph.
pub fn text_of(html: &str) -> String {
    let body = &html[header(html).len()..];
    let body = body.split_once("<!--StartFragment-->").map_or(body, |(_, b)| b);
    let body = body.split_once("<!--EndFragment-->").map_or(body, |(b, _)| b);
    let mut out = String::new();
    // in a <pre>, spaces and ends of line are as they are written
    let mut pre = 0usize;
    let mut rest = body;
    while !rest.is_empty() {
        let cut = rest.find('<').unwrap_or(rest.len());
        words(&rest[..cut], pre > 0, &mut out);
        rest = &rest[cut..];
        if rest.is_empty() {
            break;
        }
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.find("-->").map_or("", |i| &comment[i + 3..]);
            continue;
        }
        if !rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?')) {
            out.push('<');
            rest = &rest[1..];
            continue;
        }
        let Some(end) = tag_end(rest) else { break };
        let tag = &rest[1..end];
        rest = &rest[end + 1..];
        let (close, tag) = tag.strip_prefix('/').map_or((false, tag), |t| (true, t));
        let name = tag.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or("").to_ascii_lowercase();
        match name.as_str() {
            "style" | "script" | "title" | "template" if !close && !tag.ends_with('/') => rest = after(rest, &name),
            "br" => {
                out.truncate(out.trim_end_matches(' ').len());
                out.push('\n');
            }
            "pre" => {
                line(&mut out);
                pre = if close { pre.saturating_sub(1) } else { pre + 1 };
            }
            "td" | "th" if !close && !out.is_empty() && !out.ends_with('\n') => {
                out.truncate(out.trim_end_matches(' ').len());
                out.push('\t');
            }
            "p" | "div" | "li" | "tr" | "ul" | "ol" | "table" | "blockquote" | "section" | "article" | "header" | "footer" | "hr" | "dt" | "dd" | "h1"
            | "h2" | "h3" | "h4" | "h5" | "h6" => line(&mut out),
            _ => {}
        }
    }
    out.trim().replace('\n', "\r\n")
}

/// Where a tag ends (its `>`): one inside quotes is part of a value.
fn tag_end(s: &str) -> Option<usize> {
    let mut quote = None;
    for (i, c) in s.char_indices() {
        match (quote, c) {
            (None, '>') => return Some(i),
            (None, '"' | '\'') if s[..i].trim_end().ends_with('=') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            _ => {}
        }
    }
    None
}

/// What follows the end of the element `name`.
fn after<'a>(s: &'a str, name: &str) -> &'a str {
    let mut from = 0;
    while let Some(i) = s[from..].find("</") {
        let at = from + i + 2;
        if s.get(at..at + name.len()).is_some_and(|n| n.eq_ignore_ascii_case(name)) {
            return s[at..].find('>').map_or("", |e| &s[at + e + 1..]);
        }
        from = at;
    }
    ""
}

/// A new line, unless one was just begun.
fn line(out: &mut String) {
    out.truncate(out.trim_end_matches(' ').len());
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}

fn words(s: &str, as_is: bool, out: &mut String) {
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        let (c, len) = if c == '&' { sign(rest).unwrap_or(('&', 1)) } else { (c, c.len_utf8()) };
        let typed = len == 1 || rest.as_bytes()[0] != b'&';
        rest = &rest[len..];
        if as_is {
            if c != '\r' {
                out.push(c);
            }
        } else if typed && c.is_ascii_whitespace() {
            if !out.is_empty() && !out.ends_with([' ', '\n', '\t']) {
                out.push(' ');
            }
        } else {
            out.push(if c == '\u{a0}' { ' ' } else { c });
        }
    }
}

/// "&amp;" at the start of `s`: the sign it stands for, and its length.
fn sign(s: &str) -> Option<(char, usize)> {
    let end = s.bytes().take(12).position(|b| b == b';')?;
    let name = &s[1..end];
    let c = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        _ => {
            let n = name.strip_prefix('#')?;
            let n = n.strip_prefix(['x', 'X']).map_or_else(|| n.parse().ok(), |h| u32::from_str_radix(h, 16).ok())?;
            char::from_u32(n).filter(|c| *c != '\0')?
        }
    };
    Some((c, end + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_site_of_an_address() {
        for (a, s) in [
            ("https://www.github.com/owner/repo?token=x#y", Some("github.com")),
            ("http://localhost:57773/some/page?token=abc#frag", Some("localhost")),
            ("HTTPS://Docs.Rust-Lang.org", Some("docs.rust-lang.org")),
            ("https://me:secret@example.com:8080/", Some("example.com")),
            ("https://example.com?q=@evil.org", Some("example.com")),
            ("blob:https://app.example.com/0f-1", Some("app.example.com")),
            ("http://[::1]:80/a", Some("::1")),
            ("https://www.fr/", Some("www.fr")),
            ("https://é.example/", Some("é.example")),
            ("file:///C:/Users/me/secret.html", None),
            ("chrome-extension://abcdef/popup.html", None),
            ("about:blank", None),
            ("https://", None),
            ("https://a b/", None),
            ("", None),
        ] {
            assert_eq!(site_of(a).as_deref(), s, "{a}");
        }
        assert_eq!(site_of(&format!("https://{}/", "a".repeat(300))), None);
    }

    #[test]
    fn sites_that_are_ignored() {
        for (typed, s) in [
            (" GitHub.com ", Some("github.com")),
            ("https://www.github.com/a?b", Some("github.com")),
            ("*.bank.fr", Some("bank.fr")),
            ("localhost", Some("localhost")),
            ("github", None),
            ("", None),
            ("a b.com", None),
        ] {
            assert_eq!(clean_site(typed).as_deref(), s, "{typed}");
        }
        let list = ["github.com".to_string()];
        assert!(listed("github.com", &list) && listed("gist.github.com", &list));
        assert!(!listed("notgithub.com", &list) && !listed("github.com.evil.org", &list) && !listed("", &list) && !listed("a.org", &[]));
    }

    /// As Chromium writes it.
    fn clip(source: &str, fragment: &str) -> String {
        let (a, b) = ("<html>\r\n<body>\r\n<!--StartFragment-->", "<!--EndFragment-->\r\n</body>\r\n</html>");
        let source = if source.is_empty() { String::new() } else { format!("SourceURL:{source}\r\n") };
        let head = |n: [usize; 4]| {
            format!("Version:0.9\r\nStartHTML:{:010}\r\nEndHTML:{:010}\r\nStartFragment:{:010}\r\nEndFragment:{:010}\r\n{source}", n[0], n[1], n[2], n[3])
        };
        let n = head([0; 4]).len();
        let f = n + a.len();
        format!("{}{a}{fragment}{b}", head([n, f + fragment.len() + b.len(), f, f + fragment.len()]))
    }

    fn at(html: &str, name: &str) -> usize {
        html.lines().find_map(|l| l.strip_prefix(name)).unwrap().trim_start_matches(':').parse().unwrap()
    }

    /// The address of the page goes, and what its header says is still where it says.
    #[test]
    fn html_without_the_address_of_its_page() {
        let whole = clip("https://www.example.com/a/search?q=my+secret#x", "<b>héllo</b>");
        let h = without_address(&whole).unwrap();
        assert!(!h.contains("secret") && source_in_html(&h) == Some("https://example.com/"));
        assert_eq!(&h[at(&h, "StartFragment")..at(&h, "EndFragment")], "<b>héllo</b>");
        assert_eq!((h[at(&h, "StartHTML")..].starts_with("<html>"), at(&h, "EndHTML")), (true, h.len()));
        assert_eq!(h, clip("https://example.com/", "<b>héllo</b>"), "as if it had been copied so");
        assert_eq!(without_address(&h).as_deref(), Some(&h[..]), "nothing more to do");
        // no address: as it is; one that is no site: taken out
        let none = clip("", "x");
        assert_eq!(without_address(&none).as_deref(), Some(&none[..]));
        let file = without_address(&clip("file:///C:/Users/me/a.html", "x")).unwrap();
        assert!(!file.contains("Users") && &file[at(&file, "StartFragment")..at(&file, "EndFragment")] == "x");
        // a short site is made longer than nothing: the places follow the other way too
        let short = without_address(&clip("http://a.b", "x")).unwrap();
        assert_eq!(&short[at(&short, "StartFragment")..at(&short, "EndFragment")], "x");
        // a header that makes no sense: the formatting is not kept rather than the address
        assert_eq!(without_address("StartHTML:x\r\nSourceURL:https://a.b/c?d\r\n<b>x</b>"), None);
        // in the page itself, such words are only words
        assert_eq!(source_in_html(&clip("", "SourceURL:https://a.b/")), None);
    }

    #[test]
    fn the_text_of_html() {
        for (html, text) in [
            ("<style>p{color:red}</style><p>only <b>html</b>&nbsp;here &amp; there</p>\n<p>two</p>", "only html here & there\r\ntwo"),
            ("<ul><li>one</li><li>two</li></ul>", "one\r\ntwo"),
            ("<table><tr><td>a</td><td>b</td></tr><tr><td>c</td><td>d</td></tr></table>", "a\tb\r\nc\td"),
            ("<pre>fn main() {\n    x &lt; 3\n}</pre>", "fn main() {\r\n    x < 3\r\n}"),
            ("a<br>b<!-- <p>no</p> -->c", "a\r\nbc"),
            (r#"<a title="a > b" href='x'>link</a> &#233;&#xe9; &nope; & co"#, "link éé &nope; & co"),
            (r#"<img src="https://a.b/c.png" alt="x">"#, ""),
            ("<script>var a = '<b>';</script>  text  ", "text"),
            ("it's <i>\"quoted\"</i>, 1 < 2", "it's \"quoted\", 1 < 2"),
        ] {
            assert_eq!(text_of(&clip("", html)), text, "{html}");
        }
        assert_eq!(text_of("<p>no header</p>"), "no header");
        assert_eq!(text_of(&clip("", "<style>never closed")), "");
        // a megabyte of tags is read in one go
        let start = std::time::Instant::now();
        text_of(&"<b a='>'>é</b> &amp; <".repeat(60_000));
        // 0.3 s alone; reading the rest again at each tag would take minutes. Wide, for a PC busy with builds.
        assert!(start.elapsed().as_secs() < 30);
    }
}
