// Saved passwords, unlock window, "Copy" buttons, history search, shortcut recorder, address bar over a plume:// tab, developer tools:
// what is sent to Rust and what stays on screen, with real keys and clicks.
// node --test tests/ui_lists.test.js        (skipped when Microsoft Edge is not installed)
const { test, before, after } = require('node:test');
const assert = require('node:assert/strict');
const { EDGE, start, defaults, sleep } = require('./ui_cdp.js');
const opt = { skip: !EDGE && 'Microsoft Edge not installed' };

let B;
before(async () => { if (EDGE) B = await start(); });
after(async () => { if (B) await B.stop(); });

const state = (o = {}) => ({ tabs: [{ id: 1, u: 'https://news.example/a', t: 'News' }], a: 1, bm: [], groups: [], exts: [], vault: { exists: true, unlocked: true, n: 3 }, spaces: [{ id: 0, name: '' }], space: 0,
  version: '2.0.1', installed: true, isDefault: true, closed: 0, repo: 'x/y', extOn: true, ubol: {}, ...o, cfg: { ...defaults(), stats: false, ...o.cfg } });
async function open(o = {}) {
  const p = await B.page();
  p.push = (more = {}) => p.ev(`U(${JSON.stringify(state({ ...o, ...more }))}); 0`);
  await p.push();
  await p.ev(`$('splash')?.remove(); splashDone = true; L({ hist: ${JSON.stringify(o.hist || [])} }); __MSG.length = 0`);
  await sleep(80);
  return p;
}
const done = async (p) => { assert.deepEqual(await p.errors(), []); await p.close(); };
const LOGINS = [['a.example', 'ann'], ['b.example', 'bob'], ['c.example', 'cat']].map(([o, u], i) => ({ i, o, u, s: 'https', t: 1 }));
const pick = (l) => ({ i: l.i, o: l.o, u: l.u, s: l.s });

test('a saved password is deleted by two separate clicks on its own row', opt, async () => {
  const p = await open();
  await p.ev(`P(${JSON.stringify(LOGINS)}); openPanel('set', 'pw')`); await sleep(100);
  const bin = (i) => `.pwr [data-spw=del][data-i="${i}"]`;
  await p.click(bin(1)); await p.click(bin(1)); // a double click
  assert.deepEqual(await p.msgs('vault-del'), [], 'a double click deletes nothing');
  assert.equal(await p.ev(`document.querySelectorAll('.pwr .pill').length`), 1, 'one row asks');
  await p.click(bin(0));
  assert.deepEqual(await p.msgs('vault-del'), [], 'another row: it asks too');
  assert.equal(await p.ev(`document.querySelector('.pwr .pill').dataset.i`), '0');
  await p.click('#pwq');
  assert.equal(await p.ev(`document.querySelectorAll('.pwr .pill').length + '/' + document.activeElement.id`), '0/pwq', 'a click elsewhere: nothing asked any more');
  await p.click(bin(1)); await sleep(600); await p.click(bin(1)); await p.click(bin(1));
  assert.deepEqual(await p.msgs('vault-del'), [{ c: 'vault-del', ...pick(LOGINS[1]) }], 'once, with what the login is');
  // the list comes back: the next login has taken the place, and does not take the question
  await p.ev(`P(${JSON.stringify([LOGINS[0], { ...LOGINS[2], i: 1 }])})`); await sleep(60);
  assert.equal(await p.ev(`document.querySelectorAll('.pwr').length + '/' + document.querySelectorAll('.pwr .pill').length`), '2/0');
  await p.clear();
  await p.click('.pwr [data-spw=show][data-i="1"]'); await p.click('.pwr [data-spw=copy][data-i="1"]');
  const who = { ...pick(LOGINS[2]), i: 1 };
  assert.deepEqual([await p.msgs('vault-reveal'), await p.msgs('vault-copy')], [[{ c: 'vault-reveal', ...who }], [{ c: 'vault-copy', ...who }]]);
  await done(p);
});

test('nothing typed stays in the unlock window once it is closed', opt, async () => {
  const p = await open({ vault: { exists: true, unlocked: false, n: 0 } });
  const type = async () => { await p.ev('openUnlock()'); await sleep(80); await p.text('master password'); assert.equal(await p.ev(`$('ulp').value`), 'master password'); };
  const empty = async (how) => {
    assert.equal(await p.ev(`$('ulp') ? $('ulp').value : 'gone'`), 'gone', how);
    await p.clear(); await p.ev('openUnlock()'); await sleep(80);
    assert.equal(await p.ev(`$('ulp').value`), '', how + ', opened again');
    await p.click('#ulb'); assert.deepEqual(await p.msgs('vault-unlock'), [], how + ': the button has nothing to send');
    await p.ev('setMode(null)');
  };
  await type(); await p.push({ tabs: [{ id: 1, u: 'https://news.example/a', t: 'Other title' }] });
  assert.equal(await p.ev(`$('ulp').value`), 'master password', 'a new state leaves what is typed');
  await p.ev(`vaultRes({ ok: false, err: 'wrong' })`);
  assert.equal(await p.ev(`$('ulp').value + '/' + ($('ule').textContent !== '')`), 'master password/true', 'a wrong password: the window stays, with its message');
  await p.ev('vaultRes({ ok: true })'); await empty('unlocked');
  await type(); await p.key('Escape'); await empty('Escape');
  await type(); await p.click('[data-m=close-ov]'); await empty('Cancel');
  // the same field in Settings
  await p.ev(`openPanel('set', 'pw')`); await sleep(80); await p.ev(`$('pwu1').value = 'master password'; setMode(null)`);
  assert.equal(await p.ev(`$('pwu1') ? $('pwu1').value : ''`), '');
  await done(p);
});

test('every Copy button asks the program', opt, async () => {
  const p = await open();
  // the result of a calculation: Enter, then a click
  for (const by of ['Enter', 'click']) {
    await p.clear();
    await p.ev(`$('q').blur()`); await p.ev(`$('q').focus()`); await p.ev(`$('q').value = ''`); await p.text('12*12'); await sleep(80);
    if (by === 'Enter') await p.key('Enter'); else await p.click('[role=option][data-i="0"]');
    assert.deepEqual(await p.msgs('copy'), [{ c: 'copy', t: '144', ok: ['calc-copied'] }], by);
    await p.ev('setMode(null)');
  }
  await p.clear(); await p.ev(`dqColor('#12abEF', false); dqColor('<b>x</b>', false); dqColor('#000000', true)`);
  assert.deepEqual(await p.msgs('copy'), [{ c: 'copy', t: '#12abEF', ok: ['dq-copied', { c: '#12abEF' }], ko: ['dq-shown', { c: '#12abEF' }] }], 'a colour only');
  await p.clear(); await p.ev(`P(${JSON.stringify(LOGINS)}); openPanel('set', 'pw')`); await sleep(100);
  await p.ev(`pwGen('Generated-Password-1'); document.querySelector('[data-f=pwg-copy]').scrollIntoView({ block: 'center' })`); await p.click('[data-f=pwg-copy]');
  assert.deepEqual(await p.msgs('copy'), [{ c: 'copy', t: 'Generated-Password-1', ok: ['pw-copied'], ko: null, secret: true }], 'the generated password, as a secret');
  await p.ev(`setMode(null); FX.click['qr-copy']()`);
  const [q] = await p.msgs('copy-qr');
  assert.ok(q.m.length === q.n * q.n && /^[01]+$/.test(q.m) && q.k >= 1 && q.n * q.k <= 512, 'the picture of the QR code, as modules');
  assert.equal(q.m.slice(0, q.n * 4 + 4) + q.m.slice(q.n * 4 + 4, q.n * 4 + 11), '0'.repeat(q.n * 4 + 4) + '1111111', 'a white edge, then the first corner');
  await done(p);
});

test('the history is searched whole, and a late answer does not replace a newer one', opt, async () => {
  const page = (n) => ({ u: `https://old.example/${n}`, t: `Page ${n}`, f: '', n: 1.7e12 - n, c: 1 });
  const p = await open({ hist: [0, 1, 2].map(page) });
  const rows = () => p.ev(`[...document.querySelectorAll('#ov [data-hrm]')].map((x) => x.dataset.hrm.split('/').pop())`);
  await p.ev(`openPanel('hist')`); await sleep(100);
  assert.deepEqual(await rows(), ['0', '1', '2']);
  const field = await p.ev(`(() => { const f = document.querySelector('#ov .search'); f.focus(); return f.id; })()`);
  await p.text('page 90'); await sleep(80);
  assert.deepEqual((await p.msgs('hist-find')).at(-1), { c: 'hist-find', q: 'page 90' });
  await p.ev(`HFOUND({ q: 'page 9', hist: ${JSON.stringify([page(9)])} })`);
  assert.deepEqual(await rows(), [], 'the answer to an older text');
  await p.ev(`HFOUND({ q: 'page 90', hist: ${JSON.stringify([page(900), page(901)])} })`);
  assert.deepEqual(await rows(), ['900', '901']);
  assert.deepEqual(await p.ev(`[document.activeElement.id, document.activeElement.value, document.activeElement.selectionStart]`), [field, 'page 90', 7], 'the field keeps the focus and the caret');
  await p.click('#ov [data-hrm$="/900"]');
  assert.deepEqual(await p.msgs('histrm'), [{ c: 'histrm', u: page(900).u }]);
  // the program sends the lists again: the same text is asked again, once
  await p.clear(); await p.ev(`L({ hist: ${JSON.stringify([0, 1, 2].map(page))} })`); await sleep(60);
  assert.equal((await p.msgs('hist-find')).length, 1);
  assert.deepEqual(await rows(), ['901']);
  await p.ev('setMode(null)');
  // the address bar: the older pages too
  await p.ev(`$('q').focus()`); await p.ev(`$('q').value = ''`); await p.text('page 777'); await sleep(80);
  assert.deepEqual((await p.msgs('hist-find')).at(-1), { c: 'hist-find', q: 'page 777' });
  await p.ev(`HFOUND({ q: 'page 777', hist: ${JSON.stringify([page(777)])} })`);
  assert.equal(await p.ev(`items.some((x) => x.u === ${JSON.stringify(page(777).u)})`), true);
  assert.equal(await p.ev(`$('q').value`), 'page 777');
  await done(p);
});

test('the shortcut recorder waits for keys that work, and Escape keeps the former one', opt, async () => {
  const p = await open();
  await p.ev(`openPanel('set')`); await sleep(80);
  const k = await p.ev(`(() => { for (const s of [...document.querySelectorAll('[data-ssec]')].map((x) => x.dataset.ssec)) { SET.sec = s; renderSettings(); const b = document.querySelector('[data-keycap]'); if (b) { b.scrollIntoView({ block: 'center' }); return b.dataset.keycap; } } })()`);
  assert.ok(k);
  const btn = `[data-keycap="${k}"]`, was = await p.ev(`document.querySelector('${btn}').textContent`);
  const press = (key, code, mod) => p.c('Input.dispatchKeyEvent', { type: 'rawKeyDown', key, windowsVirtualKeyCode: code, modifiers: mod }).then(() => sleep(60));
  await p.click(btn);
  for (const bad of [[',', 188, 2], ['a', 65, 0], ['Home', 36, 2], [' ', 32, 2]]) await press(...bad);
  assert.deepEqual(await p.msgs('set'), []);
  assert.equal(await p.ev('SET.keycap'), k, 'still waiting');
  await press('&', 0x31, 1);
  assert.deepEqual(await p.msgs('set'), [{ c: 'set', k, v: 'Alt+1' }]);
  await p.click(btn); await p.key('Escape');
  assert.deepEqual([await p.ev('SET.keycap'), await p.ev(`document.querySelector('${btn}').textContent`), (await p.msgs('set')).length], ['', was, 1]);
  await done(p);
});

test('a plume:// tab: what is typed in the address bar survives a new state', opt, async () => {
  const tabs = [{ id: 1, u: 'https://news.example/a', t: 'News' }, { id: 2, u: 'plume://settings', t: 'Settings' }];
  const p = await open({ tabs, a: 2, cfg: { pageTabs: true } });
  assert.equal(await p.ev('mode'), 'set');
  await p.ev(`$('q').focus()`); await p.ev(`$('q').value = ''`); await p.text('hello wor'); await sleep(60);
  const title = (t) => p.push({ tabs: [{ ...tabs[0], t }, tabs[1]] });
  await title('Another title'); await sleep(60);
  assert.deepEqual(await p.ev(`[mode, $('q').value, document.activeElement.id]`), ['omni', 'hello wor', 'q']);
  await p.ev('setMode(null)');
  assert.equal(await p.ev('mode'), 'set', 'closing brings the page back');
  await p.ev(`openPanel('menu')`).catch(() => {}); await p.ev(`setMode('menu')`); await title('A third one');
  assert.equal(await p.ev('mode'), 'menu');
  await p.push({ a: 1 }); await p.ev('setMode(null)');
  assert.equal(await p.ev('mode'), null, 'the other tab: its page');
  await p.push({ a: 2 });
  assert.equal(await p.ev('mode'), 'set');
  await p.push({ a: 1 });
  assert.equal(await p.ev('mode'), null);
  await done(p);
});

test('developer tools: the filter keeps the keyboard, an opened object stays open', opt, async () => {
  const p = await open();
  await p.ev(`DT.tab = 'network'; devOpen(true)`);
  const req = (i) => p.ev(`DT.ev('Network.requestWillBeSent', { requestId: 'r${i}', request: { url: 'https://x.example/${i}', method: 'GET', headers: {} }, timestamp: ${i} }); 0`);
  await req(1); await sleep(160);
  await p.ev(`$('netf').focus()`); await p.text('abcd');
  await p.ev(`$('netf').setSelectionRange(1, 3)`); await req(2); await sleep(200);
  assert.deepEqual(await p.ev(`[document.activeElement.id, $('netf').value, $('netf').selectionStart, $('netf').selectionEnd]`), ['netf', 'abcd', 1, 3]);
  await p.ev(`$('netf').blur()`); await req(3); await sleep(200);
  assert.notEqual(await p.ev('document.activeElement.id'), 'netf', 'no focus taken');
  const log = (args) => p.ev(`DT.ev('Runtime.consoleAPICalled', { type: 'log', args: ${JSON.stringify(args)} }); 0`);
  await p.ev(`DT.tab = 'console'; dtRender()`);
  await log([{ type: 'object', objectId: 'o1', description: 'Object' }]); await sleep(60);
  await p.clear(); await p.click('#dt .obj');
  const [m] = await p.msgs('dt');
  assert.equal(m.m, 'Runtime.getProperties');
  const kids = [{ name: 'k', enumerable: true, value: { type: 'string', value: '<img src=x id=bad>' } }, { name: 'in', enumerable: true, value: { type: 'object', objectId: 'o2', description: 'Inner' } }];
  await p.ev(`DT.res(${m.r}, ${JSON.stringify({ result: kids })})`); await sleep(30);
  const shown = () => p.ev(`document.querySelectorAll('#dt .kids').length + '/' + !!$('bad')`);
  assert.equal(await shown(), '1/false');
  await log([{ type: 'string', value: 'more' }]); await sleep(60);
  assert.equal(await shown(), '1/false', 'still open after another line');
  await p.click('#dt .obj'); assert.equal(await shown(), '0/false');
  await log([{ type: 'string', value: 'more' }]); await sleep(60);
  assert.equal(await shown(), '0/false', 'and closed stays closed');
  await done(p);
});
