// New tab page, menus, settings: layout, keyboard, names, contrast and what is sent to Rust, with real keys and clicks.
// node --test tests/ui_home.test.js        (skipped when Microsoft Edge is not installed)
const { test, before, after } = require('node:test');
const assert = require('node:assert/strict');
const { EDGE, start, defaults, sleep } = require('./ui_cdp.js');
const opt = { skip: !EDGE && 'Microsoft Edge not installed' };

let B;
before(async () => { if (EDGE) B = await start(); });
after(async () => { if (B) await B.stop(); });

const favs = (n) => Array.from({ length: n }, (_, i) => ({ u: `https://fav${i}.example/`, t: `Favorite ${i}`, f: '' }));
const hist = (n) => Array.from({ length: n }, (_, i) => ({ u: `https://www.freq${i}.example/a`, t: `Frequent ${i}`, f: '', n: 1.7e12 - i, c: 50 - i }));
const state = (o = {}) => ({ tabs: [{ id: 1, u: 'https://news.example/a', t: 'News' }, { id: 2, u: '', t: '' }], a: 2, bm: favs(3), groups: [], exts: [], vault: {}, spaces: [{ id: 0, name: '' }], space: 0,
  version: '2.0.0', installed: true, isDefault: true, closed: 1, repo: 'x/y', extOn: true, ubol: {}, ...o, cfg: { ...defaults(), stats: false, ...o.cfg } });
async function open(o = {}, page = {}) {
  const p = await B.page(page);
  p.push = (more = {}) => p.ev(`U(${JSON.stringify(state({ ...o, ...more }))}); 0`);
  await p.push();
  await p.ev(`$('splash')?.remove(); splashDone = true; L({ hist: ${JSON.stringify(o.hist || [])} }); __MSG.length = 0`);
  await sleep(80);
  return p;
}
const active = `(() => { const a = document.activeElement; return a.id || a.dataset.m || a.dataset.f || a.dataset.tk || a.dataset.ssec || a.tagName; })()`;
const done = async (p) => { assert.deepEqual(await p.errors(), []); await p.close(); };

test('one column: the greeting, the search field and full rows of tiles share their edges', opt, async () => {
  for (const [w, h] of [[1000, 700], [1280, 800], [1920, 1040], [2560, 1300]]) for (const n of [0, 3, 20]) {
    const p = await open({ bm: favs(n), hist: hist(20) }, { w, h });
    const r = await p.ev(`(() => { const b = (q) => { const r = document.querySelector(q).getBoundingClientRect(); return [r.left, r.right]; };
      const f = b('.fake'), grids = [...document.querySelectorAll('.tiles')].map((g) => { const top = g.firstElementChild.offsetTop, l = [...g.children].filter((x) => x.offsetTop === top); return [l[0].getBoundingClientRect().left, l.at(-1).getBoundingClientRect().right, l.length]; });
      return { f, head: b('.hhd'), side: b('.hside'), grids, cols: homeCols(), tiles: document.querySelectorAll('[data-bi].tile').length, wide: document.querySelector('#ov').scrollWidth - document.querySelector('#ov').clientWidth, mid: (f[0] + f[1]) / 2, view: document.querySelector('#ov').clientWidth / 2 }; })()`);
    const near = (a, b, what) => assert.ok(Math.abs(a - b) <= 1, `${w}x${h}, ${n} favorites, ${what}: ${a} / ${b}`);
    near(r.head[0], r.f[0], 'greeting, left'); near(r.side[1], r.f[1], 'clock, right');
    near(r.mid, r.view, 'centre');
    assert.equal(r.tiles, n); assert.equal(r.wide, 0, 'no sideways scroll');
    r.grids.forEach((g, i) => { near(g[0], r.f[0], `grid ${i}, left`); if (g[2] === r.cols) near(g[1], r.f[1], `grid ${i}, right`); });
    assert.equal(r.grids.at(-1)[2], r.cols, 'the frequent sites fill exactly one row');
    if (n === 20) assert.equal(r.grids[0][2], r.cols, 'homeCols follows the style sheet');
    await done(p);
  }
});

test('tiles with the keyboard: move, edit, remove with Undo, hide a frequent site', opt, async () => {
  const p = await open({ hist: hist(4) });
  await p.ev(`document.querySelector('.tile[data-bi="0"] .tgo').focus()`);
  await p.key('ArrowRight');
  assert.equal(await p.ev(active), 'https://fav1.example/');
  assert.equal(await p.ev(`document.querySelectorAll('.favgrid .tgo[tabindex="0"][data-tk]').length`), 1, 'one Tab stop per grid');
  await p.key('ArrowRight', 2);
  assert.deepEqual(await p.msgs('bm-move'), [{ c: 'bm-move', from: 1, to: 2 }]);
  assert.equal(await p.ev(active), 'https://fav1.example/', 'the focus follows the moved tile');
  // F2: a dialog that keeps Tab, and gives the focus back
  await p.key('F2');
  assert.equal(await p.ev(active), 'tln');
  for (let i = 0; i < 6; i++) { await p.key('Tab'); assert.ok(await p.ev(`!!document.activeElement.closest('.wmodal')`), `Tab ${i} stays in the dialog`); }
  await p.key('Escape'); await sleep(60);
  assert.equal(await p.ev(active), 'https://fav1.example/');
  await p.key('F2');
  await p.ev(`$('tlu').value = 'two words'; $('tlu').focus()`); await p.key('Enter');
  assert.deepEqual(await p.ev(`[$('tle').textContent !== '', $('tlu').getAttribute('aria-invalid'), $('tlu').value]`), [true, 'true', 'two words']);
  assert.deepEqual(await p.msgs('bm-set'), []);
  // a new state (another minute on the clock) does not lose what is being typed
  await p.ev(`$('tln').focus(); $('tln').value = 'Typed'; $('wct').textContent = 'x'; clockNow = undefined`).catch(() => {});
  await p.push({ asleep: 3 });
  assert.equal(await p.ev(`$('tln').value`), 'Typed');
  await p.ev(`$('tlu').value = ' other.example/x '`); await p.ev(`$('tln').focus()`); await p.key('Enter');
  assert.deepEqual(await p.msgs('bm-set'), [{ c: 'bm-set', u: 'https://fav1.example/', t: 'Typed', nu: 'other.example/x', d: '' }]);
  // Delete, then Ctrl+Z
  await sleep(60);
  await p.ev(`document.querySelector('.tile[data-bi="1"] .tgo').focus()`);
  const gone = await p.ev(`S.bm[1]`);
  await p.key('Delete');
  assert.deepEqual(await p.msgs('bmdel'), [{ c: 'bmdel', u: gone.u }]);
  assert.ok(await p.ev(`!!tileOf(document.activeElement)`), 'the focus goes to the next tile');
  await p.key('z', 2);
  assert.deepEqual(await p.msgs('bm-add'), [{ c: 'bm-add', u: gone.u, t: gone.t, f: '', d: '', at: 1 }]);
  // a frequent site: hidden, one more takes its place, Undo
  await p.push(); await p.clear();
  await p.ev(`document.querySelector('.tile[data-fq="0"] .tgo').focus()`); await p.key('Delete');
  assert.deepEqual((await p.msgs('set')).map((m) => [m.k, m.v]), [['freqHide', ['freq0.example']]]);
  assert.equal(await p.ev(`document.querySelector('.tile[data-fq="0"]').dataset.u`), 'https://www.freq1.example/a');
  await p.click('#toast .mini');
  assert.deepEqual((await p.msgs('set')).at(-1).v, []);
  await done(p);
});

test('tiles with the mouse: menu, add, reorder, a frequent site dropped on the favorites', opt, async () => {
  const p = await open({ hist: hist(4) });
  await p.click('.tile[data-bi="1"] .tm');
  assert.equal(await p.ev(`document.querySelector('#ov .card.pop').getAttribute('role')`), 'menu');
  await p.click('#ov [data-f="tl-open"]');
  assert.deepEqual(await p.msgs('open'), [{ c: 'open', u: 'https://fav1.example/' }]);
  assert.deepEqual(await p.msgs('go'), [], 'the menu does not open the tile too');
  await p.click('.tile[data-bi="1"] .tgo');
  assert.deepEqual(await p.msgs('go'), [{ c: 'go', u: 'https://fav1.example/' }]);
  await p.click('[data-f="tl-add"]');
  await p.text('localhost:3000'); await p.key('Enter');
  assert.deepEqual(await p.msgs('bm-add'), [{ c: 'bm-add', u: 'localhost:3000', t: '', d: '' }]);
  await p.clear(); await sleep(60);
  await p.drag('.tile[data-bi="0"] .tgo', '.tile[data-bi="2"]');
  assert.deepEqual(await p.msgs('bm-move'), [{ c: 'bm-move', from: 0, to: 2, whole: false }]);
  await p.drag('.tile[data-fq="1"] .tgo', '.tile[data-bi="1"]');
  assert.deepEqual((await p.msgs('bm-add')).map((m) => [m.u, m.at]), [['https://www.freq1.example/a', 1]]);
  await p.clear();
  await p.drag('.tile[data-fq="1"] .tgo', '.fake');
  assert.deepEqual([await p.msgs('go'), await p.msgs('bm-add')], [[], []], 'dropped elsewhere: nothing opens');
  await done(p);
});

const folded = () => { const l = favs(5); l[1].d = l[2].d = 'Work'; return l; };
test('folders of favorites: one tile and one button, open, open all, rename, remove with Undo', opt, async () => {
  const p = await open({ bm: folded(), hist: hist(2), cfg: { bmbar: true } });
  assert.deepEqual(await p.ev(`[...document.querySelectorAll('.favgrid .tile[data-bi]')].map((x) => x.dataset.fold || x.dataset.u)`), ['https://fav0.example/', 'Work', 'https://fav3.example/', 'https://fav4.example/']);
  assert.equal(await p.ev(`document.querySelectorAll('.bmf').length`), 1, 'one button in the bar');
  await p.click('.tile[data-fold] .tgo');
  assert.deepEqual(await p.ev(`[...document.querySelectorAll('.bfr')].map((x) => x.dataset.u)`), ['https://fav1.example/', 'https://fav2.example/']);
  await p.click('.bfr[data-bi="2"]');
  assert.deepEqual(await p.msgs('go'), [{ c: 'go', u: 'https://fav2.example/' }]);
  await p.click('.bmf'); await p.click('[data-f="bf-all"]');
  assert.deepEqual(await p.msgs('open-all'), [{ c: 'open-all', l: ['https://fav1.example/', 'https://fav2.example/'] }]);
  // F2 on the folder gives it another name; the same key as for a favorite
  await p.ev(`document.querySelector('.tile[data-fold] .tgo').focus()`); await p.key('F2'); await sleep(60);
  assert.equal(await p.ev(active), 'bfn');
  await p.text('Job'); await p.key('Enter');
  assert.deepEqual(await p.msgs('bm-fold'), [{ c: 'bm-fold', d: 'Work', name: 'Job' }]);
  await p.ev(`document.querySelector('.tile[data-fold] .tgo').focus()`); await p.key('Delete');
  assert.deepEqual(await p.msgs('bm-del'), [{ c: 'bm-del', l: ['https://fav1.example/', 'https://fav2.example/'] }]);
  await p.click('#toast .mini');
  const [m] = await p.msgs('bm-put');
  assert.deepEqual([m.l.map((b) => [b.u, b.d]), m.at], [[['https://fav1.example/', 'Work'], ['https://fav2.example/', 'Work']], 1]);
  await done(p);
});

test('a download can be paused and goes on again', opt, async () => {
  const p = await open();
  await p.ev(`D([{ id: 1, name: 'a.zip', url: 'https://a.example/f', state: 'run', total: 9e6, recv: 4e6 }]); setMode('dl')`); await sleep(80);
  await p.click('[data-dl="pause"]');
  assert.equal((await p.msgs('dl-pause')).length, 1);
  await p.ev(`D([{ id: 1, name: 'a.zip', url: 'https://a.example/f', state: 'run', paused: true, total: 9e6, recv: 4e6 }])`); await sleep(80);
  await p.click('[data-dl="go"]');
  assert.equal((await p.msgs('dl-go')).length, 1);
  await done(p);
});

test('frequent sites leave out favorites; favorites of another space stay out', opt, async () => {
  const p = await open({ bm: [{ u: 'https://freq1.example/z', t: 'x' }, { u: 'https://b.example/', t: 'b', sp: 2 }], hist: hist(3), cfg: { spaces: true, spacesBm: 'separate' } });
  assert.deepEqual(await p.ev(`[...document.querySelectorAll('.tile[data-u]')].map((x) => x.dataset.u)`), ['https://freq1.example/z', 'https://www.freq0.example/a', 'https://www.freq2.example/a']);
  await done(p);
});

test('the star: bubble to name or remove, a message with Undo over the page', opt, async () => {
  const p = await open({ a: 1 });
  await p.click('#star');
  assert.deepEqual(await p.msgs('star'), [{ c: 'star' }]);
  assert.equal(await p.ev(active), 'fvn');
  await p.ev(`starDone(null)`);
  assert.equal(await p.ev(`$('toast').classList.contains('on')`), false, 'the bubble says it already');
  await p.text('My news'); await p.key('Enter');
  assert.deepEqual(await p.msgs('bm-set'), [{ c: 'bm-set', u: 'https://news.example/a', t: 'My news', d: '' }]);
  await p.push({ star: true }); await p.clear();
  await p.click('#star'); assert.deepEqual(await p.msgs('star'), [], 'already a favorite: nothing is removed by the click');
  await p.click('#ov [data-f="fv-del"]'); assert.equal((await p.msgs('star')).length, 1);
  // Rust answers: the message is over the page, so its place is sent; it leaves with it
  await p.clear();
  await p.ev(`starDone({ u: 'https://news.example/a', t: 'My news', f: '', at: 2 })`);
  const [r] = (await p.msgs('tip')).at(-1).rects, view = await p.ev('[innerWidth, innerHeight]');
  assert.ok(r[2] > 100 && Math.abs(r[0] + r[2] / 2 - view[0] / 2) <= 1 && r[1] + r[3] === view[1] - 24, JSON.stringify(r));
  await sleep(250);
  const at = await p.ev(`(() => { const r = $('toast').getBoundingClientRect(); return [r.left, r.top, r.width, r.height]; })()`);
  assert.ok(at.every((v, i) => Math.abs(v - r[i]) <= 1), `the place sent ${r} is the place shown ${at}`);
  await p.click('#toast .mini');
  assert.deepEqual(await p.msgs('bm-add'), [{ c: 'bm-add', u: 'https://news.example/a', t: 'My news', f: '', d: '', at: 2 }]);
  await sleep(300);
  assert.deepEqual((await p.msgs('tip')).at(-1).rects, []);
  await done(p);
});

test('menus: opened from the keyboard, arrows, letters, Tab stays inside, Esc goes back to the button', opt, async () => {
  const p = await open({ a: 1 });
  await p.ev(`$('menuBtn').focus()`); await p.key('Enter'); await sleep(60);
  assert.equal(await p.ev(active), 'new');
  await p.key('ArrowDown'); assert.equal(await p.ev(active), 'window');
  await p.key('End'); assert.equal(await p.ev(active), 'settings');
  await p.key('ArrowDown'); assert.equal(await p.ev(active), 'new');
  await p.key('p'); assert.equal(await p.ev(active), 'pw');
  await p.key('Home'); await p.key('Tab', 8);
  assert.equal(await p.ev(active), 'settings', 'Shift+Tab from the first row goes to the last');
  await p.key('Tab'); assert.equal(await p.ev(active), 'new');
  // More tools opens in place and keeps the focus
  await p.ev(`document.querySelector('[data-m=more]').focus()`); await p.key('Enter');
  assert.deepEqual(await p.ev(`[document.activeElement.dataset.m, document.activeElement.getAttribute('aria-expanded')]`), ['more', 'true']);
  await p.key('ArrowDown'); assert.equal(await p.ev(active), 'speak');
  await p.key('Escape'); await sleep(60);
  assert.equal(await p.ev(active), 'menuBtn');
  assert.equal((await p.msgs('ov')).at(-1).f, false, 'the page does not take the focus');
  // with the mouse the page gets it back
  await p.click('#menuBtn'); await p.key('Shift'); await p.ev(`KBD = false; closeBack()`);
  assert.equal((await p.msgs('ov')).at(-1).f, true);
  await done(p);
});

test('the address field in use follows the tab until something is typed', opt, async () => {
  const p = await open({ a: 1 });
  await p.ev(`focusBar()`); await sleep(60);
  assert.equal(await p.ev(`$('q').value`), 'https://news.example/a');
  await p.push({ a: 2 }); // Ctrl+T: the focus was asked before the state of the new tab
  assert.equal(await p.ev(`$('q').value`), '');
  await p.push({ a: 1 });
  assert.equal(await p.ev(`$('q').value`), 'https://news.example/a');
  await p.ev(`$('q').value = 'plume'; typed = 'plume'; 0`);
  await p.push({ a: 2 });
  assert.equal(await p.ev(`$('q').value`), 'plume', 'what is typed stays');
  await done(p);
});

test('a state that comes late: the start screen waits, nobody known is asked to set Plume up', opt, async () => {
  const p = await B.page({});
  await sleep(3400);
  assert.deepEqual(await p.ev(`[splashDone, ONB.on]`), [false, false]);
  await p.ev(`U(${JSON.stringify(state({ cfg: { onboarded: true } }))}); 0`); await sleep(700);
  assert.deepEqual(await p.ev(`[splashDone, ONB.on, !!$('splash')]`), [true, false, false]);
  await done(p);
});

test('a master password being typed is not wiped by a new state', opt, async () => {
  const p = await open({ a: 1 });
  await p.ev(`openUnlock()`); await sleep(60); await p.text('secret words');
  await p.push({ asleep: 9 });
  assert.deepEqual(await p.ev(`[$('ulp').value, document.activeElement.id]`), ['secret words', 'ulp']);
  await done(p);
});

test('settings: search, highlighted words, options that depend on another, focus kept, choices with arrows', opt, async () => {
  const p = await open({});
  await p.ev(`SET.sec = 'look'; setMode('set')`); await sleep(60);
  assert.equal(await p.ev(`!!$('l-ntpColor') || !!$('l-wCity')`), false, 'shown only when they are of use');
  await p.click('#setq'); await p.text('background colour'); await p.ev(`$('setq').value = 'BACKGROUND côlor'; $('setq').dispatchEvent(new Event('input'))`);
  assert.ok(await p.ev(`!!$('l-ntpColor')`), 'the search finds them, with any order, case or accent');
  assert.deepEqual(await p.ev(`[...$('l-ntpColor').querySelectorAll('mark')].map((m) => m.textContent.toLowerCase())`), ['background', 'color']);
  await p.key('Escape');
  assert.deepEqual(await p.ev(`[SET.find, mode]`), ['', 'set'], 'Esc empties the search first');
  // every setting of the registry can be found
  const lost = await p.ev(`(() => { const out = []; for (const i of REG) { if (i.ui === 0 || i.k === 'freqHide') continue; SET.find = t('k.' + i.k); renderSettings(); if (!$('l-' + i.k) && !document.querySelector('[data-sk="' + i.k + '"]')) out.push(i.k); } SET.find = ''; renderSettings(); return out; })()`);
  assert.deepEqual(lost, []);
  // arrows in a choice, then the state comes back: the focus is still there
  await p.ev(`SET.sec = 'look'; renderSettings(); document.querySelector('[data-sk=theme][aria-checked=true]').focus()`); await p.clear();
  await p.key('ArrowRight');
  assert.deepEqual((await p.msgs('set')).map((m) => [m.k, m.v]), [['theme', 'light']]);
  await p.push({ cfg: { theme: 'light' } });
  assert.deepEqual(await p.ev(`[document.activeElement.dataset.sk, document.activeElement.getAttribute('aria-checked'), document.activeElement.tabIndex]`), ['theme', 'true', 0]);
  assert.ok(await p.ev(`document.getAnimations().some((a) => a.effect.pseudoElement === '::before')`), 'the pill slides');
  await done(p);
  const q = await open({}, { calm: true });
  await q.ev(`SET.sec = 'look'; setMode('set')`); await q.push({ cfg: { theme: 'light' } });
  assert.equal(await q.ev(`document.getAnimations().length`), 0, 'no movement when Windows asks for less');
  await done(q);
});

// every button and field has a name, and every text is readable on what is behind it
const AUDIT = `(() => {
  const rgb = (s) => { const c = document.createElement('canvas').getContext('2d', { willReadFrequently: true }); c.clearRect(0, 0, 1, 1); c.fillStyle = s; c.fillRect(0, 0, 1, 1); const d = c.getImageData(0, 0, 1, 1).data; return [d[0], d[1], d[2], d[3] / 255]; };
  const over = (a, b) => a.slice(0, 3).map((v, i) => v * a[3] + b[i] * (1 - a[3])).concat(1);
  const lum = (c) => { const f = c.slice(0, 3).map((v) => { v /= 255; return v <= .03928 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4; }); return .2126 * f[0] + .7152 * f[1] + .0722 * f[2]; };
  const bad = [], root = getComputedStyle(document.body), base = rgb(root.getPropertyValue('--bg2'));
  const seen = (x) => { const r = x.getBoundingClientRect(); return r.width > 1 && r.height > 1 && getComputedStyle(x).visibility !== 'hidden' && !x.closest('[hidden]'); };
  for (const x of document.querySelectorAll('button,input,select,textarea,[role=tab]')) {
    if (!seen(x)) continue;
    const by = (x.getAttribute('aria-labelledby') || '').split(' ').map((i) => i && document.getElementById(i)?.textContent).join('');
    const n = x.getAttribute('aria-label') || by || (x.labels && x.labels[0]?.textContent) || (x.tagName === 'BUTTON' || x.getAttribute('role') === 'tab' ? x.textContent.trim() || x.title : '') || (x.id === 'q' && x.placeholder);
    if (!n) bad.push('no name: ' + x.outerHTML.slice(0, 120));
  }
  const w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  while (w.nextNode()) {
    const x = w.currentNode.parentElement;
    if (!w.currentNode.data.trim() || !x || /SCRIPT|STYLE|OPTION/.test(x.tagName) || !seen(x) || x.closest(':disabled,.off,.dis,.ic,.caption,.done,.gchip')) continue;
    const layers = []; let light = false;
    for (let y = x; y; y = y.parentElement) { const s = getComputedStyle(y), before = y.matches('.seg [aria-checked=true]') ? getComputedStyle(y, '::before').backgroundColor : ''; if (before) layers.push(rgb(before)); layers.push(rgb(s.backgroundColor)); }
    let bg = base; for (const l of layers.reverse()) bg = over(l, bg);
    const s = getComputedStyle(x), fg = over(rgb(s.color), bg), a = lum(fg), b = lum(bg), k = (Math.max(a, b) + .05) / (Math.min(a, b) + .05);
    // (white on the accent colour is the choice of all Plume apps: left out)
    if (k < 4.5 && !x.closest('.pill.pri,.row.sel,.kwchip,.num,.ii,.badge')) bad.push(k.toFixed(2) + ' ' + w.currentNode.data.trim().slice(0, 40) + ' <' + x.tagName + ' ' + x.className + '>');
  }
  return [...new Set(bad)];
})()`;
test('names and contrast in every panel, dark and light', { ...opt, timeout: 120000 }, async () => {
  const dl = [{ id: 1, name: 'a.pdf', url: 'https://a.example/f', state: 'run', total: 9e6, recv: 4e6 }, { id: 2, name: 'b.zip', url: 'https://b.example/z', state: 'done', total: 1e6 }, { id: 3, name: 'c', url: 'https://c.example/g', state: 'fail' }];
  const bad = [];
  for (const theme of ['dark', 'light']) {
    const o = { bm: favs(5), hist: hist(9), cfg: { theme, bmbar: true, widgets: ['clock', 'weather', 'todo', 'freq'], stats: true, focus: true } };
    const p = await open(o);
    await p.ev(`D(${JSON.stringify(dl)}); todoRes([{ t: 'Water the plants', d: 0 }]); STATS({ days: { '2026-01-01': { b: 5, f: 9 } } })`);
    const look = async (what, js) => { if (js) await p.ev(`(() => { ${js} })()`); await sleep(260); const l = await p.ev(AUDIT); if (l.length) bad.push(`${theme}, ${what}: ${l.join(' | ')}`); };
    await look('new tab');
    await look('tile menu', `tileMenuAt(document.querySelector('.tile[data-bi]'), 400, 300)`);
    await look('add a site', `setMode(null); tileEdit(-1)`);
    await p.push({ bm: folded(), info: null });
    await look('folder', `setMode(null); document.querySelector('.tile[data-fold] .tgo').click()`);
    await look('folder name', `setMode(null); foldEdit('Work')`);
    await p.push({ bm: favs(5) });
    for (const s of ['general', 'look', 'a11y', 'privacy', 'perf', 'tabs', 'nav', 'pw', 'ext', 'import', 'tools', 'about']) await look('settings ' + s, `setMode(null); SET.sec = '${s}'; setMode('set')`);
    await look('settings search', `SET.find = 'tab'; renderSettings()`);
    await p.push({ a: 1, star: true, info: { k: 'save', u: 'alex', host: 'news.example' } });
    await look('page, info bar', `SET.find = ''; setMode(null)`);
    await look('main menu', `MENU.more = true; setMode('menu')`);
    await look('tab menu', `setMode(null); ctx = { id: 1, x: 20, y: 20 }; setMode('ctx')`);
    await look('downloads', `setMode(null); setMode('dl')`);
    await look('downloads bubble', `setMode(null); openDlPop(false)`);
    await look('history', `setMode(null); setMode('hist')`);
    await look('star', `setMode(null); favBubble()`);
    await look('spaces', `setMode(null); FX.click['space-menu']()`);
    await look('new space', `setMode(null); FX.click['space-new']()`);
    await look('site panel', `setMode(null); siteToggle(); siData({ id: SI.id, o: SI.o, perms: {}, cookies: 2, bytes: 9 })`);
    await look('privacy report', `setMode(null); openPriv(); privRep({ id: 1, bl: [['ads.example', 3]], third: ['cdn.example'], perms: [], blocked: 1, cookies: 2 })`);
    await look('palette', `setMode(null); openPalette()`);
    await look('sessions', `setMode(null); openPage('sessions'); SESS([{ id: 1, n: 'Trip', t: 1.7e12, tabs: [] }])`);
    await done(p);
  }
  assert.deepEqual(bad, []);
});
