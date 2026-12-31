// Moteur de recherche personnalisé : validation de l'adresse, encodage des mots, recherche OpenSearch d'un site.
// Mêmes cas que search.rs (Rust revérifie l'adresse à chaque recherche).   node --test tests/search.test.js
const { test } = require('node:test');
const assert = require('node:assert/strict');
const { isAddress, searchCheck, searchEncode, searchFill, searchName, searchFromSite, SEARCH_MAX } = require('../src/ui/search_pure.js');

test('custom address: accepted', () => {
  assert.equal(searchCheck('https://search.example/?q=%s'), '');
  assert.equal(searchCheck('  HTTP://Example.com/s/%s  '), '');
  assert.equal(searchCheck('http://127.0.0.1:9541/?q=%s'), '');
  assert.equal(searchCheck('https://e.com/?q=%s&mail=a@b'), ''); // @ après le nom du site
  assert.equal(searchCheck('https://e.com/?q=%s\n'), '');
});

test('custom address: refused with a reason', () => {
  assert.equal(searchCheck(''), 'empty');
  assert.equal(searchCheck('   '), 'empty');
  assert.equal(searchCheck(undefined), 'empty');
  assert.equal(searchCheck('https://e.com/?q=%s&p=' + 'a'.repeat(SEARCH_MAX)), 'long');
  assert.equal(searchCheck('https://e.com/?q=%s &x'), 'space');
  assert.equal(searchCheck('https://e.com/?a=\u0007%s'), 'space');
  for (const hostile of ['javascript:alert(%s)', 'JavaScript://e.com/%0aalert(%s)', 'data:text/html,%s', 'file:///C:/%s', 'plume://settings/%s',
    'chrome-extension://abc/%s', 'ftp://e.com/%s', 'vbscript:%s', '//e.com/?q=%s', 'e.com/?q=%s']) {
    assert.equal(searchCheck(hostile), 'scheme', hostile);
  }
  assert.equal(searchCheck('https://e.com/?q='), 'none');
  assert.equal(searchCheck('https://e.com/?q=%S'), 'none');
  assert.equal(searchCheck('https://e.com/?q=%s&r=%s'), 'twice');
  assert.equal(searchCheck('https://user:pw@e.com/?q=%s'), 'cred');
  assert.equal(searchCheck('https://user@e.com/?q=%s'), 'cred');
  assert.equal(searchCheck('https://e.com\\@evil.test/?q=%s'), 'cred');
  assert.equal(searchCheck('https://%s.e.com/'), 'host');
  assert.equal(searchCheck('https://e.com:%s/'), 'host');
  assert.equal(searchCheck('https:///?q=%s'), 'host');
});

test('words are encoded like search.rs', () => {
  assert.equal(searchEncode('été à Noël', true), '%C3%A9t%C3%A9+%C3%A0+No%C3%ABl');
  assert.equal(searchEncode('c++ & c#', true), 'c%2B%2B+%26+c%23');
  assert.equal(searchEncode('100% sûr', true), '100%25+s%C3%BBr');
  assert.equal(searchEncode('🦊', true), '%F0%9F%A6%8A');
  assert.equal(searchEncode('%s', true), '%25s');
  assert.equal(searchEncode('a b', false), 'a%20b');
  assert.equal(searchFill('https://ex.test/s?q=%s&lang=fr', 'a b'), 'https://ex.test/s?q=a+b&lang=fr');
  assert.equal(searchFill('https://ex.test/search/%s', 'a b'), 'https://ex.test/search/a%20b');
  assert.equal(searchFill('https://ex.test/?q=%s', '%s %s'), 'https://ex.test/?q=%25s+%25s');
  // décodé, on retrouve exactement ce qui a été tapé
  for (const q of ['été +1 = 100% 🦊', 'a&b=c#d', "l'œuf « dur »"]) {
    const u = new URL(searchFill('https://ex.test/?q=%s', q));
    assert.equal(u.searchParams.get('q'), q);
  }
});

test('display name', () => {
  assert.equal(searchName('  Mon moteur ', 'https://x.test/?q=%s'), 'Mon moteur');
  assert.equal(searchName('', 'https://www.search.example/?q=%s'), 'search.example');
  assert.equal(searchName('x'.repeat(60), ''), 'x'.repeat(40));
});

test("a site's OpenSearch template", () => {
  const page = 'https://www.wiki.example/wiki/Accueil';
  assert.equal(searchFromSite('https://www.wiki.example/w/index.php?search={searchTerms}&title=Special:Search', page),
    'https://www.wiki.example/w/index.php?search=%s&title=Special:Search');
  assert.equal(searchFromSite('/search?q={searchTerms}&p={startPage?}', page), 'https://www.wiki.example/search?q=%s&p=');
  assert.equal(searchFromSite('https://fr.wiki.example/s?q={searchTerms}', page), 'https://fr.wiki.example/s?q=%s'); // sous-domaine
  assert.equal(searchFromSite('https://evil.test/s?q={searchTerms}', page), null); // autre site
  assert.equal(searchFromSite('http://www.wiki.example/s?q={searchTerms}', page), null); // https → http
  assert.equal(searchFromSite('javascript:alert({searchTerms})', page), null);
  assert.equal(searchFromSite('https://www.wiki.example/s?q={searchTerms}&n={count}', page), null); // paramètre obligatoire inconnu
  assert.equal(searchFromSite('https://www.wiki.example/s?q=x', page), null); // pas de {searchTerms}
  assert.equal(searchFromSite('https://u:p@www.wiki.example/s?q={searchTerms}', page), null);
  assert.equal(searchFromSite('https://www.wiki.example/s?q={searchTerms}', 'file:///C:/x.html'), null);
  assert.equal(searchFromSite(42, page), null);
});

// The interface says « search » or « open » before Enter; address.rs then does it. The cases are those of its own test.
test('an address, a file or words: as address.rs decides', () => {
  const rs = require('node:fs').readFileSync(require('node:path').join(__dirname, '../src/address.rs'), 'utf8');
  const lines = rs.split('fn what_is_typed_is_an_address_or_words')[1].split('fn local_hosts_only')[0].split(/\r?\n/).map((l) => l.trim());
  const text = (l) => { const m = /^\(?(?:r#"(.*?)"#|r"(.*?)"|("(?:[^"\\]|\\.)*"))(?:, |,$)/.exec(l); return m && (m[1] ?? m[2] ?? JSON.parse(m[3])); };
  const of = (start) => lines.filter((l) => l.startsWith(start)).map(text).filter((x) => x !== null && x !== undefined);
  const yes = [...of('("'), ...of('(r')], no = of('"');
  assert.ok(yes.length >= 24 && no.length >= 20, `${yes.length} ${no.length}`);
  for (const s of yes) assert.equal(isAddress(s), true, s);
  for (const s of no) assert.equal(isAddress(s), false, s);
});
