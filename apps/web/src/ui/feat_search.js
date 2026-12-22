/* ===== Moteur de recherche (2.0) : moteurs ajoutés, moteur personnalisé (Réglages › Général), recherche d'un site,
   choix au premier démarrage, recherche depuis la palette. Les adresses sont faites par search.rs. ===== */
Object.assign(TXT.en, {
  'se.startpage': 'Startpage', 'se.mojeek': 'Mojeek', 'se.plume': 'Plume (results by DuckDuckGo)', 'se.custom': 'Custom…',
  'se.plumeSub': "DuckDuckGo's results and ads, shown in Plume's colours.",
  'se.customSub': 'Your own search engine: any site that puts your search words in its address.',
  'se.name': 'Name', 'se.namePh': 'My search', 'se.url': 'Address', 'se.save': 'Save',
  'se.hint': 'Search for something on the site, copy the address of the results page and put %s in place of your search words.',
  'se.err.empty': 'Type the address of the results page.',
  'se.err.long': 'This address is too long.',
  'se.err.space': 'The address must not contain spaces.',
  'se.err.scheme': 'The address must start with https:// or http://.',
  'se.err.none': 'Put %s where your search words go, for example https://example.com/search?q=%s',
  'se.err.twice': 'Use %s only once.',
  'se.err.cred': 'The address must not contain a user name or a password.',
  'se.err.host': '%s must come after the site name, not inside it.',
  'toast.se-saved': 'Search engine saved', 'toast.se-none': 'Plume found no search box it can add on this page.',
  'se.add': "Add this site's search", 'pl.web': 'Web', 'pl.searchFor': 'Search {e} for “{q}”',
  'onb.seT': 'Your search engine', 'onb.seSub': 'Used by the address bar. You can change it at any time in Settings.',
  'onb.seMore': 'More engines, and your own, in Settings › General.',
  'onb.se.google': 'The most complete results. Google keeps your searches and uses them for ads.',
  'onb.se.ddg': 'Private: does not keep your searches. Results mostly from Bing.',
  'onb.se.plume': "DuckDuckGo's results and ads, in Plume's colours.",
  'onb.se.brave': 'Private, with its own independent index.',
  'onb.se.qwant': 'French and private. Results partly from Bing.',
  'onb.se.startpage': "Google's results, without tracking.",
});
Object.assign(TXT.fr, {
  'se.startpage': 'Startpage', 'se.mojeek': 'Mojeek', 'se.plume': 'Plume (résultats DuckDuckGo)', 'se.custom': 'Personnalisé…',
  'se.plumeSub': 'Les résultats et les publicités de DuckDuckGo, aux couleurs de Plume.',
  'se.customSub': 'Votre propre moteur : tout site qui met les mots cherchés dans son adresse.',
  'se.name': 'Nom', 'se.namePh': 'Ma recherche', 'se.url': 'Adresse', 'se.save': 'Enregistrer',
  'se.hint': "Cherchez quelque chose sur le site, copiez l'adresse de la page de résultats et mettez %s à la place des mots cherchés.",
  'se.err.empty': "Saisissez l'adresse de la page de résultats.",
  'se.err.long': 'Cette adresse est trop longue.',
  'se.err.space': "L'adresse ne doit pas contenir d'espace.",
  'se.err.scheme': "L'adresse doit commencer par https:// ou http://.",
  'se.err.none': 'Mettez %s à la place des mots cherchés, par exemple https://example.com/search?q=%s',
  'se.err.twice': "N'utilisez %s qu'une seule fois.",
  'se.err.cred': "L'adresse ne doit contenir ni nom d'utilisateur ni mot de passe.",
  'se.err.host': '%s doit venir après le nom du site, pas dedans.',
  'toast.se-saved': 'Moteur de recherche enregistré', 'toast.se-none': "Plume n'a trouvé sur cette page aucune recherche à ajouter.",
  'se.add': 'Ajouter la recherche de ce site', 'pl.web': 'Web', 'pl.searchFor': 'Rechercher « {q} » avec {e}',
  'onb.seT': 'Votre moteur de recherche', 'onb.seSub': "Utilisé par la barre d'adresse. Vous pourrez le changer à tout moment dans les réglages.",
  'onb.seMore': "D'autres moteurs, et le vôtre, dans Réglages › Général.",
  'onb.se.google': "Les résultats les plus complets. Google garde vos recherches et s'en sert pour la publicité.",
  'onb.se.ddg': 'Privé : ne garde pas vos recherches. Résultats surtout issus de Bing.',
  'onb.se.plume': 'Les résultats et les publicités de DuckDuckGo, aux couleurs de Plume.',
  'onb.se.brave': 'Privé, avec son propre index indépendant.',
  'onb.se.qwant': 'Français et privé. Résultats en partie issus de Bing.',
  'onb.se.startpage': 'Les résultats de Google, sans pistage.',
});

// moteurs ajoutés en 2.0 (adresses dans search.rs) ; « plume » : résultats DuckDuckGo, couleurs de Plume
Object.assign(ENGINES, { startpage: 'Startpage', mojeek: 'Mojeek', plume: 'DuckDuckGo' });
const SE_LIST = ['google', 'bing', 'ddg', 'brave', 'ecosia', 'qwant', 'startpage', 'mojeek', 'plume', 'custom'];
// choix proposé au premier démarrage (le premier de la liste n'est pas imposé : la carte cochée est le réglage actuel)
const SE_ONB = ['google', 'ddg', 'plume', 'brave', 'qwant', 'startpage'];
const seLabel = (k) => k === 'plume' || k === 'custom' ? t('se.' + k) : ENGINES[k];
// moteur réellement utilisé : un moteur personnalisé invalide retombe sur Google (comme search.rs)
const seCustomOk = () => C().search === 'custom' && !searchCheck(C().searchUrl);
window.engineName = () => {
  const k = C().search;
  if (k === 'custom') return seCustomOk() ? searchName(C().searchName, C().searchUrl) : 'Google';
  return ENGINES[k] || 'Google';
};

/* ---------- Réglages › Général ---------- */
const SRCH = { edit: false, name: '', url: '', err: '' };
window.searchRows = () => {
  const c = C(), custom = c.search === 'custom' || SRCH.edit;
  const cur = custom ? 'custom' : (SE_LIST.includes(c.search) ? c.search : 'google');
  const sub = cur === 'plume' ? t('se.plumeSub') : custom ? t('se.customSub') : '';
  let html = `<div class="opt"><div class="lbl"><b id="l-search">${t('g.search')}</b>${sub ? `<span>${esc(sub)}</span>` : ''}</div>`
    + `<select class="sel2" id="srchsel" aria-labelledby="l-search">${SE_LIST.map((k) => `<option value="${k}"${k === cur ? ' selected' : ''}>${esc(seLabel(k))}</option>`).join('')}</select></div>`;
  if (custom) {
    if (!SRCH.edit) { SRCH.name = c.searchName || ''; SRCH.url = c.searchUrl || ''; }
    html += `<form id="srchf" class="srchf">`
      + `<div class="opt"><div class="lbl"><b><label for="srchn">${t('se.name')}</label></b></div><input class="inp" id="srchn" maxlength="40" spellcheck="false" placeholder="${esc(t('se.namePh'))}" value="${esc(SRCH.name)}" style="width:260px"></div>`
      + `<div class="opt"><div class="lbl"><b><label for="srchu">${t('se.url')}</label></b><span>${esc(t('se.hint'))}</span></div><input class="inp" id="srchu" maxlength="${SEARCH_MAX}" spellcheck="false" autocomplete="off" placeholder="https://example.com/search?q=%s" value="${esc(SRCH.url)}" style="width:260px" aria-describedby="srche"${SRCH.err ? ' aria-invalid="true"' : ''}></div>`
      + `<div class="opt"><div class="lbl"><span id="srche" class="srche" role="alert">${SRCH.err ? esc(t('se.err.' + SRCH.err)) : ''}</span></div><button class="pill pri" type="submit">${t('se.save')}</button></div></form>`;
  }
  return html;
};
window.bindSearch = () => {
  const sel = $('srchsel'); if (!sel) return;
  sel.onchange = () => {
    const v = sel.value; SRCH.err = '';
    // l'état poussé ne redessine pas les réglages tant que le choix a le focus (settings.js) : on redessine ici
    const done = () => { renderSettings(); const n = $('srchsel'); if (n) n.focus(); };
    if (v === 'custom') {
      // une adresse déjà enregistrée et valide : on la reprend ; sinon le formulaire, sans changer de moteur
      if (!searchCheck(C().searchUrl)) { SRCH.edit = false; send('set', { k: 'search', v: 'custom' }); C().search = 'custom'; return done(); }
      Object.assign(SRCH, { edit: true, name: C().searchName || '', url: C().searchUrl || '' });
      return done();
    }
    SRCH.edit = false; send('set', { k: 'search', v }); C().search = v; done();
  };
  const n = $('srchn'), u = $('srchu'), f = $('srchf');
  if (!f) return;
  // tapé mais pas encore enregistré : gardé si la page est redessinée
  for (const el of [n, u]) el.oninput = () => { SRCH.edit = true; SRCH[el === n ? 'name' : 'url'] = el.value; };
  f.onsubmit = (e) => {
    e.preventDefault();
    const url = u.value.trim(), err = searchCheck(url);
    SRCH.err = err;
    if (err) { renderSettings(); return $('srchu') && $('srchu').focus(); }
    const name = searchName(n.value, url);
    SRCH.edit = false;
    send('set', { k: 'searchUrl', v: url }); send('set', { k: 'searchName', v: name }); send('set', { k: 'search', v: 'custom' });
    Object.assign(C(), { searchUrl: url, searchName: name, search: 'custom' });
    renderSettings();
    toast('se-saved');
  };
};

/* ---------- « Ajouter la recherche de ce site » (menu ⋯) : lue dans la page ouverte, sans requête ---------- */
const SE_WANT = { u: '', at: 0 };
FX.menu.push((x, web) => web ? row('se-add', t('se.add')) : '');
FX.act['se-add'] = () => { SE_WANT.u = act().u || ''; SE_WANT.at = Date.now(); send('site-search'); };
window.siteSearchFound = (found, pageUrl) => {
  // seulement en réponse à la demande qui vient d'être faite, pour la page demandée
  if (!SE_WANT.at || Date.now() - SE_WANT.at > 10000 || pageUrl !== SE_WANT.u) return;
  SE_WANT.at = 0;
  const tpl = searchFromSite(found && found.t, pageUrl);
  if (!tpl) return toast('se-none');
  Object.assign(SRCH, { edit: true, name: searchName('', pageUrl), url: tpl, err: '' });
  SET.sec = 'general'; SET.find = '';
  setMode('set');
};

/* ---------- Palette : « Rechercher … avec <moteur> » ---------- */
window.palSearch = (q) => ({ kind: 'act', label: t('pl.searchFor', { q, e: engine() }), kb: '', run: () => send('search', { q }) });

/* ---------- Premier démarrage : le moteur ---------- */
window.onbSearchHtml = () => {
  const cur = ONB.se2 || C().search || 'google';
  return `<h1>${t('onb.seT')}</h1><p class="l">${t('onb.seSub')}</p><div class="modes onbse" role="radiogroup" aria-label="${esc(t('onb.seT'))}">`
    + SE_ONB.map((k) => `<button class="mode" role="radio" aria-checked="${cur === k}" data-ose="${k}"><b>${esc(seLabel(k))}</b><span class="d">${t('onb.se.' + k)}</span></button>`).join('')
    + `</div><p class="small">${t('onb.seMore')}</p><div class="acts"><button class="pill" data-o="back">${t('b.back')}</button><button class="pill pri" data-o="next">${t('b.next')}</button></div>`;
};
$('onb').addEventListener('click', (e) => {
  const b = e.target.closest('[data-ose]'); if (!b) return;
  ONB.se2 = b.dataset.ose;
  if (ONB.se2 !== C().search) { send('set', { k: 'search', v: ONB.se2 }); C().search = ONB.se2; }
  renderOnb();
});
