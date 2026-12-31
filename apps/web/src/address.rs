//! What is typed or pasted in the address bar: an address, a file of this PC, or words to search.
//! The interface shows the same choice before Enter (`isAddress`, ui/search_pure.js): both have the same cases in their tests.

/// The address meant by `s`; None: words to search.
pub fn typed(s: &str) -> Option<String> {
    // (« Copy as path » of the Explorer puts quotes around)
    let s = s.trim();
    let s = s.strip_prefix('"').and_then(|r| r.strip_suffix('"')).filter(|r| file(r).is_some()).unwrap_or(s);
    if let Some(f) = file(s) {
        return Some(f);
    }
    if s.starts_with("file:") || (s.starts_with("about:") && !s.contains(char::is_whitespace)) {
        return Some(s.into());
    }
    if let Some((scheme, rest)) = s.split_once("://") {
        let name = scheme.strip_prefix("view-source:").unwrap_or(scheme);
        let plain = name.starts_with(|c: char| c.is_ascii_alphabetic()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"+-".contains(&b));
        let web = name.eq_ignore_ascii_case("http") || name.eq_ignore_ascii_case("https");
        // (« https://site.example is down »: a sentence)
        if plain && !(web && (authority(rest).is_empty() || authority(rest).contains(char::is_whitespace))) {
            return Some(s.into());
        }
    }
    let host = authority(s);
    if s.contains(char::is_whitespace) || host.is_empty() {
        return None;
    }
    // Serveurs locaux / réseau privé : en HTTP comme Chrome (localhost:3000, 192.168.1.10, monpc:8080)
    let (name, port) = match host.rsplit_once(':') {
        Some((h, p)) if !h.is_empty() && !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) => (h, true),
        _ => (host, false),
    };
    if is_local(s) || (port && !name.contains('.') && label(name)) {
        return Some(format!("http://{s}"));
    }
    let site = match name.rsplit_once('@') {
        // « name@site » is somebody's address; « name:password@site » opens the site
        Some((who, _)) if !who.contains(':') => false,
        Some((_, h)) => dotted(h),
        // (a machine of the network: router/index.html)
        None => dotted(name) || (label(name) && s.contains('/') && s.contains('.')) || (name.starts_with('[') && name.ends_with(']')),
    };
    site.then(|| format!("https://{s}"))
}

fn authority(s: &str) -> &str {
    s.split(['/', '?', '#']).next().unwrap_or("")
}

/// One part of the name of a site, accents included.
fn label(l: &str) -> bool {
    !l.is_empty() && l.chars().all(|c| c.is_alphanumeric() || !c.is_ascii() || c == '-' || c == '_')
}

/// The name of a site or an IPv4 address, not a number (« 3.14 ») nor a piece of code (« Math.max(1,2) »).
fn dotted(h: &str) -> bool {
    let h = h.strip_suffix('.').unwrap_or(h);
    h.contains('.') && h.split('.').all(label) && (h.bytes().any(|b| !b.is_ascii_digit() && b != b'.') || h.parse::<std::net::Ipv4Addr>().is_ok())
}

/// The path of a file or folder (« C:\page.html », « \\server\share\page.html ») as an address.
fn file(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let drive = b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/');
    let start = if drive {
        "file:///"
    } else if s.starts_with(r"\\") && b.len() > 2 && b[2].is_ascii_alphanumeric() {
        "file:"
    } else {
        return None;
    };
    let mut out = String::from(start);
    for c in s.chars() {
        match c {
            '\\' => out.push('/'),
            '%' => out.push_str("%25"),
            '#' => out.push_str("%23"),
            '?' => out.push_str("%3F"),
            ' ' => out.push_str("%20"),
            c => out.push(c),
        }
    }
    Some(out)
}

/// Hôte local ou réseau privé (accepte « hôte[:port][/chemin] » sans schéma).
pub fn is_local(s: &str) -> bool {
    let a = authority(s);
    let h = if let Some(r) = a.strip_prefix('[') { r.split(']').next().unwrap_or("") } else { a.split(':').next().unwrap_or("") }.to_ascii_lowercase();
    h == "localhost"
        || h.ends_with(".localhost")
        || h.ends_with(".local")
        || h == "::1"
        || h.parse::<std::net::Ipv4Addr>().is_ok_and(|ip| ip.is_loopback() || ip.is_private() || ip.is_unspecified())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_typed_is_an_address_or_words() {
        for (s, want) in [
            ("https://a.example/x y", "https://a.example/x y"),
            ("HTTP://a.example", "HTTP://a.example"),
            ("view-source:https://a.example/", "view-source:https://a.example/"),
            ("about:blank", "about:blank"),
            ("plume://settings", "plume://settings"),
            ("chrome-extension://abc/x.html", "chrome-extension://abc/x.html"),
            (" a.example ", "https://a.example"),
            ("a.example:8443/x", "https://a.example:8443/x"),
            ("été.example/é", "https://été.example/é"),
            // an address inside the address
            ("a.example/login?next=https://b.example/x", "https://a.example/login?next=https://b.example/x"),
            ("a.example?u=http://b", "https://a.example?u=http://b"),
            ("name:pw@a.example/x", "https://name:pw@a.example/x"),
            ("8.8.8.8", "https://8.8.8.8"),
            ("router/index.html", "https://router/index.html"),
            ("localhost", "http://localhost"),
            ("localhost:3000/a", "http://localhost:3000/a"),
            ("mypc:8080", "http://mypc:8080"),
            ("192.168.1.10", "http://192.168.1.10"),
            ("10.0.0.5:3000", "http://10.0.0.5:3000"),
            ("printer.local/x", "http://printer.local/x"),
            ("[::1]:80", "http://[::1]:80"),
            // files
            (r"C:\My pages\a#1 100%.html", "file:///C:/My%20pages/a%231%20100%25.html"),
            (r#""D:\a.pdf""#, "file:///D:/a.pdf"),
            ("c:/a.html", "file:///c:/a.html"),
            (r"\\nas\share\a.html", "file://nas/share/a.html"),
            ("file:///C:/a b.html", "file:///C:/a b.html"),
        ] {
            assert_eq!(typed(s).as_deref(), Some(want), "{s}");
        }
        for s in [
            "",
            "two words",
            "word",
            "node.js tutorial",
            "Failed to load https://a.example/x: 404",
            "https://a.example is down",
            "what is http://",
            "https://",
            "about: blank pages",
            "3.14",
            "10.5",
            "1.2.3",
            ".net",
            "etc...",
            "hello.",
            "Math.max(1,2)",
            "console.log('x')",
            "a+b=c.d",
            "somebody@a.example",
            "what:is",
            "\"quoted.example\"",
        ] {
            assert_eq!(typed(s), None, "{s}");
        }
    }

    #[test]
    fn local_hosts_only() {
        for h in ["localhost", "a.localhost:1/x", "127.0.0.1", "10.1.2.3/x", "172.16.0.1", "192.168.0.1:80", "0.0.0.0", "[::1]", "nas.local"] {
            assert!(is_local(h), "{h}");
        }
        for h in ["10.example.com", "127.evil.example", "192.168.evil.example", "172.15.0.1", "172.32.0.1", "localhost.example", "a.example", ""] {
            assert!(!is_local(h), "{h}");
        }
    }
}
