// Cadres (iframes) des pages : page.js y tourne aussi (wry ajoute ses scripts à tous les cadres sous Windows), mais
// WebView2 ne remet à Plume les messages d'un cadre que si Plume écoute CE cadre. Plume écoute chaque cadre de chaque
// onglet (cadres dans des cadres compris) et n'en accepte que les mots de passe : demander (pw-get) et proposer
// d'enregistrer (pw-save), toujours pour l'origine du cadre lui-même, donnée par WebView2 et non par la page.
// Un cadre d'un autre site ne reçoit donc jamais les mots de passe du site principal, ni l'inverse : le remplissage
// s'exécute dans ce cadre seulement, et page.js y vérifie encore son origine juste avant de remplir.
use super::*;
use webview2_com::{ExecuteScriptCompletedHandler, FrameChildFrameCreatedEventHandler, FrameCreatedEventHandler, FrameDestroyedEventHandler};
use webview2_com::{FrameNavigationStartingEventHandler, FrameWebMessageReceivedEventHandler};

/// Un cadre suivi : l'onglet qui le contient, le cadre, et son nombre de navigations (un document de plus à chaque
/// navigation : ce qu'un document a demandé n'est jamais rempli dans le suivant).
struct Frame {
    tab: u32,
    frame: ICoreWebView2Frame2,
    nav: u64,
}

thread_local! {
    /// Cadres vivants (objets COM, thread UI uniquement), par clé à Plume.
    static FRAMES: RefCell<HashMap<u64, Frame>> = RefCell::new(HashMap::new());
}
static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Le document d'un cadre au moment où il a demandé : sa clé et son numéro de navigation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameAt {
    pub key: u64,
    pub nav: u64,
}

impl FrameAt {
    /// Pour la barre d'info (le choix revient de l'interface avec la barre, jamais de la page).
    pub fn json(self) -> Value {
        json!({"key": self.key, "nav": self.nav})
    }

    pub fn of(v: &Value) -> Option<Self> {
        Some(Self { key: v["key"].as_u64()?, nav: v["nav"].as_u64()? })
    }

    /// Le cadre existe encore, dans cet onglet, et montre toujours le document qui a demandé.
    pub fn alive_in(self, tab: u32) -> bool {
        FRAMES.with(|m| m.borrow().get(&self.key).is_some_and(|f| f.tab == tab && f.nav == self.nav))
    }

    /// Exécute `js` dans ce cadre, s'il montre toujours le même document.
    pub fn run(self, tab: u32, js: &str) {
        let Some(f) = FRAMES.with(|m| m.borrow().get(&self.key).filter(|f| f.tab == tab && f.nav == self.nav).map(|f| f.frame.clone())) else { return };
        unsafe {
            let _ = f.ExecuteScript(&HSTRING::from(js), &ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(()))));
        }
    }
}

/// Suit les cadres de l'onglet `tab` (ceux qui naîtront : appelé à la création de la vue).
pub unsafe fn hook(core: &ICoreWebView2, tab: u32, proxy: &EventLoopProxy<Ev>) -> Result<()> {
    let c4 = core.cast::<ICoreWebView2_4>()?;
    let p = proxy.clone();
    let mut tok = 0i64;
    unsafe {
        c4.add_FrameCreated(
            &FrameCreatedEventHandler::create(Box::new(move |_, args| {
                if let Some(f) = args.and_then(|a| a.Frame().ok()) {
                    let _ = follow(&f, tab, &p);
                }
                Ok(())
            })),
            &mut tok,
        )
    }
}

/// Un cadre vient de naître : ses messages, ses navigations, sa fin, et les cadres qu'il contiendra.
unsafe fn follow(f: &ICoreWebView2Frame, tab: u32, proxy: &EventLoopProxy<Ev>) -> Result<()> {
    let f2 = f.cast::<ICoreWebView2Frame2>()?;
    let key = NEXT.fetch_add(1, Ordering::Relaxed);
    FRAMES.with(|m| {
        let mut m = m.borrow_mut();
        // cadres d'une page fermée sans que WebView2 l'ait signalé : la liste ne grossit pas sans fin
        m.retain(|_, x| {
            let mut gone = BOOL(0);
            unsafe { x.frame.IsDestroyed(&mut gone) }.is_ok() && !gone.as_bool()
        });
        m.insert(key, Frame { tab, frame: f2.clone(), nav: 0 });
    });
    let mut tok = 0i64;
    unsafe {
        f.add_Destroyed(
            &FrameDestroyedEventHandler::create(Box::new(move |_, _| {
                FRAMES.with(|m| m.borrow_mut().remove(&key));
                Ok(())
            })),
            &mut tok,
        )?;
        f2.add_NavigationStarting(
            &FrameNavigationStartingEventHandler::create(Box::new(move |_, _| {
                FRAMES.with(|m| {
                    if let Some(x) = m.borrow_mut().get_mut(&key) {
                        x.nav += 1;
                    }
                });
                Ok(())
            })),
            &mut tok,
        )?;
        let p = proxy.clone();
        f2.add_WebMessageReceived(
            &FrameWebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                let Some(a) = args else { return Ok(()) };
                // l'adresse du document du cadre, donnée par WebView2 (la page ne peut pas la choisir)
                let mut src = PWSTR::null();
                a.Source(&mut src)?;
                let src = webview2_com::take_pwstr(src);
                let mut body = PWSTR::null();
                if a.TryGetWebMessageAsString(&mut body).is_ok() {
                    let body = webview2_com::take_pwstr(body);
                    let at = FRAMES.with(|m| m.borrow().get(&key).map(|x| FrameAt { key, nav: x.nav }));
                    if let Some(at) = at.filter(|_| body.len() <= 4096) {
                        let _ = p.send_event(Ev::FramePage(tab, at, src, body));
                    }
                }
                Ok(())
            })),
            &mut tok,
        )?;
        // cadres dans ce cadre (WebView2 récent ; sinon seuls les cadres de la page elle-même sont suivis)
        if let Ok(f7) = f.cast::<ICoreWebView2Frame7>() {
            let p = proxy.clone();
            f7.add_FrameCreated(
                &FrameChildFrameCreatedEventHandler::create(Box::new(move |_, args| {
                    if let Some(c) = args.and_then(|a| a.Frame().ok()) {
                        let _ = follow(&c, tab, &p);
                    }
                    Ok(())
                })),
                &mut tok,
            )?;
        }
    }
    Ok(())
}

/// Ce qu'un cadre peut demander à Plume : ses propres mots de passe, rien d'autre.
pub fn accepted(body: &Value) -> bool {
    matches!(body["c"].as_str(), Some("pw-get" | "pw-save"))
}

/// May a login typed in a frame of `host` take the place of the bar the tab shows? Only of that frame's own bar about
/// passwords: another one (the login of the page itself, an extension to add…) waits for the person.
pub fn may_offer(bar: Option<&Value>, host: &str) -> bool {
    bar.is_none_or(|b| matches!(b["k"].as_str(), Some("save" | "unlock" | "choose")) && b["host"] == host)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_may_only_ask_for_its_passwords() {
        for c in ["pw-get", "pw-save"] {
            assert!(accepted(&json!({"c": c})));
        }
        // everything else page.js can send stays reserved to the page itself
        for c in ["open-bg", "peek", "gesture", "cc-js", "reader-pref", "form", "call", "tint", "md-out", "rl-data", "dq-picked", "pw-new", "scroll", ""] {
            assert!(!accepted(&json!({"c": c})), "{c}");
        }
        assert!(!accepted(&json!({})) && !accepted(&json!("pw-get")));
    }

    #[test]
    fn a_frame_replaces_only_its_own_bar() {
        assert!(may_offer(None, "ads.example"));
        for k in ["save", "unlock", "choose"] {
            assert!(may_offer(Some(&json!({"k": k, "host": "login.example"})), "login.example"), "{k}");
            assert!(!may_offer(Some(&json!({"k": k, "host": "shop.example"})), "ads.example"), "{k}");
        }
        for k in ["ext-ok", "store", "crash", "gen", "site"] {
            assert!(!may_offer(Some(&json!({"k": k})), "ads.example"), "{k}");
        }
    }

    #[test]
    fn a_frame_document_is_named_by_key_and_navigation() {
        let at = FrameAt { key: 7, nav: 3 };
        assert_eq!(FrameAt::of(&at.json()), Some(at));
        assert_eq!(FrameAt::of(&json!({"key": 7})), None);
        assert_eq!(FrameAt::of(&Value::Null), None);
        // a frame Plume does not follow (gone, or never seen) is never alive, never filled
        assert!(!at.alive_in(1));
    }
}
