// Writes tools/i18n/en/web.json: every text of Plume Web's interface (apps/web/src/ui/*.js: the `TXT.en` and
// `TXT.fr` tables) with a number, its key, its English and its French. A text keeps its number for good.
//   node tools/i18n/web_extract.js
const fs = require('fs');
const path = require('path');
const ui = path.join(__dirname, '..', '..', 'apps', 'web', 'src', 'ui');
const out = path.join(__dirname, 'en', 'web.json');
const TXT = { en: {}, fr: {} };

// the text of the object literal that starts at `at` (its opening brace), strings and templates skipped over
function literal(src, at) {
  let depth = 0;
  for (let i = at; i < src.length; i++) {
    const c = src[i];
    if (c === "'" || c === '"' || c === '`') {
      for (i++; src[i] !== c; i++) if (src[i] === '\\') i++;
    } else if (c === '/' && src[i + 1] === '/') {
      while (src[i] !== '\n') i++;
    } else if (c === '{') depth++;
    else if (c === '}' && --depth === 0) return src.slice(at, i + 1);
  }
  throw new Error('no end');
}

for (const name of fs.readdirSync(ui).filter((f) => f.endsWith('.js') && f !== 'i18n_more.js').sort()) {
  const src = fs.readFileSync(path.join(ui, name), 'utf8');
  if (name === 'i18n.js') {
    const all = (0, eval)('(' + literal(src, src.indexOf('{', src.indexOf('const TXT'))) + ')');
    Object.assign(TXT.en, all.en);
    Object.assign(TXT.fr, all.fr);
  }
  const re = /Object\.assign\(TXT\.(en|fr),\s*\{/g;
  for (let m; (m = re.exec(src)); ) {
    Object.assign(TXT[m[1]], (0, eval)('(' + literal(src, m.index + m[0].length - 1) + ')'));
  }
}

const old = fs.existsSync(out) ? JSON.parse(fs.readFileSync(out, 'utf8')).items : [];
const ids = new Map(old.map((it) => [it.key, it.id]));
let free = old.reduce((n, it) => Math.max(n, it.id + 1), 0);
const items = [];
for (const key of Object.keys(TXT.en)) {
  const en = TXT.en[key];
  if (typeof en !== 'string') continue;
  const id = ids.has(key) ? ids.get(key) : free++;
  items.push({ id, key, en, fr: typeof TXT.fr[key] === 'string' ? TXT.fr[key] : en });
}
fs.writeFileSync(out, JSON.stringify({ app: 'web', kind: 'js', items }, null, 1));
console.log('web', items.length, 'texts,', Object.keys(TXT.fr).length, 'in French');
