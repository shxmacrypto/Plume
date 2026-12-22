// Everything a web page controls (title, address, site name, favicon, file names, console output...) is shown in
// Plume's interface as text, never as markup. The interface is assembled exactly like build.rs does, opened in a
// headless Edge (no window, a throwaway profile, file:// only, nothing leaves the machine), fed hostile data through
// every panel that shows page data, and the resulting document is searched for anything the data could have added.
// node --test tests/ui_inject.test.js        (skipped when Microsoft Edge is not installed)
const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { spawnSync } = require('node:child_process');

const APP = path.join(__dirname, '..');
const EDGE = ['C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', 'C:/Program Files/Microsoft/Edge/Application/msedge.exe']
  .find((p) => fs.existsSync(p));

// the interface's one document, in build.rs order (the list is read from build.rs so the two never differ)
function uiHtml() {
  const rs = fs.readFileSync(path.join(APP, 'build.rs'), 'utf8');
  const list = rs.slice(rs.indexOf('const UI: &[&str] = &['), rs.indexOf('];', rs.indexOf('const UI: &[&str]')));
  const parts = [...list.matchAll(/^\s*"((?:[^"\\]|\\.)*)",\s*$/gm)].map((m) => m[1].replace(/\\"/g, '"'));
  assert.ok(parts.length > 10, 'build.rs UI list read');
  return parts.map((p) => (p.startsWith('@') ? fs.readFileSync(path.join(APP, p.slice(1)), 'utf8') : p)).join('');
}

// attribute break, element injection and a script that would run: each one leaves a trace the driver counts
const P = `"' data-xss="1"><plume-xss data-xss="1"></plume-xss><img src="x:" data-xss="1" onerror="__XSS.push(1)"><script>__XSS.push(2)</script>`;

const PRELUDE = `<script>window.ipc = { postMessage() {} }; window.__XSS = [];</script>`;

// runs after the interface's own script, in the same global scope (its const/let/functions are visible)
const DRIVER = `<script>
(() => {
  const P = ${JSON.stringify(P).replace(/</g, '\\u003c')};
  const U1 = 'https://evil.example/' + encodeURIComponent(P) + '?q=' + P;
  const U2 = 'not a url ' + P;
  const res = { steps: [], errors: [] };
  const count = () => document.querySelectorAll('plume-xss, [data-xss], script:not([data-ok])').length;
  document.querySelectorAll('script').forEach((s) => s.setAttribute('data-ok', ''));
  const step = (name, fn) => {
    try { fn(); } catch (e) { res.errors.push(name + ': ' + (e && e.message)); }
    res.steps.push([name, count()]);
  };
  const cfg = { tabs: 'h', bmbar: true, onboarded: true, ab: true, privReport: true, containers: true, notes: true, sessions: true,
    tabSearch: true, palette: true, readLater: true, spaces: true, contList: [{ id: 1, name: P, color: 'blue' }] };
  const tab = (id, u, t, x) => Object.assign({ id, u, t, f: u + '/favicon.ico', l: false }, x || {});
  const state = () => ({
    tabs: [tab(1, U1, P, { g: 1, c: 1 }), tab(2, U2, P, { g: 1 }), tab(3, U1, P, { pin: true }), tab(4, U1, P, { s: true, nt: 1 })],
    a: 1, cfg, groups: [{ id: 1, name: P, color: 'blue', col: false }], bm: [{ u: U1, t: P, f: U1 }, { u: U2, t: P }],
    exts: [{ id: P, name: P, icon: U1, popup: P, options: P, side: P }], vault: {}, closed: 1, version: '1.9.0',
    spaces: [{ id: 0, name: P }, { id: 1, name: P, color: 'red' }], space: 0,
    info: { k: 'save', u: P, host: P }, sidep: { id: P, name: P, icon: U1 }, repo: 'x/y',
  });
  step('tabs + bookmarks bar + info bar', () => U(state()));
  step('info: choose', () => { const s = state(); s.info = { k: 'choose', u: P, host: P, list: [P, P] }; U(s); });
  step('info: extension', () => { const s = state(); s.info = { k: 'ext-ok', name: P, hosts: [P, P, P, P, P] }; U(s); });
  step('info: generated password', () => { const s = state(); s.info = { k: 'gen', pw: P }; U(s); });
  step('vertical tabs', () => { const s = state(); s.cfg = Object.assign({}, cfg, { tabs: 'v' }); U(s); });
  step('start page', () => { const s = state(); s.tabs.push(tab(9, '', '')); s.a = 9; U(s); L({ hist: [{ u: U1, t: P, f: U1, n: Date.now(), c: 9 }, { u: U2, t: P, n: Date.now() }] }); });
  step('suggestions', () => { U(state()); setMode('omni'); typed = 'e'; renderSuggest(); });
  step('history', () => { setMode(null); setMode('hist'); });
  step('downloads', () => { setMode(null); D([{ id: 1, name: P, url: U1, state: 'run', total: 10, recv: 5 }, { id: 2, name: P, url: U2, state: 'done', total: 9 }]); setMode('dl'); });
  step('downloads bubble', () => { setMode(null); openDlPop(false); });
  step('tab menu', () => { setMode(null); ctx = { id: 1, x: 20, y: 20 }; setMode('ctx'); });
  step('group menu', () => { setMode(null); ctx = { g: 1, x: 20, y: 20 }; setMode('ctx'); });
  step('extensions menu', () => { setMode(null); setMode('ext'); });
  step('main menu', () => { setMode(null); setMode('menu'); });
  step('video download', () => {
    setMode(null); MED.url = U1; MED.all = true;
    MEDIA({ url: U1, state: 'info', info: { url: U1, title: P, by: P, site: P, thumb: U1, dur: 61, maxh: 1080, formats: [{ id: P, ext: P, v: 1, a: 1, res: P, vc: P, ac: P, h: 720 }] } });
    setMode('media');
  });
  step('video download error', () => { MEDIA({ url: U1, state: 'error', msg: P }); });
  step('tab search', () => { setMode(null); openTabSearch(); ALLTABS({ tabs: [{ id: 1, u: U1, t: P, w: 2, sp: 1 }, { id: 2, u: U2, t: P }], closed: [{ u: U1, t: P }], archive: [{ u: U2, t: P }] }); renderTS(); });
  step('palette', () => { setMode(null); openPalette(); PAL.q = 'e'; renderPal(); });
  step('archive page', () => { setMode(null); openPage('archive'); ARCH([{ u: U1, t: P, f: U1, closed: Date.now() }, { u: U2, t: P }]); });
  step('sessions page', () => { setMode(null); openPage('sessions'); SESS([{ id: 1, n: P, t: Date.now(), tabs: [{ u: U1, t: P, f: U1 }] }]); });
  step('reading list page', () => { setMode(null); openPage('reading-list'); rlRes([{ id: 1, t: P, u: U1, site: P, ex: P, n: 900, f: U1 }]); });
  step('task manager page', () => { setMode(null); openPage('tasks'); RAM({ tabs: {}, procs: [{ pid: 7, kind: 'renderer', mem: 1e6, cpu: 1, tabs: [2], titles: [P], ext: [P] }] }); });
  step('privacy report', () => { setMode(null); openPriv(); privRep({ id: 1, bl: [[P, 3]], third: [P], perms: [], blocked: 1, cookies: 2 }); });
  step('site panel', () => { setMode(null); siteToggle(); siData({ id: SI.id, o: SI.o, perms: {}, cookies: 2, bytes: 9, names: [[P, P]], sec: { subject: P, issuer: P, error: P, protocol: P } }); SI.v = 'conn'; renderPanel(); SI.v = 'data'; renderPanel(); SI.v = 'about'; siData({ id: SI.id, o: SI.o, about: { lang: P, type: P, cs: P } }); renderPanel(); });
  step('media pop (sound)', () => { setMode(null); const s = state(); s.tabs[0].au = 1; U(s); FX.click['media-pop'](); });
  step('tab note', () => { setMode(null); FX.act.note({}, 1); NOTE({ id: 1, u: U2, text: P }); });
  step('site css editor', () => { setMode(null); ccRes({ h: P, css: P, js: P }); });
  step('spaces menu', () => { setMode(null); FX.click['space-menu'](); });
  const blank = () => { const s = state(); s.tabs.push(tab(9, '', '')); s.a = 9; s.cfg = Object.assign({}, cfg, { widgets: ['freq', 'todo'], freqHide: [P], name: P }); setMode(null); U(s); };
  step('tile menu and edit', () => { blank(); FX.click['tl-menu'](document.querySelector('.tile[data-bi="0"] .tm')); tileEdit(0); tileEdit(1); });
  step('favorite and frequent site removed: message with Undo', () => { blank(); todoRes([{ t: P, d: 0 }]); tileDel(0); HOME.freq = [{ u: U1, t: P }]; freqHide(0); starDone({ u: U1, t: P, at: 0 }); });
  step('star bubble', () => { setMode(null); U(state()); favBubble(); });
  step('settings: search, hidden sites', () => { blank(); SET.sec = 'look'; setMode('set'); SET.find = P; renderSettings(); SET.find = 'hidden'; renderSettings(); SET.find = ''; });
  step('devtools', () => {
    devOpen(true);
    DT.ev('Runtime.consoleAPICalled', { type: 'log', args: [{ type: 'string', value: P }, { type: 'object', description: P, className: P, objectId: P, preview: { properties: [{ name: P, type: 'string', value: P }] } }] });
    DT.ev('Runtime.exceptionThrown', { exceptionDetails: { text: P, url: U1 } });
    DT.ev('Network.requestWillBeSent', { requestId: P, request: { url: U1, method: P, headers: { [P]: P } }, type: P, timestamp: 1 });
    DT.ev('Network.responseReceived', { requestId: P, response: { status: 200, mimeType: P, headers: { [P]: P }, protocol: P, remoteIPAddress: P } });
    DT.netSel = P;
    for (const k of ['console', 'network']) { DT.tab = k; dtRender(); }
    DT.root = { nodeId: 1, nodeType: 9, children: [{ nodeId: 2, nodeType: 1, nodeName: P, localName: P, attributes: [P, P], children: [{ nodeId: 3, nodeType: 3, nodeValue: P }] }] };
    DT.exp.add(2); DT.storeData = { l: [[P, P]], s: [[P, P]], c: [{ name: P, value: P }] };
    for (const k of ['elements', 'storage']) { DT.tab = k; dtRender(); }
  });
  step('settings: passwords', () => { devOpen(false); setMode(null); SET.sec = 'pw'; S.vault = { has: true, unlocked: true }; P_(); });
  function P_() { window.P([{ i: 1, o: P, u: P }]); setMode('set'); }
  step('settings: extensions', () => { setMode(null); SET.sec = 'ext'; setMode('set'); });
  // let image errors and timers run, then report
  setTimeout(() => {
    res.final = count(); res.xss = __XSS.length;
    const pre = document.createElement('pre'); pre.id = '__res'; pre.setAttribute('data-ok', ''); pre.textContent = JSON.stringify(res);
    document.documentElement.appendChild(pre);
  }, 1500);
})();
</script>`;

test('page titles, addresses and names never become markup in the interface', { skip: !EDGE && 'Microsoft Edge not installed' }, () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'plume-ui-inject-'));
  try {
    const html = uiHtml().replace('<body>', '<body>' + PRELUDE).replace(/<\/body><\/html>$/, DRIVER + '</body></html>');
    const file = path.join(dir, 'ui.html');
    fs.writeFileSync(file, html);
    const r = spawnSync(EDGE, ['--headless=new', '--edge-skip-compat-layer-relaunch', '--disable-gpu', '--no-first-run', '--no-default-browser-check', '--disable-extensions',
      '--mute-audio', `--user-data-dir=${path.join(dir, 'profile')}`, '--virtual-time-budget=8000', '--dump-dom',
      'file:///' + file.replace(/\\/g, '/')], { encoding: 'utf8', timeout: 90000, windowsHide: true, maxBuffer: 64 << 20 });
    const m = /<pre id="__res"[^>]*>([^<]*)<\/pre>/.exec(r.stdout || '');
    assert.ok(m, 'driver result in the dumped document; stderr: ' + String(r.stderr).slice(-600));
    const res = JSON.parse(m[1].replace(/&quot;/g, '"').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&'));
    console.log(JSON.stringify(res));
    assert.deepEqual(res.errors, [], 'every panel rendered');
    assert.equal(res.steps.length, 35);
    for (const [name, n] of res.steps) assert.equal(n, 0, `${name}: ${n} element(s) or attribute(s) came from page data`);
    assert.equal(res.final, 0);
    assert.equal(res.xss, 0, 'no script from page data ran');
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
