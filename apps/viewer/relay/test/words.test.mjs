// The viewer page speaks the eleven languages of Plume (Node alone). Run: node test/words.test.mjs
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const here = (p) => new URL(p, import.meta.url);

let pass = 0, fail = 0;
const ok = (c, name, got) => { if (c) { pass++; console.log('ok  ', name); } else { fail++; console.log('FAIL', name, got === undefined ? '' : JSON.stringify(got)); } };

const LANGS = ['en', 'fr', 'es', 'de', 'it', 'pt', 'nl', 'pl', 'tr', 'ja', 'zh'];
let W = null;
try {
  W = require('../public/words.js');
} catch (e) {
  ok(false, 'public/words.js loads', String(e.message).split('\n')[0]);
}
const viewer = readFileSync(here('../public/viewer.js'), 'utf8');
const html = readFileSync(here('../public/index.html'), 'utf8');
ok(!/startsWith\('fr'\)/.test(viewer), 'viewer.js no longer picks between English and French only');

if (W) {
  const { WORDS, pickLang, textOf } = W;
  ok(same(Object.keys(WORDS).sort(), [...LANGS].sort()), 'eleven languages', Object.keys(WORDS));
  const keys = Object.keys(WORDS.en);
  const holes = (s) => (s.match(/\{\w+\}/g) || []).sort().join(',');
  for (const lang of LANGS) {
    const w = WORDS[lang] || {};
    const missing = keys.filter((k) => typeof w[k] !== 'string' || !w[k].trim());
    const extra = Object.keys(w).filter((k) => !(k in WORDS.en));
    const badHoles = keys.filter((k) => typeof w[k] === 'string' && holes(w[k]) !== holes(WORDS.en[k]));
    ok(!missing.length && !extra.length && !badHoles.length, `${lang}: every text, same {fields}`, { missing, extra, badHoles });
    // not English left in place (the short names of keys are allowed to match: "Windows", "ID")
    if (lang !== 'en') {
      const copied = keys.filter((k) => w[k] === WORDS.en[k] && WORDS.en[k].length > 12);
      ok(!copied.length, `${lang}: translated, not English copied`, copied);
    }
  }
  // every key the page uses exists
  const used = new Set([
    ...[...viewer.matchAll(/\bt\('(\w+)'/g)].map((m) => m[1]),
    ...[...viewer.matchAll(/'([cf]_\w+)'/g)].map((m) => m[1]),
    ...[...html.matchAll(/data-i(?:-title|-aria|-hint)?="(\w+)"/g)].map((m) => m[1]),
  ]);
  const unknown = [...used].filter((k) => !(k in WORDS.en));
  ok(used.size > 20 && !unknown.length, `every key used by the page exists (${used.size})`, unknown);
  // refusals from the PC are shown by their name
  for (const why of ['wrong', 'denied', 'busy', 'locked', 'offer']) ok(why in WORDS.en, `refusal "${why}" has a text`);

  // the browser's languages, in order of preference
  ok(pickLang(['de-DE', 'en-US']) === 'de', 'de-DE -> de', pickLang(['de-DE', 'en-US']));
  ok(pickLang(['pt-BR']) === 'pt', 'pt-BR -> pt', pickLang(['pt-BR']));
  ok(pickLang(['zh-CN']) === 'zh' && pickLang(['zh-Hant-TW']) === 'zh', 'zh-CN, zh-Hant-TW -> zh');
  ok(pickLang(['ja']) === 'ja', 'ja');
  ok(pickLang(['ru-RU', 'pl-PL']) === 'pl', 'an unknown language is skipped, the next one taken', pickLang(['ru-RU', 'pl-PL']));
  ok(pickLang(['ru-RU']) === 'en' && pickLang([]) === 'en' && pickLang(undefined) === 'en', 'nothing known -> English');
  ok(pickLang(['FR-ca']) === 'fr', 'case does not matter');
  ok(textOf('tr', 'connecting', { id: '123 456 789' }).includes('123 456 789'), 'fields filled', textOf('tr', 'connecting', { id: '123 456 789' }));
  ok(textOf('xx', 'ended') === WORDS.en.ended, 'unknown language -> English');
}

function same(a, b) { return JSON.stringify(a) === JSON.stringify(b); }
console.log(`\n${pass} passed, ${fail} failed`);
process.exit(fail ? 1 : 0);
