// Plume 0.7 · Outils (#32–#38) : PiP automatique, contrôle média, mode focus + Pomodoro, pipette et règle,
// export PDF / Markdown, lire plus tard hors ligne. (Le QR code #36 est généré dans l'interface.)
use super::*;
use std::net::IpAddr;
use std::sync::RwLock;
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, CapturePreviewCompletedHandler, IsDocumentPlayingAudioChangedEventHandler, PrintToPdfCompletedHandler,
};
use windows::Win32::{
    System::Com::{IStream, STREAM_SEEK_SET},
    UI::Shell::SHCreateMemStream,
};

/// Contenu d'un flux mémoire (capture de la page).
fn stream_bytes(s: &IStream) -> Vec<u8> {
    let mut out = vec![];
    unsafe {
        if s.Seek(0, STREAM_SEEK_SET, None).is_err() {
            return out;
        }
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut n = 0u32;
            if s.Read(buf.as_mut_ptr() as *mut _, buf.len() as u32, Some(&mut n)).is_err() || n == 0 {
                break;
            }
            out.extend_from_slice(&buf[..n as usize]);
        }
    }
    out
}

/* ---------- #34 Sites bloqués pendant une session de focus (lu par NavigationStarting, hors de App) ---------- */
pub struct Focus {
    pub sites: Vec<String>,
    /// « 5 minutes de plus » : domaine → fin du sursis
    pub snooze: Vec<(String, Instant)>,
}
pub static FOCUS: RwLock<Option<Focus>> = RwLock::new(None);

/// Le site est-il bloqué en ce moment ? (domaine ou sous-domaine d'un site de la liste, hors sursis)
pub fn focus_blocked(host: &str) -> bool {
    let Ok(f) = FOCUS.read() else { return false };
    let Some(f) = f.as_ref() else { return false };
    let h = host.split(':').next().unwrap_or(host).trim_start_matches("www.");
    let hit = |k: &str| {
        let k = k.trim().trim_start_matches("www.");
        let k = k.split(':').next().unwrap_or(k); // sans le port
        !k.is_empty() && (h == k || h.ends_with(&format!(".{k}")))
    };
    f.sites.iter().any(|s| hit(s)) && !f.snooze.iter().any(|(s, t)| hit(s) && Instant::now() < *t)
}

/// Page de blocage douce (affichée à la place du site), dans la langue de Plume (`tr` : i18n::tr, `lang` son code).
pub fn block_page(url: &str, host: &str, end_ms: u64, snooze: bool, tr: fn(&'static str) -> &'static str, lang: &str) -> String {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let (t1, more, back) = (esc(tr("Stay focused")), esc(tr("5 more minutes")), esc(tr("Go back")));
    let paused = esc(tr("{site} is paused during your focus session.")).replace("{site}", &format!("<b>{}</b>", esc(host)));
    let left = esc(tr("Come back in {time}")).replace("{time}", r#"<b id="m">–</b>"#);
    format!(
        r#"<!doctype html><html lang="{lang}"><head><meta charset="utf-8"><meta name="color-scheme" content="dark light"><title>{t1}</title><style>
:root{{color-scheme:dark light;--bg:#141416;--fg:#f5f5f7;--mut:#a1a1a6;--acc:#30d158}}
@media (prefers-color-scheme:light){{:root{{--bg:#f2f2f7;--fg:#1d1d1f;--mut:#6e6e73;--acc:#248a3d}}}}
html,body{{height:100%;margin:0;background:var(--bg);color:var(--fg);font:16px/1.5 "Segoe UI",system-ui,sans-serif}}
main{{height:100%;display:flex;flex-direction:column;align-items:center;justify-content:center;gap:10px;text-align:center;padding:24px}}
.ring{{width:88px;height:88px;border-radius:50%;border:6px solid var(--acc);display:grid;place-items:center;font:700 22px "Segoe UI";margin-bottom:8px}}
h1{{margin:0;font:600 30px/1.2 "Segoe UI Variable Display","Segoe UI",sans-serif}} p{{margin:0;color:var(--mut)}} b{{color:var(--fg)}}
.acts{{display:flex;gap:10px;margin-top:22px}} button{{font:600 14px "Segoe UI";height:38px;padding:0 18px;border-radius:19px;border:0;cursor:pointer;background:rgba(127,127,127,.2);color:var(--fg)}}
button.pri{{background:var(--acc);color:#fff}} button:focus-visible{{outline:2px solid var(--acc);outline-offset:2px}}
</style></head><body><main><div class="ring" id="r">–</div><h1>{t1}</h1><p>{paused}</p><p>{left}</p>
<div class="acts">{more_btn}<button class="pri" id="back">{back}</button></div></main><script>
const end={end_ms},u={url_js};
const post=(o)=>{{try{{window.ipc.postMessage(JSON.stringify(o))}}catch(e){{}}}};
function tick(){{const s=Math.max(0,Math.round((end-Date.now())/1000)),m=Math.ceil(s/60);document.getElementById('m').textContent=m+' min';document.getElementById('r').textContent=m;if(s<=0)location.replace(u);}}
tick();setInterval(tick,5000);
document.getElementById('back').onclick=()=>history.length>1?history.back():post({{c:'focus-close'}});
const mb=document.getElementById('more');if(mb)mb.onclick=()=>post({{c:'focus-more',u}});
</script></body></html>"#,
        lang = esc(lang),
        more_btn = if snooze { format!(r#"<button id="more">{more}</button>"#) } else { String::new() },
        url_js = serde_json::to_string(url).unwrap_or_else(|_| "\"\"".into()).replace("</", "<\\/"),
    )
}

/// Évalue du JS avec un « geste utilisateur » (PiP, pipette) via le protocole DevTools, sans le port de débogage.
unsafe fn eval_gesture(w: &ICoreWebView2, expr: &str, done: impl FnOnce(Value) + 'static) {
    let p = json!({"expression": expr, "awaitPromise": true, "userGesture": true, "returnByValue": true}).to_string();
    unsafe {
        let _ = w.CallDevToolsProtocolMethod(
            w!("Runtime.evaluate"),
            &HSTRING::from(p),
            &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |_, out| {
                let v: Value = serde_json::from_str(&out).unwrap_or_default();
                done(v["result"]["value"].clone());
                Ok(())
            })),
        );
    }
}

/// Chromium draws no picture larger than this, in points of the screen.
const PICTURE_MAX: f64 = 16_384.0;

/// The part of a page of `w` × `h` that fits in a picture with `ratio` points for each of its own, and whether some is missing.
fn picture_size(w: f64, h: f64, ratio: f64) -> Option<(f64, f64, bool)> {
    if !(w >= 1.0 && h >= 1.0 && ratio.is_finite() && ratio > 0.0) {
        return None;
    }
    let max = (PICTURE_MAX / ratio).floor();
    Some((w.min(max), h.min(max), h > max || w > max))
}

/// The pictures a page keeps for later are asked for now, and waited for (4 seconds at most).
const LAZY_JS: &str = "(async () => {
  const l = [...document.images].filter((i) => i.loading === 'lazy' && !i.complete);
  for (const i of l) i.loading = 'eager';
  await Promise.race([Promise.all(l.map((i) => i.decode().catch(() => 0))), new Promise((r) => setTimeout(r, 4000))]);
})()";

/// Nom de fichier sûr à partir du titre d'une page.
pub fn file_name(title: &str, ext: &str) -> String {
    let mut n: String = title.chars().map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { ' ' } else { c }).collect();
    n = n.split_whitespace().collect::<Vec<_>>().join(" ");
    let n: String = n.trim_matches(['.', ' ']).chars().take(80).collect();
    format!("{}.{ext}", if n.is_empty() { "page".to_string() } else { n })
}

/// Hôte qu'on peut demander depuis Plume lui-même (images d'un article enregistré) : un nom de domaine public,
/// jamais une adresse du réseau local, de la machine ou de l'intranet (Plume y serait reçu avec la session Windows).
pub fn public_host(host: &str) -> bool {
    let h = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => host.split(':').next().unwrap_or(""),
    }
    .trim_end_matches('.')
    .to_ascii_lowercase();
    if let Ok(ip) = h.parse::<IpAddr>() {
        return public_ip(ip);
    }
    let local = ["localhost", "local", "lan", "home", "internal", "intranet", "corp", "localdomain", "home.arpa"];
    h.contains('.') && !local.iter().any(|l| h == *l || h.ends_with(&format!(".{l}")))
}

/// An address of the public Internet (not of this PC, of the local network, or kept for special uses), including an
/// IPv4 address written as IPv6.
fn public_ip(ip: IpAddr) -> bool {
    let v4 = |a: std::net::Ipv4Addr| {
        let [x, y, z, _] = a.octets();
        !(a.is_private()
            || a.is_loopback()
            || a.is_link_local()
            || a.is_broadcast()
            || a.is_multicast()
            || x == 0
            || x >= 240
            || x == 100 && (64..128).contains(&y)
            || x == 192 && y == 0 && z == 0
            || x == 198 && (y == 18 || y == 19))
    };
    match ip {
        IpAddr::V4(a) => v4(a),
        IpAddr::V6(a) => {
            let s = a.segments();
            let low = |hi: u16, lo: u16| std::net::Ipv4Addr::from((hi as u32) << 16 | lo as u32);
            match s {
                // IPv4 inside IPv6: mapped, compatible (`::` and `::1` too), NAT64, 6to4
                [0, 0, 0, 0, 0, 0xffff | 0, h, l] | [0x64, 0xff9b, 0, 0, 0, 0, h, l] => v4(low(h, l)),
                [0x2002, h, l, ..] => v4(low(h, l)),
                _ => s[0] & 0xe000 == 0x2000, // the addresses given out for the Internet (2000::/3)
            }
        }
    }
}

/// The host of `u` is public, and so is every address its name leads to.
fn public_url(u: &str) -> bool {
    use std::net::ToSocketAddrs;
    let Some(rest) = u.strip_prefix("https://").or_else(|| u.strip_prefix("http://")).filter(|r| !r.contains(['\\', ' '])) else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let name = host.strip_prefix('[').map_or_else(|| host.split(':').next(), |v6| v6.split(']').next()).unwrap_or("");
    if host.contains('@') || !public_host(host) {
        return false;
    }
    let ips: Vec<IpAddr> = (name, 443u16).to_socket_addrs().map(|l| l.map(|a| a.ip()).collect()).unwrap_or_default();
    !ips.is_empty() && ips.into_iter().all(public_ip)
}

/// An image of a saved article: from public addresses only, checked again at each redirection; no cookie, no sign-in.
fn image(url: &str) -> Option<Vec<u8>> {
    const MAX: usize = 8 << 20;
    let mut u = url.to_string();
    for _ in 0..5 {
        if !public_url(&u) {
            return None;
        }
        match media::get_once(&u, MAX).ok()? {
            media::Got::Body(b) => return Some(b).filter(|b| !b.is_empty()),
            media::Got::Moved(to) => u = to,
        }
    }
    None
}

fn html_esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Boîte « Enregistrer sous » (PDF / Markdown / téléchargements). `name` peut être un chemin complet :
/// la boîte s'ouvre alors dans ce dossier.
pub fn save_dialog(owner: HWND, name: &str, filter: &str, ext: &str) -> Option<std::path::PathBuf> {
    use windows::Win32::UI::Controls::Dialogs::{GetSaveFileNameW, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OPENFILENAMEW};
    let mut buf = [0u16; 1024];
    for (i, c) in name.encode_utf16().take(1000).enumerate() {
        buf[i] = c;
    }
    let filter: Vec<u16> = filter.encode_utf16().collect();
    let ext: Vec<u16> = format!("{ext}\0").encode_utf16().collect();
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        // fichier sans extension : rien n'est ajouté au nom choisi
        lpstrDefExt: if ext.len() > 1 { PCWSTR(ext.as_ptr()) } else { PCWSTR::null() },
        Flags: OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    unsafe { GetSaveFileNameW(&mut ofn) }.as_bool().then(|| {
        let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
        std::path::PathBuf::from(String::from_utf16_lossy(&buf[..n]))
    })
}

/// Fichier libre dans un dossier : « titre.pdf », sinon « titre (2).pdf »…
fn free_path(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let p = dir.join(name);
    if !p.exists() {
        return p;
    }
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    (2..1000).map(|i| dir.join(format!("{stem} ({i}).{ext}"))).find(|p| !p.exists()).unwrap_or(p)
}

/// Politique des articles enregistrés : ni script, ni formulaire envoyé ailleurs, ni adresse de base changée.
pub const RL_CSP: &str = "default-src 'none'; img-src 'self' data: https: http:; style-src 'unsafe-inline'; form-action 'none'; base-uri 'none'";

/// Balises retirées d'un article enregistré (le contenu de `script` part avec elle ; ailleurs le texte reste).
const RL_DROP: [&str; 8] = ["form", "meta", "base", "iframe", "object", "embed", "link", "script"];

/// Nettoie le HTML d'un article : une vraie lecture des balises, comme le navigateur les lit (nom jusqu'à un espace,
/// « / » ou « > » ; attributs entre guillemets), pas un remplacement de texte. Les balises de `RL_DROP` disparaissent,
/// les commentaires et déclarations (`<!…>`, `<?…>`) aussi, et tout « < » qui n'ouvre pas une balise gardée devient
/// `&lt;` : le résultat relu ne contient aucune balise qui n'était pas une balise gardée.
pub fn rl_clean(html: &str) -> String {
    let b = html.as_bytes();
    let (mut out, mut i, mut text) = (String::with_capacity(html.len()), 0usize, 0usize);
    let low = html.to_ascii_lowercase();
    while i < b.len() {
        if b[i] != b'<' {
            i += 1;
            continue;
        }
        out.push_str(&html[text..i]);
        let next = b.get(i + 1).copied().unwrap_or(0);
        let end_tag = next == b'/' && b.get(i + 2).is_some_and(|c| c.is_ascii_alphabetic());
        if next == b'!' || next == b'?' || (next == b'/' && !end_tag && b.get(i + 2).is_some()) {
            // commentaire, déclaration, instruction : retirés
            let stop = if html[i..].starts_with("<!--") { low[i + 4..].find("-->").map(|k| i + 4 + k + 3) } else { html[i..].find('>').map(|k| i + k + 1) };
            i = stop.unwrap_or(b.len());
            text = i;
            continue;
        }
        if !(next.is_ascii_alphabetic() || end_tag) {
            out.push_str("&lt;");
            i += 1;
            text = i;
            continue;
        }
        // balise : nom puis attributs, jusqu'au « > » qui la ferme
        let start = i;
        let mut j = i + if end_tag { 2 } else { 1 };
        let name_at = j;
        while j < b.len() && !matches!(b[j], b' ' | b'\t' | b'\n' | b'\r' | 0x0c | b'/' | b'>') {
            j += 1;
        }
        let name = low[name_at..j].to_string();
        // états des attributs : 0 avant un nom, 1 nom, 2 après le nom, 3 avant une valeur, 4 « », 5 ' ', 6 sans guillemets
        let (mut st, mut closed) = (0u8, false);
        while j < b.len() {
            let c = b[j];
            let ws = matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0c);
            j += 1;
            st = match (st, c) {
                (4, b'"') | (5, b'\'') => 0,
                (4, _) => 4,
                (5, _) => 5,
                (_, b'>') if st != 4 && st != 5 => {
                    closed = true;
                    break;
                }
                (6, _) if ws => 0,
                (6, _) => 6,
                (3, b'"') => 4,
                (3, b'\'') => 5,
                (3, _) if ws => 3,
                (3, _) => 6,
                (1 | 2, b'=') => 3,
                (1, _) if ws => 2,
                (_, b'/') => 0,
                (0 | 2, _) if ws => st,
                _ => 1,
            };
        }
        if !closed {
            // balise jamais fermée : le navigateur l'ignore, elle part
            i = b.len();
            text = i;
            break;
        }
        if RL_DROP.contains(&name.as_str()) {
            if name == "script" && !end_tag {
                // son contenu aussi, jusqu'à « </script »
                j = low[j..].find("</script").map_or(b.len(), |k| j + k);
            }
        } else {
            out.push_str(&html[start..j]);
        }
        i = j;
        text = i;
    }
    out.push_str(&html[text.min(html.len())..]);
    out
}

/// `https://reading.plume/<id>.html` → `<id>.html` (des chiffres seulement), sinon rien (les images restent servies
/// par le dossier).
pub fn rl_page(u: &str) -> Option<String> {
    let name = u.strip_prefix("https://reading.plume/")?.split(['?', '#']).next()?;
    let id = name.strip_suffix(".html")?;
    (!id.is_empty() && id.bytes().all(|c| c.is_ascii_digit())).then(|| name.to_string())
}

/// Les pages d'articles enregistrés servies par Plume, nettoyées (`rl_clean`) et avec `RL_CSP` en en-tête : les pages
/// enregistrées par une version précédente aussi.
pub unsafe fn hook_reading(v: &WebView) {
    use webview2_com::WebResourceRequestedEventHandler;
    unsafe {
        let core = v.webview();
        let env = v.environment();
        if core.AddWebResourceRequestedFilter(w!("https://reading.plume/*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT).is_err() {
            return;
        }
        let mut tok = 0i64;
        let _ = core.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(a) = args else { return Ok(()) };
                let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
                a.ResourceContext(&mut ctx)?;
                let mut u = PWSTR::null();
                a.Request()?.Uri(&mut u)?;
                let u = webview2_com::take_pwstr(u);
                let Some(name) = rl_page(&u).filter(|_| ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT) else { return Ok(()) };
                let Ok(html) = std::fs::read_to_string(App::rl_dir().join(name)) else { return Ok(()) };
                let body = rl_clean(&html);
                let Some(stream) = SHCreateMemStream(Some(body.as_bytes())) else { return Ok(()) };
                let headers = format!("Content-Type: text/html; charset=utf-8\r\nContent-Security-Policy: {RL_CSP}\r\nCache-Control: no-store");
                a.SetResponse(&env.CreateWebResourceResponse(&stream, 200, w!("OK"), &HSTRING::from(headers))?)?;
                Ok(())
            })),
            &mut tok,
        );
    }
}

const READER_CSS: &str = ":root{color-scheme:light dark;--bg:#fbfaf7;--fg:#1d1d1f;--mut:#6e6e73;--link:#0066cc}@media (prefers-color-scheme:dark){:root{--bg:#1c1c1e;--fg:#e8e8ed;--mut:#98989d;--link:#64a8ff}}html{background:var(--bg);color:var(--fg)}main{max-width:68ch;margin:0 auto;padding:28px 28px 120px;font:20px/1.65 Georgia,'Iowan Old Style',serif}h1{font:700 1.7em/1.2 system-ui,'Segoe UI',sans-serif;margin:.2em 0 .3em}.src{font:14px system-ui;color:var(--mut)}.src a{color:var(--mut)}img,figure{max-width:100%;height:auto;border-radius:10px}a{color:var(--link)}pre{white-space:pre-wrap;font-size:.8em}blockquote{border-left:3px solid var(--mut);margin-left:0;padding-left:1em;color:var(--mut)}";

/// Each mark `__PLUME_IMG_<n>__` that page.js left in the article becomes the address `srcs[n]`.
fn rl_images(html: &str, srcs: &[String]) -> String {
    const MARK: &str = "__PLUME_IMG_";
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find(MARK) {
        out.push_str(&rest[..at]);
        rest = &rest[at + MARK.len()..];
        let src = rest.split_once("__").and_then(|(n, after)| Some((srcs.get(n.parse::<usize>().ok()?)?, after)));
        match src {
            Some((src, after)) => {
                out.push_str(src);
                rest = after;
            }
            None => out.push_str(MARK),
        }
    }
    out + rest
}

/// Enregistrement d'un article pour plus tard (#38), hors du fil de l'interface : images téléchargées puis page autonome.
fn rl_write(dir: std::path::PathBuf, id: u64, v: Value, imgs_on: bool, date: String) -> std::result::Result<(), String> {
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let imgs: Vec<String> = v["imgs"].as_array().map(|l| l.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    let mut srcs = Vec::with_capacity(imgs.len());
    for (n, u) in imgs.iter().enumerate() {
        let mut src = html_esc(u);
        if imgs_on
            && n < 40
            && u.starts_with("http")
            && let Some(b) = image(u)
        {
            let ext = match b.get(..4) {
                Some([0x89, b'P', b'N', b'G']) => "png",
                Some([b'G', b'I', b'F', _]) => "gif",
                Some([b'R', b'I', b'F', b'F']) => "webp",
                Some([b'<', ..]) => "svg",
                _ => "jpg",
            };
            let sub = dir.join(id.to_string());
            let _ = std::fs::create_dir_all(&sub);
            if std::fs::write(sub.join(format!("{n}.{ext}")), &b).is_ok() {
                src = format!("{id}/{n}.{ext}");
            }
        }
        srcs.push(src);
    }
    let html = rl_clean(&rl_images(&str_of(&v["html"]), &srcs));
    let (t, u) = (str_of(&v["t"]), str_of(&v["u"]));
    let site = import::host_of(&u);
    let page = format!(
        "<!doctype html><html lang=\"{lang}\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><meta http-equiv=\"Content-Security-Policy\" content=\"{RL_CSP}\"><title>{te}</title><style>{READER_CSS}</style></head><body><main><p class=\"src\"><a href=\"{ue}\">{se}</a> · {date}</p><h1>{te}</h1>{html}</main></body></html>",
        lang = html_esc(&str_of(&v["lang"])),
        te = html_esc(&t),
        ue = html_esc(&u),
        se = html_esc(&site),
    );
    std::fs::write(dir.join(format!("{id}.html")), page).map_err(|e| e.to_string())
}

impl App {
    /* ---------- #32 Picture-in-Picture automatique ---------- */
    /// On quitte l'onglet `i` : sa vidéo en lecture passe en PiP (avec du son si demandé, hors sites exclus).
    pub fn auto_pip(&mut self, i: usize) {
        let c = &self.cfg;
        let Some(t) = self.tabs.get(i) else { return };
        if c["autoPip"] != true
            || !t.url.starts_with("http")
            || strs(&c["pipExclude"]).iter().any(|h| priv07::kept(std::slice::from_ref(h), &import::host_of(&t.url)))
        {
            return;
        }
        let sound = c["pipSound"] != false;
        if sound && t.audio != 1 {
            return; // pas de son en cours : rien à faire (aucun appel)
        }
        let Some(w) = t.view.as_ref().map(|v| v.webview()) else { return };
        let (id, p) = (t.id, self.proxy.clone());
        self.tabs[i].pip = true; // protégé de la mise en veille tant que la page n'a pas répondu
        unsafe {
            eval_gesture(&w, &format!("window.__plume&&__plume.pipAuto&&__plume.pipAuto({sound})"), move |r| {
                if r != "on" {
                    let _ = p.send_event(Ev::Do(Box::new(move |app: &mut App| {
                        if let Some(t) = app.tab_mut(id) {
                            t.pip = false;
                        }
                    })));
                }
            });
        }
    }

    /// Retour sur un onglet en PiP : la vidéo revient dans la page.
    pub fn pip_back(&mut self, i: usize) {
        if self.tabs[i].pip {
            self.tabs[i].pip = false;
            self.eval_tab(i, "document.pictureInPictureElement&&document.exitPictureInPicture().catch(()=>{})");
        }
    }

    /* ---------- #33 Contrôle média ---------- */
    pub fn hook_audio(v: &WebView, id: u32, proxy: &EventLoopProxy<Ev>) {
        let p = proxy.clone();
        unsafe {
            let Ok(c8) = v.webview().cast::<ICoreWebView2_8>() else { return };
            let mut tok = 0i64;
            let _ = c8.add_IsDocumentPlayingAudioChanged(
                &IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |s, _| {
                    if let Some(s) = s.and_then(|s| s.cast::<ICoreWebView2_8>().ok()) {
                        let mut b = BOOL(0);
                        s.IsDocumentPlayingAudio(&mut b)?;
                        let _ = p.send_event(Ev::Audio(id, b.as_bool()));
                    }
                    Ok(())
                })),
                &mut tok,
            );
        }
    }

    /// Son qui démarre ou s'arrête : 1 = en lecture, 2 = en pause après avoir joué (reste dans le contrôle média).
    pub fn on_audio(&mut self, id: u32, on: bool) {
        let Some(t) = self.tab_mut(id) else { return };
        let a = if on {
            1
        } else if t.audio != 0 {
            2
        } else {
            0
        };
        if a != t.audio {
            t.audio = a;
            if self.cfg["mediaCtl"] == true && self.idx(id).is_some() {
                self.push();
            }
        }
    }

    pub fn set_mute(&mut self, i: usize, m: bool) {
        let Some(v) = &self.tabs[i].view else { return };
        unsafe {
            if let Ok(c8) = v.webview().cast::<ICoreWebView2_8>()
                && c8.SetIsMuted(m).is_ok()
            {
                self.tabs[i].muted = m;
                self.tabs[i].auto_muted = false;
            }
        }
    }

    /// Nouvel onglet ouvert en arrière-plan : coupé d'office si demandé (il retrouve le son à sa première visite).
    pub fn bg_mute(&mut self, i: usize) {
        if self.cfg["mediaCtl"] == true && self.cfg["autoMuteBg"] == true {
            self.set_mute(i, true);
            self.tabs[i].auto_muted = true;
        }
    }

    /* ---------- #34 Mode focus + Pomodoro ---------- */
    pub fn focus_start(&mut self, phase: &str) {
        let mins = if phase == "break" { self.cfg["breakMin"].as_u64().unwrap_or(5) } else { self.cfg["focusMin"].as_u64().unwrap_or(25) }.clamp(1, 180);
        let end = now_ms() + mins * 60_000;
        self.focus_gen += 1;
        let snooze = FOCUS.read().ok().and_then(|f| f.as_ref().map(|f| f.snooze.clone())).unwrap_or_default();
        *FOCUS.write().unwrap() = (phase == "focus").then(|| Focus { sites: strs(&self.cfg["focusSites"]), snooze });
        self.focus = json!({"phase": phase, "end": end});
        // minuteur : un fil qui regarde l'heure de fin (le temps passé en veille compte aussi)
        let (g, p) = (self.focus_gen, self.proxy.clone());
        std::thread::spawn(move || {
            while let Some(left) = end.checked_sub(now_ms()).filter(|l| *l > 0) {
                std::thread::sleep(Duration::from_millis(left.min(5000)));
            }
            let _ = p.send_event(Ev::Do(Box::new(move |app: &mut App| app.focus_next(g))));
        });
        if phase == "focus" {
            // onglets déjà ouverts sur un site bloqué, dans chaque fenêtre : page de blocage
            let blocked = |t: &Tab| t.view.is_some() && t.url.starts_with("http") && focus_blocked(&import::host_of(&t.url));
            self.in_every_window(|app| {
                let on: Vec<(u32, String)> = app.tabs.iter().filter(|t| blocked(t)).map(|t| (t.id, t.url.clone())).collect();
                for (id, u) in on {
                    app.focus_block(id, &u);
                }
                // (those of the spaces not on screen are loaded, and blocked, when their space shows)
                for t in app.x.stash.iter_mut().flat_map(|s| s.1.iter_mut()).filter(|t| blocked(t)) {
                    t.view = None;
                    t.still();
                }
            });
        }
        self.push_all();
    }

    fn focus_next(&mut self, g: u64) {
        if g != self.focus_gen || self.focus.is_null() {
            return; // minuteur d'une ancienne phase
        }
        let next = if self.focus["phase"] == "focus" { "break" } else { "focus" };
        self.focus_start(next);
        self.js(&format!("focusEnd({})", json!(next)));
    }

    pub fn focus_stop(&mut self) {
        self.focus_gen += 1;
        self.focus = Value::Null;
        *FOCUS.write().unwrap() = None;
        self.push_all();
    }

    /// Navigation vers un site bloqué : la page de blocage la remplace.
    pub fn focus_block(&mut self, id: u32, url: &str) {
        let end = self.focus["end"].as_u64().unwrap_or(0);
        let Some(i) = self.idx(id) else {
            // le coup d'œil : la même page, sans « 5 minutes de plus » ; « Retour » le ferme
            if let Some(v) = self.x.peek.as_ref().filter(|_| self.x.peek_id == id) {
                let html = block_page(url, &import::host_of(url), end, false, crate::i18n::tr, self.lang()).replace("'focus-close'", "'peek-close'");
                unsafe {
                    let _ = v.webview().NavigateToString(&HSTRING::from(html));
                }
            }
            return;
        };
        let html = block_page(url, &import::host_of(url), end, self.cfg["focusSnooze"] != false, crate::i18n::tr, self.lang());
        // la barre garde l'adresse du site en pause (la page de blocage est un document about:blank de Plume)
        self.tabs[i].focus_url = Some(url.to_string());
        if let Some(v) = &self.tabs[i].view {
            unsafe {
                let _ = v.webview().NavigateToString(&HSTRING::from(html));
            }
        }
        self.stat_add("fb", 1.0);
    }

    fn focus_more(&mut self, i: usize, u: &str) {
        if self.cfg["focusSnooze"] == false {
            return;
        }
        let h = import::host_of(u);
        if let Ok(mut f) = FOCUS.write()
            && let Some(f) = f.as_mut()
        {
            f.snooze.retain(|(_, t)| Instant::now() < *t);
            f.snooze.push((h, Instant::now() + Duration::from_secs(5 * 60)));
        }
        if u.starts_with("http")
            && let Some(v) = &self.tabs[i].view
        {
            let _ = v.load_url(u);
        }
    }

    /* ---------- #35 Pipette ---------- */
    /// La pipette système (EyeDropper) est annulée d'office dans WebView2 : Plume capture la partie visible
    /// de la page et la page l'affiche par-dessus elle-même, avec une loupe ; un clic copie la couleur.
    pub fn dq_color(&mut self) {
        let i = self.active;
        if !self.tabs[i].url.starts_with("http") {
            return self.js("dqColor('unsupported')");
        }
        let Some(w) = self.tabs[i].view.as_ref().map(|v| v.webview()) else { return };
        let Some(stream) = (unsafe { SHCreateMemStream(None) }) else { return };
        if let Some(v) = &self.tabs[i].view {
            let _ = v.focus();
        }
        let (id, p, fmt, s2) = (self.tabs[i].id, self.proxy.clone(), str_of(&self.cfg["dqFmt"]), stream.clone());
        let tx = json!({"tip": crate::i18n::tr("Click a color · Esc to cancel")});
        unsafe {
            let _ = w.CapturePreview(
                COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                &stream,
                &CapturePreviewCompletedHandler::create(Box::new(move |res| {
                    let png = if res.is_ok() { stream_bytes(&s2) } else { vec![] };
                    let _ = p.send_event(Ev::Do(Box::new(move |app: &mut App| {
                        let Some(i) = app.idx(id) else { return };
                        if png.is_empty() {
                            return app.js("dqColor('')");
                        }
                        app.asks.ask(id, "dq");
                        app.eval_tab(i, &format!("window.__plume&&__plume.pickColor({},{},{tx})", json!(ext::b64(&png)), json!(fmt)));
                    })));
                    Ok(())
                })),
            );
        }
    }

    /* ---------- #37 Export PDF et Markdown ---------- */
    fn export_target(&self, title: &str, ext: &str, filter: &str) -> Option<std::path::PathBuf> {
        let name = file_name(title, ext);
        if self.cfg["expAsk"] != false {
            return save_dialog(HWND(self.window.hwnd() as _), &name, filter, ext);
        }
        let d = self.cfg["expDir"].as_str().map(str::trim).filter(|d| !d.is_empty()).map(std::path::PathBuf::from).unwrap_or_else(media::downloads_dir);
        let _ = std::fs::create_dir_all(&d);
        Some(free_path(&d, &name))
    }

    pub fn export(&mut self, fmt: &str) {
        let i = self.active;
        if self.cfg["export"] != true || !self.tabs[i].url.starts_with("http") {
            return;
        }
        if fmt == "md" {
            let img = self.cfg["expImg"] != false;
            self.asks.ask(self.tabs[i].id, "md");
            return self.eval_tab(i, &format!("window.__plume&&__plume.mdExport&&__plume.mdExport({img})"));
        }
        if fmt == "png" {
            return self.export_png(i);
        }
        let title = self.tabs[i].title.clone();
        let Some(path) = self.export_target(&title, "pdf", "PDF (*.pdf)\0*.pdf\0\0") else { return };
        let Some(v) = &self.tabs[i].view else { return };
        let p = self.proxy.clone();
        let shown = path.display().to_string();
        unsafe {
            let Ok(c7) = v.webview().cast::<ICoreWebView2_7>() else { return };
            self.toast("exp-busy");
            let _ = c7.PrintToPdf(
                &HSTRING::from(path.as_path()),
                None,
                &PrintToPdfCompletedHandler::create(Box::new(move |res, ok| {
                    let ok = res.is_ok() && ok;
                    let _ = p.send_event(Ev::Do(Box::new(move |app: &mut App| app.js(&format!("expDone({})", json!({"ok": ok, "path": shown}))))));
                    Ok(())
                })),
            );
        }
    }

    fn export_md(&mut self, v: &Value) {
        let title = str_of(&v["t"]);
        let Some(path) = self.export_target(&title, "md", "Markdown (*.md)\0*.md\0\0") else { return };
        let ok = std::fs::write(&path, str_of(&v["md"])).is_ok();
        self.js(&format!("expDone({})", json!({"ok": ok, "path": path.display().to_string()})));
    }

    /// The whole page as a picture, from its top to its end, as it is drawn on this screen.
    fn export_png(&mut self, i: usize) {
        let title = self.tabs[i].title.clone();
        let Some(path) = self.export_target(&title, "png", "PNG (*.png)\0*.png\0\0") else { return };
        // (the box above lets the tabs live: this one may have gone)
        let Some(v) = self.tabs.get(i).and_then(|t| t.view.as_ref()) else { return };
        let (w, p) = (v.webview(), self.proxy.clone());
        let screen = self.window.scale_factor();
        self.toast("exp-busy");
        let done = move |r: Option<bool>, path: &std::path::Path| {
            let r = json!({"ok": r.is_some(), "path": path.display().to_string(), "cut": r == Some(true)});
            let _ = p.send_event(Ev::Do(Box::new(move |app: &mut App| app.js(&format!("expDone({r})")))));
        };
        let w2 = w.clone();
        unsafe {
            // what a page only loads near the screen is loaded first (4 seconds at most)
            site07::cdp(&w, "Runtime.evaluate", json!({"expression": LAZY_JS, "awaitPromise": true}), move |_| {
                let w3 = w2.clone();
                site07::cdp(&w2, "Page.getLayoutMetrics", json!({}), move |m| {
                    let n = |a: &str, b: &str| m[a][b].as_f64().unwrap_or(0.0);
                    let (w, h) = (n("cssContentSize", "width"), n("cssContentSize", "height"));
                    // (points of the picture for one of the page: the scale of the screen and the zoom)
                    let Some((width, height, cut)) = picture_size(w, h, (n("contentSize", "width") / w).max(screen)) else { return done(None, &path) };
                    let clip = json!({"x": 0, "y": 0, "width": width, "height": height, "scale": 1});
                    site07::cdp(&w3, "Page.captureScreenshot", json!({"format": "png", "captureBeyondViewport": true, "clip": clip}), move |mut r| {
                        let data = r["data"].take();
                        std::thread::spawn(move || {
                            let png = data.as_str().and_then(ext::unb64).filter(|b| b.starts_with(b"\x89PNG"));
                            done(png.filter(|b| std::fs::write(&path, b).is_ok()).map(|_| cut), &path);
                        });
                    });
                });
            });
        }
    }

    /* ---------- #38 Lire plus tard (hors ligne) ---------- */
    pub fn rl_dir() -> std::path::PathBuf {
        setup::data_dir().join("reading")
    }

    fn rl_index(&self) -> Vec<Value> {
        tabs07::load_json("reading.json", json!([])).as_array().cloned().unwrap_or_default()
    }

    /// Liste, après avoir retiré les articles lus depuis plus de N jours (si demandé).
    pub fn rl_list(&mut self) {
        let mut l = self.rl_index();
        let days = self.cfg["rlPurge"].as_u64().unwrap_or(0);
        if days > 0 {
            let lim = now_ms().saturating_sub(days * 86_400_000);
            let (old, keep): (Vec<Value>, Vec<Value>) = l.into_iter().partition(|x| x["read"].as_u64().is_some_and(|r| r < lim));
            for x in &old {
                self.rl_files_rm(x["id"].as_u64().unwrap_or(0));
            }
            if !old.is_empty() {
                tabs07::save_json("reading.json", &json!(keep));
            }
            l = keep;
        }
        self.js(&format!("rlRes({})", json!(l)));
    }

    fn rl_files_rm(&self, id: u64) {
        if id == 0 {
            return;
        }
        let d = Self::rl_dir();
        let _ = std::fs::remove_file(d.join(format!("{id}.html")));
        let _ = std::fs::remove_dir_all(d.join(id.to_string()));
    }

    /// La page a extrait son article : il est enregistré avec ses images (dans un fil), puis ajouté à la liste.
    fn rl_save(&mut self, i: usize, v: &Value) {
        if self.cfg["readLater"] != true || str_of(&v["html"]).trim().is_empty() || str_of(&v["html"]).len() > 4 << 20 {
            return self.toast("rl-fail");
        }
        // l'adresse est celle de l'onglet (le document que la personne a demandé d'enregistrer), pas celle que dit la page
        let u = self.tabs[i].url.clone();
        if !u.starts_with("http") {
            return self.toast("rl-fail");
        }
        let mut v = v.clone();
        v["u"] = json!(u);
        let v = &v;
        let mut l = self.rl_index();
        if l.iter().any(|x| x["u"] == u.as_str()) {
            return self.toast("rl-already");
        }
        let id = now_ms();
        l.insert(
            0,
            json!({"id": id, "u": u, "t": str_of(&v["t"]).chars().take(300).collect::<String>(), "ex": str_of(&v["ex"]).chars().take(300).collect::<String>(),
                           "site": import::host_of(&u), "saved": id, "read": Value::Null, "n": v["n"], "f": self.tabs[i].fav}),
        );
        tabs07::save_json("reading.json", &json!(l));
        let (imgs, p, v, date) = (self.cfg["rlImages"] != false, self.proxy.clone(), v.clone(), today());
        self.toast("rl-saving");
        std::thread::spawn(move || {
            let ok = rl_write(Self::rl_dir(), id, v, imgs, date).is_ok();
            let _ = p.send_event(Ev::Do(Box::new(move |app: &mut App| {
                let mut l = app.rl_index();
                let listed = l.iter().any(|x| x["id"] == id);
                if !ok && listed {
                    // not there: its line would only stand in the way of a second try
                    l.retain(|x| x["id"] != id);
                    tabs07::save_json("reading.json", &json!(l));
                    app.rl_list();
                }
                if !ok || !listed {
                    app.rl_files_rm(id); // (removed from the list while it was being saved)
                }
                app.toast(if ok { "rl-saved" } else { "rl-fail" })
            })));
        });
    }

    /// Ouvrir un article : version hors ligne (https://reading.plume/…) ou l'adresse d'origine.
    fn rl_open(&mut self, id: u64) {
        let l = self.rl_index();
        let Some(x) = l.iter().find(|x| x["id"] == id) else { return };
        let offline = Self::rl_dir().join(format!("{id}.html"));
        let u = if self.cfg["rlReader"] != false && offline.exists() { format!("https://reading.plume/{id}.html") } else { str_of(&x["u"]) };
        self.new_tab(Some(u), true, false);
    }

    /* ---------- Messages ---------- */
    pub fn on_ui_tools(&mut self, c: &str, v: &Value) {
        let tab = v["id"].as_u64().and_then(|id| self.idx(id as u32));
        match c {
            "mute" => {
                if let Some(i) = tab {
                    let m = !self.tabs[i].muted;
                    self.set_mute(i, m);
                    self.push();
                }
            }
            "media-act" => {
                if let Some(i) = tab {
                    let a = v["a"].as_str().unwrap_or("toggle");
                    if matches!(a, "toggle" | "next" | "prev") {
                        self.eval_tab(i, &format!("window.__plume&&__plume.mediaCtl&&__plume.mediaCtl('{a}')"));
                    }
                }
            }
            "focus-start" => {
                if self.cfg["focus"] == true {
                    self.focus_start("focus")
                }
            }
            "focus-stop" => self.focus_stop(),
            "focus-skip" => {
                if !self.focus.is_null() {
                    let next = if self.focus["phase"] == "focus" { "break" } else { "focus" };
                    self.focus_start(next);
                }
            }
            "dq-color" => self.dq_color(),
            "dq-ruler" => {
                let i = self.active;
                if self.tabs[i].url.starts_with("http") {
                    if let Some(w) = &self.tabs[i].view {
                        let _ = w.focus();
                    }
                    let tx = json!({"tip": crate::i18n::tr("Drag to measure · Esc to exit")});
                    self.eval_tab(i, &format!("window.__plume&&__plume.ruler&&__plume.ruler({tx})"));
                }
            }
            "export" => {
                let f = v["fmt"].as_str().map(String::from).unwrap_or_else(|| str_of(&self.cfg["expFmt"]));
                self.export(&f);
            }
            "rl-save" => {
                let i = self.active;
                if self.cfg["readLater"] == true && self.tabs[i].url.starts_with("http") {
                    self.asks.ask(self.tabs[i].id, "rl");
                    self.eval_tab(i, "window.__plume&&__plume.rlExtract&&__plume.rlExtract()");
                }
            }
            "rl-list" => self.rl_list(),
            "rl-open" => self.rl_open(v["rid"].as_u64().unwrap_or(0)),
            "rl-read" => {
                let (rid, read) = (v["rid"].as_u64().unwrap_or(0), v["read"] == true);
                let mut l = self.rl_index();
                if let Some(x) = l.iter_mut().find(|x| x["id"] == rid) {
                    x["read"] = if read { json!(now_ms()) } else { Value::Null };
                }
                tabs07::save_json("reading.json", &json!(l));
                self.rl_list();
            }
            "rl-del" => {
                let rid = v["rid"].as_u64().unwrap_or(0);
                let mut l = self.rl_index();
                l.retain(|x| x["id"] != rid);
                tabs07::save_json("reading.json", &json!(l));
                self.rl_files_rm(rid);
                self.rl_list();
            }
            _ => {}
        }
    }

    /// Messages des pages (outils). Une page ne fait rien au-delà d'elle-même sans la personne : les réponses
    /// (export, lire plus tard, pipette) seulement quand Plume les a demandées à cet onglet ; ouvrir un onglet ou
    /// fermer la page seulement juste après un vrai clic (vérifié par `trusted`, voir App::with_gesture).
    pub fn on_page_tools(&mut self, i: usize, c: &str, v: &Value, trusted: bool) {
        let id = self.tabs[i].id;
        match c {
            // la page ne peut que rendre la main (vidéo revenue dans la page) ; Plume met lui-même `pip` à vrai
            "pip" if v["on"] == false => {
                let was = std::mem::take(&mut self.tabs[i].pip);
                let shown = i == self.active || self.x.split.is_some_and(|sp| sp.a == id || sp.b == id);
                if was && !shown && self.tabs[i].audio != 1 {
                    self.sleep(i); // la vidéo est revenue dans un onglet caché : il peut dormir
                }
            }
            // page de blocage du mode focus : un document de Plume (about:blank), boutons cliqués par la personne
            "focus-more" | "focus-close" if trusted && self.tabs[i].focus_url.is_some() => {
                if c == "focus-more" {
                    let u = self.tabs[i].focus_url.clone().unwrap_or_default();
                    self.focus_more(i, &u);
                } else {
                    self.close_tab(i);
                }
            }
            // Ctrl+clic ou clic molette sur un lien : onglet en arrière-plan, même conteneur que la page (sauf site
            // associé à un autre) ; jamais un domaine de pub, jamais en rafale
            "open-bg" if trusted => {
                let u = str_of(&v["u"]);
                let page = import::host_of(&self.tabs[i].url);
                if !guard::may_open(&u, guard::Src::Page) {
                    return;
                }
                if adblock::listed(&popups::host(&u)) && !adblock::allowed(&page) {
                    return self.count_blocked(id, popups::host(&u));
                }
                if !self.rate.allow(id, 4, Duration::from_secs(3)) {
                    return;
                }
                let (oc, p) = (self.tabs[i].cont, self.tabs[i].private);
                self.open_cont = self.cont_site(&u).or((oc > 0).then_some(oc));
                self.next_opener = id;
                self.new_tab(Some(u), false, p);
                self.push();
            }
            "md-out" if self.asks.take(id, "md", Duration::from_secs(60)) => self.export_md(v),
            "dq-picked" if self.asks.take(id, "dq", Duration::from_secs(600)) => {
                let col: String = str_of(&v["v"]).chars().take(40).collect();
                self.js(&format!("dqColor({},{})", json!(col), v["copied"] == true))
            }
            "rl-data" if self.asks.take(id, "rl", Duration::from_secs(60)) => self.rl_save(i, v),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The images of a saved article: public addresses only, whatever the way the address is written.
    #[test]
    fn a_picture_of_a_page_has_a_limit() {
        assert_eq!(picture_size(1200.0, 9000.0, 1.5), Some((1200.0, 9000.0, false)));
        assert_eq!(picture_size(1200.0, 90000.0, 2.0), Some((1200.0, 8192.0, true)));
        for bad in [(0.0, 5.0, 1.0), (f64::NAN, 5.0, 1.0), (5.0, 5.0, f64::NAN), (5.0, 5.0, f64::INFINITY)] {
            assert_eq!(picture_size(bad.0, bad.1, bad.2), None);
        }
    }

    #[test]
    fn article_images_come_from_public_addresses_only() {
        for h in ["127.0.0.1", "[::1]", "[::]", "[::ffff:127.0.0.1]", "[::ffff:c0a8:101]:8080", "[64:ff9b::a00:1]", "[2002:c0a8:1::]", "[fd00::1]", "[fe80::1]"]
        {
            assert!(!public_host(h), "{h}");
        }
        for h in ["10.0.0.1:80", "0.1.2.3", "100.64.0.1", "169.254.169.254", "198.18.0.1", "224.0.0.1", "255.255.255.255", "localhost", "nas.local", "router"] {
            assert!(!public_host(h), "{h}");
        }
        for h in ["example.com", "93.184.216.34", "[2606:2800:220:1:248:1893:25c8:1946]", "[::ffff:93.184.216.34]:443"] {
            assert!(public_host(h), "{h}");
        }
        // names are looked up: these lead to this PC (no request leaves it)
        for u in ["http://0x7f.1/a.png", "http://127.1/", "https://user@example.com/", "http://example.com\\@127.0.0.1/", "file:///c:/x", "http://"] {
            assert!(!public_url(u), "{u}");
        }
        assert!(public_url("https://93.184.216.34/a.png"));
    }

    #[test]
    fn focus_list_matching_and_snooze() {
        *FOCUS.write().unwrap() = Some(Focus { sites: vec!["youtube.com".into(), "x.com".into()], snooze: vec![] });
        assert!(focus_blocked("www.youtube.com") && focus_blocked("m.youtube.com") && focus_blocked("x.com"));
        assert!(!focus_blocked("notyoutube.com") && !focus_blocked("example.org"));
        FOCUS.write().unwrap().as_mut().unwrap().snooze.push(("youtube.com".into(), Instant::now() + Duration::from_secs(60)));
        assert!(!focus_blocked("youtube.com") && focus_blocked("x.com"));
        // le sursis enregistré avec un port vaut pour le site
        FOCUS.write().unwrap().as_mut().unwrap().snooze.push(("x.com:8080".into(), Instant::now() + Duration::from_secs(60)));
        assert!(!focus_blocked("x.com"));
        *FOCUS.write().unwrap() = None;
        assert!(!focus_blocked("youtube.com"));
    }

    #[test]
    fn saved_articles_keep_no_dangerous_tag() {
        let c = |h: &str| rl_clean(h);
        assert_eq!(c("<p>a <b>b</b></p>"), "<p>a <b>b</b></p>");
        assert_eq!(c("<form action=https://e.test><input name=x></form>"), "<input name=x>");
        assert_eq!(c("<FoRm/><META http-equiv=refresh content='0;url=https://e.test'><base href=//e.test><link rel=x href=y>t"), "t");
        assert_eq!(c("<script>alert(1)</script>x<SCRIPT src=a></SCRIPT>y"), "xy");
        assert_eq!(c("<iframe src=x>i</iframe><object data=x>o</object><embed src=x>"), "io");
        // nesting and joining: a removed tag never lets the text around it form a new tag
        assert_eq!(c("<<script></script>script>alert(1)"), "&lt;script>alert(1)");
        assert_eq!(c("<scr<script>ipt>"), "<scr<script>ipt>"); // one unknown element named "scr<script", as the browser reads it
        assert_eq!(c("<<form>form action=x>"), "&lt;form action=x>");
        // quotes: a ">" inside a quoted value does not end the tag; a quote inside a name does not start a value
        assert_eq!(c(r#"<a title=">"><form>z"#), r#"<a title=">">z"#);
        assert_eq!(c(r#"<a b"c><form>z"#), r#"<a b"c>z"#);
        assert_eq!(c("<img alt='<form>' src=x>"), "<img alt='<form>' src=x>");
        // comments, declarations, unclosed tags, stray "<"
        assert_eq!(c("a<!-- <form> -->b<!doctype html>c<?x?>d"), "abcd");
        assert_eq!(c("1 < 2 <3 </ x> <form"), "1 &lt; 2 &lt;3  ");
        assert_eq!(c("é<p title=ü>ö</p>"), "é<p title=ü>ö</p>");
        assert_eq!(rl_page("https://reading.plume/1734.html"), Some("1734.html".into()));
        assert_eq!(rl_page("https://reading.plume/1734/0.png"), None);
        assert_eq!(rl_page("https://reading.plume/..%2Fx.html"), None);
    }

    #[test]
    fn a_saved_article_keeps_every_image() {
        let n = 80;
        let html: String = (0..n).map(|i| format!("<img src=\"__PLUME_IMG_{i}__\">")).collect::<String>() + "<p>__PLUME_IMG_99__ __PLUME_IMG_x</p>";
        let imgs: Vec<String> = (0..n).map(|i| format!("https://a.test/{i}.png?a=1&b=2")).collect();
        let dir = std::env::temp_dir().join(format!("plume-rl-img-{}", std::process::id()));
        rl_write(dir.clone(), 8, json!({"html": html, "imgs": imgs, "t": "T", "u": "https://a.test/x"}), false, "2026-12-16".into()).unwrap();
        let page = std::fs::read_to_string(dir.join(format!("{}.html", 8))).unwrap();
        for i in 0..n {
            assert!(page.contains(&format!("<img src=\"https://a.test/{i}.png?a=1&amp;b=2\">")), "{i}");
        }
        assert!(page.contains("<p>__PLUME_IMG_99__ __PLUME_IMG_x</p>"), "a text that only looks like a mark stays");
        // a folder that cannot be written is an error, told to the caller
        let file = dir.join(format!("{}.html", 8));
        assert!(rl_write(file, 9, json!({"html": "x", "imgs": [], "t": "T", "u": "https://a.test/x"}), false, String::new()).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_saved_article_page_has_no_form_and_a_strict_policy() {
        let dir = std::env::temp_dir().join(format!("plume-rl-test-{}", std::process::id()));
        let v = json!({"html": "<p>t</p><form action='https://e.test'><input></form><meta http-equiv=refresh content='0;url=https://e.test'>", "t": "T", "u": "https://a.test/x"});
        rl_write(dir.clone(), 7, v, false, "2026-12-16".into()).unwrap();
        let page = std::fs::read_to_string(dir.join(format!("{}.html", 7))).unwrap();
        assert!(!page.contains("<form") && !page.contains("refresh"), "{page}");
        assert!(page.contains("form-action 'none'; base-uri 'none'"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_file_names() {
        assert_eq!(file_name("Hello: World? <test>", "pdf"), "Hello World test.pdf");
        assert_eq!(file_name("   ", "md"), "page.md");
        assert_eq!(file_name(&"a".repeat(200), "md").len(), 83);
    }

    #[test]
    fn block_page_escapes() {
        let h = block_page("https://x.com/\"</script>", "x.com<b>", 0, true, |en| en, "en");
        assert!(h.contains("x.com&lt;b&gt;") && !h.contains("</script>\"") && h.contains("5 more minutes"));
        assert!(h.contains("<p><b>x.com&lt;b&gt;</b> is paused during your focus session.</p>") && h.contains(r#"Come back in <b id="m">"#));
    }
}
