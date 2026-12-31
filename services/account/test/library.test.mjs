import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import * as L from "../client/plume-library.mjs";

const v = JSON.parse(readFileSync(new URL("./vectors.json", import.meta.url)));
const byName = (r) => [...r].sort((a, b) => (a.k + a.n < b.k + b.n ? -1 : 1));

test("vectors", async () => {
  assert.deepEqual(byName(await L.unpack(L.unb64(v.batch.packed))), byName(v.batch.records));
  assert.deepEqual(byName(L.batchRecords(v.batch.text)), byName(v.batch.records));
  for (const b of v.bad) assert.throws(() => L.batchRecords(b), undefined, b);
  for (const m of v.merges) { assert.deepEqual(L.mergeFields(m.a, m.b), m.out); assert.ok(L.sameFields(L.mergeFields(m.b, m.a), m.out)); }
  for (const c of v.clock) assert.equal(new L.Clock(c.last).next(c.now), c.next);
  for (const [a, b] of v.folds) assert.equal(L.fold(a), b);
  for (const [a, b, k] of v.betweens) { assert.equal(L.between(a, b), k); assert.ok(k > a && (b === null || k < b)); }
  for (const [a, b, n, k] of v.runs) { assert.deepEqual(L.run(a, b, n, [7, 200]), k); for (const x of k) assert.ok(x > a && (b === null || x < b)); }
});

test("a bomb is refused", async () => {
  const big = new Uint8Array(L.LIMITS.plain + 10).fill(32);
  const w = new Blob([big]).stream().pipeThrough(new CompressionStream("deflate-raw"));
  const z = new Uint8Array(await new Response(w).arrayBuffer());
  const b = new Uint8Array(z.length + 1); b[0] = 1; b.set(z, 1);
  assert.ok(b.length < 100000);
  await assert.rejects(L.unpack(b), /too big/);
});

test("order keys: thousands of insertions anywhere stay in order", () => {
  const keys = [];
  for (let i = 0; i < 4000; i++) {
    const at = Math.floor(Math.random() * (keys.length + 1)), n = 1 + Math.floor(Math.random() * 3);
    const k = L.run(keys[at - 1] ?? "", keys[at] ?? null, n);
    keys.splice(at, 0, ...k);
  }
  for (let i = 1; i < keys.length; i++) assert.ok(keys[i - 1] < keys[i]);
  assert.ok(Math.max(...keys.map((k) => k.length)) < 100);
});
