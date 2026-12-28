//! Un message en HTML rendu en texte à lire : paragraphes, listes, liens, citations. Rien n'est exécuté, rien
//! n'est téléchargé : les scripts et les styles sont ignorés, une image n'est que son texte de remplacement.

/// Les balises qui commencent une nouvelle ligne.
#[rustfmt::skip]
const BLOCKS: [&str; 26] = [
    "p", "div", "br", "tr", "table", "ul", "ol", "li", "h1", "h2", "h3", "h4", "h5", "h6", "blockquote", "pre", "hr",
    "section", "article", "header", "footer", "center", "address", "dl", "dt", "dd",
];
/// Celles dont le contenu ne s'affiche pas.
const HIDDEN: [&str; 6] = ["script", "style", "head", "title", "template", "noscript"];

/// Les balises dont le contenu n'est pas du HTML : seule leur fermeture y compte.
const RAW: [&str; 3] = ["script", "style", "title"];
/// Texte rendu au plus : au-delà, le message est coupé (il reste entier dans la boîte).
const MOST: usize = 2 * 1024 * 1024;

/// Où commence `needle` (en minuscules) dans `text`, sans tenir compte de la casse.
fn find_no_case(text: &str, needle: &str) -> Option<usize> {
    let (t, n) = (text.as_bytes(), needle.as_bytes());
    (0..t.len().saturating_sub(n.len() - 1)).find(|&i| t[i] == n[0] && t[i..i + n.len()].eq_ignore_ascii_case(n))
}

/// La fin d'une balise (sa place, après « < ») : le premier « > » hors des guillemets d'un attribut. Un guillemet
/// jamais refermé ne fait pas avaler la suite du message.
fn tag_end(tag: &str) -> Option<usize> {
    let bytes = tag.as_bytes();
    let mut quote = 0u8;
    let first = bytes.iter().position(|&b| b == b'>')?;
    for (i, &b) in bytes.iter().enumerate().take(first + 1024) {
        match b {
            b'>' if quote == 0 => return Some(i),
            b'"' | b'\'' if quote == 0 && i > 0 && (bytes[i - 1] == b'=' || bytes[i - 1].is_ascii_whitespace()) => quote = b,
            b if b == quote => quote = 0,
            _ => {}
        }
    }
    Some(first)
}

/// L'adresse d'un lien, d'un seul tenant : sans espace, retour à la ligne ni caractère invisible qui la déguiserait.
fn link_address(href: &str) -> String {
    // (its entities first: a character written as one is cleaned like any other, and the address shown is the one that opens)
    let (mut out, mut rest) = (String::with_capacity(href.len()), href);
    while let Some(c) = rest.chars().next() {
        let (c, len) = entity_at(rest).unwrap_or((c, c.len_utf8()));
        out.push(c);
        rest = &rest[len..];
    }
    crate::message::visible(&out).chars().filter(|c| !c.is_whitespace()).take(2000).collect()
}

/// La valeur d'un attribut d'une balise : `attribute("a href=\"x\" id=y", "href")` donne `x`.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find(name) {
        let at = from + i;
        let before_ok = at == 0 || lower.as_bytes()[at - 1].is_ascii_whitespace();
        let rest = tag[at + name.len()..].trim_start();
        if before_ok && let Some(value) = rest.strip_prefix('=') {
            let value = value.trim_start();
            return Some(match value.chars().next() {
                Some(q @ ('"' | '\'')) => value[1..].split(q).next().unwrap_or_default().to_string(),
                _ => value.split(|c: char| c.is_whitespace() || c == '>').next().unwrap_or_default().to_string(),
            });
        }
        from = at + name.len();
    }
    None
}

/// Le caractère d'une entité : « &eacute; », « &#233; », « &#xE9; ».
fn entity(name: &str) -> Option<char> {
    if let Some(code) = name.strip_prefix('#') {
        let n = match code.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => code.parse().ok()?,
        };
        // les codes de l'ancien Windows que beaucoup de messages emploient pour les guillemets et les tirets
        return char::from_u32(match n {
            0x91 => 0x2018,
            0x92 => 0x2019,
            0x93 => 0x201c,
            0x94 => 0x201d,
            0x96 => 0x2013,
            0x97 => 0x2014,
            0x85 => 0x2026,
            0x80 => 0x20ac,
            n => n,
        });
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "eacute" => 'é',
        "egrave" => 'è',
        "ecirc" => 'ê',
        "euml" => 'ë',
        "agrave" => 'à',
        "acirc" => 'â',
        "auml" => 'ä',
        "ccedil" => 'ç',
        "icirc" => 'î',
        "iuml" => 'ï',
        "ocirc" => 'ô',
        "ouml" => 'ö',
        "ugrave" => 'ù',
        "ucirc" => 'û',
        "uuml" => 'ü',
        "Eacute" => 'É',
        "Egrave" => 'È',
        "Ecirc" => 'Ê',
        "Agrave" => 'À',
        "Ccedil" => 'Ç',
        "oelig" => 'œ',
        "OElig" => 'Œ',
        "aelig" => 'æ',
        "ntilde" => 'ñ',
        "szlig" => 'ß',
        "laquo" => '«',
        "raquo" => '»',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "ndash" => '–',
        "mdash" => '—',
        "hellip" => '…',
        "bull" => '•',
        "middot" => '·',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        "euro" => '€',
        "pound" => '£',
        "deg" => '°',
        "times" => '×',
        "rarr" => '→',
        "larr" => '←',
        "zwnj" | "zwj" | "shy" => '\u{200b}',
        _ => return None,
    })
}

/// L'entité par laquelle commence `rest`, si elle se termine vite par un point-virgule : son caractère, sa longueur écrite.
fn entity_at(rest: &str) -> Option<(char, usize)> {
    let name = rest.strip_prefix('&')?;
    let end = name.as_bytes().iter().take(11).position(|&b| b == b';')?;
    Some((entity(&name[..end])?, end + 2))
}

/// Le texte entre deux balises : entités remplacées, espaces et retours à la ligne ramenés à un espace.
fn push_text(out: &mut String, raw: &str, keep_lines: bool) {
    let mut rest = raw;
    while !rest.is_empty() {
        let c = rest.chars().next().unwrap_or(' ');
        if let Some((decoded, len)) = entity_at(rest) {
            if decoded != '\u{200b}' {
                out.push(decoded);
            }
            rest = &rest[len..];
            continue;
        }
        if keep_lines && c.is_whitespace() {
            // texte préformaté : espaces et retours à la ligne comptent
            if c != '\r' {
                out.push(if c == '\t' { ' ' } else { c });
            }
        } else if c.is_whitespace() {
            if !out.ends_with([' ', '\n']) && !out.is_empty() {
                out.push(' ');
            }
        } else if c != '\u{200b}' && c != '\u{feff}' && c != '\r' {
            out.push(c);
        }
        rest = &rest[c.len_utf8()..];
    }
}

/// Commence une nouvelle ligne (une seule ligne vide de suite au plus).
fn new_line(out: &mut String, blank: bool) {
    while out.ends_with(' ') {
        out.pop();
    }
    if out.is_empty() {
        return;
    }
    if !out.ends_with('\n') {
        out.push('\n');
    }
    if blank && !out.ends_with("\n\n") {
        out.push('\n');
    }
}

/// Rend un message en HTML en texte à lire.
pub fn to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    let mut rest = html;
    // la balise dont on ignore le contenu, le lien en cours (adresse, début de son texte), « pre »
    let (mut hidden, mut link, mut pre): (Option<String>, Option<(String, usize)>, bool) = (None, None, false);
    while !rest.is_empty() {
        let Some(open) = rest.find('<') else {
            if hidden.is_none() {
                push_text(&mut out, rest, pre);
            }
            break;
        };
        if hidden.is_none() {
            push_text(&mut out, &rest[..open], pre);
        }
        if out.len() > MOST {
            out.push('…');
            break;
        }
        rest = &rest[open..];
        // un commentaire : jusqu'à « --> »
        if rest.starts_with("<!--") {
            rest = rest.find("-->").map_or("", |end| &rest[end + 3..]);
            continue;
        }
        // « < » suivi d'autre chose qu'une balise (« 3 < 5 ») : du texte
        if !rest.as_bytes().get(1).is_some_and(|b| b.is_ascii_alphabetic() || b"/!?".contains(b)) {
            if hidden.is_none() {
                out.push('<');
            }
            rest = &rest[1..];
            continue;
        }
        let Some(close) = tag_end(&rest[1..]).map(|i| i + 1) else { break };
        let tag = &rest[1..close];
        rest = &rest[close + 1..];
        let closing = tag.starts_with('/');
        let name: String = tag.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
        if let Some(waiting) = &hidden {
            // un en-tête jamais refermé s'arrête où le corps commence
            let ends = (closing && *waiting == name) || (*waiting == "head" && name == "body");
            if ends {
                hidden = None;
            } else if !closing && RAW.contains(&name.as_str()) {
                // dans un en-tête, le contenu d'un style ou d'un script se saute en entier
                let needle = format!("</{name}");
                rest = find_no_case(rest, &needle).map_or("", |i| &rest[i..]);
            }
            continue;
        }
        if HIDDEN.contains(&name.as_str()) {
            if !closing && !tag.ends_with('/') {
                if RAW.contains(&name.as_str()) {
                    // ce qu'il contient peut ressembler à des balises : on va droit à sa fermeture
                    let needle = format!("</{name}");
                    rest = find_no_case(rest, &needle).map_or("", |i| &rest[i..]);
                }
                hidden = Some(name);
            }
            continue;
        }
        match name.as_str() {
            "br" => new_line(&mut out, false),
            "hr" => {
                new_line(&mut out, false);
                out.push_str("────────\n");
            }
            "li" if !closing => {
                new_line(&mut out, false);
                out.push_str("• ");
            }
            "blockquote" => {
                new_line(&mut out, true);
            }
            "pre" => {
                new_line(&mut out, true);
                pre = !closing;
            }
            "a" if !closing => link = attribute(tag, "href").map(|href| (href, out.len())),
            "a" => {
                // l'adresse d'un lien s'affiche si son texte ne la montre pas déjà
                if let Some((href, start)) = link.take() {
                    // le texte a pu raccourcir depuis (espaces retirés en fin de ligne)
                    let shown = out.get(start.min(out.len())..).unwrap_or_default().trim().to_string();
                    let href = link_address(&href);
                    let lower = href.to_ascii_lowercase();
                    let web = lower.starts_with("http://") || lower.starts_with("https://");
                    // une adresse de courrier se montre elle aussi, sans ce que le lien voudrait y ajouter
                    let mail = lower.starts_with("mailto:").then(|| href[7..].split('?').next().unwrap_or_default().to_string()).filter(|m| !m.is_empty());
                    let bare = |s: &str| s.trim_start_matches("https://").trim_start_matches("http://").trim_end_matches('/').to_lowercase();
                    if web && shown.is_empty() {
                        out.push_str(&href);
                    } else if web && bare(&shown) != bare(&href) {
                        out.push_str(&format!(" ({href})"));
                    } else if let Some(mail) = mail.filter(|m| !shown.contains(m.as_str())) {
                        out.push_str(&if shown.is_empty() { mail } else { format!(" ({mail})") });
                    }
                }
            }
            "img" => {
                if let Some(alt) = attribute(tag, "alt").filter(|a| !a.trim().is_empty()) {
                    push_text(&mut out, &format!("[{}]", alt.trim()), false);
                }
            }
            "td" | "th" if closing => {
                if !out.ends_with([' ', '\n']) {
                    out.push(' ');
                }
            }
            "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "table" | "ul" | "ol" => new_line(&mut out, true),
            n if BLOCKS.contains(&n) => new_line(&mut out, false),
            _ => {}
        }
    }
    // les lignes sans rien, et pas plus d'une ligne vide de suite
    let mut clean = String::with_capacity(out.len());
    let mut blank = 0;
    for line in out.lines().map(str::trim_end) {
        blank = if line.trim().is_empty() { blank + 1 } else { 0 };
        if blank <= 1 {
            clean.push_str(line);
            clean.push('\n');
        }
    }
    clean.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_newsletter_becomes_readable_text() {
        let html = r#"<!DOCTYPE html><html><head><title>Ignored</title><style>p { color: red }</style></head>
<body><!-- preview --><h1>Plume&nbsp;0.8</h1>
<p>Bonjour  Sam,<br>voici   les <b>nouveaut&eacute;s</b> &amp; plus&#8230;</p>
<ul><li>Recherche &#x2192; rapide</li><li>Onglets</li></ul>
<table><tr><td>Prix</td><td>10&nbsp;&euro;</td></tr><tr><td>Total</td><td>12 $</td></tr></table>
<p>Voir <a href="https://example.com/notes?id=1">les notes</a>, ou <a href="https://example.com/">example.com</a>.
<a href="mailto:sam@example.com">Écrire</a> <a href="https://example.com/x"><img src="https://tracker.example/p.gif" alt="Logo"></a></p>
<script>alert("no")</script><hr><div>Fin</div><img src="x.png"></body></html>"#;
        let text = to_text(html);
        assert_eq!(
            text,
            "Plume 0.8\n\nBonjour Sam,\nvoici les nouveautés & plus…\n\n• Recherche → rapide\n• Onglets\n\nPrix 10 €\nTotal 12 $\n\nVoir les notes (https://example.com/notes?id=1), ou example.com. Écrire (sam@example.com) [Logo] (https://example.com/x)\n\n────────\nFin"
        );
        // rien de ce qui ne se lit pas ne passe
        assert!(!text.contains("alert") && !text.contains("color") && !text.contains("Ignored") && !text.contains("tracker"));
    }

    #[test]
    fn odd_html_does_not_break() {
        assert_eq!(to_text(""), "");
        assert_eq!(to_text("just text &unknown; &amp; <unclosed"), "just text &unknown; &");
        assert_eq!(to_text("a<br/>b<BR>c"), "a\nb\nc");
        assert_eq!(to_text("<p>one</p><p></p><p></p><p>two</p>"), "one\n\ntwo");
        assert_eq!(to_text("<pre>a\n  b</pre>"), "a\n  b");
        assert_eq!(to_text("x &#147;quoted&#148; &#150; y"), "x “quoted” – y");
        assert_eq!(to_text("<a href='javascript:alert(1)'>click</a>"), "click");
        assert_eq!(to_text("<style>a{}</style><STYLE>b{}</STYLE>seen"), "seen");
        assert_eq!(to_text("<a href='JAVASCRIPT:x'>a</a> <a href=' file:///c:/x '>b</a> <a href='ms-settings:'>c</a>"), "a b c");
        // un lien qui se fait passer pour un autre montre le vrai
        assert_eq!(to_text("<a href=\"https://evil.example/\n x\u{202e}y\">https://bank.example</a>"), "https://bank.example (https://evil.example/xy)");
        assert_eq!(to_text("<a href='HTTPS://evil.example'>here</a>"), "here (HTTPS://evil.example)");
        assert_eq!(to_text("3 < 5 and 7 > 2"), "3 < 5 and 7 > 2");
        assert_eq!(to_text("<img alt='a > b'>c"), "[a > b]c");
        assert_eq!(to_text("<p title=\"never closed>seen</p> and this"), "seen\n\nand this");
        assert_eq!(to_text("<script>if(a<b)x=\"</p>\"</script>seen"), "seen");
        assert_eq!(to_text("<html><head><title>no</title><body>seen"), "seen");
        assert_eq!(to_text("<head><style>a>b{}</style></head>seen"), "seen");
        // des espaces retirés après le début d'un lien : jamais au milieu d'une lettre
        assert_eq!(to_text("<pre>a    <a href='https://e.com'><p>éééé</a></pre>"), "a\n\néééé (https://e.com)");
        // the entities of an address, as a mail program writes « = » and « / »
        let link = |href: &str| to_text(&format!("<a href=\"{href}\">go</a>"));
        assert_eq!(link("https://site.com/confirm?token&#x3D;abc&amp;id&#61;5"), "go (https://site.com/confirm?token=abc&id=5)");
        assert_eq!(link("https:&#x2F;&#x2F;site.com&#x2F;a"), "go (https://site.com/a)");
        assert_eq!(link("https://e.com/?a=1&amp;#x3D;2"), "go (https://e.com/?a=1&#x3D;2)");
        assert_eq!(link("https://e.com/?a=1&copy=2&reg=3&é;"), "go (https://e.com/?a=1&copy=2&reg=3&é;)");
        assert_eq!(link("https://e.com/a&#x202E;b&#10;c&#8203;d&nbsp;e"), "go (https://e.com/abcde)");
        assert_eq!(
            (link("java&#10;script:x"), link("java&#115;cript&#58;x"), link("mailto&#58;a@b.co?bcc&#61;c@d.co")),
            ("go".into(), "go".into(), "go (a@b.co)".into())
        );
        assert_eq!(attribute("a id=x href=\"https://e.com/a b\"", "href").as_deref(), Some("https://e.com/a b"));
        assert_eq!(attribute("img data-alt=no alt=yes", "alt").as_deref(), Some("yes"));
    }
}
