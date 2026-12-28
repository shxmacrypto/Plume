// page.js proposes to save what the person typed, and not what Plume has just filled in.
// node --test tests/page_pw.test.js
const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const src = fs.readFileSync(path.join(__dirname, '../src/page.js'), 'utf8').replace(/\r\n/g, '\n');
const from = src.indexOf('const isPw = (el)'), to = src.indexOf('/* ---------- Mode lecture');
const at = src.indexOf('fill(u, p');
const fill = src.slice(at, src.indexOf('\n      },', at) + 8);

// A page with one form: `fields` are its inputs, in order.
function page(...fields) {
  const on = {}, sent = [];
  class HTMLInputElement { get value() { return this.v; } set value(x) { this.v = x; } }
  const form = { querySelectorAll: (q) => inputs.filter((i) => !q.includes('password') || i.type === 'password') };
  const inputs = fields.map(([type, v = '']) => Object.assign(new HTMLInputElement(), {
    tagName: 'INPUT', type, v, form, offsetParent: {}, dispatchEvent() {}, closest: () => null,
    compareDocumentPosition(o) { return inputs.indexOf(o) > inputs.indexOf(this) ? 4 : 2; },
  }));
  const document = { addEventListener: (n, f) => (on[n] = on[n] || []).push(f), querySelectorAll: form.querySelectorAll };
  const api = new Function('location', 'document', 'post', 'Node', 'HTMLInputElement', 'Event', `${src.slice(from, to)}
    return { ${fill} };`)({ origin: 'https://a.example' }, document, (m) => sent.push(m), { DOCUMENT_POSITION_FOLLOWING: 4 }, HTMLInputElement, class {});
  const fillIn = (u, p) => { api.fill(u, p, 'https://a.example'); assert.equal(inputs.at(-1).value, p); };
  return { inputs, sent, fill: fillIn, submit: () => on.submit.forEach((f) => f({ target: form })) };
}

test('a filled password is not proposed again, with or without a name field', () => {
  const both = page(['text'], ['password']);
  both.fill('sam', 'one');
  both.submit();
  assert.deepEqual(both.sent, []);
  // the page asks only for the password (the name was given on the page before)
  const alone = page(['password']);
  alone.fill('sam', 'one');
  alone.submit();
  assert.deepEqual(alone.sent, []);
});

test('what the person typed over it is proposed', () => {
  const alone = page(['password']);
  alone.fill('sam', 'one');
  alone.inputs[0].value = 'two';
  alone.submit();
  alone.submit();
  assert.deepEqual(alone.sent, [{ c: 'pw-save', u: '', p: 'two' }]);
  const both = page(['email'], ['password']);
  both.fill('sam', 'one');
  both.inputs[0].value = 'alex';
  both.submit();
  assert.deepEqual(both.sent, [{ c: 'pw-save', u: 'alex', p: 'one' }]);
});
