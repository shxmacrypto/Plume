// page.js keeps only its own site's settings out of Plume's page configuration (audit finding 8).
// node --test tests/page_cfg.test.js
const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const src = fs.readFileSync(path.join(__dirname, '../src/page.js'), 'utf8');
const body = src.slice(src.indexOf('function digest(c) {'), src.indexOf('  let CFG = {};'));
const make = (hostname, hostport) =>
  new Function('location', `const host = location.hostname.replace(/^www\\./, '');
    const ccHost = () => location.host.replace(/^www\\./, '').toLowerCase();
    ${body}; return digest;`)({ hostname, host: hostport || hostname });

const FULL = {
  ab: true, allow: ['secret-allow.example', 'news.example'], dark: ['news.example'], light: [], darkAll: false,
  cc: { 'news.example': 'body{x}', 'bank.example': 'secret' }, ccjs: ['news.example', 'secret-js.example'],
  noAuto: ['*', '-news.example'], peekSites: ['secret-peek.example'], tint: true, pf: 'off', peek: 'shift',
};

test('a page gets only its own settings', () => {
  const mine = make('www.news.example')(FULL);
  assert.equal(mine.ab, false);
  assert.equal(mine.dark, true);
  assert.equal(mine.css, 'body{x}');
  assert.equal(mine.ccjs, true);
  assert.equal(mine.auto, false);
  const other = make('shop.example', 'shop.example:8443')(FULL);
  assert.deepEqual([other.ab, other.dark, other.css, other.auto, other.peekSite], [true, false, '', true, false]);
  const text = JSON.stringify([mine, other]);
  for (const s of ['secret-allow.example', 'bank.example', 'secret-js.example', 'secret-peek.example', 'allow', 'peekSites']) {
    assert.ok(!text.includes(s), s + ' leaked');
  }
  assert.equal(make('m.news.example')(FULL).css, 'body{x}', 'custom CSS applies to subdomains, as before');
  // what Plume sends to an open page (already reduced) is kept as is
  assert.deepEqual(make('x.example')({ v: 2, ab: false }), { v: 2, ab: false });
});

test('page.js deletes the global before any page script can read it', () => {
  assert.match(src, /takeCfg\(\);\s*\n\s*const cfg = \(\) => CFG;/);
  assert.match(src, /delete window\.__plumeCfg/);
  assert.ok(!/window\.__plumeCfg \|\| \{\}/.test(src), 'no reader of the global left');
});
