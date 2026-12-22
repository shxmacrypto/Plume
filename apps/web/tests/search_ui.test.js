// Le moteur de recherche dans l'interface : liste des moteurs, moteur personnalisé (validation, messages, ce qui est
// envoyé à Rust), nom d'un moteur hostile affiché comme du texte, palette, choix au premier démarrage, recherche
// d'un site. L'interface est assemblée comme build.rs le fait et ouverte dans un Edge sans fenêtre (profil jetable,
// file:// seulement, rien ne sort de la machine).        node --test tests/search_ui.test.js
const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { spawnSync } = require('node:child_process');

const APP = path.join(__dirname, '..');
const EDGE = ['C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', 'C:/Program Files/Microsoft/Edge/Application/msedge.exe']
  .find((p) => fs.existsSync(p));

function uiHtml() {
  const rs = fs.readFileSync(path.join(APP, 'build.rs'), 'utf8');
  const list = rs.slice(rs.indexOf('const UI: &[&str] = &['), rs.indexOf('];', rs.indexOf('const UI: &[&str]')));
  const parts = [...list.matchAll(/^\s*"((?:[^"\\]|\\.)*)",\s*$/gm)].map((m) => m[1].replace(/\\"/g, '"'));
  return parts.map((p) => (p.startsWith('@') ? fs.readFileSync(path.join(APP, p.slice(1)), 'utf8') : p)).join('');
}

const P = `"' data-xss="1"><plume-xss data-xss="1"></plume-xss><img src="x:" data-xss="1" onerror="__XSS.push(1)">`;
const PRELUDE = `<script>window.__MSG = []; window.__XSS = []; window.ipc = { postMessage(m) { try { __MSG.push(JSON.parse(m)); } catch {} } };</script>`;

const DRIVER = `<script>
(() => {
  const P = ${JSON.stringify(P).replace(/</g, '\\u003c')};
  const R = { errors: [] };
  const msgs = (c) => __MSG.filter((m) => m.c === c);
  const sets = () => msgs('set').map((m) => [m.k, m.v]);
  const xss = () => document.querySelectorAll('plume-xss, [data-xss]').length;
  const st = (cfg, extra) => Object.assign({ tabs: [{ id: 1, u: 'https://www.wiki.example/wiki/Page', t: 'Page' }], a: 1, bm: [], groups: [], exts: [], vault: {},
    cfg: Object.assign({ onboarded: true, palette: true, lang: 'en', search: 'google', searchName: '', searchUrl: '' }, cfg) }, extra || {});
  const step = (name, fn) => { try { R[name] = fn(); } catch (e) { R.errors.push(name + ': ' + (e && e.stack || e)); } };
  const general = () => { SET.sec = 'general'; SET.find = ''; mode = null; setMode('set'); return document.querySelector('#ov .set'); };
  const submit = (url, name) => { $('srchu').value = url; $('srchu').dispatchEvent(new Event('input')); if (name != null) { $('srchn').value = name; $('srchn').dispatchEvent(new Event('input')); }
    $('srchf').requestSubmit(); return ($('srche') || {}).textContent || ''; };

  step('names', () => {
    const out = {};
    for (const [k, cfg] of [['google', {}], ['plume', { search: 'plume' }], ['startpage', { search: 'startpage' }],
      ['customOk', { search: 'custom', searchName: 'Fake', searchUrl: 'http://127.0.0.1:9541/?q=%s' }],
      ['customBad', { search: 'custom', searchName: 'Fake', searchUrl: 'javascript:alert(%s)' }]]) { U(st(cfg)); out[k] = [engine(), $('q').placeholder]; }
    return out;
  });
  step('list', () => {
    U(st({})); general();
    const s = $('srchsel');
    return { opts: [...s.options].map((o) => [o.value, o.textContent]), sel: s.value, form: !!$('srchf') };
  });
  step('pickCustomEmpty', () => {
    __MSG.length = 0; const s = $('srchsel'); s.value = 'custom'; s.dispatchEvent(new Event('change', { bubbles: true }));
    return { form: !!$('srchf'), sets: sets() };
  });
  step('bad', () => {
    const out = {};
    for (const [k, u] of [['empty', ''], ['scheme', 'javascript:alert(%s)'], ['none', 'https://e.test/?q='], ['twice', 'https://e.test/?q=%s&r=%s'],
      ['cred', 'https://u:p@e.test/?q=%s'], ['host', 'https://%s.e.test/'], ['space', 'https://e.test/?q=%s x']]) {
      __MSG.length = 0; out[k] = [submit(u), sets().length, $('srchu').getAttribute('aria-invalid')];
    }
    return out;
  });
  step('save', () => {
    __MSG.length = 0; const e = submit('  http://127.0.0.1:9541/find?q=%s  ', ' Fake engine ');
    return { err: e, sets: sets() };
  });
  step('pickOther', () => { __MSG.length = 0; const s = $('srchsel'); s.focus(); s.value = 'mojeek'; s.dispatchEvent(new Event('change', { bubbles: true }));
    return { sets: sets(), form: !!$('srchf'), sel: $('srchsel').value, focus: document.activeElement && document.activeElement.id }; });
  step('hostileName', () => {
    U(st({ search: 'custom', searchName: P, searchUrl: 'http://127.0.0.1:9541/?q=%s' })); general(); const a = xss();
    setMode(null); mode = 'omni'; typed = 'abc'; renderSuggest(); const b = xss();
    return { settings: a, suggest: b, xss: __XSS.length };
  });
  step('french', () => {
    U(st({ lang: 'fr' })); general(); const s = $('srchsel'); s.value = 'custom'; s.dispatchEvent(new Event('change', { bubbles: true }));
    return { opt: [...$('srchsel').options].find((o) => o.value === 'plume').textContent, err: submit('ftp://e.test/%s'), ph: (U(st({ lang: 'fr', search: 'plume' })), $('q').placeholder) };
  });
  step('palette', () => {
    U(st({})); __MSG.length = 0; openPalette(); PAL.q = 'node.js'; const it = palItems().find((g) => g[0] === 'pl.web');
    it[1][0].run(); setMode(null);
    return { label: it[1][0].label, sent: msgs('search') };
  });
  step('onboarding', () => {
    const s = st({ onboarded: false }); U(s); ONB.on = true; ONB.step = 1; ONB.se = false; $('onb').classList.add('on'); renderOnb();
    __MSG.length = 0;
    document.querySelector('#onb [data-o=next]').click();
    const cards = [...document.querySelectorAll('#onb [data-ose]')].map((b) => [b.dataset.ose, b.getAttribute('aria-checked')]);
    const title = document.querySelector('#onb h1').textContent, dots = document.querySelectorAll('#onb .steps i').length;
    document.querySelector('#onb [data-ose=ddg]').click();
    const after = document.querySelector('#onb [data-ose=ddg]').getAttribute('aria-checked');
    document.querySelector('#onb [data-o=next]').click(); const stepAfterNext = [ONB.step, !!ONB.se];
    document.querySelector('#onb [data-o=back]').click(); const stepAfterBack = [ONB.step, !!ONB.se];
    document.querySelector('#onb [data-o=back]').click(); const stepBack2 = [ONB.step, !!ONB.se];
    ONB.on = false; $('onb').classList.remove('on');
    return { cards, title, dots, after, sets: sets(), stepAfterNext, stepAfterBack, stepBack2 };
  });
  step('siteSearch', () => {
    U(st({})); setMode(null);
    const menu = (setMode('menu'), !!document.querySelector('#ov [data-m="se-add"]')); setMode(null);
    __MSG.length = 0;
    siteSearchFound({ t: 'https://www.wiki.example/s?q={searchTerms}' }, 'https://www.wiki.example/wiki/Page'); const unasked = mode;
    featAction('se-add', {}, 0); const asked = msgs('site-search').length;
    siteSearchFound({ t: 'https://evil.test/s?q={searchTerms}' }, 'https://www.wiki.example/wiki/Page'); const evil = [mode, $('toast').textContent];
    featAction('se-add', {}, 0);
    siteSearchFound({ t: 'https://www.wiki.example/w/index.php?search={searchTerms}&title=Special%3ASearch' }, 'https://www.wiki.example/wiki/Page');
    const ok = [mode, $('srchu') && $('srchu').value, $('srchn') && $('srchn').value, sets().length];
    return { menu, unasked, asked, evil, ok };
  });
  setTimeout(() => {
    R.xss = __XSS.length;
    const pre = document.createElement('pre'); pre.id = '__res'; pre.textContent = JSON.stringify(R);
    document.documentElement.appendChild(pre);
  }, 1200);
})();
</script>`;

test('search engine settings, first run, palette and site search in the interface', { skip: !EDGE && 'Microsoft Edge not installed' }, () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'plume-search-ui-'));
  try {
    const html = uiHtml().replace('<body>', '<body>' + PRELUDE).replace(/<\/body><\/html>$/, DRIVER + '</body></html>');
    const file = path.join(dir, 'ui.html');
    fs.writeFileSync(file, html);
    const r = spawnSync(EDGE, ['--headless=new', '--edge-skip-compat-layer-relaunch', '--disable-gpu', '--no-first-run', '--no-default-browser-check', '--disable-extensions',
      '--mute-audio', `--user-data-dir=${path.join(dir, 'profile')}`, '--virtual-time-budget=8000', '--dump-dom',
      'file:///' + file.replace(/\\/g, '/')], { encoding: 'utf8', timeout: 90000, windowsHide: true, maxBuffer: 64 << 20 });
    const m = /<pre id="__res"[^>]*>([^<]*)<\/pre>/.exec(r.stdout || '');
    assert.ok(m, 'driver result in the dumped document; stderr: ' + String(r.stderr).slice(-600));
    const R = JSON.parse(m[1].replace(/&quot;/g, '"').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&'));
    console.log(JSON.stringify(R, null, 1));
    assert.deepEqual(R.errors, []);
    // noms affichés : Plume dit d'où viennent les résultats ; un moteur personnalisé invalide = Google (comme Rust)
    assert.deepEqual(R.names.google, ['Google', 'Search Google or type a URL']);
    assert.deepEqual(R.names.plume, ['DuckDuckGo', 'Search DuckDuckGo or type a URL']);
    assert.equal(R.names.startpage[0], 'Startpage');
    assert.deepEqual(R.names.customOk, ['Fake', 'Search Fake or type a URL']);
    assert.equal(R.names.customBad[0], 'Google');
    // la liste
    assert.deepEqual(R.list.opts.map((o) => o[0]), ['google', 'bing', 'ddg', 'brave', 'ecosia', 'qwant', 'startpage', 'mojeek', 'plume', 'custom']);
    assert.ok(R.list.opts.some(([k, l]) => k === 'plume' && l === 'Plume (results by DuckDuckGo)'));
    assert.equal(R.list.sel, 'google');
    assert.equal(R.list.form, false);
    // « Personnalisé » sans adresse : le formulaire, et le moteur ne change pas encore
    assert.deepEqual(R.pickCustomEmpty, { form: true, sets: [] });
    // messages en clair, rien n'est envoyé
    const B = R.bad;
    assert.deepEqual(B.empty, ['Type the address of the results page.', 0, 'true']);
    assert.deepEqual(B.scheme, ['The address must start with https:// or http://.', 0, 'true']);
    assert.deepEqual(B.none, ['Put %s where your search words go, for example https://example.com/search?q=%s', 0, 'true']);
    assert.deepEqual(B.twice, ['Use %s only once.', 0, 'true']);
    assert.deepEqual(B.cred, ['The address must not contain a user name or a password.', 0, 'true']);
    assert.deepEqual(B.host, ['%s must come after the site name, not inside it.', 0, 'true']);
    assert.deepEqual(B.space, ['The address must not contain spaces.', 0, 'true']);
    // enregistré : l'adresse d'abord, puis le nom, puis le moteur
    assert.deepEqual(R.save, { err: '', sets: [['searchUrl', 'http://127.0.0.1:9541/find?q=%s'], ['searchName', 'Fake engine'], ['search', 'custom']] });
    // un autre moteur : envoyé, et le formulaire disparaît tout de suite (le choix garde le focus)
    assert.deepEqual(R.pickOther, { sets: [['search', 'mojeek']], form: false, sel: 'mojeek', focus: 'srchsel' });
    // un nom hostile reste du texte
    assert.deepEqual(R.hostileName, { settings: 0, suggest: 0, xss: 0 });
    // français
    assert.equal(R.french.opt, 'Plume (résultats DuckDuckGo)');
    assert.equal(R.french.err, "L'adresse doit commencer par https:// ou http://.");
    assert.equal(R.french.ph, 'Rechercher avec DuckDuckGo ou saisir une adresse');
    // palette : une vraie recherche, même pour un texte qui ressemble à une adresse
    assert.equal(R.palette.label, 'Search Google for “node.js”');
    assert.deepEqual(R.palette.sent, [{ c: 'search', q: 'node.js' }]);
    // premier démarrage : une étape entre le mode et l'import ; la carte cochée est le réglage actuel
    const O = R.onboarding;
    assert.equal(O.title, 'Your search engine');
    assert.deepEqual(O.cards, [['google', 'true'], ['ddg', 'false'], ['plume', 'false'], ['brave', 'false'], ['qwant', 'false'], ['startpage', 'false']]);
    assert.ok(O.dots >= 4);
    assert.equal(O.after, 'true');
    assert.deepEqual(O.sets, [['search', 'ddg']]);
    assert.deepEqual(O.stepAfterNext, [2, false]);
    assert.deepEqual(O.stepAfterBack, [1, true]);
    assert.deepEqual(O.stepBack2, [1, false]);
    // recherche d'un site : seulement sur demande, seulement le même site, la personne enregistre elle-même
    const SS = R.siteSearch;
    assert.equal(SS.menu, true);
    assert.equal(SS.unasked, null);
    assert.equal(SS.asked, 1);
    assert.deepEqual(SS.evil, [null, 'Plume found no search box it can add on this page.']);
    assert.deepEqual(SS.ok, ['set', 'https://www.wiki.example/w/index.php?search=%s&title=Special%3ASearch', 'wiki.example', 0]);
    assert.equal(R.xss, 0);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
