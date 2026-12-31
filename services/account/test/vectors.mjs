// Makes test/vectors.json (`node test/vectors.mjs`), read by the tests here and by those of crates/plume-account.
import { writeFileSync } from "node:fs";
import * as P from "../client/plume-library.mjs";

const T = 115565570000; // 16 ms steps: a day of 2028
const song = (n, i, f = {}) => ({ k: "song", n, f: { i: [T, i], ...f } });
const LIST = "a1b2c3d4e5f60718";
const files = P.nameByTags("Étoile  Lente", "Nova Quill", "Tin Boats");
const records = [
  song("y:dQw4w9WgXcQ", ["Blue Kettle", "Nova Quill", "Tin Boats", 213000, 2021, 4, 0], { l: [T + 1, true], a: [T + 1, 1849078125] }),
  song(files, ["Étoile  Lente", "Nova Quill", "Tin Boats", 187500, 2021, 5, 0], { y: [T + 9, "AAAAAAAAAAA"], f0a1b2c3d: [T, true] }),
  song("s:https://soundcloud.com/nova/lamp", ["Lamp 😀", "Nova", "", 61000, 0, 0, 1], { l: [T + 3, false], c: [T, "https://i1.sndcdn.com/a.jpg"] }),
  { k: "list", n: LIST, f: { n: [T + 2, "Evening"], a: [T + 2, 1849078126], o: [T + 2, "UzzzzAB"], x: [T + 2, false] } },
  { k: "list", n: "00000000000000ff", f: { n: [T + 4, "Loud"], s: [T + 4, [0, 50, "added", [["artist", 0, "nova"], ["year", 1, "2020"]]]] } },
  { k: "item", n: `${LIST}\ny:dQw4w9WgXcQ\n0`, f: { o: [T + 5, "UzzzzAB1V"] } },
  { k: "item", n: `${LIST}\ny:dQw4w9WgXcQ\n1`, f: { o: [T + 5, "UzzzzAB2V"], x: [T + 7, true] } },
  { k: "item", n: `${LIST}\ny:notinthisba\n0`, f: { o: [T + 6, "UzzzzCDV"] } },
  { k: "plays", n: "0a1b2c3d\n20280804\n0", f: { p: [T + 8, [[1849078125, 200, "y:dQw4w9WgXcQ", "Blue Kettle", "Nova Quill"]]] } },
  { k: "later", n: "a kind of a later version", f: { zz9: [T, [1, ["x", null, true]]] } },
];

const merges = [
  ["each field on its own", { l: [T, true], i: [T, ["A"]] }, { l: [T + 5, false], c: [T, "https://x/y.jpg"] }],
  ["the newest", { n: [T + 9, "Evening"] }, { n: [T + 8, "Morning"] }],
  ["same moment: the greater value", { l: [T, false], n: [T, "a"], o: [T, "zz"] }, { l: [T, true], n: [T, "\u{1F600}"], o: [T, null] }],
  ["same moment, texts by UTF-8 bytes", { n: [T, "\uFFFD"] }, { n: [T, "\u{1F600}"] }],
  ["same moment, lists", { i: [T, ["A", 2]] }, { i: [T, ["A", 2, 0]] }],
  ["a field of a later version stays", { zz9: [T, [1, ["x"]]] }, { l: [T, true] }],
];

// texts that are not a batch: taken by nobody
const bad = [
  '{"v":2,"t":[]}',
  '{"v":1,"t":[["song",["y:a"],{"l":[0,[1.5],[0,[true]]]}]]}',
  '{"v":1,"t":[["song",["y:a"],{"l":[0,[5],[0,[true,false]]]}]]}',
  '{"v":1,"t":[["song",["y:a"],{"l":[[3],[5],[0,[true]]]}]]}',
  '{"v":1,"t":[["song",["y:a"],{"l":[0,[0],[0,[true]]]}]]}',
  '{"v":1,"t":[["song",[""],{}]]}',
  '{"v":1,"t":[["song",["y:a"],{"L":[0,[5],[0,[true]]]}]]}',
  '{"v":1,"t":[["song",["y:a"],{"l":[0,[5],[0,[{"a":1}]]]}]]}',
  '{"v":1,"t":[["item",[[0],[0],[0]],{}]]}',
  '{"v":1,"t":[["song",["y:a"],{"l":[0,[9007199254740992],[0,[true]]]}]]}',
  '{"v":1,"t":[["song",["\\ud800"],{}]]}',
];
for (const b of bad) {
  let ok = false;
  try { P.batchRecords(b); ok = true; } catch {}
  if (ok) throw new Error("taken: " + b);
}

const folds = ["  Étoile  FILANTE\u00a0\u3000(Live) ", "E\u0301toile", "ΟΔΟΣ", "İstanbul", "A\u0000B\tC", "東京\u2003ナイト"];
const betweens = [["", null], ["", "V"], ["V", null], ["V", "W"], ["V", "V1"], ["", "01"], ["zz", null], ["Az", "B"]];

const verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const sha = new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(verifier)));
const batch = await P.pack(records);
const byName = (a, b) => (a.k + a.n < b.k + b.n ? -1 : 1);
if (JSON.stringify((await P.unpack(batch)).sort(byName).map((r) => [r.k, r.n])) !== JSON.stringify([...records].sort(byName).map((r) => [r.k, r.n]))) throw new Error("batch");

const out = {
  pkce: { verifier, challenge: P.b64(sha).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "") },
  batch: { records, text: P.batchText(P.sorted(records)), packed: P.b64(batch) },
  bad,
  merges: merges.map(([what, a, b]) => ({ what, a, b, out: P.mergeFields(a, b) })),
  clock: [[0, 1849049125000], [T + 100, 1849049125000], [T, 1000], [P.MAX_STAMP, 1000]].map(([last, now]) => ({ last, now, next: new P.Clock(last).next(now) })),
  folds: folds.map((s) => [s, P.fold(s)]),
  tags: ["Blue  Kettle", "Nova Quill", "", P.nameByTags("Blue  Kettle", "Nova Quill", "")],
  betweens: betweens.map(([a, b]) => [a, b, P.between(a, b)]),
  runs: [["", null, 1], ["UzzzzAB", null, 3], ["V", "W", 2], ["zzzzzz", null, 1]].map(([a, b, n]) => [a, b, n, P.run(a, b, n, [7, 200])]),
};
for (const m of merges) if (!P.sameFields(P.mergeFields(m[1], m[2]), P.mergeFields(m[2], m[1]))) throw new Error("merge depends on the order: " + m[0]);
writeFileSync(new URL("./vectors.json", import.meta.url), JSON.stringify(out, null, 1) + "\n");
