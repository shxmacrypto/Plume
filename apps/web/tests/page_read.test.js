// page.js: the article of a page, its Markdown, and forced dark mode on a page that is dark already. The functions are taken out of the
// file and given a small pretended document.
// node --test tests/page_read.test.js
const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const src = fs.readFileSync(path.join(__dirname, '../src/page.js'), 'utf8').replace(/\r\n/g, '\n');
const cut = (a, b) => { const i = src.indexOf(a), j = src.indexOf(b, i); assert.ok(i >= 0 && j > i, a); return src.slice(i, j); };

test('the article is found again the second time', () => {
  const article = (document) => new Function('document', cut('  function article() {', '  function clean(') + 'return article;')(document);
  const block = (...texts) => { const el = { children: [] }; el.children = texts.map((t) => ({ tagName: 'P', innerText: t, parentElement: el })); return el; };
  const menu = block('a', 'b'), story = block('x'.repeat(900), 'y'.repeat(900)), notes = block('z'.repeat(50));
  const all = [menu, story, notes].flatMap((b) => b.children);
  for (const pick of [null, { innerText: 'a short summary' }]) {
    const f = article({ querySelector: () => pick, querySelectorAll: () => all, body: 'body' });
    assert.equal(f(), story);
    assert.equal(f(), story, 'the second time');
    assert.deepEqual(Object.keys(story), ['children'], 'the page is left as it was');
  }
});

test('Markdown: a picture that is a link stays a picture', () => {
  const toMd = new Function(cut('  const linkText =', '  // #33 lecture') + 'return toMd;')();
  const txt = (t) => ({ nodeType: 3, nodeValue: t });
  const el = (tag, attrs, ...kids) => ({ nodeType: 1, tagName: tag.toUpperCase(), childNodes: kids, getAttribute: (k) => attrs[k] ?? null });
  const cat = el('img', { src: 'https://x/s.jpg', alt: 'Cat [1]' });
  assert.equal(toMd(el('a', { href: 'https://x/big.jpg' }, cat), true), '[![Cat 1](https://x/s.jpg)](https://x/big.jpg)');
  assert.equal(toMd(el('a', { href: 'h' }, txt('a [b] '), cat, txt(' c]')), true), '[a b ![Cat 1](https://x/s.jpg) c](h)');
  assert.equal(toMd(el('a', { href: 'h' }, txt('a [b] c')), true), '[a b c](h)', 'brackets of the text still removed');
  assert.equal(toMd(el('a', { href: 'h' }, cat), false), '', 'without pictures: no empty link');
  assert.equal(toMd(el('a', { href: 'h' }, el('img', { src: 'https://x/a_(1).jpg' })), true), '[![](https://x/a_%281%29.jpg)](h)');
});

test('forced dark mode leaves a page that is dark by itself', () => {
  // html and body colours of the page alone; Plume's white background covers the one of html while its style is there
  const run = (html, body, color) => {
    const style = { textContent: '', isConnected: false };
    const document = { body: null, head: null, documentElement: { appendChild() { style.isConnected = true; } }, createElement: () => style, addEventListener() {} };
    const getComputedStyle = (el) => el === document.documentElement
      ? { backgroundColor: style.textContent.includes('background:#fff') ? 'rgb(255, 255, 255)' : html } : { backgroundColor: body, color };
    const apply = new Function('document', 'getComputedStyle', 'cfg', cut('  const ADS =', "  document.addEventListener('DOMContentLoaded', apply);") + 'return apply;')(document, getComputedStyle, () => ({ dark: true }));
    apply(); // the start of the document: no body yet
    assert.match(style.textContent, /invert/, 'no white flash');
    document.body = {};
    apply(); // DOMContentLoaded
    return style.textContent.includes('invert');
  };
  const none = 'rgba(0, 0, 0, 0)';
  assert.equal(run('rgb(17, 17, 17)', none, 'rgb(238, 238, 238)'), false, 'dark background on html');
  assert.equal(run(none, none, 'rgb(255, 255, 255)'), false, 'color-scheme: dark');
  assert.equal(run(none, 'rgb(17, 17, 17)', 'rgb(238, 238, 238)'), false, 'dark background on body');
  assert.equal(run(none, none, 'rgb(0, 0, 0)'), true, 'a white page');
  assert.equal(run('rgb(255, 255, 255)', none, 'rgb(0, 0, 0)'), true);
});
