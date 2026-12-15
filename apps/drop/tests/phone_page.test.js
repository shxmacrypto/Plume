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
