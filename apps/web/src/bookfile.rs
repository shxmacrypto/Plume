//! Favorites in a file every browser reads (the « Netscape » HTML of Chrome, Edge, Firefox, Safari): written by
//! « Export », read by « Import ». Folders inside folders become one name (« Work / Mail »): Plume Web has one level.
use super::*;

/// A favorite as the list keeps it (`marks.rs`), in the folder `d` ('' for none).
pub fn entry(u: &str, t: &str, d: &str) -> Value {
    let mut b = json!({"u": u, "t": if t.trim().is_empty() { import::host_of(u) } else { t.trim().to_string() }, "f": ""});
    let d = marks::folder(d);
    if !d.is_empty() {
        b["d"] = json!(d);
    }
    b
}

/// The folder `name` inside `d`.
pub fn under(d: &str, name: &str) -> String {
    match (d.trim(), name.trim()) {
        (d, "") => d.to_string(),
        ("", n) => n.to_string(),
        (d, n) => format!("{d} / {n}"),
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn unesc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.char_indices().take(12).find(|(_, c)| *c == ';').map(|(k, _)| k);
        let c = end.and_then(|k| match &rest[1..k] {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            n => {
                let n = n.strip_prefix('#')?;
                let code = n.strip_prefix(['x', 'X']).map_or_else(|| n.parse().ok(), |h| u32::from_str_radix(h, 16).ok());
                code.and_then(char::from_u32)
            }
        });
        match (c, end) {
            (Some(c), Some(k)) => {
                out.push(c);
                rest = &rest[k + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

/// The file written by « Export ».
pub fn write(list: &[Value]) -> String {
    let mut out = String::from(
        "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n<TITLE>Bookmarks</TITLE>\n<H1>Bookmarks</H1>\n<DL><p>\n",
    );
    let mut open = "";
    for b in list {
        let d = b["d"].as_str().unwrap_or("");
        if d != open {
            if !open.is_empty() {
                out.push_str("    </DL><p>\n");
            }
            if !d.is_empty() {
                out.push_str(&format!("    <DT><H3>{}</H3>\n    <DL><p>\n", esc(d)));
            }
            open = d;
        }
        let pad = if d.is_empty() { "    " } else { "        " };
        out.push_str(&format!("{pad}<DT><A HREF=\"{}\">{}</A>\n", esc(b["u"].as_str().unwrap_or("")), esc(b["t"].as_str().unwrap_or(""))));
    }
    if !open.is_empty() {
        out.push_str("    </DL><p>\n");
    }
    out + "</DL><p>\n"
}

/// Value of the attribute `name` of a tag (`text`: what follows « < »).
fn attr(text: &str, name: &str) -> Option<String> {
    let low = text.to_ascii_lowercase();
    let mut at = 0;
    while let Some(i) = low[at..].find(name).map(|i| i + at) {
        at = i + name.len();
        let Some(v) = low[at..].trim_start().strip_prefix('=') else { continue };
        if !low[..i].ends_with(|c: char| c.is_ascii_whitespace()) {
            continue;
        }
        let v = v.trim_start();
        let v = &text[text.len() - v.len()..];
        return Some(unesc(match v.chars().next() {
            Some(q @ ('"' | '\'')) => v[1..].split(q).next().unwrap_or(""),
            _ => v.split(|c: char| c.is_whitespace()).next().unwrap_or(""),
        }));
    }
    None
}

/// The favorites of a file, web addresses only. The folder « Bookmarks bar » of a browser is not a folder here.
pub fn read(html: &str) -> Vec<Value> {
    let (mut out, mut path, mut next): (Vec<Value>, Vec<String>, Option<String>) = (vec![], vec![], None);
    let mut rest = html;
    while let Some(i) = rest.find('<') {
        rest = &rest[i + 1..];
        let Some(end) = rest.find('>') else { break };
        let (tag, after) = (&rest[..end], &rest[end + 1..]);
        let name = tag.split(|c: char| c.is_whitespace()).next().unwrap_or("").to_ascii_lowercase();
        let text = || unesc(after[..after.find('<').unwrap_or(after.len())].trim());
        match name.as_str() {
            "h3" => next = Some(if attr(tag, "personal_toolbar_folder").is_some_and(|v| v.eq_ignore_ascii_case("true")) { String::new() } else { text() }),
            // (the first list has no name)
            "dl" => path.push(next.take().unwrap_or_default()),
            "/dl" => _ = path.pop(),
            "a" => {
                if let Some(u) = attr(tag, "href").filter(|u| u.starts_with("http://") || u.starts_with("https://")) {
                    out.push(entry(&u, &text(), &path.iter().fold(String::new(), |d, n| under(&d, n))));
                }
            }
            _ => {}
        }
        rest = after;
    }
    out
}

impl App {
    pub fn bm_export(&mut self) {
        let filter = "HTML (*.html)\0*.html\0\0";
        let Some(p) = tools07::save_dialog(HWND(self.window.hwnd() as _), "plume-favorites.html", filter, "html") else { return };
        let ok = std::fs::write(p, write(&self.bookmarks)).is_ok();
        self.js(&format!("toast('{}',{})", if ok { "bm-exported" } else { "file-fail" }, json!({"n": self.bookmarks.len()})));
    }

    /// The end is the one of an import from a browser (`Ev::Imported`).
    pub fn bm_import(&mut self) {
        let Some(p) = open_file(HWND(self.window.hwnd() as _), "HTML (*.html)\0*.html;*.htm\0*.*\0*.*\0\0") else { return };
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            // (a file of another format or a wrong one of several GB is not read)
            let html = std::fs::metadata(&p).ok().filter(|m| m.len() < 64 << 20).and_then(|_| std::fs::read(&p).ok());
            let list = html.as_ref().map(|b| read(&String::from_utf8_lossy(b))).unwrap_or_default();
            let error = match &html {
                None => Some(i18n::tr("Can't read the favorites")),
                Some(_) if list.is_empty() => Some(i18n::tr("There are no favorites in this file")),
                _ => None,
            };
            let _ = proxy.send_event(Ev::Imported(json!({"bookmarks": list, "history": [], "errors": error.into_iter().collect::<Vec<_>>()})));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_exported_is_read_back() {
        let l = vec![
            entry("https://a.example/?a=1&b=\"2\"", "A & <b>", ""),
            entry("https://b.example/", "B", "Work"),
            entry("https://c.example/", "C é 日本", "Work"),
            entry("https://d.example/", "D", "Home / Garden"),
            entry("https://e.example/", "E", ""),
        ];
        let html = write(&l);
        assert_eq!(read(&html), l);
        assert_eq!(html.matches("<DL>").count(), html.matches("</DL>").count());
        assert!(read(&write(&[])).is_empty());
    }

    #[test]
    fn files_of_other_browsers() {
        let chrome = r#"<!DOCTYPE NETSCAPE-Bookmark-file-1>
<!-- This is an automatically generated file. -->
<TITLE>Bookmarks</TITLE><H1>Bookmarks</H1>
<DL><p>
    <DT><H3 ADD_DATE="1" LAST_MODIFIED="0" PERSONAL_TOOLBAR_FOLDER="true">Bookmarks bar</H3>
    <DL><p>
        <DT><A HREF="https://one.example/" ADD_DATE="1" ICON="data:image/png;base64,AA==">One &amp; only &#39;x&#39; &#x2014;</A>
        <DT><H3 ADD_DATE="1">Work</H3>
        <DL><p>
            <DT><H3>Mail</H3>
            <DL><p><DT><A HREF="http://two.example/?q=a&amp;b=c">Two</A></DL><p>
            <DT><A HREF="https://three.example/"></A>
        </DL><p>
    </DL><p>
    <DT><a add_date="1" href='https://four.example/'>Four</a>
    <DT><A HREF="javascript:alert(1)">No</A><DT><A HREF="place:sort=8">No</A>
</DL><p>"#;
        let got: Vec<(String, String, String)> = read(chrome).iter().map(|b| (str_of(&b["u"]), str_of(&b["t"]), str_of(&b["d"]))).collect();
        let want = [
            ("https://one.example/", "One & only 'x' —", ""),
            ("http://two.example/?q=a&b=c", "Two", "Work / Mail"),
            ("https://three.example/", "three.example", "Work"),
            ("https://four.example/", "Four", ""),
        ];
        assert_eq!(got, want.map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string())));
        for junk in ["", "<", "<a", "<a href", "<a href=", "&", "<dl></dl></dl><a href=\"https://x.example\">", "<h3>é<", "<a href=\"https://é"] {
            let _ = read(junk);
        }
    }
}
