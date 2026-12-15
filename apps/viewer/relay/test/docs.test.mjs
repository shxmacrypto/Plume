// The relay's README says the same limits as the code (Node alone). Run: node test/docs.test.mjs
import { readFileSync } from 'node:fs';

const here = (p) => new URL(p, import.meta.url);
const worker = readFileSync(here('../src/worker.js'), 'utf8');
const readme = readFileSync(here('../README.md'), 'utf8');
let pass = 0, fail = 0;
const ok = (c, name, got) => { if (c) { pass++; console.log('ok  ', name); } else { fail++; console.log('FAIL', name, JSON.stringify(got)); } };

const perSource = Number(/const JOINS_PER_SOURCE = (\d+)/.exec(worker)?.[1]);
const perId = Number(/const JOINS_PER_MINUTE = (\d+)/.exec(worker)?.[1]);
ok(perSource > 0 && perId > 0, 'limits found in worker.js', { perSource, perId });

// every "<n> a minute per address / per ID" of the README
const said = [...readme.replace(/\s+/g, ' ').matchAll(/(\d+) a minute per (address|ID)/g)].map((m) => ({ n: Number(m[1]), per: m[2] }));
ok(said.length >= 2, 'the README gives the limits', said);
for (const s of said) {
  const want = s.per === 'ID' ? perId : perSource;
  ok(s.n === want, `README "${s.n} a minute per ${s.per}" = code (${want})`, s);
}

console.log(`\n${pass} passed, ${fail} failed`);
process.exit(fail ? 1 : 0);
