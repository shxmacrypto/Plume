// The phone page (src/web/app.js) in the eleven languages of Plume: loaded as a phone's browser loads it, with
// stand-ins for the few browser objects it touches. Run: node --test apps/drop/tests
'use strict';

const { test } = require('node:test');
const assert = require('node:assert');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

const SOURCE = fs.readFileSync(path.join(__dirname, '..', 'src', 'web', 'app.js'), 'utf8');
const CODES = ['en', 'fr', 'es', 'de', 'it', 'pt', 'nl', 'pl', 'tr', 'ja', 'zh'];
const REGIONAL = ['en-GB', 'fr-CA', 'es-MX', 'de-AT', 'it-IT', 'pt-BR', 'nl-BE', 'pl-PL', 'tr-TR', 'ja-JP', 'zh-CN'];
// a phone whose browser hides its model ("K"): its name is "Android phone", in the page's language
const ANDROID = 'Mozilla/5.0 (Linux; Android 14; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36';

// `answer`: what the PC answers to every request (none: it never answers)
function load({ languages, ua = ANDROID, hash = '', answer = null }) {
  const els = {};
  const el = (id) => {
    if (!els[id]) {
      els[id] = { id, textContent: '', hidden: false, placeholder: '', className: '', title: '', value: '', style: {} };
      els[id].addEventListener = () => {};
      els[id].append = () => {};
      els[id].prepend = () => {};
    }
    return els[id];
  };
  const saved = {};
  const asked = [];
  const ctx = {
    navigator: { language: languages[0], languages, userAgent: ua, maxTouchPoints: 5 },
    document: { documentElement: { lang: '' }, getElementById: el, addEventListener() {}, createElement: () => el('new' + Object.keys(els).length), body: { append() {} } },
    window: { addEventListener() {}, isSecureContext: false },
    localStorage: {
      getItem: (k) => (k in saved ? saved[k] : null),
      setItem: (k, v) => { saved[k] = String(v); },
      removeItem: (k) => { delete saved[k]; },
    },
    location: { hash, pathname: '/' },
    history: { replaceState() {} },
    crypto: globalThis.crypto,
    fetch: (url) => {
      asked.push(url);
      if (!answer) return new Promise(() => {});
      const r = { status: answer.status, ok: answer.status === 200, json: async () => answer.body };
      r.clone = () => r;
      return Promise.resolve(r);
    },
    // the page's own waits never fire here: the test looks at the page between them
    setTimeout: () => 0,
    clearTimeout: () => {},
    console,
  };
  vm.createContext(ctx);
  vm.runInContext(SOURCE, ctx, { filename: 'app.js' });
  return { els, texts: vm.runInContext('TEXTS', ctx), lang: ctx.document.documentElement.lang, asked };
}

const settle = async () => {
  for (let i = 0; i < 20; i += 1) await new Promise((r) => setImmediate(r));
};

const holes = (s) => (s.match(/\{\w+\}/g) || []).sort().join(',');

test('every language of Plume is on the page', () => {
  const { texts } = load({ languages: ['en-US'] });
  assert.deepStrictEqual(Object.keys(texts).sort(), [...CODES].sort());
});

test('each language has every text of the English one, with the same {holes}', () => {
  const { texts } = load({ languages: ['en-US'] });
  const keys = Object.keys(texts.en).sort();
  for (const code of CODES) {
    assert.deepStrictEqual(Object.keys(texts[code]).sort(), keys, code);
    for (const k of keys) {
      const v = texts[code][k];
      assert.ok(typeof v === 'string' && v.trim().length > 0, `${code}.${k} is empty`);
      assert.strictEqual(holes(v), holes(texts.en[k]), `${code}.${k}: ${v}`);
    }
  }
});

test('the other languages are translated, not English', () => {
  const { texts } = load({ languages: ['en-US'] });
  // "Browser" is the same word in German, Italian and Dutch
  const same = { de: ['browser'], it: ['browser'], nl: ['browser'] };
  for (const code of CODES.filter((c) => c !== 'en')) {
    const left = Object.keys(texts.en).filter((k) => texts[code][k] === texts.en[k] && !(same[code] || []).includes(k));
    assert.deepStrictEqual(left, [], `${code}: still in English`);
  }
});

for (const [i, tag] of REGIONAL.entries()) {
  const code = CODES[i];
  test(`a phone set to ${tag} gets the page in ${code}`, () => {
    const p = load({ languages: [tag] });
    assert.strictEqual(p.lang, code);
    const L = p.texts[code];
    assert.strictEqual(p.els.gateTitle.textContent, L.noCodeTitle);
    assert.strictEqual(p.els.gateText.textContent, L.noCodeText);
    assert.strictEqual(p.els.sendLabel.textContent, L.sendLabel);
    assert.strictEqual(p.els.foot.textContent, L.foot);
    assert.strictEqual(p.els.text.placeholder, L.textPlaceholder);
  });

  test(`waiting for the PC, in ${code}, with the phone's name in ${code}`, () => {
    const p = load({ languages: [tag], hash: '#Code0123456789abcdefXY' });
    const L = p.texts[code];
    assert.strictEqual(p.els.gateTitle.textContent, L.pendingTitle);
    assert.ok(p.els.gateText.textContent.includes(L.androidPhone), p.els.gateText.textContent);
    assert.deepStrictEqual(p.asked, ['/api/hello']);
  });
}

test('the first of the phone languages that Plume speaks is chosen, else English', () => {
  const cases = [
    [['xx', 'de-CH', 'fr'], 'de'],
    [['sv-SE'], 'en'],
    [['nb-NO', 'pt-PT'], 'pt'],
    [['FR_be'], 'fr'],
    [['zh'], 'zh'],
    [['zh-SG'], 'zh'],
    [['zh-Hans-HK'], 'zh'],
    // Plume's Chinese is the simplified script: Taiwan, Hong Kong, Macao and "Hant" are not given it (as on the PC)
    [['zh-TW'], 'en'],
    [['zh-HK', 'ja-JP'], 'ja'],
    [['zh-Hant-CN'], 'en'],
    [[], 'en'],
  ];
  for (const [languages, want] of cases) {
    assert.strictEqual(load({ languages }).lang, want, JSON.stringify(languages));
  }
});

test('a PC too busy to answer: the page says so in its language and keeps waiting', async () => {
  for (const [i, tag] of REGIONAL.entries()) {
    const p = load({ languages: [tag], hash: '#Code0123456789abcdefXY', answer: { status: 429, body: { status: 'busy' } } });
    await settle();
    const L = p.texts[CODES[i]];
    assert.strictEqual(p.els.gateTitle.textContent, L.busyTitle, tag);
    assert.strictEqual(p.els.gateText.textContent, L.busyText, tag);
    assert.strictEqual(p.els.spin.hidden, false, tag);
    // no request goes out before its wait is over
    assert.deepStrictEqual(p.asked, ['/api/hello'], tag);
  }
});

// ───────── what is sent, what is offered: a page with real lines (a small stand-in for the document) ─────────

class El {
  constructor(tag) {
    Object.assign(this, { tag, children: [], parent: null, className: '', hidden: false, style: {}, attrs: {}, own: '', scrollTop: 0 });
  }
  set textContent(v) { for (const c of this.children) c.parent = null; this.children = []; this.own = String(v); }
  get textContent() { return this.own + this.children.map((c) => c.textContent).join(''); }
  set innerHTML(v) { this.svg = v; }
  setAttribute(k, v) { this.attrs[k] = v; }
  addEventListener() {}
  insertBefore(e, before) {
    if (e.parent) e.remove();
    const at = before ? this.children.indexOf(before) : this.children.length;
    assert.ok(at >= 0);
    this.children.splice(at, 0, e);
    e.parent = this;
  }
  append(...list) { for (const e of list) this.insertBefore(e, null); }
  prepend(e) { this.insertBefore(e, this.children[0] || null); }
  remove() {
    if (this.parent) this.parent.children.splice(this.parent.children.indexOf(this), 1);
    this.parent = null;
  }
  find(f) { return f(this) ? this : this.children.map((c) => c.find(f)).find(Boolean); }
}

// `answer(url)`: what the PC answers to a fetch (throws: it cannot be reached)
function page(answer = () => ({})) {
  const els = {};
  const requests = [];
  class Request {
    constructor() { this.upload = {}; requests.push(this); }
    open(method, url) { this.url = url; }
    setRequestHeader() {}
    send(body) { this.body = body; }
    abort() { this.onabort(); }
    broken() { this.onerror(); }
    answer(status, body) { Object.assign(this, { status, responseText: JSON.stringify(body) }); this.onload(); }
  }
  const freed = [];
  const asked = [];
  const waits = [];
  const ctx = {
    navigator: { language: 'en', languages: ['en'], userAgent: ANDROID, maxTouchPoints: 5 },
    document: {
      documentElement: {}, body: new El('body'), addEventListener() {}, createElement: (t) => new El(t),
      getElementById: (id) => (els[id] ||= new El(id)),
    },
    window: { addEventListener() {} }, history: { replaceState() {} }, location: { hash: '', pathname: '/' },
    localStorage: { getItem: () => null, setItem() {}, removeItem() {} },
    URL: { createObjectURL: () => `blob:${freed.length}`, revokeObjectURL: (u) => freed.push(u) },
    crypto: globalThis.crypto, XMLHttpRequest: Request, setTimeout: (f, ms) => { if (ms === 2000) waits.push(f); return 0; }, clearTimeout() {}, console,
    fetch: async (url) => { asked.push(url); const body = answer(url); return { ok: true, status: 200, blob: async () => ({}), json: async () => body }; },
  };
  vm.createContext(ctx);
  vm.runInContext(SOURCE, ctx, { filename: 'app.js' });
  return { els, requests, freed, asked, waits, run: (code) => vm.runInContext(code, ctx) };
}

const button = (li) => li.find((e) => e.className === 'round');
const line = (p, name) => p.els.queue.children.find((li) => li.textContent.includes(name));

test('files go one at a time; one can be cancelled before or while it is sent, then tried again', async () => {
  const p = page();
  p.run("addFiles([{ name: 'a.jpg', size: 10 }, { name: 'b.jpg', size: 20 }, { name: 'c.jpg', size: 2048 }])");
  assert.strictEqual(p.requests.length, 1);
  assert.match(p.requests[0].url, /a\.jpg/);
  // waiting: it never leaves
  button(line(p, 'b.jpg')).onclick();
  assert.match(line(p, 'b.jpg').textContent, /Cancelled/);
  // being sent: stopped, and the next one starts
  button(line(p, 'a.jpg')).onclick();
  await settle();
  assert.match(line(p, 'a.jpg').textContent, /Cancelled/);
  assert.strictEqual(p.requests.length, 2);
  assert.match(p.requests[1].url, /c\.jpg/);
  p.requests[1].answer(200, { status: 'ok', name: 'c (2).jpg' });
  await settle();
  assert.match(line(p, 'c.jpg').textContent, /Sent · 2\.0 KB/);
  assert.ok(button(line(p, 'c.jpg')).hidden);
  // the same button sends it again
  button(line(p, 'a.jpg')).onclick();
  assert.match(p.requests[2].url, /a\.jpg/);
  p.requests[2].answer(413, { status: 'space' });
  await settle();
  assert.match(line(p, 'a.jpg').textContent, /Not enough free space/);
  assert.strictEqual(p.requests.length, 3);
});

test('a new offer leaves the lines already on the page where they are', async () => {
  const p = page();
  const file = (id, ticket) => ({ id, kind: 'file', name: `f${id}.jpg`, sizeText: '1 KB', image: true, ticket });
  const show = (list) => p.run(`offers(${JSON.stringify(list)})`);
  show([file(1, 't1')]);
  await settle();
  const first = p.els.offers.children[0];
  assert.strictEqual(p.els.none.hidden, true);
  show([{ id: 3, kind: 'text', name: '<b>hello</b>' }, file(2, 't2'), file(1, 't9')]);
  await settle();
  assert.deepStrictEqual(p.els.offers.children.map((li) => li.textContent.match(/f\d|hello/)[0]), ['hello', 'f2', 'f1']);
  assert.strictEqual(p.els.offers.children[2], first);
  // its link carries the new ticket, and nothing from the PC is ever read as HTML
  assert.strictEqual(first.find((e) => e.tag === 'a').href, '/api/dl/t9');
  assert.ok(p.els.offers.children[0].textContent.includes('<b>hello</b>'));
  // taken back at the PC: gone, its preview freed
  show([file(2, 't3')]);
  assert.strictEqual(p.els.offers.children.length, 1);
  assert.strictEqual(p.freed.length, 1);
  show([]);
  assert.strictEqual(p.els.none.hidden, false);
});

// a file of the phone: its bytes are only counted here
const file = (name, size) => `({ name: '${name}', size: ${size}, slice(at) { return { from: at }; } })`;
const query = (url) => Object.fromEntries(new URL(url, 'http://pc').searchParams);

test('a file cut on its way goes on by itself from where the PC has it', async () => {
  let there = false;
  const p = page((url) => {
    if (!there) throw new Error('unreachable');
    assert.match(url, /^\/api\/upload\?up=/);
    return { status: 'from', at: 700 };
  });
  p.run(`addFiles([${file('film.mp4', 2000)}, ${file('b.jpg', 20)}])`);
  const first = query(p.requests[0].url);
  assert.deepStrictEqual([first.name, first.at, first.size], ['film.mp4', '0', '2000']);
  assert.match(first.up, /^[0-9a-f]{32}$/);
  p.requests[0].broken();
  await settle();
  // the PC does not answer: it says so and waits, the next file waits too
  assert.match(line(p, 'film.mp4').textContent, /Connection lost/);
  assert.strictEqual(p.requests.length, 1);
  p.waits.shift()();
  await settle();
  assert.strictEqual(p.requests.length, 1);
  there = true;
  p.run('online(false)');
  p.waits.shift()();
  await settle();
  assert.strictEqual(p.els.dotText.textContent, p.run('L.online'));
  const second = query(p.requests[1].url);
  assert.deepStrictEqual([second.up, second.at, second.size], [first.up, '700', '2000']);
  assert.strictEqual(p.requests[1].body.from, 700);
  p.requests[1].upload.onprogress({ lengthComputable: true, loaded: 300, total: 1300 });
  assert.match(line(p, 'film.mp4').textContent, /1000 B \/ 2\.0 KB/);
  p.requests[1].answer(200, { status: 'ok', name: 'film.mp4' });
  await settle();
  assert.match(line(p, 'film.mp4').textContent, /Sent · 2\.0 KB/);
  assert.match(p.requests[2].url, /b\.jpg/);
});

test('the connection comes back: the page asks for an answer at once and says so', async () => {
  const asked = [];
  const p = page((url) => {
    asked.push(url);
    if (asked.length === 1) throw new Error('unreachable');
    return asked.length === 2 ? { status: 'allowed', rev: 9, offers: [] } : { status: 'refused', rev: 10 };
  });
  p.run('rev = 7; loop()');
  await settle();
  assert.strictEqual(p.els.dotText.textContent, p.run('L.away'));
  p.waits.shift()();
  await settle();
  assert.deepStrictEqual(asked, ['/api/poll?since=7', '/api/poll?since=0', '/api/poll?since=9']);
  assert.strictEqual(p.els.dotText.textContent, p.run('L.online'));
});

test('only the answer was lost: the file is not sent twice', async () => {
  const p = page(() => ({ status: 'ok', name: 'a (2).jpg' }));
  p.run(`addFiles([${file('a.jpg', 10)}])`);
  p.requests[0].broken();
  await settle();
  assert.strictEqual(p.requests.length, 1);
  assert.match(line(p, 'a.jpg').textContent, /Sent · 10 B/);
});

test('cancelled while the PC is away: the PC is told, and trying again starts from the beginning', async () => {
  const p = page((url) => { if (!url.includes('cancel')) throw new Error('unreachable'); return {}; });
  p.run(`addFiles([${file('a.jpg', 10)}])`);
  const { up } = query(p.requests[0].url);
  p.requests[0].broken();
  await settle();
  button(line(p, 'a.jpg')).onclick();
  await settle();
  assert.match(line(p, 'a.jpg').textContent, /Cancelled/);
  assert.ok(p.asked.includes(`/api/upload/cancel?up=${up}`));
  button(line(p, 'a.jpg')).onclick();
  await settle();
  const again = query(p.requests[1].url);
  assert.notStrictEqual(again.up, up);
  assert.strictEqual(again.at, '0');
});

test('tried again, cancelled and tried again while the PC is slow to answer: the file goes once', async () => {
  const answers = [];
  const p = page((url) => (url.includes('cancel') ? {} : new Promise((done) => { answers.push(done); })));
  p.run(`addFiles([${file('film.mp4', 2000)}])`);
  p.requests[0].answer(500, { status: 'save' });
  await settle();
  const tap = () => button(line(p, 'film.mp4')).onclick();
  // the page asks where the file stopped, and the answer is slow to come
  tap();
  await settle();
  assert.strictEqual(answers.length, 1);
  tap();
  await settle();
  assert.match(line(p, 'film.mp4').textContent, /Cancelled/);
  tap();
  await settle();
  assert.match(line(p, 'film.mp4').textContent, /Waiting/);
  answers[0]({ status: 'from', at: 0 });
  await settle();
  assert.strictEqual(p.requests.length, 2);
  p.requests[1].answer(200, { status: 'ok', name: 'film.mp4' });
  await settle();
  assert.strictEqual(p.requests.length, 2, 'sent twice');
  assert.match(line(p, 'film.mp4').textContent, /Sent · 2\.0 KB/);
  // cancelled during that same question, and left so: nothing leaves, and the next file has its turn
  p.run(`addFiles([${file('b.jpg', 20)}, ${file('c.jpg', 30)}])`);
  p.requests[2].answer(500, { status: 'save' });
  await settle();
  p.requests[3].answer(500, { status: 'save' });
  await settle();
  button(line(p, 'b.jpg')).onclick();
  await settle();
  button(line(p, 'b.jpg')).onclick();
  button(line(p, 'c.jpg')).onclick();
  answers[1]({ status: 'from', at: 10 });
  await settle();
  assert.match(line(p, 'b.jpg').textContent, /Cancelled/);
  answers[2]({ status: 'from', at: 10 });
  await settle();
  assert.strictEqual(p.requests.length, 5);
  assert.match(p.requests[4].url, /c\.jpg/);
});

test('the PC was restarted: what it offers now takes the place of what it offered before', async () => {
  const p = page();
  // (the numbers start at the PC's clock at each launch: never the same twice)
  p.run(`offers(${JSON.stringify([{ id: 1790000000001, kind: 'text', name: 'old text' }])})`);
  p.run(`offers(${JSON.stringify([{ id: 1790000360001, kind: 'text', name: 'new text' }])})`);
  assert.strictEqual(p.els.offers.children.length, 1);
  assert.match(p.els.offers.textContent, /new text/);
  assert.doesNotMatch(p.els.offers.textContent, /old text/);
});

test('the PC cannot write: the page says why and does not insist', async () => {
  const p = page();
  p.run(`addFiles([${file('a.jpg', 10)}])`);
  p.requests[0].answer(500, { status: 'folder' });
  await settle();
  assert.match(line(p, 'a.jpg').textContent, /folder for received files/);
  assert.strictEqual(p.requests.length, 1);
});
