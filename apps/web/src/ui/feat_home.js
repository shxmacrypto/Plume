/* ===== New tab page: one column shared by the greeting (with the clock and the weather), the search field and the sites.
   Favorites and frequent sites are changed in place: add, rename, reorder (mouse or Ctrl+arrows), remove with Undo, hide.
   Also the bubble of the star, which names or removes the favorite of the page. ===== */
Object.assign(TXT.en, {
  'tl.add': 'Add a site', 'tl.edit': 'Edit…', 'tl.editT': 'Edit favorite', 'tl.newTab': 'Open in a new tab', 'tl.left': 'Move left', 'tl.right': 'Move right',
  'tl.hide': "Don't show this site", 'tl.more': 'Options for {n}',
  'tl.bad': 'Type the address of a site, for example example.com.',
  'fv.edit': 'Favorite', 'b.undo': 'Undo',
  'toast.fv-del': '“{n}” removed from favorites', 'toast.fv-add': 'Added to favorites', 'toast.fq-hide': '{h} is hidden from frequent sites',
  'm.more': 'More tools', 'v.col': 'Narrow or widen the tab list', 'sg.list': 'Suggestions', 'dl.left': '{t} left', 'dl.rm': 'Remove from the list',
  'c.blue': 'Blue', 'c.purple': 'Purple', 'c.pink': 'Pink', 'c.red': 'Red', 'c.orange': 'Orange', 'c.yellow': 'Yellow', 'c.green': 'Green', 'c.teal': 'Turquoise', 'c.indigo': 'Indigo', 'c.gray': 'Gray',
  'bf.folder': 'Folder (optional)', 'bf.name': 'Folder name', 'bf.all': 'Open all ({n})', 'bf.rename': 'Rename…', 'bf.out': 'Take the favorites out',
  'bf.del': 'Remove the folder', 'toast.bf-del': 'Folder “{n}” removed', 'toast.bm-exported': '{n} favorites exported',
  'i.file': 'Favorites file', 'i.fileSub': 'An HTML file that every browser can read.', 'i.fileIn': 'Import a file…', 'i.fileOut': 'Export…',
  'k.freqHide': 'Hidden frequent sites', 'k.freqHide.d': 'These sites never show under “Frequently visited”.',
});
Object.assign(TXT.fr, {
  'tl.add': 'Ajouter un site', 'tl.edit': 'Modifier…', 'tl.editT': 'Modifier le favori', 'tl.newTab': 'Ouvrir dans un nouvel onglet', 'tl.left': 'Déplacer à gauche', 'tl.right': 'Déplacer à droite',
  'tl.hide': 'Ne plus afficher ce site', 'tl.more': 'Options de {n}',
  'tl.bad': "Tapez l'adresse d'un site, par exemple example.com.",
  'fv.edit': 'Favori', 'b.undo': 'Annuler',
  'toast.fv-del': '« {n} » retiré des favoris', 'toast.fv-add': 'Ajouté aux favoris', 'toast.fq-hide': "{h} n'apparaît plus dans les sites fréquents",
  'm.more': "Plus d'outils", 'v.col': "Réduire ou élargir la liste d'onglets", 'sg.list': 'Suggestions', 'dl.left': 'encore {t}', 'dl.rm': 'Retirer de la liste',
  'c.blue': 'Bleu', 'c.purple': 'Violet', 'c.pink': 'Rose', 'c.red': 'Rouge', 'c.orange': 'Orange', 'c.yellow': 'Jaune', 'c.green': 'Vert', 'c.teal': 'Turquoise', 'c.indigo': 'Indigo', 'c.gray': 'Gris',
  'bf.folder': 'Dossier (facultatif)', 'bf.name': 'Nom du dossier', 'bf.all': 'Tout ouvrir ({n})', 'bf.rename': 'Renommer…', 'bf.out': 'Sortir les favoris du dossier',
  'bf.del': 'Supprimer le dossier', 'toast.bf-del': 'Dossier « {n} » supprimé', 'toast.bm-exported': '{n} favoris exportés',
  'i.file': 'Fichier de favoris', 'i.fileSub': 'Un fichier HTML que tous les navigateurs savent lire.', 'i.fileIn': 'Importer un fichier…', 'i.fileOut': 'Exporter…',
  'k.freqHide': 'Sites fréquents masqués', 'k.freqHide.d': "Ces sites n'apparaissent jamais dans « Sites fréquents ».",
});

/* ---------- La page ---------- */
const HOME = { at: {}, freq: [], drag: null }; // at : tuile qui reçoit Tab dans chaque grille ; freq : sites affichés ; drag : site fréquent glissé
// largeur de la colonne et nombre de tuiles par ligne : les mêmes calculs que style.css (.hcol, .tiles)
function homeCols() {
  const w = innerWidth - (parseFloat(document.documentElement.style.getPropertyValue('--sw')) || 0);
  return Math.max(3, Math.floor((Math.min(Math.max(680, Math.min(innerWidth * 0.44, 960)), w - 64) + 10) / 94));
}
addEventListener('resize', () => { if (isBlank() && (!mode || mode === 'omni') && HOME.cols !== homeCols()) renderPanel(); });

const tileHtml = (grid, k, u, f, name, first) => {
  const tab = (HOME.at[grid] || first) === u ? 0 : -1;
  return `<div class="tile" role="listitem" draggable="true" data-${grid}="${k}" data-u="${esc(u)}"><button class="tgo" data-tk="${esc(u)}" tabindex="${tab}" title="${esc(name)}\n${esc(u)}">${icon(u, f, true)}<span class="tl">${esc(name)}</span></button>`
    + `<button class="tm" data-f="tl-menu" data-tk="${esc(u)}" tabindex="${tab}" aria-haspopup="menu" aria-label="${esc(t('tl.more', { n: name }))}">${I.dots}</button></div>`;
};
// a folder: `k` is its name with « folder: », the key an address has for the others
const foldKey = (d) => 'folder:' + d;
const foldHtml = ({ d, i, l }, first) => {
  const key = foldKey(d), tab = (HOME.at.bi || first) === key ? 0 : -1;
  const ic = l.slice(0, 4).map((k) => icon(S.bm[k].u, S.bm[k].f, true)).join('');
  return `<div class="tile" role="listitem" draggable="true" data-bi="${i}" data-fold="${esc(d)}" data-k="${esc(key)}"><button class="tgo" data-f="bf-open" data-tk="${esc(key)}" tabindex="${tab}" aria-haspopup="dialog" title="${esc(d)} (${l.length})"><span class="tfold" aria-hidden="true">${ic}</span><span class="tl">${esc(d)}</span></button>`
    + `<button class="tm" data-f="tl-menu" data-tk="${esc(key)}" tabindex="${tab}" aria-haspopup="menu" aria-label="${esc(t('tl.more', { n: d }))}">${I.dots}</button></div>`;
};
// les plus visités, un par site, sans ceux déjà en favori ni ceux qu'on a masqués
function homeFreqList(n) {
  const out = [], seen = new Set([...S.bm.filter(bmShow).map((b) => host(b.u)), ...(C().freqHide || [])]);
  for (const h of [...H].sort((a, b) => (b.c || 1) - (a.c || 1))) {
    const k = host(h.u);
    if (seen.has(k)) continue;
    seen.add(k); out.push(h);
    if (out.length >= n) break;
  }
  return out;
}
window.homeHtml = (o) => {
  const x = o.x, w = x.p ? [] : wList(), cols = HOME.cols = homeCols(), name = (C().name || '').trim();
  const title = x.p ? t('home.priv') : name ? esc(t('home.hi', { n: name })) : 'Plume';
  const side = w.filter((k) => k === 'clock' || k === 'weather').map((k) => W_RENDER[k]()).join('');
  const sub = x.p ? t('home.privNote') : w.includes('clock') ? `<span id="wcd">${esc(clockNow()[1])}</span>` : '';
  const head = `<header class="hhd">${logo('home')}<div class="hhi"><h1>${title}</h1>${sub ? `<p>${sub}</p>` : ''}</div>${side ? `<div class="hside">${side}</div>` : ''}</header>`;
  const fake = `<button class="fake" data-fake="1">${C().search === 'google' || !C().search ? I.g : I.search}<span${o.typing ? ' class="typed"' : ''}>${esc(o.typing ? typed : t('q.ph', { e: engine() }))}</span><kbd>Ctrl L</kbd></button>`;
  const fav = bmUnits(), key = (x) => x.d ? foldKey(x.d) : S.bm[x.i].u, first = fav.length ? key(fav[0]) : '';
  if (fav.length && !fav.some((x) => key(x) === HOME.at.bi)) HOME.at.bi = first;
  const favs = `<section aria-label="${esc(t('home.fav'))}"><h2>${t('home.fav')}</h2>`
    + (fav.length ? '' : `<p class="hint">${t('home.favHint')}</p>`)
    + `<div class="tiles favgrid" role="list">${fav.map((x) => { const b = S.bm[x.i]; return x.d ? foldHtml(x, first) : tileHtml('bi', x.i, b.u, b.f, b.t || host(b.u), first); }).join('')}`
    + `<div class="tile add" role="listitem"><button class="tgo" data-f="tl-add"><span class="tplus">${svg('<path d="M8 3v10M3 8h10"/>')}</span><span class="tl">${t('tl.add')}</span></button></div></div></section>`;
  HOME.freq = w.includes('freq') ? homeFreqList(cols) : [];
  if (HOME.freq.length && !HOME.freq.some((h) => h.u === HOME.at.fq)) HOME.at.fq = HOME.freq[0].u;
  const freq = HOME.freq.length ? `<section aria-label="${esc(t('home.freq'))}"><h2>${t('home.freq')}</h2><div class="tiles" role="list">${HOME.freq.map((h, i) => tileHtml('fq', i, h.u, h.f, h.t || host(h.u), HOME.freq[0].u)).join('')}</div></section>` : '';
  // la liste de tâches suit sa place dans les réglages : avant ou après les sites fréquents
  const todo = w.includes('todo') ? W_RENDER.todo() : '', late = todo && w.includes('freq') && w.indexOf('todo') > w.indexOf('freq');
  const extra = FX.home.map((f) => f(x) || '').join('');
  return `<div class="start${o.wasSeen ? ' seen' : ''}${o.typing ? ' typing' : ''}${x.p ? ' priv' : ''}"><div class="hcol">${head}${fake}${late ? '' : todo}${favs}${freq}${late ? todo : ''}${extra}</div>${ntpCredit()}</div>`;
};

/* ---------- Clavier dans les tuiles : un arrêt de Tab par grille, flèches, Ctrl+flèches déplacent, F2 modifie, Suppr retire ---------- */
const tileKey = (x) => x.dataset.u || x.dataset.k || '';
const tileOf = (el) => { const x = el && el.closest && el.closest('.tile'); return x && tileKey(x) ? x : null; };
const tileGrid = (x) => (x.dataset.bi != null ? 'bi' : 'fq');
const tileFocus = (u, grid) => { const x = [...document.querySelectorAll(`.tile[data-${grid}]`)].find((y) => tileKey(y) === u); if (x) x.querySelector('.tgo').focus(); };
document.addEventListener('focusin', (e) => {
  const x = tileOf(e.target); if (!x) return;
  const g = tileGrid(x); HOME.at[g] = tileKey(x);
  x.parentNode.querySelectorAll('.tile:not(.add) button').forEach((b) => { b.tabIndex = b.closest('.tile') === x ? 0 : -1; });
});
document.addEventListener('keydown', (e) => {
  const x = e.target.closest && e.target.closest('.tiles .tile');
  if (!x || mode && mode !== 'omni') return;
  const all = [...x.parentNode.children], i = all.indexOf(x), g = tileKey(x) ? tileGrid(x) : '', fold = x.dataset.fold || '';
  if (e.key === 'F2' && g === 'bi') { e.preventDefault(); return fold ? foldEdit(fold) : tileEdit(+x.dataset.bi); }
  if (e.key === 'Delete' && g) { e.preventDefault(); return fold ? foldDel(fold) : g === 'bi' ? tileDel(+x.dataset.bi) : freqHide(+x.dataset.fq); }
  if (!/^Arrow/.test(e.key) || e.altKey || e.shiftKey) return;
  e.preventDefault();
  if (e.ctrlKey) { if (g === 'bi' && /Left|Right/.test(e.key)) tileMove(+x.dataset.bi, e.key === 'ArrowLeft' ? -1 : 1, fold); return; }
  const row = all.filter((y) => y.offsetTop === all[0].offsetTop).length;
  const to = i + { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -row, ArrowDown: row }[e.key];
  if (all[to]) all[to].querySelector('.tgo').focus();
});

/* ---------- Ce qu'on peut faire d'une tuile ---------- */
// places parmi les favoris affichés (un autre espace peut en avoir entre deux) : celles de son dossier, ou de la page
// (`fold` : le dossier lui-même est déplacé)
const tileRow = (i, fold) => { const us = bmUnits(), d = !fold && (S.bm[i] || {}).d; return d ? (us.find((x) => x.d === d) || { l: [] }).l : us.map((x) => x.i); };
function tileMove(i, d, fold) {
  const l = tileRow(i, fold), to = l[l.indexOf(i) + d];
  if (to == null) return;
  if (S.bm[i].d || S.bm[to].d) return send('bm-move', { from: i, to, whole: !!fold }); // (a folder is several lines: Rust answers)
  const u = S.bm[i].u;
  S.bm.splice(to, 0, S.bm.splice(i, 1)[0]); // affiché tout de suite ; Rust confirme
  send('bm-move', { from: i, to });
  if (!mode || mode === 'omni') { renderPanel(); tileFocus(u, 'bi'); }
}
const bmBack = (b, at) => ({ label: t('b.undo'), run: () => send('bm-add', { u: b.u, t: b.t, f: b.f || '', d: b.d || '', sp: b.sp, at }) });
function tileDel(i) {
  const b = S.bm[i]; if (!b) return;
  const l = S.bm.filter(bmShow), k = l.indexOf(b), next = l[k + 1] || l[k - 1];
  if (next) HOME.at.bi = next.u;
  const had = !!tileOf(document.activeElement);
  S.bm = S.bm.filter((y) => y !== b);
  send('bmdel', { u: b.u });
  if (isBlank() && !mode) { renderPanel(); if (had && next) tileFocus(next.u, 'bi'); }
  toast('fv-del', { n: b.t || host(b.u) }, bmBack(b, i));
}
function freqHide(k) {
  const h = HOME.freq[k]; if (!h) return;
  const d = host(h.u), l = (C().freqHide || []).filter((x) => x !== d);
  C().freqHide = [...l, d];
  send('set', { k: 'freqHide', v: C().freqHide });
  if (isBlank() && !mode) renderPanel();
  toast('fq-hide', { h: d }, { label: t('b.undo'), run: () => { C().freqHide = l; send('set', { k: 'freqHide', v: l }); if (isBlank() && !mode) renderPanel(); } });
}
const freqKeep = (h, at) => { send('bm-add', { u: h.u, t: h.t || host(h.u), f: h.f || '', at }); toast('fv-add'); };

/* ---------- Menu d'une tuile (bouton ⋯, clic droit, touche Menu), aussi pour la barre des favoris ---------- */
const TL = { bi: -1, fq: -1, fold: '', x: 0, y: 0 };
const mrow = (f, label, kb, dis, cls) => `<button class="row${cls ? ' ' + cls : ''}" role="menuitem" data-f="${f}"${dis ? ' disabled' : ''}><span class="tt">${label}</span><span class="kb">${kb || ''}</span></button>`;
function tileMenu() {
  const open = mrow('tl-open', t('tl.newTab'));
  if (TL.fq >= 0) return open + mrow('tl-keep', t('m.star')) + '<div class="hr"></div>' + mrow('tl-hide', t('tl.hide'), t('kb.del'), false, 'red');
  const l = tileRow(TL.bi, TL.fold), k = l.indexOf(TL.bi);
  if (TL.fold) return mrow('bf-all', t('bf.all', { n: foldList(TL.fold).length }), '', foldList(TL.fold).length > BF_MAX) + mrow('tl-edit', t('bf.rename'), 'F2') + mrow('tl-left', t('tl.left'), 'Ctrl+←', k <= 0) + mrow('tl-right', t('tl.right'), 'Ctrl+→', k === l.length - 1)
    + '<div class="hr"></div>' + mrow('bf-out', t('bf.out')) + mrow('tl-del', t('bf.del'), t('kb.del'), false, 'red');
  return open + mrow('tl-edit', t('tl.edit'), 'F2') + mrow('tl-left', t('tl.left'), 'Ctrl+←', k <= 0) + mrow('tl-right', t('tl.right'), 'Ctrl+→', k === l.length - 1)
    + '<div class="hr"></div>' + mrow('tl-del', t('b.remove'), t('kb.del'), false, 'red');
}
Object.assign(TXT.en, { 'kb.del': 'Del' });
Object.assign(TXT.fr, { 'kb.del': 'Suppr' });
const tileAt = () => {
  const o = $('ov').getBoundingClientRect(), h = TL.fq >= 0 ? 130 : TL.fold ? 225 : 190;
  return `left:${Math.max(6, Math.min(TL.x - o.left, o.width - 246))}px;top:${Math.max(6, Math.min(TL.y - o.top, innerHeight - o.top - h - 8))}px;width:240px`;
};
function tileMenuAt(el, x, y) {
  const d = el.dataset;
  Object.assign(TL, { bi: d.bi != null ? +d.bi : -1, fq: d.fq != null ? +d.fq : -1, fold: d.fold || '', x, y });
  openPop(tileMenu, { at: tileAt, cls: 'menu', role: 'menu', label: t('tl.more', { n: d.fold || (d.u ? host(d.u) : '') }) });
}
FX.click['tl-menu'] = (el) => { const x = tileOf(el), r = el.getBoundingClientRect(); tileMenuAt(x, r.right - 240, r.bottom + 4); };
document.addEventListener('contextmenu', (e) => {
  const x = tileOf(e.target) || (e.target.closest && e.target.closest('.bm, .bfr'));
  if (!x) return;
  // touche Menu : sous l'élément, pas à l'endroit de la souris
  const r = x.getBoundingClientRect(), k = KBD || (!e.clientX && !e.clientY);
  tileMenuAt(x, k ? r.left + 8 : e.clientX, k ? r.bottom - 8 : e.clientY);
});
const tileUrl = () => (TL.fq >= 0 ? (HOME.freq[TL.fq] || {}).u : (S.bm[TL.bi] || {}).u);
FX.click['tl-open'] = () => { const u = tileUrl(); setMode(null); if (u) send('open', { u }); };
FX.click['tl-edit'] = () => (TL.fold ? foldEdit(TL.fold) : tileEdit(TL.bi));
FX.click['tl-left'] = () => { closeBack(); tileMove(TL.bi, -1, TL.fold); };
FX.click['tl-right'] = () => { closeBack(); tileMove(TL.bi, 1, TL.fold); };
FX.click['tl-del'] = () => { setMode(null, true); if (TL.fold) foldDel(TL.fold); else tileDel(TL.bi); };
FX.click['tl-hide'] = () => { setMode(null, true); freqHide(TL.fq); };
FX.click['tl-keep'] = () => { const h = HOME.freq[TL.fq]; setMode(null, true); if (h) freqKeep(h); };

/* ---------- Folders: only a name that favorites share (marks.rs) ---------- */
const BF = { d: '', at: null }, BF_MAX = 25; // (more tabs than that at once is a slip)
const foldList = (d) => S.bm.filter((b) => b.d === d && bmShow(b));
const foldNames = () => [...new Set(S.bm.filter(bmShow).map((b) => b.d).filter(Boolean))];
const foldPop = () => {
  const l = S.bm.map((b, i) => [b, i]).filter(([b]) => b.d === BF.d && bmShow(b));
  return `<h3 class="ph3">${esc(BF.d)}</h3><div class="bflist">` + l.map(([b, i]) => `<button class="row bfr" draggable="true" data-bi="${i}" data-u="${esc(b.u)}" title="${esc(b.t)}\n${esc(b.u)}">${icon(b.u, b.f, true)}<span class="tt">${esc(b.t || host(b.u))}</span></button>`).join('')
    + `</div>${l.length && l.length <= BF_MAX ? `<button class="dlall" data-f="bf-all">${t('bf.all', { n: l.length })}</button>` : ''}`;
};
const foldAt = () => {
  const o = $('ov').getBoundingClientRect(), n = foldList(BF.d).length, h = Math.min(92 + n * 34, 420, o.height - 12);
  return `left:${Math.max(6, Math.min(BF.at.x - o.left, o.width - 306))}px;top:${Math.max(6, Math.min(BF.at.y - o.top, o.height - h - 6))}px;width:300px;max-height:${h}px`;
};
FX.click['bf-open'] = (el) => {
  const x = el.closest('[data-fold]'), r = x.getBoundingClientRect(), d = x.dataset.fold;
  if (mode === 'pop' && POP.html === foldPop && BF.d === d) return setMode(null, true);
  Object.assign(BF, { d, at: { x: r.left, y: r.bottom + 6 } });
  openPop(foldPop, { at: foldAt, label: d, cls: 'bfpop' });
};
FX.click['bf-all'] = () => {
  const l = foldList(mode === 'pop' && POP.html === foldPop ? BF.d : TL.fold);
  setMode(null);
  send('open-all', { l: l.map((b) => b.u) });
};
FX.click['bf-out'] = () => { setMode(null, true); send('bm-fold', { d: TL.fold, name: '' }); };
function foldDel(d) {
  const l = foldList(d), at = S.bm.indexOf(l[0]);
  if (!l.length) return;
  send('bm-del', { l: l.map((b) => b.u) });
  toast('bf-del', { n: d }, { label: t('b.undo'), run: () => send('bm-put', { l, at }) });
}
const foldForm = () => `<h3>${t('bf.name')}</h3><form id="bff" class="form wide"><label class="sr" for="bfn">${t('bf.name')}</label><input class="inp" id="bfn" maxlength="200" value="${esc(BF.d)}" autocomplete="off">`
  + `<div class="acts"><button class="pill" type="button" data-m="close-ov">${t('b.cancel')}</button><button class="pill pri" type="submit">${t('b.save')}</button></div></form>`;
function foldEdit(d) {
  BF.d = d;
  openModal(foldForm);
  setTimeout(() => { const x = $('bfn'); if (x) { x.focus(); x.select(); } }, 20);
}
document.addEventListener('submit', (e) => {
  if (e.target.id !== 'bff') return;
  e.preventDefault();
  const name = $('bfn').value.trim();
  if (!name) return $('bfn').focus();
  send('bm-fold', { d: BF.d, name });
  closeBack();
});
// the field « Folder » of a favorite, with the folders there already
const foldField = (id, d) => `<label for="${id}">${t('bf.folder')}</label><input class="inp" id="${id}" maxlength="200" value="${esc(d)}" list="${id}l" autocomplete="off"><datalist id="${id}l">${foldNames().map((n) => `<option value="${esc(n)}"></option>`).join('')}</datalist>`;

/* ---------- Ajouter, modifier un favori ---------- */
const TE = { u: '', t: '', nu: '', d: '', err: false };
// adresse telle qu'elle sera gardée ('' : ce n'en est pas une) ; mêmes règles que marks.rs, qui a le dernier mot
function favAddr(s) {
  s = String(s).trim();
  if (!s || /\s/.test(s)) return '';
  if (/^[a-z][a-z0-9+.-]*:\/\/./i.test(s) || /^(about|file):/.test(s)) return s;
  return !s.includes('://') && (s.includes('.') || /^(localhost$|localhost[/:]|[^/?#:]+:\d+([/?#]|$))/i.test(s)) ? 'https://' + s : '';
}
const tileForm = () => `<h3>${t(TE.u ? 'tl.editT' : 'tl.add')}</h3><form id="tlf" class="form wide" novalidate>`
  + `<label for="tlu">${t('se.url')}</label><input class="inp" id="tlu" value="${esc(TE.nu)}" placeholder="example.com" autocomplete="off" spellcheck="false" inputmode="url" aria-describedby="tle"${TE.err ? ' aria-invalid="true"' : ''}>`
  + `<label for="tln">${t('se.name')}</label><input class="inp" id="tln" maxlength="200" value="${esc(TE.t)}" autocomplete="off">` + foldField('tld', TE.d)
  + `<div class="err" id="tle" role="alert">${TE.err ? t('tl.bad') : ''}</div>`
  + `<div class="acts"><button class="pill" type="button" data-m="close-ov">${t('b.cancel')}</button><button class="pill pri" type="submit">${t('b.save')}</button></div></form>`;
function tileEdit(i) {
  const b = S.bm[i];
  Object.assign(TE, b ? { u: b.u, t: b.t || '', nu: b.u, d: b.d || '', err: false } : { u: '', t: '', nu: '', d: '', err: false });
  openModal(tileForm);
  setTimeout(() => { const x = $(b ? 'tln' : 'tlu'); if (x) { x.focus(); x.select(); } }, 20);
}
FX.click['tl-add'] = () => tileEdit(-1);
document.addEventListener('submit', (e) => {
  if (e.target.id !== 'tlf') return;
  e.preventDefault();
  TE.nu = $('tlu').value; TE.t = $('tln').value.trim(); TE.d = $('tld').value.trim();
  if (!favAddr(TE.nu)) { TE.err = true; renderPanel(); return $('tlu').focus(); }
  if (TE.u) send('bm-set', { u: TE.u, t: TE.t, nu: TE.nu.trim(), d: TE.d });
  else send('bm-add', { u: TE.nu.trim(), t: TE.t, d: TE.d });
  closeBack();
});

/* ---------- Bulle de l'étoile : la page rejoint les favoris, on la nomme ou on la retire ---------- */
const FAV = { u: '', t: '', d: '', nt: '', nd: '', added: false, tm: 0 }; // nt, nd : what is typed
const favPop = () => `<h3 class="ph3">${t(FAV.added ? 'toast.fv-add' : 'fv.edit')}</h3><form id="fvf" class="form wide"><label class="sr" for="fvn">${t('se.name')}</label><input class="inp" id="fvn" maxlength="200" value="${esc(FAV.t)}" autocomplete="off">` + foldField('fvd', FAV.d)
  + `<div class="acts"><button class="pill red" type="button" data-f="fv-del">${t('b.remove')}</button><span class="sp"></span><button class="pill pri" type="submit">${t('b.done')}</button></div></form>`;
const favAt = () => {
  const r = $('star').getBoundingClientRect(), o = $('ov').getBoundingClientRect();
  return `left:${Math.max(6, Math.min(r.right - o.left - 300, o.width - 306))}px;top:6px;width:300px`;
};
window.favBubble = () => {
  if (mode === 'pop' && POP.html === favPop) return setMode(null, true);
  const x = act(), b = S.bm.find((y) => y.u === x.u && bmShow(y));
  if (!x.u) return;
  Object.assign(FAV, { u: x.u, t: b ? b.t : x.t || host(x.u), d: b ? b.d || '' : '', added: !S.star });
  FAV.nt = FAV.t; FAV.nd = FAV.d;
  if (!S.star) { S.star = true; send('star'); }
  openPop(favPop, { at: favAt, label: t('fv.edit') });
  setTimeout(() => { const i = $('fvn'); if (i) { i.focus(); i.select(); } }, 20);
};
// (what was typed is kept: the bubble may close before it is sent)
const favSave = () => { clearTimeout(FAV.tm); FAV.tm = 0; send('bm-set', { u: FAV.u, t: FAV.nt.trim(), d: FAV.nd.trim() }); };
document.addEventListener('input', (e) => { if (e.target.id === 'fvn' || e.target.id === 'fvd') { FAV[e.target.id === 'fvn' ? 'nt' : 'nd'] = e.target.value; clearTimeout(FAV.tm); FAV.tm = setTimeout(favSave, 300); } });
document.addEventListener('submit', (e) => { if (e.target.id !== 'fvf') return; e.preventDefault(); if (FAV.tm) favSave(); closeBack(); });
FX.click['fv-del'] = () => { clearTimeout(FAV.tm); FAV.tm = 0; if (S.star) send('star'); setMode(null, true); };
// réponse de Rust à l'étoile, au menu et à Ctrl+D ; b : le favori retiré, avec sa place (null : ajouté)
window.starDone = (b) => {
  if (b) return toast('fv-del', { n: b.t || host(b.u) }, bmBack(b, b.at));
  if (!(mode === 'pop' && POP.html === favPop)) toast('fv-add');
};

/* ---------- Site fréquent glissé sur les favoris : il les rejoint, à la place visée ---------- */
document.addEventListener('dragstart', (e) => {
  const x = e.target.closest && e.target.closest('.tile[data-fq]');
  if (!x) return;
  HOME.drag = HOME.freq[+x.dataset.fq];
  e.dataTransfer.effectAllowed = 'copy';
  e.dataTransfer.setData('text/plain', x.dataset.u);
}, true);
const favOver = (e) => { const g = e.target.closest && e.target.closest('.favgrid'); return g && (e.target.closest('.tile') || g.lastElementChild); };
for (const ev of ['dragover', 'drop']) document.addEventListener(ev, (e) => {
  if (!HOME.drag) return;
  e.preventDefault(); e.stopImmediatePropagation(); // jamais « un lien venu d'ailleurs » (app.js)
  const x = favOver(e);
  document.querySelectorAll('.tile.over').forEach((y) => y !== x && y.classList.remove('over'));
  if (ev === 'dragover') { e.dataTransfer.dropEffect = x ? 'copy' : 'none'; if (x) x.classList.add('over'); return; }
  if (x) { x.classList.remove('over'); freqKeep(HOME.drag, x.dataset.bi != null ? +x.dataset.bi : undefined); }
  HOME.drag = null;
}, true);
document.addEventListener('dragend', () => { HOME.drag = null; document.querySelectorAll('.tile.over').forEach((y) => y.classList.remove('over')); });
