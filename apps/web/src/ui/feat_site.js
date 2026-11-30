/* ===== 1.3 · Panneau du site (icône « réglages » à gauche de l'adresse) : connexion, autorisations, cookies et données,
   à propos, et la page plume://sites (tous les choix d'un site). Les choix vivent dans le profil WebView2 (site07.rs). ===== */
Object.assign(TXT.en, {
  't.site': 'Site information', 't.siteBad': 'Site information: connection not secure', 'b.reloadPage': 'Reload', 'info.site': 'Reload this page to apply your new choices for this site.',
  'si.insec': 'Not secure', 'si.back': 'Back', 'si.closeP': 'Close site information',
  'si.c.secure': 'Connection is secure', 'si.c.secure.d': 'What you send to this site (passwords, card numbers…) is encrypted and cannot be read by others on the way.',
  'si.c.mixed': 'Not everything is secure', 'si.c.mixed.d': 'The page itself is encrypted, but it loaded images or other content that is not. Someone on the network could see or change that part.',
  'si.c.cert': 'Certificate problem', 'si.c.cert.d': 'This site could not prove that it is really the one it claims to be. Do not type a password or a card number here.',
  'si.c.http': 'Connection is not secure', 'si.c.http.d': 'What you send to this site is not encrypted: others on the network can read or change it. Do not type a password or a card number here.',
  'si.c.local': 'A page from your own PC', 'si.c.local.d': 'This address is this computer (localhost). Nothing goes over the network, so it does not need encryption.',
  'si.c.noload': 'The page did not load', 'si.c.noload.d': 'What you see is an error page, so there is no connection to check.',
  'si.x.file': 'A file on your PC', 'si.x.file.d': 'This page is a file stored on this computer. It has no connection, and no permissions or cookies to manage.',
  'si.x.saved': 'A saved article', 'si.x.saved.d': 'This is an article from your reading list, read from this PC. It has no connection, and no permissions or cookies to manage.',
  'si.x.ext': 'An extension page', 'si.x.ext.d': 'This page belongs to an extension you installed. Its permissions are in Settings › Extensions.',
  'si.x.internal': 'A built-in page', 'si.x.internal.d': 'This page is part of the browser. It has no connection, and no permissions or cookies to manage.',
  'si.cert': 'Certificate', 'si.cert.to': 'Issued to', 'si.cert.by': 'Issued by', 'si.cert.from': 'Valid from', 'si.cert.until': 'Expires', 'si.proto': 'Encryption', 'si.err': 'Problem',
  'si.old': 'This site uses an old kind of encryption.', 'si.weak': 'This certificate uses an outdated signature.', 'si.noCert': 'No details to show.',
  'si.perms': 'Permissions', 'si.p.cam': 'Camera', 'si.p.mic': 'Microphone', 'si.p.geo': 'Location', 'si.p.notif': 'Notifications', 'si.p.sensors': 'Motion sensors', 'si.p.clip': 'Read the clipboard',
  'si.p.multidl': 'Several downloads in a row', 'si.p.files': 'Edit files on your PC', 'si.p.autoplay': 'Autoplay with sound', 'si.p.fonts': 'See your fonts', 'si.p.midi': 'MIDI devices', 'si.p.windows': 'Place windows on your screens',
  'si.st.allow': 'Allowed', 'si.st.deny': 'Blocked', 'si.st.ask': 'Asks first', 'si.st.def': 'Default', 'si.st.off': 'Needs a secure connection (https)', 'si.block': 'Block', 'si.blockL': 'Block: {p}',
  'si.reset': 'Reset permissions', 'si.reload': 'Reload the page to apply your choices.', 'si.noPerm': 'Open the page to see its permissions.', 'si.wait': 'Reading…',
  'si.priv': 'Private window: these choices and cookies are forgotten when you close it.', 'si.cont': 'Container “{c}”: these choices and cookies belong to this container only.',
  'si.data': 'Cookies and site data', 'si.ck0': 'No cookies', 'si.ck1': '1 cookie', 'si.ckn': '{n} cookies', 'si.none': 'Nothing stored',
  'si.del': 'Delete cookies and data', 'si.delQ': 'Delete the cookies and data of {h}?', 'si.delD': 'You will be signed out of this site, and what it saved on this PC is lost. Other sites keep theirs.',
  'si.delShared': 'This includes cookies shared with all of {d}.', 'si.delYes': 'Delete', 'si.names': 'Cookies of this site', 'si.more': '+{n} more',
  'si.set': 'Site settings', 'si.about': 'About this page',
  'si.a.addr': 'Address', 'si.a.title': 'Title', 'si.a.seen': 'Your visits', 'si.a.seen0': 'First visit to this page', 'si.a.seenN': 'This page: {n} · this site: {m}', 'si.a.seenP': 'Not recorded (private window)',
  'si.a.mod': 'Last changed', 'si.a.lang': 'Language', 'si.a.type': 'Type', 'si.a.blocked': 'Trackers blocked', 'si.a.note': 'Read from the page and your own history. Nothing is sent anywhere.', 'si.a.priv': 'Privacy on this site',
  'si.pg.title': 'Site settings', 'si.pg.lead': 'What each site may use. A site you have not decided on asks you first.', 'si.pg.all': 'All sites', 'si.pg.list': 'Sites with your choices', 'si.pg.none': 'No site has a choice yet. Open a site and click the icon at the left of its address.', 'si.pg.noHit': 'No site matches.',
  'si.pg.rules': 'Plume on this site', 'si.pg.ab': 'Block trackers', 'si.pg.abOff': 'Tracker blocking is off in Settings.', 'si.pg.pw': 'Offer to save passwords', 'si.pg.sleep': 'Keep its tabs awake', 'si.pg.sum': 'Allowed: {a} · blocked: {d}', 'si.pg.edit': 'Change', 'si.pg.http': 'This address is not secure (http): most of these are never available to it.',
  'si.setTitle': 'Site permissions', 'si.setSub': 'Camera, microphone, location and the other choices you made for each site.', 'si.setOpen': 'Open',
  'toast.si-err': 'The browser engine refused this change', 'toast.si-cleared': 'Cookies and data of this site deleted', 'toast.si-reset': 'Permissions reset',
});
Object.assign(TXT.fr, {
  't.site': 'Informations sur le site', 't.siteBad': 'Informations sur le site : connexion non sécurisée', 'b.reloadPage': 'Recharger', 'info.site': 'Rechargez cette page pour appliquer vos nouveaux choix pour ce site.',
  'si.insec': 'Non sécurisé', 'si.back': 'Retour', 'si.closeP': 'Fermer les informations sur le site',
  'si.c.secure': 'La connexion est sécurisée', 'si.c.secure.d': 'Ce que vous envoyez à ce site (mots de passe, numéros de carte…) est chiffré et ne peut pas être lu en chemin.',
  'si.c.mixed': "Tout n'est pas sécurisé", 'si.c.mixed.d': "La page elle-même est chiffrée, mais elle a chargé des images ou d'autres contenus qui ne le sont pas. Quelqu'un sur le réseau pourrait voir ou modifier cette partie.",
  'si.c.cert': 'Problème de certificat', 'si.c.cert.d': "Ce site n'a pas pu prouver qu'il est bien celui qu'il prétend être. N'y tapez ni mot de passe ni numéro de carte.",
  'si.c.http': "La connexion n'est pas sécurisée", 'si.c.http.d': "Ce que vous envoyez à ce site n'est pas chiffré : d'autres personnes sur le réseau peuvent le lire ou le modifier. N'y tapez ni mot de passe ni numéro de carte.",
  'si.c.local': 'Une page de votre propre PC', 'si.c.local.d': "Cette adresse est cet ordinateur (localhost). Rien ne passe par le réseau, il n'y a donc pas besoin de chiffrement.",
  'si.c.noload': "La page ne s'est pas chargée", 'si.c.noload.d': "Vous voyez une page d'erreur : il n'y a pas de connexion à vérifier.",
  'si.x.file': 'Un fichier de votre PC', 'si.x.file.d': "Cette page est un fichier enregistré sur cet ordinateur. Elle n'a pas de connexion, ni d'autorisations ou de cookies à gérer.",
  'si.x.saved': 'Un article enregistré', 'si.x.saved.d': "C'est un article de votre liste de lecture, lu depuis ce PC. Il n'a pas de connexion, ni d'autorisations ou de cookies à gérer.",
  'si.x.ext': "Une page d'extension", 'si.x.ext.d': 'Cette page appartient à une extension que vous avez installée. Ses autorisations sont dans Paramètres › Extensions.',
  'si.x.internal': 'Une page intégrée', 'si.x.internal.d': "Cette page fait partie du navigateur. Elle n'a pas de connexion, ni d'autorisations ou de cookies à gérer.",
  'si.cert': 'Certificat', 'si.cert.to': 'Délivré à', 'si.cert.by': 'Délivré par', 'si.cert.from': 'Valable depuis', 'si.cert.until': 'Expire', 'si.proto': 'Chiffrement', 'si.err': 'Problème',
  'si.old': 'Ce site utilise un chiffrement ancien.', 'si.weak': 'Ce certificat utilise une signature dépassée.', 'si.noCert': 'Aucun détail à afficher.',
  'si.perms': 'Autorisations', 'si.p.cam': 'Caméra', 'si.p.mic': 'Micro', 'si.p.geo': 'Position', 'si.p.notif': 'Notifications', 'si.p.sensors': 'Capteurs de mouvement', 'si.p.clip': 'Lire le presse-papiers',
  'si.p.multidl': 'Plusieurs téléchargements de suite', 'si.p.files': 'Modifier des fichiers du PC', 'si.p.autoplay': 'Lecture automatique avec le son', 'si.p.fonts': 'Voir vos polices', 'si.p.midi': 'Appareils MIDI', 'si.p.windows': 'Placer des fenêtres sur vos écrans',
  'si.st.allow': 'Autorisé', 'si.st.deny': 'Bloqué', 'si.st.ask': "Demande d'abord", 'si.st.def': 'Par défaut', 'si.st.off': 'Demande une connexion sécurisée (https)', 'si.block': 'Bloquer', 'si.blockL': 'Bloquer : {p}',
  'si.reset': 'Réinitialiser les autorisations', 'si.reload': 'Rechargez la page pour appliquer vos choix.', 'si.noPerm': 'Ouvrez la page pour voir ses autorisations.', 'si.wait': 'Lecture…',
  'si.priv': 'Fenêtre privée : ces choix et ces cookies sont oubliés à sa fermeture.', 'si.cont': 'Conteneur « {c} » : ces choix et ces cookies ne valent que dans ce conteneur.',
  'si.data': 'Cookies et données du site', 'si.ck0': 'Aucun cookie', 'si.ck1': '1 cookie', 'si.ckn': '{n} cookies', 'si.none': 'Rien d’enregistré',
  'si.del': 'Supprimer les cookies et données', 'si.delQ': 'Supprimer les cookies et données de {h} ?', 'si.delD': 'Vous serez déconnecté de ce site, et ce qu’il a enregistré sur ce PC sera perdu. Les autres sites gardent les leurs.',
  'si.delShared': 'Cela comprend des cookies partagés avec tout {d}.', 'si.delYes': 'Supprimer', 'si.names': 'Cookies de ce site', 'si.more': '+{n} autres',
  'si.set': 'Paramètres du site', 'si.about': 'À propos de cette page',
  'si.a.addr': 'Adresse', 'si.a.title': 'Titre', 'si.a.seen': 'Vos visites', 'si.a.seen0': 'Première visite sur cette page', 'si.a.seenN': 'Cette page : {n} · ce site : {m}', 'si.a.seenP': 'Non enregistrées (fenêtre privée)',
  'si.a.mod': 'Dernière modification', 'si.a.lang': 'Langue', 'si.a.type': 'Type', 'si.a.blocked': 'Traqueurs bloqués', 'si.a.note': "Lu dans la page et dans votre propre historique. Rien n'est envoyé.", 'si.a.priv': 'Confidentialité sur ce site',
  'si.pg.title': 'Paramètres du site', 'si.pg.lead': "Ce que chaque site peut utiliser. Un site pour lequel vous n'avez rien choisi vous demande d'abord.", 'si.pg.all': 'Tous les sites', 'si.pg.list': 'Sites avec vos choix', 'si.pg.none': "Aucun site n'a encore de choix. Ouvrez un site et cliquez sur l'icône à gauche de son adresse.", 'si.pg.noHit': 'Aucun site ne correspond.',
  'si.pg.rules': 'Plume sur ce site', 'si.pg.ab': 'Bloquer les traqueurs', 'si.pg.abOff': 'Le blocage des traqueurs est coupé dans les paramètres.', 'si.pg.pw': "Proposer d'enregistrer les mots de passe", 'si.pg.sleep': 'Garder ses onglets éveillés', 'si.pg.sum': 'Autorisé : {a} · bloqué : {d}', 'si.pg.edit': 'Modifier', 'si.pg.http': "Cette adresse n'est pas sécurisée (http) : la plupart de ces accès ne lui sont jamais ouverts.",
  'si.setTitle': 'Autorisations des sites', 'si.setSub': 'Caméra, micro, position et les autres choix que vous avez faits pour chaque site.', 'si.setOpen': 'Ouvrir',
  'toast.si-err': 'Le moteur du navigateur a refusé ce changement', 'toast.si-cleared': 'Cookies et données de ce site supprimés', 'toast.si-reset': 'Autorisations réinitialisées',
});

const SI_I = {
  cam: '<rect x="1.5" y="4" width="9" height="8" rx="2"/><path d="m10.5 7.2 4-2.2v6l-4-2.2"/>',
  mic: '<rect x="6" y="1.8" width="4" height="7.4" rx="2"/><path d="M3.5 7.5a4.5 4.5 0 0 0 9 0M8 12v2.2"/>',
  geo: '<path d="M8 14.2S3.2 9.8 3.2 6.6a4.8 4.8 0 0 1 9.6 0c0 3.2-4.8 7.6-4.8 7.6z"/><circle cx="8" cy="6.6" r="1.7"/>',
  notif: '<path d="M4 11.2V7a4 4 0 0 1 8 0v4.2l1 1H3z"/><path d="M6.7 14h2.6"/>',
  sensors: '<rect x="5" y="2" width="6" height="12" rx="1.5"/><path d="M2.5 6v4M13.5 6v4"/>',
  clip: '<rect x="3.5" y="3" width="9" height="11" rx="1.8"/><path d="M6 3V1.8h4V3M6 8h4M6 10.8h3"/>',
  multidl: '<path d="M6 2v7M3.2 6.4 6 9.2l2.8-2.8M11 5v5M9.8 9 11 10.2 12.6 8.6M3 13.2h10"/>',
  files: '<path d="M4 2h5l3 3v9H4z"/><path d="M9 2v3h3M6.2 11l.3-1.6L9 6.9l1.2 1.2-2.5 2.5z"/>',
  autoplay: '<circle cx="8" cy="8" r="6"/><path d="m6.7 5.6 3.8 2.4-3.8 2.4z"/>',
  fonts: '<path d="M3 13 7 3h2l4 10M4.6 9.4h6.8"/>',
  midi: '<rect x="2" y="3.5" width="12" height="9" rx="1.8"/><path d="M6 3.5v5M10 3.5v5M6 12.5v-1.6M10 12.5v-1.6"/>',
  windows: '<rect x="1.8" y="3" width="8" height="7" rx="1.4"/><rect x="7" y="7.5" width="7.2" height="6" rx="1.4"/>',
  lock: '<rect x="3.5" y="7" width="9" height="6.5" rx="1.5"/><path d="M5.5 7V5a2.5 2.5 0 0 1 5 0v2"/>',
  warn: '<path d="M8 2.2 14.6 13.6H1.4z"/><path d="M8 6.6v3.2M8 11.8v.1"/>',
  pc: '<rect x="2" y="3" width="12" height="8" rx="1.5"/><path d="M6 14h4M8 11v3"/>',
  info: '<circle cx="8" cy="8" r="6"/><path d="M8 7.4v3.8M8 4.9v.1"/>',
  back: '<path d="M10 3 5 8l5 5"/>', fwd: '<path d="m6 3 5 5-5 5"/>', reset: '<path d="M3 8a5 5 0 1 0 1.5-3.6M3 2.5v3h3"/>',
};
const siI = (k) => svg(SI_I[k] || SI_I.info);
// état du panneau : d = ce que Plume sait du site affiché ; changed = un choix a été fait, la page doit être rechargée
const SI = { open: false, id: 0, o: '', u: '', v: 'main', d: {}, changed: false, del: false, kb: false };
// page plume://sites : profil de l'onglet `id`, site `o` ('' = liste)
const SITEP = { id: 0, o: '', d: {}, all: null, del: false, go: false, ch: new Set() };

/* ---------- Icône ---------- */
// libellé d'un choix : le moteur ne pose pas de question pour tout (capteurs, lecture automatique)
const siSt = (k, st) => t('si.st.' + (st === 'ask' && !siteAsks(k) ? 'def' : st));
const siteNow = () => siteKind(act().u, SI.id === act().id && SI.u === act().u ? SI.d.sec : null, act().bc);
function renderSiteBtn() {
  const b = $('siteBtn'), k = siteNow(), bad = k === 'http' || k === 'cert';
  b.classList.toggle('hide', !k);
  b.classList.toggle('bad', bad);
  b.classList.toggle('mixed', k === 'mixed');
  b.querySelector('.nsec').textContent = bad ? t('si.insec') : '';
  const l = t(bad ? 't.siteBad' : 't.site');
  if (b.title !== l) { b.title = l; b.setAttribute('aria-label', l); }
  b.setAttribute('aria-expanded', SI.open);
}
// site affiché changé (autre onglet, autre adresse) : le panneau se ferme, ses choix ne valent que pour ce site
FX.bar.push((x) => {
  if (!SI.open && x.l && x.id === SI.id) SI.d = {}; // page rechargée : l'état de sécurité lu avant ne vaut plus
  if (SI.open && x.id === SI.id) SI.u = x.u; // même site, autre page
  if (SI.open && (mode !== 'pop' || POP.html !== sitePop || act().id !== SI.id || siteOrigin(act().u) !== SI.o || !siteNow())) {
    const mine = mode === 'pop' && POP.html === sitePop;
    siteClosed();
    if (mine) setMode(null);
  }
  renderSiteBtn();
});

/* ---------- Ouverture, fermeture ---------- */
window.siteToggle = (e) => {
  if (SI.open && mode === 'pop' && POP.html === sitePop) return siteClose(!e || !e.detail);
  if (!siteNow()) return;
  Object.assign(SI, { open: true, id: act().id, o: siteOrigin(act().u), u: act().u, v: 'main', d: {}, changed: false, del: false, kb: !!e && e.detail === 0 });
  if (SI.o) send('si-open', { id: SI.id });
  openPop(sitePop, { at: siteAt, cls: 'site', label: t('t.site') });
  renderSiteBtn();
  setTimeout(() => siteFocus(SI.kb), 40);
};
// clavier : premier élément ; souris : la carte (Échap et Tab marchent, sans anneau de focus)
function siteFocus(first) {
  const c = document.querySelector('#ov .card.site'); if (!c) return;
  c.tabIndex = -1;
  ((first && c.querySelector('.sibody button:not(:disabled)')) || c).focus();
}
function siteClosed() {
  if (!SI.open) return;
  SI.open = false;
  send('si-close', { id: SI.id, bar: SI.changed });
  SI.changed = false;
  renderSiteBtn();
}
function siteClose(toIcon) {
  siteClosed();
  setMode(null, !toIcon);
  if (toIcon) $('siteBtn').focus();
}
const siSetMode0 = setMode;
setMode = function (m, f) {
  if (SI.open && mode === 'pop' && POP.html === sitePop && m !== 'pop') siteClosed();
  return siSetMode0(m, f);
};
const siOpenPop0 = window.openPop;
window.openPop = (h, o) => { if (h !== sitePop) siteClosed(); return siOpenPop0(h, o); };
// sous l'icône, dans les bords de la fenêtre (onglets verticaux, fenêtre étroite)
const siteAt = () => {
  const b = $('siteBtn'), r = (b.offsetWidth ? b : $('omni')).getBoundingClientRect(), o = $('omni').getBoundingClientRect();
  const ov = $('ov').getBoundingClientRect();
  const a = siteAnchor(r.left, o.bottom, ov.left, ov.top, ov.width);
  return `left:${a.left}px;top:${a.top}px;width:${a.width}px;max-height:calc(100% - ${a.top + 10}px)`;
};
addEventListener('resize', () => { if (SI.open) renderPanel(); });
// le panneau est redessiné : le focus clavier et le défilement restent où ils étaient
const siHook0 = window.panelHook;
window.panelHook = (under) => {
  if (!(SI.open && mode === 'pop' && POP.html === sitePop)) return siHook0(under);
  const a = document.activeElement, c = a && a.closest && a.closest('#ov .card.site');
  const key = c && a !== c ? [a.dataset.f, a.dataset.k || ''] : null, top = c ? c.scrollTop : 0;
  const r = siHook0(under);
  const n = document.querySelector('#ov .card.site');
  if (n && c && n !== c) {
    n.tabIndex = -1; n.scrollTop = top;
    const same = key && [...n.querySelectorAll('[data-f]')].find((x) => x.dataset.f === key[0] && (x.dataset.k || '') === key[1] && !x.disabled);
    // l'élément a disparu (« Bloquer » après un choix) : l'interrupteur de la même ligne, sinon le panneau
    const near = key && key[1] && [...n.querySelectorAll('.sw[data-k]')].find((x) => x.dataset.k === key[1]);
    (same || near || n).focus({ preventScroll: true });
  }
  return r;
};
document.addEventListener('keydown', (e) => {
  if (!SI.open || mode !== 'pop' || POP.html !== sitePop) return;
  if (e.key === 'Escape') { e.preventDefault(); e.stopImmediatePropagation(); return siteClose(SI.kb); }
  if (e.key !== 'Tab') return;
  const c = document.querySelector('#ov .card.site'); if (!c) return;
  const l = [...c.querySelectorAll('button:not(:disabled)')], i = l.indexOf(document.activeElement);
  if (!l.length) return;
  e.preventDefault();
  l[siteTab(i, l.length, e.shiftKey)].focus();
}, true);

/* ---------- Données venues de Rust ---------- */
window.siData = (v) => {
  if (v.all) { if (v.id === SITEP.id) { SITEP.all = v.all; siteDraw(); } return; }
  if (SI.open && v.id === SI.id && v.o === SI.o) {
    Object.assign(SI.d, v);
    if (mode === 'pop' && POP.html === sitePop) renderPanel();
    if (v.sec) renderSiteBtn();
  }
  if (v.id === SITEP.id && v.o === SITEP.o) { Object.assign(SITEP.d, v); siteDraw(); }
};
const siNote = (id) => {
  const x = S.tabs.find((y) => y.id === id), c = x && x.c && contOf(x.c);
  return x && x.p ? `<p class="small2">${t('si.priv')}</p>` : c ? `<p class="small2">${t('si.cont', { c: esc(c.name) })}</p>` : '';
};
const siCk = (n) => (n === 0 ? t('si.ck0') : n === 1 ? t('si.ck1') : t('si.ckn', { n: fmtNum(n) }));
function siDataSum(d) {
  if (d.cookies === undefined && d.bytes === undefined) return t('si.wait');
  if (!d.cookies && !d.bytes) return d.cookies === 0 ? t('si.none') : '';
  return [d.cookies != null ? siCk(d.cookies) : '', d.bytes ? siteBytes(d.bytes, LANG) : ''].filter(Boolean).join(' · ');
}

/* ---------- Panneau ---------- */
const siHead = (title, back) => `<div class="sihd">${back ? `<button class="icb" data-f="si-v" data-v="main" data-k="back" aria-label="${esc(t('si.back'))}" title="${esc(t('si.back'))}">${siI('back')}</button>` : ''}<b>${esc(title)}</b><button class="icb" data-f="si-x" aria-label="${esc(t('si.closeP'))}" title="${esc(t('b.close'))}">${I.x}</button></div>`;
const siRow = (ic, f, k, label, sub, cls) => `<button class="sirow${cls ? ' ' + cls : ''}" data-f="${f}"${k ? ` data-v="${k}" data-k="${k}"` : ''}><span class="pri">${siI(ic)}</span><span class="tt"><b>${label}</b>${sub ? `<span>${sub}</span>` : ''}</span>${f === 'si-page' ? I.newtab : siI('fwd')}</button>`;
const siLine = (l, v, cls) => v === '' || v == null ? '' : `<div class="sikv${cls ? ' ' + cls : ''}"><span>${l}</span><b>${esc(v)}</b></div>`;
const siDate = (s) => { const d = new Date(s * 1000); return isNaN(d) || !s ? '' : d.toLocaleDateString(LANG, { year: 'numeric', month: 'long', day: 'numeric' }); };

function siPerm(r) {
  const name = t('si.p.' + r.k), sub = r.off ? t('si.st.off') : siSt(r.k, r.st);
  return `<div class="siperm${r.off ? ' off' : ''} ${r.st}"><span class="pri">${siI(r.k)}</span><span class="tt"><b>${name}</b><span>${sub}</span></span>`
    + (r.off ? '' : (r.st === 'ask' ? `<button class="mini" data-f="si-block" data-k="${r.k}" aria-label="${esc(t('si.blockL', { p: name }))}">${t('si.block')}</button>` : '')
      + `<button class="sw" role="switch" aria-checked="${r.st === 'allow'}" data-f="si-sw" data-k="${r.k}" aria-label="${esc(name + ', ' + sub)}"></button>`) + '</div>';
}
function sitePop() {
  const x = act(), k = siteNow() || 'internal', d = SI.d, h = siteName(x.u) || x.t || x.u;
  // fichier, article enregistré, extension, page intégrée : une explication, rien à régler
  if (!SI.o) return `<div class="sibody">${siHead(h)}<div class="siexp"><span class="pri">${siI(k === 'file' || k === 'saved' ? 'pc' : 'info')}</span><div><b>${t('si.x.' + k)}</b><p>${t('si.x.' + k + '.d')}</p></div></div>${k === 'file' ? `<p class="siurl">${esc(decodeU(x.u))}</p>` : ''}</div>`;
  if (SI.v === 'conn') return `<div class="sibody">${siConn(k, d, h)}</div>`;
  if (SI.v === 'data') return `<div class="sibody">${siData2(d, h)}</div>`;
  if (SI.v === 'about') return `<div class="sibody">${siAbout(x, d, h)}</div>`;
  const good = k === 'secure', rows = d.perms ? siteRows(d.perms, d.asked || [], siteSafe(x.u)) : null;
  let p = `<p class="small2">${t('si.wait')}</p>`;
  if (rows) p = rows.map(siPerm).join('') + `<button class="pill sireset" data-f="si-reset"${Object.keys(d.perms).length || (d.asked || []).length ? '' : ' disabled'}>${t('si.reset')}</button>`;
  else if (d.perms === null) p = `<p class="small2">${t('si.noPerm')}</p>`;
  return `<div class="sibody">${siHead(h)}`
    + siRow(good ? 'lock' : k === 'local' ? 'pc' : k === 'noload' ? 'info' : 'warn', 'si-v', 'conn', t('si.c.' + k), '', good ? 'ok' : k === 'cert' || k === 'http' ? 'bad' : k === 'mixed' ? 'warn' : '')
    + `<div class="hr"></div>${p}`
    + (SI.changed ? `<div class="sireload" role="status"><span>${t('si.reload')}</span><button class="pill pri" data-f="si-reload">${t('b.reloadPage')}</button></div>` : '')
    + '<div class="hr"></div>' + siRowC(d) + siRow('reset2', 'si-page', '', t('si.set')) + siRow('info', 'si-v', 'about', t('si.about')) + siNote(SI.id) + '</div>';
}
const siRowC = (d) => `<button class="sirow" data-f="si-v" data-v="data" data-k="data"><span class="pri">${pvIcon('cookie')}</span><span class="tt"><b>${t('si.data')}</b><span>${siDataSum(d)}</span></span>${siI('fwd')}</button>`;
SI_I.reset2 = '<circle cx="8" cy="8" r="2.2"/><path d="M8 1.5v2M8 12.5v2M1.5 8h2M12.5 8h2M3.4 3.4l1.4 1.4M11.2 11.2l1.4 1.4M3.4 12.6l1.4-1.4M11.2 4.8l1.4-1.4"/>';
const decodeU = (u) => { try { return decodeURI(u); } catch { return u; } };

function siConn(k, d, h) {
  const s = d.sec || {}, good = k === 'secure';
  let c = '';
  if (/^https:/.test(act().u)) {
    if (s.subject || s.issuer || s.error) {
      c = siLine(t('si.err'), s.error, 'bad') + siLine(t('si.cert.to'), s.subject) + siLine(t('si.cert.by'), s.issuer) + siLine(t('si.cert.from'), siDate(s.from)) + siLine(t('si.cert.until'), siDate(s.to))
        + siLine(t('si.proto'), [s.protocol, s.kx, s.cipher].filter(Boolean).join(' · '));
    } else c = `<p class="small2">${t(d.sec ? 'si.noCert' : 'si.wait')}</p>`;
    c = `<div class="hr"></div><div class="ghd sigh">${t('si.cert')}</div>${c}` + (s.weak ? `<p class="small2 siw">${t('si.weak')}</p>` : '') + (s.obsolete ? `<p class="small2 siw">${t('si.old')}</p>` : '');
  }
  return siHead(h, true) + `<div class="siexp ${good ? 'ok' : k === 'cert' || k === 'http' ? 'bad' : k === 'mixed' ? 'warn' : ''}"><span class="pri">${siI(good ? 'lock' : k === 'local' ? 'pc' : k === 'noload' ? 'info' : 'warn')}</span><div><b>${t('si.c.' + k)}</b><p>${t('si.c.' + k + '.d')}</p></div></div>${c}`;
}
function siNames(d) {
  const l = d.names || [];
  if (!l.length) return '';
  const more = d.cookies - Math.min(l.length, 30);
  return `<div class="hr"></div><div class="ghd sigh">${t('si.names')}</div><ul class="prl silist">${l.slice(0, 30).map(([n, dm]) => `<li><span>${esc(n || '—')}</span><small>${esc(dm)}</small></li>`).join('')}${more > 0 ? `<li class="more">${t('si.more', { n: fmtNum(more) })}</li>` : ''}</ul>`;
}
const siAskDel = (d, o) => {
  const h = siteName(o), sh = siteShared(d.names || [], h);
  return `<div class="sidel" role="alertdialog" aria-label="${esc(t('si.delQ', { h }))}"><b>${esc(t('si.delQ', { h }))}</b><p>${t('si.delD')}${sh.length ? ' ' + esc(t('si.delShared', { d: sh.join(', ') })) : ''}</p>`;
};
function siData2(d, h) {
  const any = d.cookies || d.bytes;
  let b = `<div class="siexp"><span class="pri">${pvIcon('cookie')}</span><div><b>${t('si.data')}</b><p>${siDataSum(d)}</p></div></div>`;
  if (SI.del) b += siAskDel(d, SI.o) + `<div class="acts"><button class="pill" data-f="si-del-no">${t('b.cancel')}</button><button class="pill red" data-f="si-del-yes">${t('si.delYes')}</button></div></div>`;
  else b += `<button class="pill red siwide" data-f="si-del"${any ? '' : ' disabled'}>${t('si.del')}</button>`;
  if (SI.changed) b += `<div class="sireload" role="status"><span>${t('si.reload')}</span><button class="pill pri" data-f="si-reload">${t('b.reloadPage')}</button></div>`;
  return siHead(h, true) + b + siNames(d) + siNote(SI.id);
}
function siAbout(x, d, h) {
  const a = d.about || {}, s = d.seen || {};
  const seen = !d.seen ? t('si.wait') : s.priv ? t('si.a.seenP') : !s.page ? t('si.a.seen0') : t('si.a.seenN', { n: fmtNum(s.page), m: fmtNum(s.site) });
  return siHead(h, true) + `<div class="siexp"><span class="pri">${siI('info')}</span><div><b>${t('si.about')}</b><p>${t('si.a.note')}</p></div></div>`
    + siLine(t('si.a.title'), x.t) + `<div class="sikv col"><span>${t('si.a.addr')}</span><b class="siurl">${esc(x.u)}</b></div>` + siLine(t('si.a.seen'), seen)
    + siLine(t('si.a.mod'), a.mod ? new Date(a.mod).toLocaleString(LANG, { dateStyle: 'long', timeStyle: 'short' }) : '') + siLine(t('si.a.lang'), a.lang)
    + siLine(t('si.a.type'), [a.type, a.cs].filter(Boolean).join(' · '))
    + (C().ab ? siLine(t('si.a.blocked'), fmtNum(S.blocked || 0)) : '')
    + (C().privReport ? `<button class="pill siwide" data-f="si-priv">${t('si.a.priv')}</button>` : '');
}

/* ---------- Clics du panneau ---------- */
const siGo = (v) => { SI.v = v; SI.del = false; renderPanel(); const c = document.querySelector('#ov .card.site'); if (c) c.scrollTop = 0; };
FX.click['si-x'] = (el, e) => siteClose(SI.kb || e.detail === 0);
FX.click['si-v'] = (el, e) => {
  const v = el.dataset.v, from = SI.v;
  if (v === 'about' && !SI.d.about) send('si-about', { id: SI.id });
  siGo(v);
  // au clavier : le bouton Retour, puis au retour la ligne d'où l'on vient
  const n = document.querySelector('#ov .card.site'), b = n && n.querySelector(v === 'main' ? `[data-k="${from}"]` : '[data-k=back]');
  if (b && e.detail === 0) b.focus(); else siteFocus(false);
};
const siPut = (k, v) => { SI.changed = true; send('si-set', { id: SI.id, o: SI.o, k, v }); };
FX.click['si-sw'] = (el) => siPut(el.dataset.k, el.getAttribute('aria-checked') === 'true' ? 'deny' : 'allow');
FX.click['si-block'] = (el) => siPut(el.dataset.k, 'deny');
FX.click['si-reset'] = () => { if (Object.keys(SI.d.perms || {}).length) SI.changed = true; send('si-reset', { id: SI.id, o: SI.o }); };
FX.click['si-reload'] = () => { SI.changed = false; send('si-reload', { id: SI.id }); siteClose(false); };
FX.click['si-del'] = () => { SI.del = true; renderPanel(); document.querySelector('#ov .card.site [data-f=si-del-no]')?.focus(); };
FX.click['si-del-no'] = () => { SI.del = false; renderPanel(); document.querySelector('#ov .card.site [data-f=si-del]')?.focus(); };
FX.click['si-del-yes'] = () => { SI.del = false; SI.changed = true; send('si-clear', { id: SI.id, o: SI.o }); renderPanel(); };
FX.click['si-priv'] = () => { if (window.openPriv) openPriv(); };
FX.click['si-page'] = () => { Object.assign(SITEP, { id: SI.id, o: SI.o, d: {}, all: null, del: false, go: true }); openPage('sites'); };

/* ---------- plume://sites : les choix d'un site, et tous les sites qui en ont ---------- */
const siteDraw = () => { if (mode === 'pg' && PG.name === 'sites') renderPage(); };
const siteAsk = () => { SITEP.d = {}; send(SITEP.o ? 'si-site' : 'si-all', { id: SITEP.id, o: SITEP.o }); };
FX.pages.sites = {
  title: () => t('si.pg.title'), search: true,
  open: () => {
    // ouverte depuis les réglages : le profil de l'onglet actif, et la liste
    if (!SITEP.go && siteOrigin(act().u)) Object.assign(SITEP, { id: act().id, o: '', all: null, del: false });
    else if (!SITEP.go && !S.tabs.some((x) => x.id === SITEP.id)) Object.assign(SITEP, { id: act().id || 0, o: '', all: null, del: false });
    SITEP.go = false;
    if (mode !== 'pg' || PG.name !== 'sites' || !SITEP.all) siteAsk();
  },
  close: () => {
    // choix changés ici pour la page encore ouverte : elle doit être rechargée
    const x = S.tabs.find((y) => y.id === SITEP.id);
    if (x && SITEP.ch.has(siteOrigin(x.u))) send('si-close', { id: x.id, bar: true });
    Object.assign(SITEP, { o: '', del: false, all: null }); SITEP.ch.clear();
  },
  body: (q) => `<p class="lead">${t('si.pg.lead')}</p>${siNote(SITEP.id)}` + (SITEP.o && !q ? siteOne() : '') + siteList(q),
};
function siteOne() {
  const d = SITEP.d, o = SITEP.o, h = hostP(o + '/'), name = siteName(o), safe = siteSafe(o);
  const sel = (k) => {
    const v = (d.perms || {})[k] || 'ask';
    return `<div class="opt"><span class="pri">${siI(k)}</span><div class="lbl"><b id="sg-${k}">${t('si.p.' + k)}</b></div><select class="sel2 ${v}" data-spk="${k}" aria-labelledby="sg-${k}">${['ask', 'allow', 'deny'].map((s) => `<option value="${s}"${s === v ? ' selected' : ''}>${siSt(k, s)}</option>`).join('')}</select></div>`;
  };
  const has = (k) => (C()[k] || []).includes(h);
  const rule = (k, label, on2, sub, dis) => `<div class="opt"><div class="lbl"><b>${label}</b>${sub ? `<span>${sub}</span>` : ''}</div>${sw2(on2, `data-f="sg-rule" data-k="${k}"${dis ? ' disabled' : ''}`, label)}</div>`;
  return `<div class="sphd"><button class="mini" data-f="sg-all">${siI('back')}${t('si.pg.all')}</button><h3>${esc(name)}</h3><span class="spo">${esc(o)}</span></div>`
    + (safe ? '' : `<p class="small2 siw">${t('si.pg.http')}</p>`)
    + `<div class="ghd">${t('si.perms')}</div><div class="group spsel">${d.perms ? SITE_KINDS.map(sel).join('') : `<p class="small2" style="padding:8px">${t(d.perms === null ? 'si.noPerm' : 'si.wait')}</p>`}`
    + `<div class="opt"><div class="lbl"></div><button class="pill" data-f="sg-reset" data-o="${esc(o)}"${d.perms && Object.keys(d.perms).length ? '' : ' disabled'}>${t('si.reset')}</button></div></div>`
    + `<div class="ghd">${t('si.data')}</div><div class="group"><div class="opt"><div class="lbl"><b>${siDataSum(d)}</b></div>`
    + (SITEP.del ? '' : `<button class="pill red" data-f="sg-del"${d.cookies || d.bytes ? '' : ' disabled'}>${t('si.del')}</button>`) + '</div>'
    + (SITEP.del ? `<div class="opt col">${siAskDel(d, o)}<div class="acts"><button class="pill" data-f="sg-del-no">${t('b.cancel')}</button><button class="pill red" data-f="sg-del-yes">${t('si.delYes')}</button></div></div></div>` : '') + '</div>'
    + `<div class="ghd">${t('si.pg.rules')}</div><div class="group">${rule('allow', t('si.pg.ab'), C().ab && !has('allow'), C().ab ? '' : t('si.pg.abOff'), !C().ab)}${rule('never', t('si.pg.pw'), !has('never'))}`
    + (C().sleepWl ? rule('sleepList', t('si.pg.sleep'), has('sleepList')) : '') + '</div>';
}
function siteList(q) {
  if (!SITEP.all) return SITEP.o && !q ? '' : `<p class="small2">${t('si.wait')}</p>`;
  const l = siteGroups(SITEP.all).filter((x) => (!q || x.o.toLowerCase().includes(q)) && (q || x.o !== SITEP.o));
  if (!l.length) return SITEP.o && !q ? '' : `<p class="hint">${t(q ? 'si.pg.noHit' : 'si.pg.none')}</p>`;
  return `<div class="ghd">${t('si.pg.list')}</div><div class="group">${l.map((x) => `<div class="opt sprow"><div class="lbl"><b>${esc(siteName(x.o))}${x.o.startsWith('http:') ? ' <small>http</small>' : ''}</b><span>${t('si.pg.sum', { a: x.allow.length, d: x.deny.length })}</span></div>`
    + `<span class="spics">${x.allow.map((k) => `<i class="ok" title="${esc(t('si.p.' + k) + ' : ' + t('si.st.allow'))}">${siI(k)}</i>`).join('')}${x.deny.map((k) => `<i class="bad" title="${esc(t('si.p.' + k) + ' : ' + t('si.st.deny'))}">${siI(k)}</i>`).join('')}</span>`
    + `<button class="mini" data-f="sg-open" data-o="${esc(x.o)}">${t('si.pg.edit')}</button><button class="icb" data-f="sg-reset" data-o="${esc(x.o)}" aria-label="${esc(t('si.reset') + ' : ' + siteName(x.o))}" title="${esc(t('si.reset'))}">${I.trash}</button></div>`).join('')}</div>`;
}
FX.click['sg-all'] = () => { SITEP.o = ''; SITEP.del = false; siteAsk(); siteDraw(); };
FX.click['sg-open'] = (el) => { SITEP.o = el.dataset.o; SITEP.del = false; const s = document.querySelector('.page .pgq'); if (s) s.value = ''; siteAsk(); siteDraw(); const p = document.querySelector('#ov .page'); if (p) p.scrollTop = 0; };
FX.click['sg-reset'] = (el) => { SITEP.ch.add(el.dataset.o); send('si-reset', { id: SITEP.id, o: el.dataset.o }); toast('si-reset'); };
FX.click['sg-del'] = () => { SITEP.del = true; siteDraw(); };
FX.click['sg-del-no'] = () => { SITEP.del = false; siteDraw(); };
FX.click['sg-del-yes'] = () => { SITEP.del = false; SITEP.ch.add(SITEP.o); send('si-clear', { id: SITEP.id, o: SITEP.o }); siteDraw(); };
FX.click['sg-rule'] = (el) => {
  const k = el.dataset.k, h = hostP(SITEP.o + '/'), l = C()[k] || [];
  send('set', { k, v: l.includes(h) ? l.filter((x) => x !== h) : [...l, h] });
};
document.addEventListener('change', (e) => {
  const k = e.target.dataset && e.target.dataset.spk;
  if (!k) return;
  SITEP.ch.add(SITEP.o);
  send('si-set', { id: SITEP.id, o: SITEP.o, k, v: e.target.value });
});
