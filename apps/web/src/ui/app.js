// wry déclare déjà une variable globale `ipc` : ne pas la redéclarer.
const send = (c, o) => window.ipc.postMessage(JSON.stringify(Object.assign({ c }, o || {})));
// every « Copy » button: the program does it (clip.rs), then shows the message `ok`, or `ko` if Windows refused (arguments of toast)
const copyText = (text, ok, ko, secret) => send('copy', { t: text, ok, ko, secret });
const $ = (id) => document.getElementById(id);
const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => '&#' + c.charCodeAt(0) + ';');
const host = (u) => { try { return new URL(u).hostname.replace(/^www\./, ''); } catch { return u || ''; } };
const store = { get(k, d) { try { const v = localStorage.getItem('plume.' + k); return v == null ? d : JSON.parse(v); } catch { return d; } }, set(k, v) { try { localStorage.setItem('plume.' + k, JSON.stringify(v)); } catch {} } };
const svg = (p, vb = 16) => `<svg viewBox="0 0 ${vb} ${vb}" aria-hidden="true">${p}</svg>`;
const I = {
  x: svg('<path d="M2 2l6 6M8 2 2 8"/>', 10),
  upd: svg('<path d="M8 2.5v8M4.5 7 8 10.5 11.5 7M3 13.5h10"/>'),
  pause: svg('<path d="M5.5 3.5v9M10.5 3.5v9"/>'),
  play: svg('<path d="M5 3.5v9l7-4.5z"/>'),
  reload: svg('<path d="M13 8a5 5 0 1 1-1.5-3.6M13 2.5v3h-3"/>'),
  stop: svg('<path d="M4 4l8 8M12 4l-8 8"/>'),
  search: svg('<circle cx="7" cy="7" r="4.5"/><path d="m10.5 10.5 3 3"/>'),
  globe: svg('<circle cx="8" cy="8" r="6"/><path d="M2 8h12M8 2c2 2 2 10 0 12M8 2c-2 2-2 10 0 12"/>'),
  alert: svg('<circle cx="8" cy="8" r="6"/><path d="M8 4.8v3.8M8 11v.1"/>'),
  clock: svg('<circle cx="8" cy="8" r="6"/><path d="M8 4.5V8l2.5 1.5"/>'),
  plusTab: '<svg class="newic" viewBox="0 0 16 16" aria-hidden="true"><rect x="2" y="2" width="12" height="12" rx="3.5"/><path d="M8 5.5v5M5.5 8h5"/></svg>',
  star: svg('<path d="m8 2 1.8 3.8 4.2.5-3.1 2.9.8 4.1L8 11.3l-3.7 2 .8-4.1L2 6.3l4.2-.5z"/>'),
  key: svg('<circle cx="5.5" cy="10.5" r="3"/><path d="m7.6 8.4 5.9-5.9M11.5 4.5l1.5 1.5M10 6l1.2 1.2"/>'),
  puzzle: svg('<path d="M6 2.5h2.5a1 1 0 0 1 1 1V5h1.3a1.6 1.6 0 1 1 0 3.2H9.5V10H8.2a1.6 1.6 0 1 0-3.2 0H2.5V7.2h1.3a1.6 1.6 0 1 0 0-3.2H2.5v-.5a1 1 0 0 1 1-1z"/>'),
  check: svg('<path d="m3 8.5 3 3 7-7"/>'),
  eye: svg('<path d="M1.5 8S4 3.5 8 3.5 14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8z"/><circle cx="8" cy="8" r="2"/>'),
  copy: svg('<rect x="5" y="5" width="8.5" height="8.5" rx="2"/><path d="M10.5 5V3.5a1.5 1.5 0 0 0-1.5-1.5H3.5A1.5 1.5 0 0 0 2 3.5V9a1.5 1.5 0 0 0 1.5 1.5H5"/>'),
  trash: svg('<path d="M2.5 4h11M6 4V2.5h4V4M4 4l.7 9.5h6.6L12 4"/>'),
  folder: svg('<path d="M2 4.5A1.5 1.5 0 0 1 3.5 3h3l1.5 1.5h4.5A1.5 1.5 0 0 1 14 6v5.5a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 2 11.5z"/>'),
  file: svg('<path d="M4 2h5l3 3v9H4z"/><path d="M9 2v3h3"/>'),
  chev: svg('<path d="m4 6 4 4 4-4"/>'),
  side: svg('<rect x="2" y="2.5" width="12" height="11" rx="2"/><path d="M10 2.5v11"/>'),
  newtab: svg('<path d="M9 2.5h4.5V7M13.5 2.5 7.5 8.5M12 9.5v3a1 1 0 0 1-1 1H3.5a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1h3"/>'),
  pin: svg('<path d="M9.5 2.5 13.5 6.5 11 8l-1 3.5-5.5-5.5L8 5z"/><path d="M6.8 9.2 3 13"/>'),
  full: svg('<path d="M2.5 6V2.5H6M10 2.5h3.5V6M13.5 10v3.5H10M6 13.5H2.5V10"/>'),
  dots: svg('<path d="M3.5 8h.01M8 8h.01M12.5 8h.01" stroke-width="2.4"/>'),
  film: svg('<rect x="2" y="3" width="12" height="10" rx="2"/><path d="m6.5 6 3.5 2-3.5 2z"/>'),
  gear: svg('<circle cx="8" cy="8" r="2.2"/><path d="M8 1.5v2M8 12.5v2M1.5 8h2M12.5 8h2M3.4 3.4l1.4 1.4M11.2 11.2l1.4 1.4M3.4 12.6l1.4-1.4M11.2 4.8l1.4-1.4"/>'),
  g: '<svg class="g" viewBox="0 0 48 48" aria-hidden="true"><path fill="#EA4335" d="M24 9.5c3.54 0 6.71 1.22 9.21 3.6l6.85-6.85C35.9 2.38 30.47 0 24 0 14.62 0 6.51 5.38 2.56 13.22l7.98 6.19C12.43 13.72 17.74 9.5 24 9.5z"/><path fill="#4285F4" d="M46.98 24.55c0-1.57-.15-3.09-.38-4.55H24v9.02h12.94c-.58 2.96-2.26 5.48-4.78 7.18l7.73 6c4.51-4.18 7.09-10.36 7.09-17.65z"/><path fill="#FBBC05" d="M10.53 28.59c-.48-1.45-.76-2.99-.76-4.59s.27-3.14.76-4.59l-7.98-6.19C.92 16.46 0 20.12 0 24c0 3.88.92 7.54 2.56 10.78l7.97-6.19z"/><path fill="#34A853" d="M24 48c6.48 0 11.93-2.13 15.89-5.81l-7.73-6c-2.15 1.45-4.92 2.3-8.16 2.3-6.26 0-11.57-4.22-13.47-9.91l-7.98 6.19C6.51 42.62 14.62 48 24 48z"/></svg>',
};
const ENGINES = { google: 'Google', bing: 'Bing', ddg: 'DuckDuckGo', brave: 'Brave', ecosia: 'Ecosia', qwant: 'Qwant' };
const GC = { blue: '#0a84ff', purple: '#bf5af2', pink: '#ff375f', red: '#ff453a', orange: '#ff9f0a', yellow: '#e5b800', green: '#30d158', teal: '#40c8e0' };
let logoN = 0;
const logo = (fixed) => {
  const n = fixed || ++logoN;
  return `<svg class="logo" viewBox="0 0 64 64" aria-hidden="true"><defs><linearGradient id="lg${n}" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#64d2ff"/><stop offset=".5" stop-color="#0a84ff"/><stop offset="1" stop-color="#5e5ce6"/></linearGradient>`
    + `<linearGradient id="ls${n}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff" stop-opacity=".28"/><stop offset=".5" stop-color="#fff" stop-opacity="0"/></linearGradient></defs>`
    + `<rect x="2" y="2" width="60" height="60" rx="15" fill="url(#lg${n})"/><rect x="2" y="2" width="60" height="60" rx="15" fill="url(#ls${n})"/>`
    + `<g class="fe"><path fill="#fff" d="M48.5 12.5c-12.6 1.2-23.4 9.6-26.6 22.4l-1.4 6.6 6.4-1.6c4.6-1.2 8.6-3.6 11.6-7.2l-6.2-.6 8.8-3.6c3.8-4.6 7-10 7.4-16z"/>`
    + `<path fill="none" stroke="#2f7bf5" stroke-width="1.5" stroke-linecap="round" d="M25 37.5C30 28 36 21 44.5 15.5"/>`
    + `<path fill="none" stroke="#fff" stroke-width="3.2" stroke-linecap="round" d="M15 50.5 33.5 29"/></g></svg>`;
};

let S = { tabs: [], bm: [], a: 0, cfg: {}, groups: [], exts: [], vault: {} }, H = [], DLS = [], mode = null, sel = 0, items = [], typed = '', drag = null, confirmClear = false, ctx = null;
const known = new Set(), loaded = new Set();
const act = () => S.tabs.find((x) => x.id === S.a) || {};
const isBlank = () => !act().u;
const C = () => S.cfg || {};
const grp = (id) => S.groups.find((g) => g.id === id);
// favoris séparés par espace (#7) : ceux sans espace appartiennent à l'espace Principal
// favorites as shown: one line for each favorite out of a folder, one for each folder (d), where its first favorite is
const bmUnits = () => {
  const out = [], by = {};
  S.bm.forEach((b, i) => {
    if (!bmShow(b)) return;
    if (b.d && by['=' + b.d]) return by['=' + b.d].l.push(i);
    const x = { d: b.d || '', i, l: [i] };
    if (b.d) by['=' + b.d] = x;
    out.push(x);
  });
  return out;
};
const bmShow = (b) => !(C().spaces && C().spacesBm === 'separate') || (b.sp || 0) === (S.space || 0);
const engine = () => (window.engineName ? engineName() : ENGINES[C().search]) || 'Google';

/* Icône de site : lettre colorée, remplacée par le favicon dès qu'il est chargé */
function icon(u, f, fb) {
  // page plume:// : son icône (réglages, historique, téléchargements, autres pages)
  const pn = pgName(u);
  if (pn) return `<span class="ic ok pgi" aria-hidden="true">${pn === 'history' ? I.clock : pn === 'downloads' ? I.upd : pn === 'settings' || pn === 'passwords' ? I.gear : I.file}</span>`;
  if (!f && fb && /^https?:/.test(u)) { try { f = new URL(u).origin + '/favicon.ico'; } catch {} }
  const h = host(u), ch = (h[0] || '?').toUpperCase();
  let hu = 0; for (const c of h) hu = (hu * 31 + c.charCodeAt(0)) % 360;
  return `<span class="ic${f && loaded.has(f) ? ' ok' : ''}" style="--hu:${hu}" aria-hidden="true"><b>${esc(ch)}</b>${f ? `<img src="${esc(f)}" alt="">` : ''}</span>`;
}
document.addEventListener('load', (e) => { const x = e.target; if (x.tagName === 'IMG' && x.parentNode.classList.contains('ic')) { loaded.add(x.getAttribute('src')); x.parentNode.classList.add('ok'); } }, true);
document.addEventListener('error', (e) => { const x = e.target; if (x.tagName === 'IMG' && x.parentNode.classList.contains('ic')) x.remove(); }, true);

/* ---------- Focus clavier : gardé quand l'interface se redessine, rendu au bouton d'où l'on vient ---------- */
let KBD = false; // dernière action faite au clavier (sinon à la souris)
addEventListener('keydown', (e) => { if (!['Control', 'Shift', 'Alt', 'Meta'].includes(e.key)) KBD = true; }, true);
addEventListener('pointerdown', () => { KBD = false; }, true);
// a word being written with the keyboard help of Japanese, Chinese or Korean: its Enter, arrows and Escape are for that help only
addEventListener('keydown', (e) => { if (e.isComposing) e.stopImmediatePropagation(); }, true);
// ce qui reconnaît un élément après un nouveau rendu : ses données, sans la valeur qui vient de changer
const focName = (a) => JSON.stringify([a.tagName, a.id, Object.entries(a.dataset).filter(([k]) => !['sv', 'on', 'r'].includes(k)),
  a.getAttribute('role') === 'radio' ? a.textContent || a.getAttribute('aria-label') : a.getAttribute('aria-labelledby') || '']);
function focOf(root) {
  const a = document.activeElement;
  if (!a || a === root || a === document.body || !root.contains(a)) return null;
  const n = focName(a), all = [...root.querySelectorAll(a.tagName)].filter((x) => focName(x) === n);
  return { n, tag: a.tagName, i: all.indexOf(a), at: /^(text|password|search|)$/.test(a.getAttribute('type') || '') && a.selectionStart != null ? [a.selectionStart, a.selectionEnd] : null };
}
function focBack(root, f) {
  if (!f) return false;
  const all = [...root.querySelectorAll(f.tag)].filter((x) => focName(x) === f.n && !x.disabled), x = all[f.i] || all[0];
  if (!x) return false;
  x.focus({ preventScroll: true });
  if (f.at && x.setSelectionRange) try { x.setSelectionRange(...f.at); } catch {}
  return true;
}
// barres redessinées à chaque état : remplacées seulement si elles ont changé, sans perdre le focus
function setHtml(el, html) {
  if (el.uiHtml === html) return;
  const f = focOf(el);
  el.innerHTML = html; el.uiHtml = html;
  focBack(el, f);
}
const shown = (x) => !x.disabled && x.offsetParent !== null;
const tabbable = (root) => [...root.querySelectorAll('button,input,select,textarea,a[href],[tabindex]')].filter((x) => x.tabIndex >= 0 && shown(x) && !x.closest('[inert]'));
// groupes de choix : un seul arrêt de Tab (le choix fait), les flèches vont de l'un à l'autre
function radioPass(root) {
  root.querySelectorAll('[role=radiogroup]').forEach((g) => {
    const l = [...g.querySelectorAll('[role=radio]')], on = l.find((x) => x.getAttribute('aria-checked') === 'true');
    if (on) l.forEach((x) => { x.tabIndex = x === on ? 0 : -1; });
  });
}
document.addEventListener('keydown', (e) => {
  const r = e.target.closest && e.target.closest('[role=radio]'), g = r && r.closest('[role=radiogroup]');
  if (!g || !['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown'].includes(e.key)) return;
  e.preventDefault(); e.stopPropagation();
  const l = [...g.querySelectorAll('[role=radio]')].filter(shown), i = l.indexOf(r), n = l[(i + (/Right|Down/.test(e.key) ? 1 : l.length - 1)) % l.length];
  n.focus(); n.click();
}, true);

/* ---------- Mouvement des choix et des interrupteurs : le panneau est redessiné, la pastille glisse de l'ancienne place ---------- */
const calm = () => { const b = document.body.classList; return b.contains('rm') || b.contains('rmb') || matchMedia('(prefers-reduced-motion:reduce)').matches; };
const ctlName = (x) => x.getAttribute('aria-labelledby') || x.getAttribute('aria-label') || focName(x);
function ctlShot(root) {
  const m = new Map();
  if (calm()) return m;
  root.querySelectorAll('.seg').forEach((s) => { const b = s.querySelector('[aria-checked=true]'); if (b) m.set('g' + ctlName(s), [b.offsetLeft, b.offsetWidth]); });
  root.querySelectorAll('.sw').forEach((s) => m.set('s' + ctlName(s), s.getAttribute('aria-checked')));
  return m;
}
function ctlMove(root, m) {
  if (!m.size) return;
  const how = { duration: 180, easing: 'cubic-bezier(.2,.7,.3,1)' };
  root.querySelectorAll('.seg').forEach((s) => {
    const b = s.querySelector('[aria-checked=true]'), p = m.get('g' + ctlName(s));
    if (b && p && p[0] !== b.offsetLeft) b.animate([{ left: p[0] - b.offsetLeft + 'px', width: p[1] + 'px' }, { left: '0px', width: b.offsetWidth + 'px' }], { ...how, pseudoElement: '::before' });
  });
  root.querySelectorAll('.sw').forEach((s) => {
    const p = m.get('s' + ctlName(s)), c = s.getAttribute('aria-checked');
    if (p == null || p === c) return;
    s.animate([{ backgroundColor: c === 'true' ? 'var(--fill2)' : 'var(--acc)' }, {}], how);
    s.animate([{ transform: c === 'true' ? 'none' : 'translateX(18px)' }, { transform: c === 'true' ? 'translateX(18px)' : 'none' }], { ...how, pseudoElement: '::after' });
  });
}

/* ---------- Messages (en bas) : visibles aussi par-dessus une page, avec une action facultative { label, run } ---------- */
function toast(k, v, act2) {
  const el = $('toast');
  el.replaceChildren(document.createTextNode(TXT.en['toast.' + k] ? t('toast.' + k, v) : k));
  toast.run = null;
  if (act2) {
    const b = document.createElement('button');
    b.className = 'mini'; b.textContent = act2.label; b.title = 'Ctrl+Z';
    toast.run = () => { toastHide(); act2.run(); };
    b.onclick = () => toast.run && toast.run();
    el.append(b);
  }
  el.classList.add('on');
  tipSend();
  clearTimeout(toast.t); toast.t = setTimeout(toastHide, act2 ? 7000 : 3200);
}
function toastHide() {
  clearTimeout(toast.t); toast.run = null;
  $('toast').classList.remove('on');
  setTimeout(tipSend, 200);
}
$('toast').addEventListener('pointerenter', () => { clearTimeout(toast.t); });
$('toast').addEventListener('pointerleave', () => { if ($('toast').classList.contains('on')) toast.t = setTimeout(toastHide, 2000); });
document.addEventListener('keydown', (e) => {
  if (toast.run && e.ctrlKey && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'z' && !/INPUT|TEXTAREA/.test(e.target.tagName || '')) { e.preventDefault(); toast.run(); }
});
// place du message dans la fenêtre (sans son mouvement d'entrée)
const toastRect = () => { const el = $('toast'), w = el.offsetWidth, h = el.offsetHeight, dh = parseFloat(document.documentElement.style.getPropertyValue('--dh')) || 0; return [Math.round(innerWidth / 2 - w / 2), Math.round(innerHeight - 24 - dh - h), w, h]; };
// ce que l'interface montre toujours autour de la page : à garder dans la forme découpée
const edgeRects = () => ['dt', 'sidep', 'splitbar'].map($).filter((x) => x && x.offsetWidth).map((x) => { const r = x.getBoundingClientRect(); return [r.left, r.top, r.width, r.height].map(Math.round); });
let lastTip = '[]';
// la page est au-dessus de l'interface : Plume fait passer devant elle la zone du message, et rien d'autre
function tipSend() {
  const on = $('toast').classList.contains('on') && !mode && !isBlank();
  const k = JSON.stringify(on ? [toastRect(), ...edgeRects()] : []);
  if (k !== lastTip) { lastTip = k; send('tip', { rects: JSON.parse(k) }); }
}
addEventListener('resize', tipSend);

/* ---------- Réglages appliqués à l'interface ---------- */
function applyCfg() {
  const c = C(), b = document.body.classList;
  const nl = uiLang(c.lang, S.lang, navigator.language);
  if (nl !== LANG) { LANG = nl; document.documentElement.lang = nl; applyLang(); }
  // Plume Suite's choice (Settings > Appearance) while this app's own Theme and Accent are on their defaults
  const hub = (S && S.hub) || {};
  const theme = c.theme === 'system' && hub.theme ? hub.theme : c.theme;
  const light = theme === 'light' || (theme === 'system' && matchMedia('(prefers-color-scheme: light)').matches);
  // Glass (Plume Suite > Appearance): a soft background in the accent colour, surfaces of glass (style.css)
  b.toggle('glass', !!hub.glass && !c.contrast);
  b.toggle('light', light); b.toggle('hc', !!c.contrast); b.toggle('rm', !!c.motion); b.toggle('big', !!c.bigTargets); b.toggle('fr', !!c.focusRings);
  b.toggle('vt', c.tabs === 'v'); b.toggle('vtn', c.tabs === 'v' && store.get('vtn', false));
  const acc = ((!c.accent || c.accent === '#0a84ff') && hub.accent) || c.accent || '#0a84ff';
  document.documentElement.style.setProperty('--acc', acc);
  const n = parseInt(acc.slice(1), 16);
  document.documentElement.style.setProperty('--acc-ring', `rgba(${n >> 16},${(n >> 8) & 255},${n & 255},.55)`);
  $('q').placeholder = t('q.ph', { e: engine() });
  sendH();
}
function applyLang() {
  document.querySelectorAll('[data-t]').forEach((el) => { el.title = t(el.dataset.t); el.setAttribute('aria-label', t(el.dataset.t)); });
  $('vnew').querySelector('span').textContent = t('tab.new');
  $('vnew').setAttribute('aria-label', t('tab.new'));
  $('vcol').setAttribute('aria-label', t('v.col')); $('vcol').title = t('v.col');
  for (const id of ['tabs', 'side']) $(id).setAttribute('aria-label', t('s.tabs'));
  $('bar').setAttribute('aria-label', t('s.nav')); $('bmb').setAttribute('aria-label', t('m.bmbar'));
}

/* ---------- État poussé par Rust ---------- */
window.U = (s) => { S = s; applyCfg(); render(); if (mode === 'ext') renderPanel(); if (window.onState) onState(); pgSyncTab(); };
// l'historique entier est cherché par Plume (H n'en a que les pages les plus récentes) : q, ce qui est trouvé pour ce texte
const HF = { asked: null, q: null, l: [] };
function histFind(q) {
  if (HF.asked !== q) { HF.asked = q; send('hist-find', { q }); }
  return HF.q === q ? HF.l : null;
}
window.HFOUND = (r) => {
  if (r.q !== HF.asked) return; // un autre texte a été tapé depuis
  HF.q = r.q; HF.l = r.hist;
  if (mode === 'hist') renderPanel();
  else if (mode === 'omni' && typed.trim()) renderSuggest();
  else if (window.palFound) palFound();
};
window.L = (l) => { H = l.hist || []; HF.asked = null; if (mode === 'hist' || (!mode && isBlank()) || (mode === 'omni' && !typed.trim())) renderPanel(); };
window.D = (l) => {
  const prev = DLS; DLS = l; dlSpeed(l); renderDlBtn();
  if (mode !== 'dl' && !dlPopOpen()) return;
  // seule la progression change : lignes mises à jour sur place (la barre glisse, un clic en cours n'est pas perdu)
  const onlyProgress = prev.length === l.length && l.every((d, i) => prev[i].id === d.id && prev[i].state === d.state && !prev[i].paused === !d.paused && !prev[i].mute === !d.mute && prev[i].name === d.name);
  if (onlyProgress && document.querySelector('#ov .dlr')) {
    for (const d of l) {
      const r = document.querySelector(`#ov .dlr[data-dlid="${d.id}"]`);
      if (!r) continue;
      r.querySelector('.meta>span').textContent = dlStatus(d);
      const b = r.querySelector('.bar2 i'); if (b) b.style.width = dlPct(d) + '%';
    }
    return;
  }
  renderPanel();
};
// Barre d'adresse : jamais volée à un panneau ouvert, sauf demande explicite (Ctrl+L)
window.focusBar = (force) => { if (!force && ['set', 'hist', 'dl', 'media', 'unlock', 'menu', 'ctx', 'ext', 'pg', 'modal', 'pop'].includes(mode)) return; $('q').focus(); $('q').select(); };
window.openPanel = (m, sub) => { if (sub) SET.sec = sub; setMode(mode === m && !sub ? null : m, true); };
window.openUnlock = (save) => { renderUnlock.save = !!save; setMode('unlock'); }; // save: shown by « Save » on the bar of a login
// clic dans la page pendant qu'un petit menu est ouvert → il se ferme
window.pageClicked = () => { if (['menu', 'ext', 'ctx', 'pop'].includes(mode)) setMode(null); };
/* Zones visibles de l'interface au-dessus de la page (le reste laisse voir la page, sans clignotement) */
let lastOvr = '';
function sendOvr() {
  // écran de démarrage / assistant / animation de bienvenue : l'interface couvre tout
  const sp = document.getElementById('splash');
  const cover = (sp && !sp.classList.contains('gone')) || ONB.on;
  if (!mode && !cover) { lastOvr = ''; return; }
  const full = cover || ['set', 'hist', 'dl', 'media', 'unlock', 'pg', 'modal'].includes(mode) || isBlank();
  const rects = full ? [] : [...document.querySelectorAll('#ov .card, #sug .card')].map((c) => { const r = c.getBoundingClientRect(); return [Math.round(r.left), Math.round(r.top), Math.round(r.width), Math.round(r.height)]; })
    .concat(edgeRects(), $('toast').classList.contains('on') ? [toastRect()] : []);
  const k = JSON.stringify([full, rects]);
  if (k !== lastOvr) { lastOvr = k; send('ovr', { full, rects }); }
}
let ovrRaf = 0;
const ovrSoon = () => { cancelAnimationFrame(ovrRaf); ovrRaf = requestAnimationFrame(sendOvr); };
new MutationObserver(ovrSoon).observe(document.body, { childList: true, subtree: true });
document.addEventListener('animationend', ovrSoon, true);
window.blk = (n) => { S.blocked = n; renderShield(); };
// début d'un téléchargement : la bulle s'ouvre sous le bouton, sauf si un autre panneau est ouvert (simple message)
window.dlStarted = (n) => { if (!mode || dlPopOpen() || (mode === 'omni' && !typed.trim() && !prevMode)) openDlPop(true); else toast(t('dl.started', { n })); };
window.extAdded = (n) => { toast('extAdded', { n }); act().info = null; };
window.extErr = (e) => toast(String(e).slice(0, 160));
// Fin d'import : on laisse l'animation se jouer au moins 2,4 s pour qu'on la voie
window.impDone = (r) => {
  const wait = Math.max(0, 2400 - (performance.now() - (IMP.t0 || 0)));
  setTimeout(() => { IMP.busy = false; IMP.done = r; if (!ONB.on) toast('imported', r); if (ONB.on) renderOnb(); if (window.renderImp) renderImp(); }, ONB.on ? wait : 0);
};
const B_COLORS = { Google: '#1a73e8', Microsoft: '#0f8a8a', Brave: '#fb542b', Opera: '#e0182d', Vivaldi: '#ef3939', Firefox: '#ff7139', Chromium: '#4a7bd6' };
// Tuile de navigateur : sa vraie icône si on l'a trouvée sur le PC, sinon une lettre colorée
const bTile = (x, style) => x.icon ? `<img class="btile bimg" src="${esc(x.icon)}" alt="" style="${style || ''}">` : `<span class="btile" style="--bc:${bColor(x.browser)};${style || ''}" aria-hidden="true">${esc(x.browser.split(' ').pop()[0])}</span>`;
const bColor = (n) => B_COLORS[n.split(' ')[0]] || '#636366';
// Compteurs qui défilent (nombre importés)
function countUp(root) {
  root.querySelectorAll('[data-count]').forEach((el) => {
    const end = +el.dataset.count, t0 = performance.now(), d = 900;
    const step = (now) => { const p = Math.min(1, (now - t0) / d); el.textContent = Math.round(end * (1 - Math.pow(1 - p, 3))).toLocaleString(LANG); if (p < 1) requestAnimationFrame(step); };
    requestAnimationFrame(step);
  });
}
window.pwImported = (n) => toast('pwImported', { n });

function render() {
  const x = act();
  document.body.classList.toggle('priv', !!x.p);
  document.body.classList.toggle('max', !!S.max);
  renderTabs();
  renderSide();
  $('back').disabled = !S.back; $('fwd').disabled = !S.fwd;
  $('reload').innerHTML = x.l ? I.stop : I.reload;
  const rl = t(x.l ? 't.stop' : 't.reload'); $('reload').title = rl; $('reload').setAttribute('aria-label', rl);
  $('reload').disabled = !x.u || !!pgName(x.u); // une page plume:// n'a rien à recharger
  $('prog').classList.toggle('on', !!x.l);
  $('star').classList.toggle('on', !!S.star);
  $('star').style.display = x.u && !pgName(x.u) ? '' : 'none';
  $('readerBtn').style.display = x.u && x.u.startsWith('http') ? '' : 'none';
  $('mediaBtn').style.display = isVideoSite() ? '' : 'none';
  if (document.activeElement !== $('q')) showUrl();
  // in the field but nothing typed: the address follows the tab (the focus often comes before its state)
  else if ($('q').value === barU && barU !== (x.u || '')) { $('q').value = barU = x.u || ''; $('q').select(); }
  renderShield();
  renderInfo();
  const bar = $('bmb');
  bar.classList.toggle('on', !!C().bmbar && S.bm.length > 0);
  setHtml(bar, bmUnits().map(({ d, i, l }) => {
    const b = S.bm[i];
    if (d) return `<button class="bm bmf" draggable="true" data-bi="${i}" data-fold="${esc(d)}" data-f="bf-open" aria-haspopup="dialog" title="${esc(d)} (${l.length})">${I.folder}<span>${esc(d)}</span></button>`;
    return `<button class="bm" draggable="true" data-bi="${i}" data-u="${esc(b.u)}" title="${esc(b.t)}\n${esc(b.u)}">${icon(b.u, b.f, true)}<span>${esc(b.t)}</span></button>`;
  }).join(''));
  $('extBtn').hidden = !(S.exts || []).length;
  document.documentElement.style.setProperty('--sr', (S.sideR || 0) + 'px');
  const sp = S.sidep;
  $('sidep').classList.toggle('on', !!(sp && sp.id));
  if (sp && sp.id) setHtml($('sidep'), `${sp.icon ? `<img src="${esc(sp.icon)}" alt="">` : I.puzzle}<b>${esc(sp.name || '')}</b><button class="icb" data-sp="side-tab" title="${esc(t('x.toTab'))}" aria-label="${esc(t('x.toTab'))}">${I.newtab}</button><button class="icb" data-sp="side-close" title="${esc(t('b.close'))}" aria-label="${esc(t('b.close'))}">${I.x}</button>`);
  const pinx = C().pinExt || [];
  setHtml($('pinx'), (S.exts || []).filter((e) => pinx.includes(e.id)).map((e) => `<button class="nb xpin" data-xo="${esc(e.id)}" data-page="${esc(e.popup || e.options || '')}" title="${esc(e.name)}" aria-label="${esc(e.name)}">${e.icon ? `<img src="${esc(e.icon)}" alt="">` : I.puzzle}</button>`).join(''));
  renderDlBtn();
  document.title = x.t || 'Plume';
  $('menuBtn').classList.toggle('upd', !!UPD.tag);
  $('menuBtn').classList.toggle('updready', UPD.state === 'ready');
  $('maxBtn').innerHTML = S.max ? '&#xE923;' : '&#xE922;';
  $('maxBtn').title = t(S.max ? 't.restore' : 't.max'); $('maxBtn').setAttribute('aria-label', $('maxBtn').title);
  tipSend();
  if (window.renderExtra) renderExtra(x);
  if (mode === 'set' && window.renderSettings) return renderSettings(true);
  if (mode || isBlank()) renderPanel(); else $('ov').classList.remove('on');
}

function renderShield() {
  const on = C().ab && S.abSite && act().u && act().u.startsWith('http');
  $('shield').classList.toggle('on', !!on);
  $('shield').classList.toggle('hide', !act().u || !act().u.startsWith('http'));
  $('blk').textContent = on && S.blocked && !(C().privReport && C().prCount === false) ? S.blocked : '';
  $('shield').title = on ? t('m.blocked', { n: S.blocked || 0 }) : t('t.shield');
}

function renderDlBtn() {
  const b = $('dlBtn');
  b.hidden = !S.dlAny && !DLS.length;
  const run = DLS.filter((d) => d.state === 'run');
  const tot = run.reduce((a, d) => a + (d.total || 0), 0), got = run.reduce((a, d) => a + (d.recv || 0), 0);
  const pct = run.length ? (tot ? Math.round(got / tot * 100) : 30) : 0;
  // progression seule : l'anneau avance sur place (remplacer le bouton pendant un clic le ferait perdre)
  const ring = b.querySelector('.ring');
  if (run.length && ring) ring.style.setProperty('--p', pct);
  else if (run.length || ring) b.innerHTML = svg('<path d="M8 2.5v8M4.5 7 8 10.5 11.5 7M3 13.5h10"/>') + (run.length ? `<i class="ring" style="--p:${pct}"></i>` : '');
  b.classList.toggle('on', run.length > 0);
}

function showUrl() {
  const u = act().u || '';
  $('q').value = u.startsWith('https://') ? host(u) : u.startsWith('http://') ? u.slice(7).replace(/\/$/, '') : u;
}

/* ---------- Onglets (horizontaux) ---------- */
function tabHtml(x, narrow) {
  const pop = !known.has(x.id) && known.size ? ' pop' : '';
  const title = tabName(x);
  const g = x.g && grp(x.g);
  const on = x.id === S.a;
  if (x.pin) return `<div class="tab pin${on ? ' on' : ''}${x.s ? ' zz' : ''}${pop}" role="tab" tabindex="${on ? 0 : -1}" aria-selected="${on}" data-id="${x.id}" title="${esc(title)}">${x.l ? '<i class="spin" aria-hidden="true"></i>' : x.u ? icon(x.u, x.f, true) : I.plusTab}</div>`;
  return `<div class="tab${on ? ' on' : ''}${x.s ? ' zz' : ''}${x.p ? ' pv' : ''}${pop}" role="tab" tabindex="${on ? 0 : -1}" aria-selected="${on}" data-id="${x.id}"`
    + `${g ? ` data-gc style="--gc:${GC[g.color]}"` : ''} title="${esc(title)}${x.s ? ' — ' + t('tab.asleep') : ''}${x.p ? ' — InPrivate' : ''}">`
    + (x.l ? '<i class="spin" aria-hidden="true"></i>' : x.u ? icon(x.u, x.f) : I.plusTab)
    + (narrow && !on ? '' : `<span class="tt">${esc(title)}</span>`) + (window.tabExtra ? tabExtra(x, narrow && !on) : '')
    + (narrow && !on ? '' : `<button class="x" data-x="${x.id}" aria-label="${esc(t('tab.closeTab'))}" tabindex="-1">${I.x}</button>`) + '</div>';
}
function renderTabs() {
  if ((drag && drag.moved) || performance.now() < tabsHold) return;
  const el = $('tabs');
  if (C().tabs === 'v') { el.innerHTML = ''; return; }
  const vis = S.tabs.filter((x) => !x.pin && !(x.g && grp(x.g)?.col && x.id !== S.a));
  const pinW = S.tabs.filter((x) => x.pin).length * 44;
  const narrow = vis.length > 0 && ($('top').clientWidth - 260 - pinW) / vis.length < 70;
  let html = '', last = 0;
  for (const x of S.tabs) {
    if (x.g && x.g !== last) {
      const g = grp(x.g);
      if (g) html += `<button class="gchip${g.col ? ' col' : ''}" data-g="${g.id}" style="--gc:${GC[g.color]}" aria-expanded="${!g.col}" title="${esc(g.name || t('g.unnamed'))}">${esc(g.name)}</button>`;
    }
    last = x.g;
    if (x.g && grp(x.g)?.col && x.id !== S.a) continue;
    html += tabHtml(x, narrow);
  }
  const foc = focOf(el);
  el.innerHTML = html;
  focBack(el, foc);
  S.tabs.forEach((x) => known.add(x.id));
}

/* ---------- Onglets verticaux ---------- */
function renderSide() {
  if (C().tabs !== 'v' || (drag && drag.moved) || performance.now() < tabsHold) return;
  const pins = S.tabs.filter((x) => x.pin);
  let html = pins.length ? `<div class="vpins">${pins.map((x) => `<div class="vpin${x.id === S.a ? ' on' : ''}" role="tab" tabindex="${x.id === S.a ? 0 : -1}" aria-selected="${x.id === S.a}" data-id="${x.id}" title="${esc(x.t || host(x.u))}">${x.u ? icon(x.u, x.f, true) : I.plusTab}</div>`).join('')}</div>` : '', last = 0;
  for (const x of S.tabs) {
    if (x.pin) continue;
    const g = x.g && grp(x.g);
    if (x.g && x.g !== last && g) html += `<button class="vgrp${g.col ? ' col' : ''}" data-g="${g.id}" style="--gc:${GC[g.color]}" aria-expanded="${!g.col}">${I.chev}<span>${esc(g.name || t('g.unnamed'))}</span></button>`;
    last = x.g;
    if (g && g.col && x.id !== S.a) continue;
    const title = tabName(x), on = x.id === S.a;
    html += `<div class="vtab${on ? ' on' : ''}${x.s ? ' zz' : ''}${x.p ? ' pv' : ''}${g ? ' ing' : ''}" role="tab" tabindex="${on ? 0 : -1}" aria-selected="${on}" data-id="${x.id}"${g ? ` style="--gc:${GC[g.color]}"` : ''} title="${esc(title)}">`
      + (x.l ? '<i class="spin" aria-hidden="true"></i>' : x.u ? icon(x.u, x.f) : I.plusTab)
      + `<span class="tt">${esc(title)}</span>` + (window.tabExtra ? tabExtra(x, false) : '') + `<button class="x" data-x="${x.id}" aria-label="${esc(t('tab.closeTab'))}" tabindex="-1">${I.x}</button></div>`;
  }
  const foc = focOf($('vlist'));
  $('vlist').innerHTML = html;
  focBack($('vlist'), foc);
}

/* ---------- Barre d'information ---------- */
function renderInfo() {
  const el = $('info'), i = S.info;
  const ub = i ? '' : noteBar() || updBar() || ubolBar() || defBar();
  el.classList.toggle('on', !!i || !!ub);
  if (!i) return setHtml(el, ub);
  const close = `<button class="icb" data-info="dismiss" aria-label="${esc(t('b.close'))}">${I.x}</button>`;
  let ic = I.key, msg = '', btns = '';
  const v = { u: esc(i.u || '—'), h: esc(i.host || '') };
  if (i.k === 'save') {
    msg = t(i.upd ? 'info.upd' : 'info.save', v);
    btns = `<button class="pill pri" data-info="save">${t(i.upd ? 'b.update' : 'b.save')}</button><button class="pill" data-info="never">${t('b.never')}</button>`;
  } else if (i.k === 'unlock') {
    msg = t('info.unlock', v); btns = `<button class="pill pri" data-info="unlock">${t('b.unlock')}</button>`;
  } else if (i.k === 'choose') {
    msg = t('info.choose', v); btns = i.list.map((u, k) => `<button class="pill" data-info="fill" data-i="${k}">${esc(u || '—')}</button>`).join('');
  } else if (i.k === 'gen') {
    msg = `${t('info.gen')} <code class="genpw">${esc(i.pw || '')}</code>`; btns = `<button class="pill pri" data-info="gen">${t('b.usePw')}</button>`;
  } else if (i.k === 'site') {
    ic = I.reload; msg = t('info.site'); btns = `<button class="pill pri" data-info="reload">${t('b.reloadPage')}</button>`;
  } else if (i.k === 'crash' || i.k === 'noview' || i.k === 'hung') {
    // la page s'est arrêtée, n'a pas pu s'ouvrir, ou ne répond plus (engine.rs)
    ic = I.alert; msg = t('info.' + i.k);
    btns = `<button class="pill pri" data-info="reload">${t(i.k === 'hung' ? 'b.stopPage' : 'b.reloadPage')}</button>`;
  } else if (i.k === 'ext-ok') {
    // l'extension téléchargée : son nom et les sites auxquels elle aura accès, avant de l'ajouter
    ic = I.puzzle;
    const hs = (i.hosts || []).slice(0, 3).map(esc).join(', ') + ((i.hosts || []).length > 3 ? ' ' + t('info.extMore', { n: i.hosts.length - 3 }) : '');
    msg = t('info.extOk', { n: esc(i.name || '?') }) + ' <span>' + (i.all ? t('info.extAll') : hs ? t('info.extSites', { s: hs }) : t('info.extNone')) + '</span>';
    btns = `<button class="pill pri" data-info="ext-ok">${t('b.add')}</button>`;
  } else if (i.k === 'store') {
    ic = I.puzzle;
    msg = S.extOn ? t('info.store') : t('info.storeOff');
    btns = S.extOn ? `<button class="pill pri" data-info="store">${t('b.add')}</button>` : `<button class="pill pri" data-info="ext-enable">${t('b.enable')}</button>`;
  }
  setHtml(el, `<span class="ii">${ic}</span><span class="msg">${msg}</span>${btns}${close}`);
}

/* ---------- Panneaux ---------- */
let prevMode = null; // panneau (réglages, historique, téléchargements) gardé sous la barre d'adresse
/* ---------- Pages plume:// en vrais onglets (option « pageTabs », comme chrome://settings) : Réglages, Historique,
   Téléchargements et pages internes s'ouvrent dans un onglet plume://… sans page web ; quand il est actif, son
   panneau occupe la page. Sans l'option, ce sont des panneaux par-dessus la page (comportement par défaut). ---------- */
const PGT = { sync: false, bound: false, at: '' };
const PGNAME = { set: 'settings', hist: 'history', dl: 'downloads' };
const pgName = (u) => { const r = /^plume:\/\/([\w-]+)/i.exec(u || ''); return r ? r[1].toLowerCase() : ''; };
// panneau d'une page plume:// : 'set', 'hist', 'dl', ou 'pg' pour les pages des modules (tâches, statistiques, archive…)
const pgMode = (n) => n === 'settings' || n === 'passwords' ? 'set' : n === 'history' ? 'hist' : n === 'downloads' ? 'dl' : n && typeof FX !== 'undefined' && FX.pages[n] ? 'pg' : null;
const pgTitle = (n) => n === 'settings' || n === 'passwords' ? t('s.title') : n === 'history' ? t('hist.title') : n === 'downloads' ? t('dl.title') : typeof FX !== 'undefined' && FX.pages[n] ? FX.pages[n].title() : n;
const tabName = (x) => pgName(x.u) ? pgTitle(pgName(x.u)) : x.t || (x.u ? host(x.u) : t('tab.new'));
// l'onglet de cette page s'il existe (dans cette fenêtre), sinon un nouvel onglet
function openAsTab(n) {
  const u = 'plume://' + n, x = S.tabs.find((y) => y.u === u);
  if (!x) send('open', { u });
  else if (x.id !== S.a) send('act', { id: x.id });
}
// onglet actif = page plume:// : son panneau s'affiche
function pgShow() {
  const n = pgName(act().u), m = pgMode(n);
  if (!m) return false;
  if (mode === m && (m !== 'pg' || PG.name === n)) return true;
  PGT.sync = true;
  try { if (m === 'pg') openPage(n); else setMode(m); } finally { PGT.sync = false; }
  return true;
}
// à chaque état : l'onglet actif décide (sa page s'affiche, ou elle se ferme quand on change d'onglet)
function pgSyncTab() {
  // même onglet, même adresse : ce qui est ouvert par-dessus sa page (saisie dans la barre, menu, fenêtre…) y reste
  const x = act(), at = x.id + ' ' + (x.u || ''), same = PGT.at === at;
  PGT.at = at;
  if (same && PGT.bound && ['omni', 'menu', 'ctx', 'ext', 'pop', 'modal', 'unlock', 'media'].includes(mode)) return;
  if (pgShow()) { PGT.bound = true; return; }
  if (PGT.bound) { PGT.bound = false; if (['set', 'hist', 'dl', 'pg'].includes(mode)) setMode(null); }
}
function setMode(m, focusPage) {
  // onglet plume:// actif : fermer un menu (ou Échap) ramène sa page, l'onglet n'est jamais vide
  if (!m && !PGT.sync && pgShow()) return;
  if (m === mode) return;
  // option : Réglages, Historique et Téléchargements s'ouvrent dans leur onglet plume://
  if (C().pageTabs && !PGT.sync && PGNAME[m]) return openAsTab(PGNAME[m]);
  const was = !!mode;
  if (mode === 'unlock') unlockDrop();
  // (Settings leave their page as it is over a web page: not the master password typed there)
  if (mode === 'set' && m !== 'omni') { SET.delPw = ''; if ($('pwu1')) $('pwu1').value = ''; }
  if (!was) OPENER = KBD ? focOf(document.body) : null;
  mode = m; sel = 0; confirmClear = false;
  if (!!m !== was) send('ov', { v: !!m, f: !!focusPage });
  if (m !== 'omni' && document.activeElement === $('q')) $('q').blur();
  if (m === 'omni' && prevMode) return renderPanel(); // le panneau reste affiché dessous
  renderPanel();
  ovrSoon();
  tipSend();
  if (m) setTimeout(() => panelFocus(m), 30);
}
// panneau ouvert : au clavier, le focus va sur son premier élément ; à la souris, sur le panneau (Échap, flèches et Tab marchent)
let OPENER = null; // bouton d'où l'on vient, quand le panneau a été ouvert au clavier
function panelFocus(m) {
  if (mode !== m || m === 'omni' || m === 'peek') return;
  const ov = $('ov'), a = document.activeElement;
  if (a && a !== ov && ov.contains(a)) return; // le panneau a déjà choisi
  const c = [...ov.querySelectorAll('.card')].pop();
  const el = c ? (KBD && ['menu', 'ctx', 'ext', 'pop'].includes(m) && c.querySelector('.row:not(:disabled),input,button:not(:disabled)')) || c
    : m === 'set' ? KBD && ov.querySelector('.set nav .on') : ov.querySelector('.pgh h2');
  if (!el) return;
  if (el === c || el.tagName === 'H2') el.tabIndex = -1;
  el.focus({ preventScroll: true });
}
// Échap ou bouton Fermer : le focus revient au bouton qui a ouvert le panneau (clavier), sinon à la page
function closeBack() {
  const o = KBD ? OPENER : null;
  setMode(null, !o);
  if (o && !mode) setTimeout(() => { if (!mode) focBack(document.body, o); }, 0);
}

/* Panneau affiché dans #ov : on ne remplace le contenu que s'il a changé. Une mise à jour du même panneau
   ne rejoue pas son animation d'entrée, et un clic en cours n'atterrit pas sur un élément qui vient d'être remplacé. */
let ovLast = { mode: null, html: '', node: null, key: '' };
// bouton pressé dans le panneau : le remplacer maintenant ferait perdre le clic, il est redessiné juste après
let ovHeldAt = 0, ovSkipped = false;
$('ov').addEventListener('mousedown', () => { ovHeldAt = performance.now(); }, true);
const ovRelease = () => {
  if (!ovHeldAt) return;
  ovHeldAt = 0;
  if (ovSkipped) { ovSkipped = false; setTimeout(() => { if (mode || isBlank()) renderPanel(); }, 0); }
};
for (const ev of ['mouseup', 'dragend', 'drop']) document.addEventListener(ev, ovRelease, true);
window.addEventListener('blur', ovRelease);
// key : ce que montre le menu ou la fenêtre du dessus. Inchangé, rien n'est redessiné, même si la page de démarrage
// dessous a changé (l'heure…) : le texte en cours de saisie reste.
function ovSet(html, key) {
  const ov = $('ov');
  const same = ovLast.mode === mode && ovLast.node && ovLast.node.isConnected && ov.firstElementChild === ovLast.node;
  if (same && (ovLast.html === html || (key && ovLast.key === key))) return false;
  if (same && ovHeldAt && performance.now() - ovHeldAt < 1500) { ovSkipped = true; return false; }
  ov.classList.toggle('again', same);
  const foc = same ? focOf(ov) : null, ctl = same ? ctlShot(ov) : new Map();
  // texte tapé et pas encore envoyé : gardé si le champ est toujours là, avec la même valeur de départ
  const typedIn = same ? [...ov.querySelectorAll('input[id]:not([type=checkbox]),textarea[id]')].filter((x) => x.value !== x.defaultValue).map((x) => [x.id, x.value, x.defaultValue]) : [];
  ov.innerHTML = html;
  ovLast = { mode, html, key, node: ov.firstElementChild };
  for (const [id, v, d] of typedIn) { const x = $(id); if (x && x.defaultValue === d) x.value = v; }
  radioPass(ov);
  focBack(ov, foc);
  ctlMove(ov, ctl);
  return true;
}
function renderPanel() {
  const ov = $('ov');
  const sug = mode === 'omni' && !!typed.trim();
  if (!sug) { $('sug').innerHTML = ''; $('q').removeAttribute('aria-activedescendant'); }
  $('q').setAttribute('aria-expanded', sug);
  if (mode === 'omni' && prevMode) { if (typed.trim()) renderSuggest(); return; }
  const show = !!mode || isBlank();
  ov.classList.toggle('on', show);
  ov.classList.toggle('dim', isBlank() && !['hist', 'dl', 'set', 'pg'].includes(mode));
  ov.classList.toggle('full', ['hist', 'dl', 'set', 'pg'].includes(mode));
  if (!show) return;
  const under = isBlank() ? startHtml() : '';
  switch (mode) {
    case 'menu': return ovSet(under + menuHtml(), menuHtml());
    case 'ext': return ovSet(under + extMenuHtml(), extMenuHtml());
    case 'ctx': return ovSet(under + ctxHtml(), ctxHtml());
    case 'unlock': return renderUnlock(under);
    case 'media': return renderMedia(under);
    case 'hist': return renderHist();
    case 'dl': return renderDl();
    case 'set': return renderSettings();
    case 'pg': return renderPage();
  }
  if (window.panelHook && panelHook(under)) return;
  ovSet(isBlank() || mode !== 'omni' ? startHtml() : '');
  if (mode === 'omni' && typed.trim()) renderSuggest();
}

let startSeen = false;
function startHtml() {
  const x = act();
  const typing = mode === 'omni' && !!typed.trim(); // le champ de la page montre ce qu'on tape dans la barre d'adresse
  const wasSeen = startSeen; startSeen = true;
  return homeHtml({ x, wasSeen, typing }); // feat_home.js
}

function suggest(raw) {
  const q = raw.trim().toLowerCase(), out = [];
  const url = isAddress(raw); // (search_pure.js: what Enter will do)
  const ci = window.calcItem && calcItem(raw);
  if (ci) out.push(ci); // résultat d'un calcul / d'une conversion : Entrée le copie
  out.push(url ? { k: 'globe', t: raw.trim(), u: raw.trim(), sub: t('q.go') } : { k: C().search === 'google' || !C().search ? 'g' : 'search', t: raw.trim(), u: raw.trim(), sub: t('q.search', { e: engine() }) });
  const seen = new Set();
  for (const [k, list] of [['star', () => S.bm], ['clock', () => H], ['clock', () => histFind(q) || []]]) {
    if (out.length >= 8) break;
    for (const h of list()) {
      if (out.length >= 8) break;
      if (seen.has(h.u) || !((h.t || '') + ' ' + h.u).toLowerCase().includes(q)) continue;
      seen.add(h.u); out.push({ k, t: h.t || host(h.u), u: h.u, sub: host(h.u), f: h.f });
    }
  }
  return out;
}

function renderSuggest() {
  items = suggest(typed);
  const r = $('omni').getBoundingClientRect(), top = $('hdr').offsetHeight, sw = parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--sw')) || 0;
  q.setAttribute('aria-activedescendant', items[sel] ? 'sug-' + sel : '');
  $('sug').innerHTML = `<div class="card" id="sugl" role="listbox" aria-label="${esc(t('sg.list'))}" style="left:${r.left - 6 - sw}px;top:${r.bottom - top + 8}px;width:${r.width + 12}px">`
    + items.map((it, i) => `<button class="row${i === sel ? ' sel' : ''}" role="option" id="sug-${i}" tabindex="-1" aria-selected="${i === sel}" data-i="${i}">${it.f ? icon(it.u, it.f) : I[it.k]}<span class="tt">${esc(it.t)}</span><span class="sub">${esc(it.sub)}</span></button>`).join('') + '</div>';
}

const MENU = { more: store.get('menuMore', false) }; // « Plus d'outils » : ouvert ou fermé, retenu
const row = (c, label, kb, dis, cls, extra) => `<button class="row${cls ? ' ' + cls : ''}" role="menuitem" data-m="${c}"${dis ? ' disabled' : ''}${extra || ''}><span class="tt">${label}</span>${kb === true ? `<span class="chk">${I.check}</span>` : `<span class="kb">${kb || ''}</span>`}</button>`;
function menuHtml() {
  const x = act(), web = x.u && x.u.startsWith('http'), z = Math.round((S.z || 1) * 100);
  return `<div class="card menu" role="menu" aria-label="${esc(t('t.menu'))}" style="right:10px;top:6px;width:300px;max-height:calc(100% - 12px);overflow:auto">`
    + updRow()
    + row('new', t('m.new'), 'Ctrl+T') + row('window', t('m.win'), 'Ctrl+N') + row('private', t('m.privWin'), 'Ctrl+Shift+N') + row('reopen', t('m.reopen'), 'Ctrl+Shift+T', !S.closed)
    + '<div class="hr"></div>'
    + row('star', t(S.star ? 'm.unstar' : 'm.star'), 'Ctrl+D', !x.u) + (window.menuTop ? menuTop(x, web) : '') + row('reader', t('m.reader'), 'F9', !web) + row('translate', t('m.translate'), '', !web) + row('media', t('m.media'), '', !web)
    + row('ab-site', t('m.abSite'), S.abSite && C().ab ? true : '', !web || !C().ab) + row('dark-site', t('m.darkSite'), S.darkSite ? true : '', !web)
    + '<div class="hr"></div>'
    + row('hist', t('m.hist'), 'Ctrl+H') + row('dl', t('m.dl'), 'Ctrl+J') + row('pw', t('m.pw'), '') + (S.extOn ? row('exts', t('m.exts'), '') : '')
    + '<div class="hr"></div>'
    + `<div class="zoom"><span>${t('m.zoom')}</span><button data-z="-1"${!x.u ? ' disabled' : ''} aria-label="${esc(t('a.zoomOut'))}">−</button><button data-z="0"${!x.u ? ' disabled' : ''} title="${esc(t('a.zoom0'))}">${z}%</button><button data-z="1"${!x.u ? ' disabled' : ''} aria-label="${esc(t('a.zoomIn'))}">+</button><button data-m="fullscreen" class="${S.fs ? 'on' : ''}" aria-pressed="${!!S.fs}" title="${esc(t('fs.menu'))} (F11)" aria-label="${esc(t('fs.menu'))}">${I.full}</button></div>`
    + row('print', t('m.print'), 'Ctrl+P', !x.u)
    + `<button class="row more" data-m="more" aria-expanded="${MENU.more}"><span class="tt">${t('m.more')}</span>${I.chev}</button><div class="morel"${MENU.more ? '' : ' hidden'}>`
    + row('speak', t(S.speaking ? 'm.stopSpeak' : 'm.speak'), '', !web) + (window.menuExtra ? menuExtra(x, web) : '') + row('bmbar', t('m.bmbar'), C().bmbar ? true : 'Ctrl+Shift+B') + row('dev', t('m.dev'), 'F12', !x.u) + '</div>'
    + '<div class="hr"></div>'
    + row('settings', t('m.settings'), '')
    + `<div class="foot"><i class="dot"></i>${t('m.saver', { n: S.asleep || 0 })}${S.eco ? ' · Eco' : ''}</div></div>`;
}

function extMenuHtml() {
  const r = $('extBtn').getBoundingClientRect(), sw = parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--sw')) || 0;
  return `<div class="card menu" role="menu" aria-label="${esc(t('m.exts'))}" style="left:${Math.max(6, r.right - 280 - sw)}px;top:6px;width:280px">`
    + (S.exts || []).map((e) => { const on = (C().pinExt || []).includes(e.id); return `<div class="row xrow"><button class="row" style="padding:0;flex:1;min-width:0" role="menuitem" data-xo="${esc(e.id)}" data-page="${esc(e.popup || e.options || '')}" ${e.popup || e.options ? '' : 'disabled'}>${e.icon ? `<img src="${esc(e.icon)}" alt="" width="18" height="18">` : I.puzzle}<span class="tt">${esc(e.name)}</span></button><button class="icb xpinb" data-xside="${esc(e.id)}" data-page="${esc(e.side || e.popup || '')}" ${e.side || e.popup ? '' : 'disabled'} title="${esc(t('x.side'))}" aria-label="${esc(t('x.side'))}">${I.side}</button><button class="icb xpinb${on ? ' on' : ''}" data-xpin="${esc(e.id)}" aria-pressed="${on}" title="${esc(t(on ? 'x.unpin' : 'x.pin'))}" aria-label="${esc(t(on ? 'x.unpin' : 'x.pin'))}">${I.pin}</button></div>`; }).join('')
    + '<div class="hr"></div>' + row('exts', t('m.exts'), '') + '</div>';
}

/* Menu contextuel d'un onglet / d'un groupe */
function ctxHtml() {
  const hh = $('hdr').offsetHeight, sw = parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--sw')) || 0;
  const pos = `left:${Math.max(6, Math.min(ctx.x - sw, innerWidth - sw - 290))}px;top:${Math.max(6, ctx.y - hh)}px;width:280px`;
  if (ctx.g) {
    const g = grp(ctx.g); if (!g) return '';
    return `<div class="card menu" role="dialog" aria-label="${esc(g.name || t('g.unnamed'))}" style="${pos};padding:12px"><input class="inp" id="gname" style="width:100%" value="${esc(g.name)}" placeholder="${esc(t('g.name'))}" aria-label="${esc(t('g.name'))}">`
      + `<div class="sw2" style="margin:12px 2px" role="radiogroup" aria-label="${esc(t('sp.color'))}">${Object.keys(GC).map((k) => `<button style="--c:${GC[k]}" role="radio" aria-checked="${g.color === k}" aria-label="${esc(t('c.' + k))}" title="${esc(t('c.' + k))}" data-gcol="${k}"></button>`).join('')}</div>`
      + '<div class="hr"></div>' + row('grp-ungroup', t('g.ungroup')) + row('grp-close', t('g.close'), '', false, 'red') + '</div>';
  }
  const x = S.tabs.find((y) => y.id === ctx.id) || {};
  const others = S.groups.filter((g) => g.id !== x.g);
  return `<div class="card menu" role="menu" aria-label="${esc(tabName(x))}" style="${pos}">`
    + row('ctx-new', t('ctx.newRight')) + row('pin', t(x.pin ? 'ctx.unpin' : 'ctx.pin')) + row('reload-tab', t('ctx.reload'), '', !x.u) + row('dup', t('ctx.dup'), '', !x.u) + row('tab-window', t('ctx.toWin'), '', S.tabs.length < 2)
    + '<div class="hr"></div>' + row('grp-new', t('ctx.newGroup'))
    + others.map((g) => `<button class="row" role="menuitem" data-m="grp-add" data-g="${g.id}"><span class="ic" style="background:${GC[g.color]}"></span><span class="tt">${esc(t('ctx.toGroup', { g: g.name || t('g.unnamed') }))}</span></button>`).join('')
    + (x.g ? row('grp-rm', t('ctx.ungroup')) : '')
    + (window.ctxExtra ? ctxExtra(x) : '')
    + '<div class="hr"></div>' + row('close-others', t('ctx.others'), '', S.tabs.length < 2) + row('close-right', t('ctx.right'), '', S.tabs.indexOf(x) === S.tabs.length - 1)
    + row('close', t('ctx.close'), 'Ctrl+W') + '</div>';
}
window.renameGroup = (g) => { const el = document.querySelector(`[data-g="${g}"]`); const r = el ? el.getBoundingClientRect() : { left: 100, bottom: 40 }; ctx = { g, x: r.left, y: r.bottom + 4 }; mode = null; setMode('ctx'); setTimeout(() => $('gname')?.focus(), 40); };

/* ---------- Télécharger vidéo / audio (yt-dlp + FFmpeg) ----------
   Le panneau sert tout de suite : les formats proposés ne dépendent pas de l'analyse de la vidéo (yt-dlp met
   plusieurs secondes à démarrer), qui complète ensuite titre, miniature, qualités et liste des formats. */
const MED = { state: 'idle', info: null, url: '', h: 0, all: false, msg: '', tool: '' };
const MEDC = new Map(); // analyses récentes (adresse → infos) : revenir sur une vidéo est instantané
function medProbe(u) {
  const c = MEDC.get(u);
  Object.assign(MED, { url: u, all: false, h: 0, info: c || null, state: c ? 'info' : 'loading' });
  if (!c) send('media-probe', { u });
}
const VIDEO_SITES = /(^|\.)(youtube\.com|youtu\.be|vimeo\.com|dailymotion\.com|twitch\.tv|tiktok\.com|instagram\.com|x\.com|twitter\.com|facebook\.com|reddit\.com|soundcloud\.com|bandcamp\.com|bilibili\.com|rumble\.com|kick\.com|streamable\.com)$/;
const isVideoSite = () => { const u = act().u || ''; return /^https?:/.test(u) && VIDEO_SITES.test(host(u)); };
function openMedia() {
  const u = act().u || '';
  if (!/^https?:/.test(u)) return;
  if (MED.url !== u || MED.state === 'error') medProbe(u);
  setMode('media');
}
// survoler le bouton lance déjà l'analyse : elle a souvent fini au moment du clic
$('mediaBtn').addEventListener('pointerenter', () => { const u = act().u || ''; if (/^https?:/.test(u) && MED.url !== u) medProbe(u); });
window.MEDIA = (v) => {
  if (v.info && v.url) { MEDC.set(v.url, v.info); if (MEDC.size > 8) MEDC.delete(MEDC.keys().next().value); }
  if (v.url && v.url !== MED.url) return; // analyse d'une vidéo qu'on a quittée entre-temps
  MED.state = v.state;
  if (v.info) { MED.info = v.info; MED.h = 0; }
  if (v.msg) MED.msg = v.msg;
  if (v.tool) MED.tool = v.tool;
  if (mode === 'media') renderPanel();
};
const fmtDur = (s) => { s = Math.round(s || 0); const h = Math.floor(s / 3600), m = Math.floor(s / 60) % 60, x = s % 60; return (h ? h + ':' + String(m).padStart(2, '0') : m) + ':' + String(x).padStart(2, '0'); };
function renderMedia(under) {
  const close = `<button class="icb" data-m="close-ov" aria-label="${esc(t('b.close'))}" style="position:absolute;top:12px;right:12px">${I.x}</button>`;
  let body = '';
  const spin = (txt) => `<div class="medwait"><i class="spin" style="width:28px;height:28px;border-width:3px"></i><p>${txt}</p></div>`;
  if (MED.state === 'need') {
    body = `<div class="medhead"><span class="medic">${I.film}</span><div><h3>${t('md.setupT')}</h3><p>${t('md.setupP')}</p></div></div>
      <ul class="medlist"><li><b>yt-dlp</b> · 23 MB — ${t('md.ytdlp')}</li><li><b>FFmpeg</b> · 115 MB — ${t('md.ffmpeg')}</li></ul>
      <p class="mednote">${t('md.legal')}</p>
      <div class="acts"><button class="pill" data-m="close-ov">${t('b.cancel')}</button><button class="pill pri" data-md="install">${t('md.install')}</button></div>`;
  } else if (MED.state === 'installing') body = spin(t('md.installing', { t: MED.tool || 'yt-dlp' }));
  else if (MED.state === 'error') body = `<h3>${t('md.err')}</h3><p class="mednote" style="user-select:text">${esc(MED.msg)}</p><div class="acts"><button class="pill" data-m="close-ov">${t('b.close')}</button><button class="pill pri" data-md="retry">${t('md.retry')}</button></div>`;
  else if (MED.state === 'loading' || (MED.state === 'info' && MED.info)) {
    // pendant l'analyse : titre de l'onglet et formats déjà cliquables (« Meilleure » qualité)
    const i = MED.info, max = i ? i.maxh || 0 : 0;
    const qs = [0, 2160, 1440, 1080, 720, 480, 360].filter((h) => h === 0 || h <= max);
    const chip = (k, label, sub) => `<button class="medfmt" data-md="get" data-k="${k}"><b>${label}</b><span>${sub}</span></button>`;
    const all = i ? (i.formats || []).filter((f) => f.v || f.a).sort((a, b) => (b.h || 0) - (a.h || 0) || (b.abr || 0) - (a.abr || 0)) : [];
    const head = i
      ? `<div class="medinfo">${i.thumb ? `<img src="${esc(i.thumb)}" alt="">` : ''}<div><h3>${esc(i.title)}</h3><p>${esc(i.by || '')}${i.dur ? ' · ' + fmtDur(i.dur) : ''}${i.site ? ' · ' + esc(i.site) : ''}</p></div></div>`
      : `<div class="medinfo"><span class="medthumb" aria-hidden="true"><i class="spin"></i></span><div><h3>${esc(act().t || host(MED.url))}</h3><p>${t('md.loading')}</p></div></div>`;
    body = head + `<div class="medsec"><div class="ghd">${t('md.video')}</div>${qs.length > 1 ? `<div class="seg" role="radiogroup" aria-label="${esc(t('md.quality'))}" style="margin-bottom:10px">${qs.map((h) => `<button role="radio" aria-checked="${MED.h === h}" data-md="h" data-h="${h}">${h ? h + 'p' : t('md.best')}</button>`).join('')}</div>` : ''}
      <div class="medgrid">${chip('mp4', 'MP4', t('md.mp4'))}${chip('webm', 'WEBM', t('md.webm'))}${chip('mkv', 'MKV', t('md.mkv'))}${chip('mov', 'MOV', t('md.mov'))}</div></div>
      <div class="medsec"><div class="ghd">${t('md.audio')}</div><div class="medgrid">${chip('mp3', 'MP3', t('md.mp3'))}${chip('m4a', 'M4A', 'AAC')}${chip('wav', 'WAV', t('md.wav'))}${chip('flac', 'FLAC', t('md.flac'))}${chip('opus', 'OPUS', t('md.opus'))}${chip('ogg', 'OGG', 'Vorbis')}</div></div>
      ${i ? `<button class="pill" data-md="all" style="margin-top:4px">${t('md.all', { n: all.length })} ${MED.all ? '▴' : '▾'}</button>` : ''}
      ${i && MED.all ? `<div class="medall"><table class="nt"><thead><tr><th>ID</th><th>${t('dt.type')}</th><th>${t('md.res')}</th><th>Codec</th><th>${t('dt.size')}</th><th></th></tr></thead><tbody>${all.map((f) => `<tr><td>${esc(f.id)}</td><td>${esc(f.ext)}</td><td>${f.v ? esc(f.res || '') + (f.fps ? ' ' + Math.round(f.fps) + 'fps' : '') : t('md.audioOnly')}</td><td>${esc([f.v ? f.vc : '', f.a ? f.ac : ''].filter((x) => x && x !== 'none').join(' + ').slice(0, 40))}</td><td>${f.size ? fmtB(f.size) : ''}</td><td><button class="mini" data-md="get" data-k="raw" data-f="${esc(f.id)}">${I.chev}</button></td></tr>`).join('')}</tbody></table></div>` : ''}
      <p class="mednote">${t('md.legal')}</p>`;
  }
  ovSet(under + `<div class="modal"><div class="card med" role="dialog" aria-modal="true" aria-label="${esc(t('md.title'))}">${close}${body}</div></div>`, close + body);
}
$('ov').addEventListener('click', (e) => {
  const b = e.target.closest('[data-md]');
  if (!b) return;
  const d = b.dataset;
  if (d.md === 'install') { MED.state = 'installing'; renderPanel(); return send('media-install', { u: MED.url }); }
  if (d.md === 'retry') { MED.state = 'loading'; renderPanel(); return send('media-probe', { u: MED.url }); }
  if (d.md === 'h') { MED.h = +d.h; return renderPanel(); }
  if (d.md === 'all') { MED.all = !MED.all; return renderPanel(); }
  if (d.md === 'get') {
    const i = MED.info || {}; // l'analyse n'est pas forcément finie : la page et son titre suffisent
    send('media-get', { u: i.url || MED.url, kind: d.k, fmt: d.f || '', h: MED.h, title: i.title || act().t || '' });
    toast('md.started');
    setMode('dl');
  }
});

function renderUnlock(under) {
  // déjà affichée : jamais redessinée pendant la saisie du mot de passe
  if (ovLast.mode === 'unlock' && $('ulf') && ovLast.node && ovLast.node.isConnected) return;
  $('ov').innerHTML = under + `<div class="modal"><div class="card" role="dialog" aria-modal="true" aria-labelledby="ult"><h3 id="ult">${t('unlock.t')}</h3><p>${t('unlock.p')}</p>`
    + `<form id="ulf" class="form"><input class="inp" type="password" id="ulp" placeholder="${esc(t('unlock.ph'))}" aria-label="${esc(t('unlock.ph'))}" autocomplete="off"><div class="err" id="ule" role="alert"></div></form>`
    + `<div class="acts">${S.vault && S.vault.hello ? `<button class="pill" id="ulh">${t('hl.use')}</button><span style="flex:1"></span>` : ''}<button class="pill" data-m="close-ov">${t('b.cancel')}</button><button class="pill pri" id="ulb">${t('b.unlock')}</button></div></div></div>`;
  ovLast = { mode: 'unlock', html: '', key: '', node: $('ov').firstElementChild };
  const go = (e) => { e && e.preventDefault(); if ($('ulp').value) send('vault-unlock', { pw: $('ulp').value, save: renderUnlock.save }); };
  $('ulf').onsubmit = go; $('ulb').onclick = go;
  if ($('ulh')) $('ulh').onclick = () => send('hello-unlock', { save: renderUnlock.save });
  setTimeout(() => $('ulp')?.focus(), 30);
  // Windows Hello configuré : demandé tout de suite (le mot de passe maître reste possible)
  if (S.vault && S.vault.hello && !renderUnlock.asked) { renderUnlock.asked = true; send('hello-unlock', { save: renderUnlock.save }); }
}
// the window is left, whatever the way: nothing of it stays, the next one is made anew
function unlockDrop() {
  const p = $('ulp');
  if (p) p.value = '';
  $('ov').innerHTML = '';
  ovLast = { mode: null, html: '', node: null, key: '' };
}
window.vaultRes = (r) => {
  if (r.hello && !r.ok) return; // Windows Hello annulé : on reste sur le mot de passe
  renderUnlock.asked = false;
  if (window.onVaultRes) onVaultRes(r);
  if (mode !== 'unlock') return;
  if (r.ok) setMode(null, true);
  else { $('ule').textContent = pwErr(r.err); $('ulp').select(); }
};
// pourquoi le coffre refuse (vault.rs)
const pwErr = (e) => e === 'wrong' ? t('unlock.wrong') : e === 'short' ? t('pw.short') : TXT.en['pw.e.' + e] ? t('pw.e.' + e) : String(e || '');

function renderHist() {
  const prev = document.querySelector('.hist-q');
  const f = (prev ? prev.value : '').toLowerCase();
  // (en attendant la réponse : ce que la fenêtre connaît déjà)
  const list = (f && histFind(f)) || H.filter((h) => !f || ((h.t || '') + ' ' + h.u).toLowerCase().includes(f));
  let day = '', rows = '';
  for (const h of list.slice(0, 400)) {
    const d = new Date(h.n || 0), lbl = dayLabel(d);
    if (lbl !== day) { day = lbl; rows += `<div class="day">${lbl}</div>`; }
    rows += `<div class="row" style="padding-right:4px"><button class="row" style="padding:0;flex:1;min-width:0" data-u="${esc(h.u)}">${icon(h.u, h.f)}<span class="tt">${esc(h.t || host(h.u))}</span><span class="sub">${esc(host(h.u))}</span></button><span class="when">${d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}</span><button class="icb" data-hrm="${esc(h.u)}" aria-label="${esc(t('b.remove'))}">${I.x}</button></div>`;
  }
  if (!prev) {
    $('ov').innerHTML = `<div class="page"><div class="pgw"><div class="pgh"><h2>${t('hist.title')}</h2><input class="search hist-q" placeholder="${esc(t('hist.search'))}" aria-label="${esc(t('hist.search'))}" spellcheck="false"><button class="pill red" data-m="histdel">${t('hist.clear')}</button><button class="icb" data-m="close-ov" aria-label="${esc(t('b.close'))}">${I.x}</button></div><div class="group hl"></div></div></div>`;
    document.querySelector('.hist-q').oninput = renderHist;
    setTimeout(() => document.querySelector('.hist-q')?.focus(), 30);
  }
  document.querySelector('.hl').innerHTML = rows || `<div class="empty">${t('hist.empty')}</div>`;
  // « Effacer l'historique » : un second clic confirme (comme dans les réglages)
  document.querySelector('[data-m=histdel]').textContent = confirmClear ? t('p.clearConfirm') : t('hist.clear');
}
function dayLabel(d) {
  const n = new Date(); n.setHours(0, 0, 0, 0);
  const diff = Math.round((n - new Date(d).setHours(0, 0, 0, 0)) / 864e5);
  return diff <= 0 ? t('hist.today') : diff === 1 ? t('hist.yesterday') : d.toLocaleDateString(LANG, { weekday: 'long', day: 'numeric', month: 'long' });
}

const fmtB = (b) => {
  const u = LANG === 'fr' ? ['Go', 'Mo', 'ko', 'o'] : ['GB', 'MB', 'kB', 'B'], n = (v, d) => v.toLocaleString(LANG, { minimumFractionDigits: d, maximumFractionDigits: d });
  return b >= 1e9 ? `${n(b / 1e9, 1)} ${u[0]}` : b >= 1e6 ? `${n(b / 1e6, 1)} ${u[1]}` : b >= 1e3 ? `${n(b / 1e3, 0)} ${u[2]}` : `${b || 0} ${u[3]}`;
};
const dlBtnHtml = (a, id, label, ic, cls) => `<button class="icb${cls || ''}" data-dl="${a}" data-id="${id}" aria-label="${esc(label)}" title="${esc(label)}">${ic}</button>`;
const dlPct = (d) => d.total > 0 ? Math.min(100, d.recv / d.total * 100) : 0;
// vitesse : moyenne glissante entre deux nouvelles de la progression
const DLV = new Map();
function dlSpeed(l) {
  const now = performance.now();
  for (const d of l) {
    if (d.state !== 'run' || d.paused) { DLV.delete(d.id); continue; }
    const p = DLV.get(d.id);
    if (!p) DLV.set(d.id, { t: now, r: d.recv || 0, v: 0 });
    else if (now - p.t >= 900) { const v = Math.max(0, (d.recv || 0) - p.r) / (now - p.t) * 1000; DLV.set(d.id, { t: now, r: d.recv || 0, v: p.v ? p.v * .6 + v * .4 : v }); }
  }
}
function dlRate(d) {
  const v = (DLV.get(d.id) || {}).v;
  if (!v || v < 1) return '';
  return ` · ${fmtB(v)}/s` + (d.total > d.recv ? ` · ${t('dl.left', { t: fmtSec(Math.max(1, (d.total - d.recv) / v)) })}` : '');
}
const dlStatus = (d) => (d.state === 'run' ? `${fmtB(d.recv)}${d.total > 0 ? ' / ' + fmtB(d.total) : ''}${d.paused ? ' · ' + t('dl.paused') : dlRate(d)}` : d.state === 'done' ? `${t('dl.done')} · ${fmtB(d.total || d.recv)}` : t('dl.fail')) + ' · ' + host(d.url);
// téléchargement par un lien qui a échoué : son adresse peut être redemandée (guard::dl_can_retry)
const dlAgain = (d) => d.state === 'fail' && !d.media && /^https?:/.test(d.url || '');
const dlExt = (n) => { const m = /\.([a-z0-9]{1,4})$/i.exec(n || ''); return m ? `<span class="dlx" aria-hidden="true">${esc(m[1].toUpperCase())}</span>` : `<span class="dlx" aria-hidden="true">${I.file}</span>`; };
// pop : dans la bulle, la place manque pour « Retirer de la liste »
function dlRow(d, pop) {
  // (the video downloads are made by a tool that cannot pause; nor can a file opened in a new tab, dlwatch.rs)
  const acts = d.state === 'run' ? (d.media || d.mute ? '' : d.paused ? dlBtnHtml('go', d.id, t('dl.go'), I.play) : dlBtnHtml('pause', d.id, t('dl.pause'), I.pause)) + dlBtnHtml('cancel', d.id, t('dl.cancel'), I.x, ' red')
    : (d.state === 'done' ? dlBtnHtml('show', d.id, t('dl.show'), I.folder) : dlAgain(d) ? `<button class="mini" data-dl="retry" data-id="${d.id}">${t('md.retry')}</button>` : '') + (pop === true ? '' : dlBtnHtml('rm', d.id, t('dl.rm'), I.x));
  const name = d.state === 'done' ? `<button class="dlgo" data-dl="open" data-id="${d.id}" title="${esc(t('dl.open'))}">${esc(d.name)}</button>` : `<b>${esc(d.name)}</b>`;
  return `<div class="row dlr${d.state === 'run' || d.state === 'done' ? '' : ' bad'}${d.paused ? ' paused' : ''}" data-dlid="${d.id}">${dlExt(d.name)}<div class="meta">${name}<span>${esc(dlStatus(d))}</span>${d.state === 'run' ? `<div class="bar2"><i style="width:${dlPct(d)}%"></i></div>` : ''}</div>${acts}</div>`;
}
function renderDl() {
  ovSet(`<div class="page"><div class="pgw"><div class="pgh"><h2>${t('dl.title')}</h2><button class="pill" data-m="dl-clear"${DLS.length ? '' : ' disabled'}>${t('dl.clear')}</button><button class="icb" data-m="close-ov" aria-label="${esc(t('b.close'))}">${I.x}</button></div><div class="group">${DLS.map((d) => dlRow(d)).join('') || `<div class="empty">${t('dl.empty')}</div>`}</div></div></div>`);
}
/* Bulle des téléchargements sous le bouton : les 4 derniers, ouverte au début d'un téléchargement ou par le bouton.
   Ouverte toute seule, elle se referme seule (vite une fois tout terminé), jamais pendant qu'on la survole. */
const DLP = { auto: false, t0: 0, timer: 0 };
const dlPop = () => `<div class="dlpop"><h3 class="ph3">${t('dl.title')}</h3><div class="group">${DLS.slice(0, 4).map((d) => dlRow(d, true)).join('') || `<div class="empty">${t('dl.empty')}</div>`}</div>`
  + `<button class="dlall" data-m="dl">${t('dl.all')}<kbd>Ctrl+J</kbd></button></div>`;
const dlPopOpen = () => mode === 'pop' && POP.html === dlPop;
function openDlPop(auto) {
  Object.assign(DLP, { auto, t0: Date.now() });
  openPop(dlPop);
  clearTimeout(DLP.timer);
  const tick = () => {
    if (!dlPopOpen()) return;
    const age = Date.now() - DLP.t0, run = DLS.some((d) => d.state === 'run');
    if (DLP.auto && !document.querySelector('#ov .pop:hover') && (age > 8000 || (!run && age > 3500))) return setMode(null);
    DLP.timer = setTimeout(tick, 600);
  };
  DLP.timer = setTimeout(tick, 600);
}
// uBlock Origin Lite was added by Plume (ubol.rs): said once, quietly, with where to switch it off
// ce que Plume Web a à dire de lui-même (recover.rs, store.rs, engine.rs) : onglets à restaurer, copie utilisée, moteur relancé…
function noteBar() {
  const b = S.bar;
  if (!b || ONB.on) return '';
  const act = b.k === 'lost' ? 'b.restoreTabs' : b.k === 'held' ? 'b.restart' : '';
  return `<span class="ii">${b.k === 'crash' || b.k === 'lost' ? I.clock : I.alert}</span><span class="msg">${t('bar.' + b.k, { n: b.n || 0 })}</span>`
    + (act ? `<button class="pill pri" data-bar="go" data-bk="${b.k}">${t(act)}</button>` : '')
    + `<button class="icb" data-bar="no" data-bk="${b.k}" aria-label="${esc(t('b.close'))}">${I.x}</button>`;
}

function ubolBar() {
  if (!S.ubol || !S.ubol.note || !C().onboarded || ONB.on) return '';
  return `<span class="ii">${I.puzzle}</span><span class="msg">${t('ub.bar')}</span><button class="pill pri" data-m="ubol-ext">${t('ub.open')}</button>`
    + `<button class="icb" data-m="ubol-seen" aria-label="${esc(t('b.close'))}">${I.x}</button>`;
}

// rappel « navigateur par défaut » : version installée, pas encore par défaut, au plus une fois par semaine
function defBar() {
  const c = C();
  if (!S.installed || S.isDefault || c.defAsk === false || !c.onboarded || ONB.on || act().p) return '';
  if (Date.now() - (+c.defLast || 0) < 7 * 864e5) return '';
  return `<span class="ii">${I.globe}</span><span class="msg">${t('def.bar')}</span><button class="pill pri" data-m="def-set">${t('def.btn')}</button>`
    + `<button class="pill" data-m="def-later">${t('def.later')}</button><button class="pill" data-m="def-never">${t('def.never')}</button>`;
}

// where a click opens an address, as in every browser: Ctrl or the middle button behind, with Shift in front, Shift alone in a window
const howOf = (e) => (e.button === 1 || e.ctrlKey ? (e.shiftKey ? 'front' : 'behind') : e.shiftKey ? 'window' : '');
// how: '' this tab, 'front', 'behind' or 'window'
function go(u, how) {
  if (!u.trim()) return;
  const pg = /^plume:\/\/([\w-]+)/i.exec(u.trim());
  if (pg && window.openPage) { typed = ''; prevMode = null; $('sug').innerHTML = ''; $('q').blur(); mode = null; return openPage(pg[1].toLowerCase()); }
  if (how) {
    send('open', { u, how });
    // (behind: the list or the menu stays, to open others)
    if (how !== 'behind') { if (mode === 'omni') leaveOmni(false); else if (mode) setMode(null); q.blur(); }
    return;
  }
  mode = null; prevMode = null; typed = ''; $('sug').innerHTML = ''; $('q').blur(); barIs(false); send('go', { u });
}

/* ---------- Barre d'adresse ---------- */
const q = $('q');
let barU = null; // what the field held when it got the focus
// tells Plume whether the keyboard is in the address bar (its menu, menus.rs). Not by focus and blur alone: they do not come while
// the window is not the active one.
let inBar = false;
const barIs = (v) => { if (v !== inBar) send('bar-in', { v: inBar = v }); };
document.addEventListener('mousedown', (e) => { if (e.target.closest(FIELDS)) barIs(e.target === q); }, true);
document.addEventListener('focusin', (e) => barIs(e.target === q));
q.addEventListener('focus', () => {
  q.value = barU = act().u || ''; q.select(); typed = '';
  barIs(true);
  if (['set', 'hist', 'dl'].includes(mode)) prevMode = mode;
  setMode('omni');
});
// Quitter la barre d'adresse : retour au panneau ouvert avant (même section, même défilement)
function leaveOmni(focusPage) {
  typed = ''; $('sug').innerHTML = '';
  if (prevMode) { mode = prevMode; prevMode = null; }
  else if (mode === 'omni') setMode(null, focusPage);
  showUrl();
}
q.addEventListener('blur', () => setTimeout(() => {
  if (document.activeElement === q) return;
  barIs(false);
  if (mode === 'omni') leaveOmni(false); else showUrl();
}, 150));
q.addEventListener('input', (e) => {
  typed = q.value; sel = 0;
  if (e.inputType === 'insertText' && q.selectionStart === q.value.length) {
    const s = q.value.toLowerCase();
    if (s.length > 1 && !s.includes(' ')) {
      const hit = [...S.bm, ...H].map((h) => host(h.u)).find((h) => h.startsWith(s));
      if (hit && hit !== s) { q.value = q.value + hit.slice(s.length); q.setSelectionRange(s.length, q.value.length); typed = q.value; }
    }
  }
  renderPanel();
});
q.addEventListener('keydown', (e) => {
  if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
    if (!items.length || !typed.trim()) return;
    e.preventDefault();
    sel = (sel + (e.key === 'ArrowDown' ? 1 : items.length - 1)) % items.length;
    renderSuggest();
  } else if (e.key === 'Enter') {
    e.preventDefault();
    if (items[sel] && items[sel].calc) { copyText(items[sel].calc.replace(/[  ]/g, ' '), ['calc-copied']); return; }
    // Alt+Enter: in a new tab (an empty one is used as it is)
    go(sel > 0 && items[sel] ? items[sel].u : q.value, e.altKey && !isBlank() ? 'front' : '');
  } else if (e.key === 'Escape') {
    e.preventDefault(); leaveOmni(true); q.blur();
  }
});
$('omni').addEventListener('mousedown', (e) => {
  if (e.target === $('omni')) {
    e.preventDefault();
    // à côté d'une icône (au-dessus, en dessous, dans l'espace entre deux) : c'est l'icône, pas la saisie
    const r = q.getBoundingClientRect();
    if (e.button === 0 && (e.clientX < r.left || e.clientX > r.right)) {
      const near = [...$('omni').querySelectorAll('.ob')].map((b) => [b, b.getBoundingClientRect()]).filter(([, br]) => br.width)
        .map(([b, br]) => [b, Math.max(0, br.left - e.clientX, e.clientX - br.right)]).sort((a, b) => a[1] - b[1])[0];
      if (near && near[1] <= 8) { near[0].click(); return; }
    }
    q.focus();
  }
  // bouclier, QR, lecteur, favori… : pas de prise de focus, sinon la barre se met en mode saisie, cache ces icônes et le clic se perd
  else if (e.target.closest('.ob')) e.preventDefault();
});

/* ---------- Clics ---------- */
document.addEventListener('mousedown', (e) => {
  if (e.target.closest('#sug .row[data-i],[data-fake]')) e.preventDefault();
  // clic dans l'interface → la popup d'extension se ferme (sauf sur son propre bouton)
  if (S.popup && !e.target.closest('[data-xo]')) { S.popup = false; send('popup-close'); }
});
document.addEventListener('click', (e) => {
  if (e.target.closest('#onb,#dt')) return;
  const fe = e.target.closest('[data-f]');
  if (fe && window.featClick && featClick(fe.dataset.f, fe, e)) { e.preventDefault(); return; } // data-f d'un module (pas les formats vidéo)
  if (e.target.closest('[data-fake]')) return q.focus();
  const spb = e.target.closest('[data-sp]');
  if (spb) return send(spb.dataset.sp);
  const xs = e.target.closest('[data-xside]');
  if (xs) { setMode(null); send('ext-open', { id: xs.dataset.xside, page: xs.dataset.page, how: 'side' }); return; }
  const xp = e.target.closest('[data-xpin]');
  if (xp) { const l = C().pinExt || [], id = xp.dataset.xpin; send('set', { k: 'pinExt', v: l.includes(id) ? l.filter((x) => x !== id) : [...l, id] }); return; }
  const el = e.target.closest('[data-c],[data-x],[data-del],[data-hrm],[data-u],[data-i],[data-m],[data-z],[data-g],[data-gcol],[data-info],[data-bar],[data-upd],[data-dl],[data-xo],#new,#vnew,#vcol,#back,#fwd,#reload,#star,#menuBtn,#shield,#siteBtn,#readerBtn,#extBtn,#dlBtn,#mediaBtn');
  if (!el) { if (e.target === $('ov') && mode) setMode(null, true); return; }
  if (el.closest('.set') && !el.dataset.m) return; // les réglages gèrent leurs propres clics
  const d = el.dataset;
  if (d.c) return send(d.c);
  if (d.x) { e.stopPropagation(); return send('close', { id: +d.x }); }
  if (d.del) { e.stopPropagation(); return send('bmdel', { u: d.del }); }
  if (d.hrm) { HF.l = HF.l.filter((h) => h.u !== d.hrm); return send('histrm', { u: d.hrm }); }
  if (d.info) return send('info', { a: d.info, i: +(d.i || 0) });
  if (d.bar) return d.bar === 'go' && d.bk === 'held' ? send('restart') : send('bar', { k: d.bk, a: d.bar });
  if (d.upd) return updAct(d.upd);
  if (d.dl) { send('dl-' + d.dl, { id: +d.id }); if (['open', 'show'].includes(d.dl) && dlPopOpen()) setMode(null); return; }
  if (d.xo) {
    const anchor = el.classList.contains('xpin') ? el : $('extBtn');
    if (mode) setMode(null);
    return send('ext-open', { id: d.xo, page: d.page, how: 'popup', x: anchor.getBoundingClientRect().right });
  }
  if (d.gcol) { send('grp-set', { g: ctx.g, color: d.gcol }); return; }
  if (d.i && mode === 'omni') { const it = items[+d.i]; if (it && it.calc) { copyText(it.calc.replace(/[  ]/g, ' '), ['calc-copied']); return; } return it && go(it.u, howOf(e)); }
  if (d.u) return go(d.u, howOf(e));
  if (d.z) return send('zoom', { d: +d.z });
  if (d.g && !d.m) { const g = grp(+d.g); if (g) send('grp-set', { g: g.id, col: !g.col }); return; }
  if (d.m) return menuAction(d.m, d);
  switch (el.id) {
    case 'new': case 'vnew': return send('new');
    case 'vcol': store.set('vtn', !store.get('vtn', false)); return applyCfg();
    case 'back': return send('back');
    case 'fwd': return send('fwd');
    case 'reload': return send(act().l ? 'stop' : 'reload');
    case 'star': return window.favBubble ? favBubble() : send('star');
    case 'shield': return C().privReport && window.openPriv ? (mode === 'pop' && !SI.open ? setMode(null, true) : openPriv()) : setMode(mode === 'menu' ? null : 'menu', true);
    case 'siteBtn': return siteToggle(e);
    case 'readerBtn': return send('reader');
    case 'mediaBtn': return openMedia();
    case 'extBtn': return setMode(mode === 'ext' ? null : 'ext', true);
    case 'dlBtn': return dlPopOpen() || mode === 'dl' ? setMode(null) : openDlPop(false);
    case 'menuBtn': return setMode(mode === 'menu' ? null : 'menu', true);
  }
});
function menuAction(m, d) {
  const id = ctx && ctx.id;
  const close = () => setMode(null, true);
  switch (m) {
    case 'hist': return setMode('hist');
    case 'dl': return setMode('dl');
    case 'settings': return setMode('set');
    case 'update': setMode(null); return updInstall();
    case 'update-restart': setMode(null); return send('update-restart');
    case 'media': mode = null; return openMedia();
    case 'pw': SET.sec = 'pw'; return setMode('set');
    case 'exts': SET.sec = 'ext'; return setMode('set');
    case 'ubol-ext': send('ubol-seen'); SET.sec = 'ext'; return setMode('set');
    case 'ubol-seen': return send('ubol-seen');
    // dans l'onglet d'une page plume://, fermer sa page ferme l'onglet
    case 'more': MENU.more = !MENU.more; store.set('menuMore', MENU.more); return renderPanel();
    case 'close-ov': if (pgMode(pgName(act().u)) === mode && (mode !== 'pg' || PG.name === pgName(act().u))) return send('close', { id: S.a }); return closeBack();
    case 'clear': if (!confirmClear) { confirmClear = true; return renderPanel(); } break;
    case 'histdel': if (!confirmClear) { confirmClear = true; return renderHist(); } confirmClear = false; send('histdel'); return renderHist();
    case 'dl-clear': return send('dl-clear');
    case 'def-set': case 'def-later': case 'def-never': return send(m);
    case 'ctx-new': close(); send('act', { id }); return send('new');
    case 'reload-tab': case 'dup': case 'close-others': case 'close-right': case 'grp-new': case 'tab-window': case 'pin': close(); return send(m, { id });
    case 'close': close(); return send('close', { id });
    case 'grp-add': close(); return send('grp-add', { id, g: +d.g });
    case 'grp-rm': close(); return send('grp-add', { id, g: 0 });
    case 'grp-ungroup': case 'grp-close': { const g = ctx.g; close(); return send(m, { g }); }
  }
  if (window.featAction && featAction(m, d, id)) return;
  send(m);
  close();
}
// Clic droit : menu des onglets / groupes ; clic molette : fermer / ouvrir en arrière-plan
const FIELDS = 'textarea,input:not([type=checkbox],[type=radio],[type=range],[type=color],[type=file],[type=button],[type=submit])';
document.addEventListener('contextmenu', (e) => {
  if (e.target.closest(FIELDS)) return; // (a field: cut, copy, paste… from WebView2, menus.rs)
  e.preventDefault();
  const tb = e.target.closest('.tab,.vtab,.vpin'), g = e.target.closest('.gchip,.vgrp');
  if (tb) { ctx = { id: +tb.dataset.id, x: e.clientX, y: e.clientY }; mode = null; setMode('ctx'); }
  else if (g) { ctx = { g: +g.dataset.g, x: e.clientX, y: e.clientY }; mode = null; setMode('ctx'); }
});
document.addEventListener('change', (e) => { if (e.target.id === 'gname') send('grp-set', { g: ctx.g, name: e.target.value.trim().slice(0, 30) }); });
document.addEventListener('keydown', (e) => {
  if (e.target.id === 'gname' && e.key === 'Enter') { e.target.blur(); setMode(null, true); }
});
document.addEventListener('auxclick', (e) => {
  if (e.button !== 1) return;
  const tb = e.target.closest('.tab,.vtab'); if (tb) return send('close', { id: +tb.dataset.id });
  const s = mode === 'omni' && e.target.closest('#sug .row[data-i]'), it = s && items[+s.dataset.i];
  if (it) return it.u ? go(it.u, howOf(e)) : undefined;
  const u = e.target.closest('[data-u]'); if (u) go(u.dataset.u, howOf(e));
});
// Clavier : Échap ferme, flèches dans les menus et les onglets
const CARDS = ['menu', 'ctx', 'ext', 'pop', 'modal', 'media', 'unlock']; // panneaux qui gardent le focus
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && mode && mode !== 'omni') { closeBack(); return; }
  // menus et petites fenêtres : flèches, Début, Fin, première lettre ; Tab reste dedans
  const card = CARDS.includes(mode) && [...document.querySelectorAll('#ov .card')].pop(), txt = /INPUT|TEXTAREA|SELECT/.test(e.target.tagName || '');
  if (card && e.key === 'Tab' && !e.ctrlKey && !e.altKey) {
    const l = tabbable(card), i = l.indexOf(document.activeElement);
    if (l.length && (i < 0 || i === (e.shiftKey ? 0 : l.length - 1))) { e.preventDefault(); l[e.shiftKey ? l.length - 1 : 0].focus(); }
  }
  if (card && !txt && card.contains(e.target)) {
    const rows = [...card.querySelectorAll('.row:not(div),.zoom button,.xrow button,.sirow')].filter(shown), i = rows.indexOf(document.activeElement), n = rows.length;
    let to = -1;
    if (e.key === 'ArrowDown') to = (i + 1) % n; else if (e.key === 'ArrowUp') to = i < 0 ? n - 1 : (i + n - 1) % n;
    else if (e.key === 'Home') to = 0; else if (e.key === 'End') to = n - 1;
    else if ((e.key === 'ArrowLeft' || e.key === 'ArrowRight') && document.activeElement.closest('.zoom,.xrow')) to = Math.max(0, Math.min(n - 1, i + (e.key === 'ArrowLeft' ? -1 : 1)));
    else if (/^[\p{L}\p{N}]$/u.test(e.key) && !e.ctrlKey && !e.altKey && card.getAttribute('role') === 'menu') for (let k = 1; k <= n && to < 0; k++) if (norm(rows[(i + k) % n].textContent.trim()).startsWith(norm(e.key))) to = (i + k) % n;
    if (to >= 0 && n) { e.preventDefault(); rows[to].focus(); }
  }
  const tb = e.target.closest && e.target.closest('[role=tab]');
  if (tb) {
    if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); send('act', { id: +tb.dataset.id }); }
    if (['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown'].includes(e.key)) {
      e.preventDefault();
      const all = [...tb.parentNode.querySelectorAll('[role=tab]')], i = all.indexOf(tb);
      all[(i + (e.key === 'ArrowRight' || e.key === 'ArrowDown' ? 1 : all.length - 1)) % all.length]?.focus();
    }
    if (e.key === 'Delete') send('close', { id: +tb.dataset.id });
  }
});

/* ---------- Fenêtre : déplacer, agrandir, redimensionner ---------- */
document.querySelectorAll('.rz').forEach((r) => r.addEventListener('mousedown', (e) => { e.preventDefault(); send('resize', { d: r.dataset.d }); }));
for (const id of ['top', 'tabs', 'spacer', 'bar', 'bmb', 'brand', 'info']) {
  $(id).addEventListener('mousedown', (e) => {
    if ((e.target !== $(id) && !(id === 'brand' && e.target.closest('#brand'))) || e.button !== 0) return;
    e.preventDefault();
    send(e.detail === 2 ? 'max' : 'drag');
  });
}

/* ---------- Onglets : activer au clic, réordonner par glisser (les autres s'écartent pour montrer la place),
   ou lâcher hors de la bande pour ouvrir l'onglet dans une nouvelle fenêtre ---------- */
const TEAR = 32; // px hors de la bande d'onglets à partir desquels l'onglet se détache
let tabsHold = 0; // fin de l'animation de dépôt : pas de nouveau rendu des onglets avant
const tabMove = (vert, px) => px ? (vert ? `translateY(${px}px)` : `translateX(${px}px)`) : '';
// les autres onglets s'écartent devant l'onglet glissé ; c = son centre (Infinity : il quitte la bande, le vide se referme)
function tabsShift(d, c) {
  const a = d.vert ? 'top' : 'left', z = d.vert ? 'height' : 'width', r = d.rects;
  let gap = Infinity;
  for (let i = 1; i < r.length; i++) { const g = r[i][a] - r[i - 1][a] - r[i - 1][z]; if (g >= 0) gap = Math.min(gap, g); }
  const size = r[d.from][z] + (gap === Infinity ? 0 : gap);
  let k = d.from;
  d.els.forEach((el, i) => {
    if (i === d.from) return;
    const mid = r[i][a] + r[i][z] / 2;
    const px = i > d.from && c > mid ? -size : i < d.from && c < mid ? size : 0;
    if (px < 0) k = Math.max(k, i); else if (px > 0) k = Math.min(k, i);
    el.style.transform = tabMove(d.vert, px);
  });
  d.k = k;
}
// fin de glisser : plus de décalage ni d'état « glissé »
function tabsDrop(d) {
  d.list.classList.remove('sorting');
  d.el.classList.remove('drag', 'tear');
  for (const c of d.els) c.style.transform = '';
  d.el.style.transform = '';
}
// FLIP : après le nouveau rendu, chaque onglet glisse depuis l'endroit où on le voyait
function tabsSettle(list, vert, seen) {
  for (const c of list.querySelectorAll('.tab,.vtab')) {
    const p = seen.get(c.dataset.id);
    if (p == null) continue;
    const r = c.getBoundingClientRect(), px = p - (vert ? r.top : r.left);
    if (Math.abs(px) < 1) continue;
    c.style.transition = 'none';
    c.style.transform = tabMove(vert, px);
    c.getBoundingClientRect(); // position de départ appliquée
    c.style.transition = 'transform .2s var(--ease)';
    c.style.transform = '';
  }
  tabsHold = performance.now() + 220;
  setTimeout(() => { tabsHold = 0; renderTabs(); renderSide(); }, 230);
}
for (const listId of ['tabs', 'vlist']) {
  const list = $(listId), vert = listId === 'vlist';
  const tabsOf = () => [...list.querySelectorAll('.tab,.vtab')];
  const center = (d, dp) => { const r = d.rects[d.from]; return vert ? r.top + r.height / 2 + dp : r.left + r.width / 2 + dp; };
  list.addEventListener('pointerdown', (e) => {
    const tb = e.target.closest('.tab,.vtab,.vpin');
    if (!tb || e.button !== 0 || e.target.closest('.x')) return;
    const id = +tb.dataset.id;
    if (id !== S.a) send('act', { id });
    const els = tabsOf();
    drag = { id, el: tb, p0: vert ? e.clientY : e.clientX, moved: false, vert, list, els, rects: els.map((c) => c.getBoundingClientRect()), from: els.indexOf(tb), out: false, box: list.getBoundingClientRect() };
    drag.k = drag.from;
    // capture sur la bande elle-même : l'activation redessine les onglets, et l'onglet capturé disparaîtrait
    // (on perdrait alors la souris dès qu'elle sort de l'en-tête)
    list.setPointerCapture(e.pointerId);
  });
  const isOut = (d, e) => (vert ? Math.max(d.box.left - e.clientX, e.clientX - d.box.right) : Math.max(d.box.top - e.clientY, e.clientY - d.box.bottom)) > TEAR;
  list.addEventListener('pointermove', (e) => {
    if (!drag || drag.list !== list) return;
    const d = drag, dp = (vert ? e.clientY : e.clientX) - d.p0, out = isOut(d, e);
    if (!d.moved && Math.abs(dp) < 6 && !out) return;
    if (!d.moved) {
      // le clic a pu redessiner les onglets (activation) : on reprend les éléments affichés
      d.els = tabsOf();
      d.el = list.querySelector(`[data-id="${d.id}"]`) || d.el;
      d.from = d.k = d.els.indexOf(d.el);
      d.el.classList.add('drag');
      list.classList.add('sorting');
    }
    d.moved = true;
    // seul onglet de la fenêtre : c'est la fenêtre entière qui suit la souris (lâchée sur la barre d'onglets
    // d'une autre fenêtre, elle la rejoint)
    if (out && S.tabs.length < 2) { tabsDrop(d); drag = null; send('drag', { tab: true }); return; }
    if (out !== d.out) { d.out = out; d.el.classList.toggle('tear', out); if (!out) send('tab-over', { id: d.id, end: true }); }
    // hors de la bande : une autre fenêtre de Plume sous la souris montre où l'onglet arriverait
    if (out && performance.now() - (d.overAt || 0) > 50) { d.overAt = performance.now(); send('tab-over', { id: d.id }); }
    d.el.style.transform = tabMove(vert, dp);
    if (d.from >= 0) tabsShift(d, out ? Infinity : center(d, dp));
  });
  const endDrag = (e) => {
    if (!drag || drag.list !== list) return;
    const d = drag; drag = null;
    if (!d.moved) return;
    // lâché hors de la bande (là où on lâche, pas seulement là où on est passé) : l'onglet rejoint la fenêtre
    // dont la barre d'onglets est sous la souris, sinon il s'ouvre dans une nouvelle fenêtre, sous la souris
    const wasOut = d.out;
    d.out = e.type === 'pointerup' && isOut(d, e);
    if (wasOut && !d.out) send('tab-over', { id: d.id, end: true });
    if (d.out && S.tabs.length > 1) {
      d.el.style.visibility = 'hidden';
      list.classList.remove('sorting');
      send('tab-window', { id: d.id, tear: true });
      setTimeout(() => { renderTabs(); renderSide(); }, 800); // si l'onglet est resté (refusé), il revient
      return;
    }
    const seen = new Map(tabsOf().map((c) => { const r = c.getBoundingClientRect(); return [c.dataset.id, vert ? r.top : r.left]; }));
    tabsDrop(d);
    if (d.from >= 0 && d.k !== d.from && !d.out) {
      const target = +d.els[d.k].dataset.id, i = S.tabs.findIndex((x) => x.id === d.id), to = S.tabs.findIndex((x) => x.id === target);
      if (i >= 0 && to >= 0) {
        S.tabs.splice(to, 0, S.tabs.splice(i, 1)[0]); // affiché tout de suite ; Rust confirme (groupes, épinglés)
        send('move', { id: d.id, to });
      }
    }
    renderTabs(); renderSide();
    tabsSettle(list, vert, seen);
  };
  list.addEventListener('pointerup', endDrag);
  list.addEventListener('pointercancel', endDrag);
}
// Onglet d'une autre fenêtre glissé au-dessus de nos onglets : un trait montre où il arriverait. Lâché, il rejoint
// cette fenêtre : Rust l'ajoute à la fin, puis on le place ici à l'endroit visé.
const tabSlot = (els, x, y, vert) => els.findIndex((e) => { const r = e.getBoundingClientRect(); return vert ? y < r.top + r.height / 2 : x < r.left + r.width / 2; });
window.tabOver = (x, y) => {
  let m = $('tabins');
  if (x == null) { if (m) m.classList.remove('on'); return; }
  const vert = C().tabs === 'v', els = [...$(vert ? 'vlist' : 'tabs').querySelectorAll('.tab,.vtab')];
  if (!els.length) return;
  if (!m) { m = document.createElement('i'); m.id = 'tabins'; document.body.appendChild(m); }
  const k = tabSlot(els, x, y, vert), r = els[k < 0 ? els.length - 1 : k].getBoundingClientRect();
  m.classList.toggle('v', vert);
  Object.assign(m.style, vert
    ? { left: r.left + 'px', width: r.width + 'px', top: (k < 0 ? r.bottom + 1 : r.top - 3) + 'px', height: '' }
    : { top: r.top + 'px', height: r.height + 'px', left: (k < 0 ? r.right + 1 : r.left - 3) + 'px', width: '' });
  m.classList.add('on');
};
window.tabDropped = (id, x, y) => {
  tabOver();
  const vert = C().tabs === 'v', list = $(vert ? 'vlist' : 'tabs'), els = [...list.querySelectorAll('.tab,.vtab')];
  const others = els.filter((e) => +e.dataset.id !== id), k = tabSlot(others, x, y, vert);
  const i = S.tabs.findIndex((t) => t.id === id);
  if (i < 0) return;
  const to = k < 0 ? i : S.tabs.findIndex((t) => t.id === +others[k].dataset.id);
  const seen = new Map(els.map((e) => { const r = e.getBoundingClientRect(); return [e.dataset.id, vert ? r.top : r.left]; }));
  seen.set(String(id), vert ? y - 15 : x - 40); // il glisse depuis l'endroit où on l'a lâché
  if (to !== i) S.tabs.splice(to, 0, S.tabs.splice(i, 1)[0]);
  send('move', { id, to }); // même à la fin : Rust règle son groupe d'après ses nouveaux voisins
  renderTabs(); renderSide();
  tabsSettle(list, vert, seen);
};

/* ---------- Dimensions de l'en-tête / barre latérale / DevTools → Rust ---------- */
let lastDim = '';
function sendH() {
  const vt = C().tabs === 'v';
  const w = vt ? (store.get('vtn', false) ? 56 : 240) : 0;
  const dh = window.DT && DT.open ? DT.h : 0;
  document.documentElement.style.setProperty('--sw', w + 'px');
  document.documentElement.style.setProperty('--dh', dh + 'px');
  const h = $('hdr').offsetHeight;
  document.documentElement.style.setProperty('--h', h + 'px');
  const k = `${h}|${w}|${dh}`;
  if (k !== lastDim) { lastDim = k; send('h', { h, w, dh }); }
}
new ResizeObserver(sendH).observe($('hdr'));
addEventListener('resize', () => { if (mode === 'omni' && typed.trim()) renderSuggest(); renderTabs(); });
matchMedia('(prefers-color-scheme: light)').addEventListener('change', applyCfg);

/* ---------- Écran de démarrage & assistant de bienvenue ---------- */
const IMP = { list: null, sel: new Set(), h: true, b: true, busy: false, done: null };
window.IMPL = (l) => { IMP.list = l; IMP.sel = new Set(l.map((x) => x.id)); if (ONB.on) renderOnb(); if (window.renderImp) renderImp(); };
const ONB = { on: false, step: 0, name: '', mode: 'full' };
// dernière étape : navigateur par défaut (version installée, pas déjà par défaut)
const onbDef = () => !!S.installed && !S.isDefault;
function renderOnb() {
  const el = $('onb');
  // le choix du moteur (feat_search.js) est une étape entre le mode et l'import : ONB.se
  const here = ONB.se ? 'se' : ONB.step;
  const dots = `<div class="steps" aria-hidden="true">${[0, 1, ...(window.onbSearchHtml ? ['se'] : []), 2, ...(onbDef() ? [3] : [])].map((i) => `<i class="${i === here ? 'on' : ''}"></i>`).join('')}</div>`;
  let html = '';
  if (ONB.step === 3) {
    html = `<div class="defbig" aria-hidden="true">${I.globe}</div><h1>${t('onb.defT')}</h1><p class="l">${t('onb.defSub')}</p>`
      + `<div class="acts"><button class="pill" data-o="def-later">${t('def.later')}</button><button class="pill pri" data-o="def-set">${t('onb.defBtn')}</button></div>`;
  } else if (ONB.step === 0) {
    // the language, preselected: the one chosen for Plume (Plume Suite), otherwise Windows', otherwise English (uiLang)
    html = `<label class="olang">${I.globe}<select id="onblang" aria-label="${esc(t('g.lang'))}${LANG === 'en' ? '' : ' / Language'}">${plumeLangs().map(([k, l]) => `<option value="${k}" lang="${k}"${LANG === k ? ' selected' : ''}>${l}</option>`).join('')}</select></label><br>${logo()}<h1>${t('onb.hi')}</h1><p class="l">${t('onb.hiSub')}</p>`
      + `<form id="onbf"><label class="sr" for="onbn">${t('onb.name')}</label><input class="inp" id="onbn" maxlength="40" placeholder="${esc(t('onb.name'))}" value="${esc(ONB.name)}" autocomplete="given-name"></form>`
      + `<div class="acts" style="margin-top:22px"><button class="pill pri" data-o="next">${t('b.next')}</button></div>`;
  } else if (ONB.step === 1 && ONB.se && window.onbSearchHtml) {
    html = onbSearchHtml();
  } else if (ONB.step === 1) {
    const card = (m, ic, list, tag) => `<button class="mode" role="radio" aria-checked="${ONB.mode === m}" data-om="${m}"><b>${ic}${t('f.' + m)}</b><span class="tag">${t(tag)}</span><ul>${list.map((k) => `<li>${t(k)}</li>`).join('')}</ul></button>`;
    html = `<h1>${t('onb.modeT')}</h1><p class="l">${t('onb.modeSub')}</p><div class="modes" role="radiogroup">`
      + card('ultra', svg('<path d="M9 1.5 3.5 9H8l-1 5.5L12.5 7H8z"/>'), ['onb.u1', 'onb.u2', 'onb.u3', 'onb.u4'], 'onb.uTag')
      + card('full', svg('<path d="m8 2 1.8 3.8 4.2.5-3.1 2.9.8 4.1L8 11.3l-3.7 2 .8-4.1L2 6.3l4.2-.5z"/>'), ['onb.f1', 'onb.f2', 'onb.f3', 'onb.f4'], 'onb.fTag')
      + `</div><div class="acts"><button class="pill" data-o="back">${t('b.back')}</button><button class="pill pri" data-o="next">${t('b.next')}</button></div>`
      + (ONB.mode === 'ultra' ? `<p class="small">${t('onb.later')}</p>` : '');
  } else {
    if (!IMP.list) send('imp-detect');
    const list = IMP.list || [];
    if (IMP.busy) {
      // Animation : les navigateurs choisis envoient favoris et historique vers Plume
      const src = list.filter((x) => IMP.sel.has(x.id)).slice(0, 3);
      html = `<h1>${t('onb.impRun')}</h1><p class="l">${t('onb.impRunSub')}</p>`
        + `<div class="flow" role="img" aria-label="${esc(t('i.running'))}"><div class="src">${src.map((x, i) => bTile(x, `animation-delay:${i * 0.2}s`)).join('')}</div>`
        + `<div class="lane"><i></i><i class="it">${I.star}</i><i></i><i class="it">${I.clock}</i><i></i><i class="it">${I.star}</i></div><div class="dst">${logo()}</div></div>`
        + `<p class="impstat" aria-live="polite">${t('i.running')}</p>`;
    } else if (IMP.done) {
      const e = IMP.done.errors || [];
      html = `<div class="okbig" aria-hidden="true"><svg viewBox="0 0 24 24"><path d="m5 12.5 4.5 4.5L19 7.5"/></svg></div><h1>${t('onb.impOk')}</h1>`
        + `<div class="impnums"><div><b data-count="${IMP.done.b}">0</b><span>${t('i.fav')}</span></div><div><b data-count="${IMP.done.h}">0</b><span>${t('i.hist')}</span></div></div>`
        + (e.length ? `<p class="small" style="margin:-10px 0 18px">${t('i.errors')} ${esc(e.join(' · '))}</p>` : '')
        + `<div class="acts"><button class="pill pri" data-o="finish">${t('b.next')}</button></div>`;
    } else {
      const rows = list.length ? list.map((x) => `<label class="bcard">${bTile(x)}<span class="nm"><b>${esc(x.browser)}</b><span>${esc(x.profile)}</span></span><input type="checkbox" class="rchk" data-imp="${x.id}" ${IMP.sel.has(x.id) ? 'checked' : ''}></label>`).join('')
        : `<div class="empty">${IMP.list ? t('i.none') : '…'}</div>`;
      html = `<h1>${t('onb.impT')}</h1><p class="l">${t('onb.impSub')}</p><div class="implist">${rows}</div>`
        + `<div class="acts"><button class="pill" data-o="back">${t('b.back')}</button>`
        + (list.length ? `<button class="pill" data-o="finish">${t('b.skip')}</button><button class="pill pri" data-o="imp" ${IMP.sel.size ? '' : 'disabled'}>${t('b.import')}</button>` : `<button class="pill pri" data-o="finish">${t('b.next')}</button>`)
        + '</div>';
    }
  }
  el.innerHTML = `<div class="onbcap"><i class="dr" data-oc="drag"></i><button data-oc="min" aria-label="${esc(t('t.min'))}">&#xE921;</button><button data-oc="quit" class="cl" aria-label="${esc(t('t.close'))}">&#xE8BB;</button></div><div class="box">${html}${dots}</div>`;
  countUp(el);
  if (ONB.step === 0) {
    const n = $('onbn'); setTimeout(() => { if (document.activeElement !== $('onblang')) n.focus(); }, 50);
    n.oninput = () => (ONB.name = n.value);
    $('onbf').onsubmit = (e) => { e.preventDefault(); ONB.step = 1; renderOnb(); };
  }
}
$('onb').addEventListener('mousedown', (e) => { if (e.target.dataset.oc === 'drag' && e.button === 0) { e.preventDefault(); send(e.detail === 2 ? 'max' : 'drag'); } });
$('onb').addEventListener('click', (e) => {
  const oc = e.target.closest('button[data-oc]'); if (oc) return send(oc.dataset.oc);
  const b = e.target.closest('[data-o],[data-om]');
  if (!b) return;
  if (b.dataset.om) { ONB.mode = b.dataset.om; return renderOnb(); }
  const o = b.dataset.o;
  const seStep = !!window.onbSearchHtml;
  if (o === 'next') { if (ONB.step === 1 && !ONB.se && seStep) ONB.se = true; else { ONB.se = false; ONB.step++; } }
  if (o === 'back') { if (ONB.se) ONB.se = false; else if (ONB.step === 2 && seStep) { ONB.step = 1; ONB.se = true; } else ONB.step--; }
  if (o === 'imp') { IMP.busy = true; IMP.done = null; IMP.t0 = performance.now(); send('imp-run', { ids: [...IMP.sel], h: true, b: true }); }
  if (o === 'finish') { if (ONB.step !== 2 || !onbDef()) return finishOnb(); ONB.step = 3; }
  // Paramètres Windows › Applications par défaut › Plume (ou plus tard) : l'assistant se termine
  if (o === 'def-set' || o === 'def-later') { send(o); return finishOnb(); }
  renderOnb();
});
$('onb').addEventListener('change', (e) => {
  // the language switch: the whole page changes at once (and the choice is kept, like in Settings)
  if (e.target.id === 'onblang') { const v = e.target.value; send('set', { k: 'lang', v }); C().lang = v; applyCfg(); renderOnb(); return $('onblang').focus(); }
  const id = e.target.dataset.imp; if (id != null) { e.target.checked ? IMP.sel.add(+id) : IMP.sel.delete(+id); renderOnb(); } });
function finishOnb() {
  const name = ONB.name.trim();
  send('onboard', { name, mode: ONB.mode });
  ONB.on = false;
  $('onb').classList.remove('on');
  // Animation de bienvenue (plus longue que le démarrage normal)
  const sp = document.createElement('div');
  sp.id = 'splash'; sp.className = 'welcome';
  sp.innerHTML = `<div class="in">${logo()}<h1>${esc(name ? t('onb.welcome', { n: name }) : t('onb.welcome0'))}<span>${t('onb.ready')}</span></h1><i class="ld"></i></div>`;
  document.body.appendChild(sp);
  setTimeout(() => sp.classList.add('out'), 3800);
  setTimeout(() => { sp.remove(); lastOvr = ''; send('ov', { v: false, f: !isBlank() }); if (isBlank()) focusBar(); }, 4260);
}

$('splashLogo').outerHTML = logo();
$('brand').innerHTML = logo() + '<span>Plume</span>';
const t0 = performance.now();
let splashDone = false;
function endSplash() {
  if (splashDone) return;
  splashDone = true;
  $('splash').classList.add('out');
  if (!C().onboarded) {
    ONB.on = true; $('onb').classList.add('on'); renderOnb();
  }
  // la page n'apparaît qu'une fois le fondu terminé (pas de coupure)
  setTimeout(() => { $('splash')?.remove(); lastOvr = ''; if (!mode && !ONB.on) send('ov', { v: false, f: !isBlank() }); else sendOvr(); }, 460);
}

/* ---------- Favoris : glisser-déposer pour changer leur place ---------- */
let bmDrag = -1, bmFold = false;
document.addEventListener('dragstart', (e) => {
  const t = e.target.closest && e.target.closest('[data-bi]');
  if (!t) return;
  bmDrag = +t.dataset.bi; bmFold = !!t.dataset.fold;
  e.dataTransfer.effectAllowed = 'move';
  e.dataTransfer.setData('text/plain', t.dataset.u);
  setTimeout(() => t.classList.add('dragging'), 0);
});
document.addEventListener('dragover', (e) => {
  const t = e.target.closest && e.target.closest('[data-bi]');
  if (bmDrag < 0 || !t) return;
  e.preventDefault();
  document.querySelectorAll('[data-bi].over').forEach((x) => x !== t && x.classList.remove('over'));
  t.classList.add('over');
});
document.addEventListener('drop', (e) => {
  const t = e.target.closest && e.target.closest('[data-bi]');
  if (bmDrag < 0 || !t) return;
  e.preventDefault();
  const to = +t.dataset.bi, b = S.bm[bmDrag], into = t.dataset.fold;
  if (to === bmDrag || !b) return;
  // a favorite dropped on a folder goes into it; a folder moves whole
  if (into && !bmFold) { if (b.d !== into) send('bm-set', { u: b.u, t: b.t, d: into }); } else send('bm-move', { from: bmDrag, to, whole: bmFold });
});
// Lien (ou fichier local) lâché depuis l'extérieur de l'interface (une page, une autre application) : jamais une
// navigation de l'interface elle-même. Sur la barre d'onglets → nouvel onglet ; sur la page de démarrage d'un onglet
// vide → cet onglet. Plume vérifie ensuite l'adresse (http, https, fichier local seulement).
const dropUrl = (dt) => {
  const l = (dt.getData('text/uri-list') || '').split(/\r?\n/).map((x) => x.trim()).find((x) => x && !x.startsWith('#'));
  const u = l || (dt.getData('text/plain') || '').trim();
  return /^(https?:\/\/|file:\/\/\/)/i.test(u) && !/\s/.test(u) ? u : '';
};
document.addEventListener('dragover', (e) => {
  if (bmDrag >= 0 || drag) return;
  e.preventDefault();
  e.dataTransfer.dropEffect = 'copy';
});
document.addEventListener('drop', (e) => {
  if (bmDrag >= 0 || drag) return;
  e.preventDefault();
  const u = dropUrl(e.dataTransfer);
  if (!u) return;
  const strip = e.target.closest && e.target.closest('#hdr,#side');
  if (isBlank() && !strip) send('go', { u, drop: true });
  else send('open', { u, drop: true });
});
document.addEventListener('dragend', () => {
  bmDrag = -1;
  document.querySelectorAll('[data-bi].over,[data-bi].dragging').forEach((x) => x.classList.remove('over', 'dragging'));
});

/* ---------- Mises à jour : à chaque démarrage (désactivable), Plume compare sa version à la dernière publiée
   sur GitHub, puis télécharge, vérifie (SHA-256) et installe la nouvelle version en un clic.
   Sans nouvelles depuis 10 s (GitHub surchargé), la barre et les réglages le disent et proposent GitHub. ---------- */
const UPD = { tag: '', page: '', state: '', pct: 0, err: '', hide: false, recv: false, slow: false, manual: false };
const UPD_SLOW = 1e4;
const verNum = (v) => String(v || '').replace(/^v/, '').split(/[.-]/).slice(0, 3).map((x) => parseInt(x, 10) || 0);
const newer = (a, b) => { const x = verNum(a), y = verNum(b); for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] > y[i]; return false; };
const updBusy = () => UPD.state === 'downloading' || UPD.state === 'installing';
const updTag = (v) => String(v || '').replace(/^v/i, '').replace(/[^\w.+-]/g, ''); // affiché tel quel : « Plume 0.6.1 »
const updPage = () => UPD.page || `https://github.com/${S.repo}/releases/latest`;
function updRender() { render(); if (mode === 'set') renderSettings(true); }
// chien de garde : rien de neuf depuis 10 s pendant une vérification ou un téléchargement → « GitHub tarde »
function updWatch() {
  clearTimeout(updWatch.t); UPD.slow = false;
  if (UPD.state === 'checking' || UPD.state === 'downloading') updWatch.t = setTimeout(() => { UPD.slow = true; updRender(); }, UPD_SLOW);
}
// force : « Vérifier » / « Réessayer » ; sinon la vérification du démarrage (une seule par lancement de Plume)
function checkUpdate(force) {
  if (!S.version || updBusy() || UPD.state === 'ready' || (!force && C().updates === false)) return;
  if (force) Object.assign(UPD, { manual: true, hide: false });
  if (force || !UPD.tag) { UPD.state = 'checking'; UPD.err = ''; updWatch(); updRender(); }
  send('update-check', force ? {} : { auto: true });
}
window.UPDS = (o) => {
  if (o.tag != null) o.tag = updTag(o.tag); // un échec n'apporte pas de version : on garde celle qu'on connaît
  const check = ['available', 'latest', 'error'].includes(o.state);
  // vérification finie pendant l'installation (ou après) : elle ne remplace rien
  if (check && (updBusy() || UPD.state === 'ready')) return;
  // vérification automatique en échec alors qu'une version est annoncée : on garde l'annonce
  if (o.state === 'error' && !UPD.manual && UPD.tag) return;
  if (o.state === 'latest') o.tag = '';
  if (o.state === 'ready' && UPD.state !== 'ready') { UPD.hide = false; toast('upd-ready', { v: o.tag }); }
  if (o.state === 'failed') UPD.hide = false;
  if (o.state === 'available' || o.state === 'latest') Object.assign(UPD, { manual: false, err: '' });
  Object.assign(UPD, o);
  updWatch(); updRender();
};
function updInstall() {
  if (!S.installed) return send('open', { u: updPage() });
  Object.assign(UPD, { state: 'downloading', pct: 0, err: '', recv: false, hide: false });
  updWatch(); updRender();
  send('update-install');
}
function updAct(a) {
  if (a === 'install') return updInstall();
  if (a === 'check') return checkUpdate(true);
  if (a === 'restart') return send('update-restart');
  if (a === 'page') return send('open', { u: updPage() });
  if (a === 'later') {
    const s = UPD.state;
    if (s === 'available') store.set('updLater', UPD.tag);
    else if (s !== 'checking') UPD.hide = true;
    if (s === 'failed' || s === 'error') UPD.state = UPD.tag ? 'available' : '';
    UPD.manual = false;
    render();
  }
}
function updLabel() {
  const s = UPD.state, v = UPD.tag, e = esc(UPD.err || '');
  const txt = s === 'checking' ? t('u.checking') : s === 'error' ? t('u.error', { e }) : s === 'latest' ? t('u.latest')
    : s === 'downloading' ? (UPD.recv ? t('u.downloading', { v, p: UPD.pct || 0 }) : t('u.connecting'))
    : s === 'installing' ? t('u.installing', { v }) : s === 'ready' ? t('u.ready', { v }) : s === 'failed' ? t('u.failed', { e }) : t('u.avail', { v });
  return UPD.slow ? `${txt} <span>${t('u.slow')}</span>` : txt;
}
// progression ; avant les premières données (vérification, connexion) la barre va et vient
const updProg = () => `<span class="upbar${UPD.recv || UPD.state === 'installing' ? '' : ' wait'}" aria-hidden="true"><i style="width:${UPD.pct || 0}%"></i></span>`;
// barre sous la barre d'adresse : vérification demandée, nouvelle version, progression, échec, redémarrage
function updBar() {
  const s = UPD.state;
  if (UPD.hide) return '';
  if (s === 'checking' || s === 'error') { if (!UPD.manual) return ''; }
  else if (!UPD.tag || !['available', 'downloading', 'installing', 'ready', 'failed'].includes(s)) return '';
  if (s === 'available' && store.get('updLater', '') === UPD.tag) return '';
  const gh = `<button class="pill" data-upd="page">${t('u.manual')}</button>`;
  const btns = s === 'ready' ? `<button class="pill pri" data-upd="restart">${t('u.restart')}</button>`
    : s === 'failed' ? `<button class="pill pri" data-upd="install">${t('u.retry')}</button>${gh}`
    : s === 'error' ? `<button class="pill pri" data-upd="check">${t('u.retry')}</button>${gh}`
    : s === 'available' ? `<button class="pill pri" data-upd="install">${t(S.installed ? 'u.install' : 'u.get')}</button><button class="pill" data-upd="page">${t('u.notes')}</button>`
    : (UPD.slow ? gh : '') + updProg();
  const close = updBusy() ? '' : `<button class="icb" data-upd="later" aria-label="${esc(t('u.later'))}">${I.x}</button>`;
  return `<span class="ii up">${I.upd}</span><span class="msg">${updLabel()}</span>${btns}${close}`;
}
function updRow() {
  const s = UPD.state, hr = '<div class="hr"></div>';
  if (s === 'ready') return row('update-restart', t('u.restartMenu', { v: UPD.tag }), '', false, 'updrow') + hr;
  if (updBusy()) return row('noop', updLabel(), '', true, 'updrow') + hr;
  return UPD.tag ? row('update', t('u.menu', { v: UPD.tag }), '', false, 'updrow') + hr : '';
}
// une fenêtre ouverte après la vérification du démarrage a déjà reçu son résultat (UPDS au chargement)
setTimeout(() => { if (!UPD.state) checkUpdate(false); }, 8000);
