// page_cfg.js, the script every document starts with, gives a page the settings of its own site only (same cases as guard.rs).
// node --test tests/page_cfg.test.js
const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const read = (f) => fs.readFileSync(path.join(__dirname, '../src', f), 'utf8');
// what guard::page_cfg_code writes at each mark (its own test checks that it does)
const cases = (l) => l.map((h) => `case ${JSON.stringify(h)}:`).join('');
const code = read('page_cfg.js');
const fill = (m) => Object.entries(m).reduce((t, [k, v]) => { assert.ok(t.includes(`/*${k}*/`), k); return t.replace(`/*${k}*/`, () => v); }, code.slice(code.indexOf("'use strict'")));
const FULL = {
  AB: 'true', DARKALL: 'false', AUTOALL: 'true', ALLOW: cases(['secret-allow.example', 'news.example']), DARK: cases(['news.example']), AUTO: cases(['news.example']),
  PEEK: cases(['secret-peek.example']), CCJS: cases(['news.example', 'secret-js.example']), REST: 'tint:true,pf:"off",peek:"shift",',
  CSS: [['news.example', 'body{x}'], ['zoo.news.example', 'zoo'], ['bank.example', 'secret'], ['local.example:8443', 'port']].map(([h, c]) => `case ${JSON.stringify(h)}:css=${JSON.stringify(c)};break;`).join(''),
};
const run = (host, marks = FULL) => {
  const window = { __plume: { n: 0, apply() { this.n++; } } };
  new Function('window', 'location', fill(marks))(window, { host, hostname: host.replace(/:\d+$/, '') });
  assert.equal(window.__plume.n, 1);
  return window.__plumeCfg;
};

test('a page gets only its own settings', () => {
  const mine = run('www.news.example');
  assert.deepEqual(mine, { v: 2, ab: false, dark: true, auto: false, css: 'body{x}', ccjs: true, peekSite: false, tint: true, pf: 'off', peek: 'shift' });
  const other = run('shop.example:8443');
  assert.deepEqual([other.ab, other.dark, other.css, other.auto, other.peekSite, other.ccjs], [true, false, '', true, false, false]);
  assert.ok(!/secret|example/.test(JSON.stringify([mine, other])));
  assert.equal(run('secret-peek.example').peekSite, true);
  assert.equal(run('').ab, true, 'an empty document');
});

test('custom CSS: a sub-domain has its own, else the one of the nearest domain above', () => {
  assert.equal(run('m.news.example').css, 'body{x}');
  assert.equal(run('zoo.news.example').css, 'zoo');
  assert.equal(run('a.zoo.news.example').css, 'zoo');
  assert.equal(run('zoo.news.example').ccjs, true);
  assert.equal(run('fakenews.example').css, '');
  assert.equal(run('local.example:8443').css, 'port');
});

test('no list at all', () => {
  const none = Object.assign(Object.fromEntries(Object.keys(FULL).map((k) => [k, ''])), { AB: 'false', DARKALL: 'true', AUTOALL: 'false' });
  assert.deepEqual(run('news.example', none), { v: 2, ab: false, dark: true, auto: false, css: '', ccjs: false, peekSite: false });
});

test('it works with the language alone, and page.js removes the global before any page script', () => {
  // no method called on a text or a list, no global object but these two
  const c = code.slice(code.indexOf("'use strict'")).replace(/\/\/.*|\/\*.*?\*\//g, '');
  assert.deepEqual([...c.matchAll(/\.(\w+)/g)].map((m) => m[1]).filter((k) => !['length', 'hostname', 'host', '__plumeCfg', '__plume', 'apply'].includes(k)), []);
  assert.ok(!/\bnew\b|\bof\b|\.\.\.|\bthrow\b/.test(c));
  const src = read('page.js');
  assert.match(src, /takeCfg\(\);\s*\n\s*const cfg = \(\) => CFG;/);
  assert.match(src, /delete window\.__plumeCfg/);
});
