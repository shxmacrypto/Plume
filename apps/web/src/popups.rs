//! Fenêtres ouvertes par les pages (window.open, target=_blank) et garde anti-détournement d'onglet.
//! Les pubs « popunder » ouvrent une fenêtre au clic puis renvoient l'onglet d'origine vers la pub
//! (`location = pub`, souvent parce que la fenêtre ouverte leur semble fermée). Juste après une fenêtre,
//! l'onglet qui l'a ouverte ne peut donc plus partir vers un autre site par script : la page reste là.
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Durée de la garde après une fenêtre.
const GUARD: Duration = Duration::from_secs(2);

/// Dernière fenêtre demandée par un onglet.
#[derive(Clone, Debug, PartialEq)]
pub struct Popup {
    tab: u32,
    at: Instant,
    /// adresse demandée
    pub url: String,
    /// onglet privé (l'adresse détournée s'ouvre alors en privé)
    pub private: bool,
    /// fenêtre ouverte (clic) ; false = bloquée (script sans clic)
    pub opened: bool,
}

static RECENT: Mutex<Vec<Popup>> = Mutex::new(Vec::new());

/// Un onglet vient de demander une fenêtre (appelé depuis le fil du gestionnaire NewWindowRequested de wry,
/// avant que le script de la page reprenne : la garde est en place avant sa redirection).
pub fn note(tab: u32, url: &str, private: bool, opened: bool) {
    if let Ok(mut r) = RECENT.lock() {
        r.retain(|p| p.tab != tab && p.at.elapsed() < GUARD);
        r.push(Popup { tab, at: Instant::now(), url: url.to_string(), private, opened });
    }
}

/// Fenêtre demandée par cet onglet il y a moins de GUARD.
pub fn recent(tab: u32) -> Option<Popup> {
    let r = RECENT.lock().ok()?;
    r.iter().find(|p| p.tab == tab && p.at.elapsed() < GUARD).cloned()
}

/// L'utilisateur navigue lui-même dans l'onglet (barre d'adresse) : plus de garde.
pub fn forget(tab: u32) {
    if let Ok(mut r) = RECENT.lock() {
        r.retain(|p| p.tab != tab);
    }
}

/// Site d'un hôte (domaine enregistrable, approché) : deux derniers libellés, trois pour co.uk, com.au…
pub fn site(host: &str) -> String {
    let h = bare(host).trim_end_matches('.').to_ascii_lowercase();
    let l: Vec<&str> = h.split('.').collect();
    if l.len() < 3 || l.iter().all(|x| x.parse::<u8>().is_ok()) {
        return h; // localhost, adresse IP, domaine court
    }
    let n = if l[l.len() - 1].len() == 2 && l[l.len() - 2].len() <= 3 { 3 } else { 2 };
    l[l.len() - n..].join(".")
}

/// Hôte d'une adresse (sans port), pour le compteur du bouclier.
pub fn host(url: &str) -> String {
    match url.split_once("://") {
        Some(_) => bare(&crate::import::host_of(url)).to_string(),
        None => format!("{}:", url.split(':').next().unwrap_or("")), // about:, data:, javascript:
    }
}

/// Hôte sans port (`[::1]:80` → `::1`).
fn bare(host: &str) -> &str {
    match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => host.split(':').next().unwrap_or(""),
    }
}

/// Que faire d'une navigation de l'onglet juste après une fenêtre.
#[derive(Debug, PartialEq)]
pub enum Steer {
    /// même site, ou pas une page web : rien à voir
    Go,
    /// détournement : annulée (compte comme bloquée)
    Drop,
}

/// `from` : page actuelle, `to` : destination, `user` : geste de l'utilisateur.
pub fn steer(p: &Popup, from: &str, to: &str, user: bool) -> Steer {
    let web = |u: &str| u.starts_with("http://") || u.starts_with("https://");
    if !web(from) || !web(to) || site(&host(from)) == site(&host(to)) {
        return Steer::Go;
    }
    // repli « fenêtre refusée → on charge la pub dans l'onglet » : jamais
    if to == p.url {
        return Steer::Drop;
    }
    // un vrai clic (lien) navigue normalement, comme dans Chrome ; fenêtre bloquée : rien n'a été ouvert
    if user || !p.opened {
        return Steer::Go;
    }
    // fenêtre ouverte puis redirection par script sans clic (« tab-under ») : annulée
    Steer::Drop
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sites() {
        assert_eq!(site("www.example.com"), "example.com");
        assert_eq!(site("a.b.example.com:8080"), "example.com");
        assert_eq!(site("news.bbc.co.uk"), "bbc.co.uk");
        assert_eq!(site("127.0.0.1:8000"), "127.0.0.1");
        assert_eq!(site("localhost"), "localhost");
        assert_eq!(site("[::1]:80"), "::1");
        assert_ne!(site("stream.example.com"), site("ads.example.net"));
        assert_eq!(host("https://www.ad.test:8443/x?y"), "ad.test");
        assert_eq!(host("about:blank"), "about:");
    }

    #[test]
    fn steering() {
        let page = "https://watch.example.com/game";
        let p = |opened| Popup { tab: 1, at: Instant::now(), url: "https://ad.test/x".into(), private: false, opened };
        for o in [true, false] {
            // le site lui-même, about:blank, autre chose qu'une page web : jamais touché
            assert_eq!(steer(&p(o), page, "https://cdn.example.com/live", false), Steer::Go);
            assert_eq!(steer(&p(o), "about:blank", "https://ad.test/x", false), Steer::Go);
            assert_eq!(steer(&p(o), page, "javascript:void(0)", true), Steer::Go);
            // repli vers l'adresse de la fenêtre : annulé, avec ou sans clic
            assert_eq!(steer(&p(o), page, "https://ad.test/x", true), Steer::Drop);
            assert_eq!(steer(&p(o), page, "https://ad.test/x", false), Steer::Drop);
        }
        // fenêtre ouverte : tab-under sans clic annulé, un vrai clic sur un lien navigue normalement
        assert_eq!(steer(&p(true), page, "https://other.test/", false), Steer::Drop);
        assert_eq!(steer(&p(true), page, "https://other.test/", true), Steer::Go);
        // fenêtre bloquée : une autre destination reste libre (connexion qui se rabat sur une redirection…)
        assert_eq!(steer(&p(false), page, "https://other.test/", false), Steer::Go);
    }

    #[test]
    fn guard_window() {
        note(901, "https://ad.test/x", true, true);
        assert!(recent(901).is_some_and(|p| p.url == "https://ad.test/x" && p.private && p.opened));
        assert_eq!(recent(902), None);
        forget(901);
        assert_eq!(recent(901), None);
    }
}
