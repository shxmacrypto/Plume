// The library of a Plume account, client side: batches of changes, merge, order keys, names of songs. The reference of
// the protocol (PROTOCOL.md): the test vectors are made with it, and the web player may load it as it is. No dependency;
// nothing here talks to the network.

const enc = new TextEncoder();
const dec = new TextDecoder("utf-8", { fatal: true });

export const MAX_STAMP = Number.MAX_SAFE_INTEGER;
/// A batch, packed and unpacked (bytes), and what one may hold.
export const LIMITS = { packed: 512 * 1024, plain: 24 * 1024 * 1024, records: 100_000, name: 2000 };

export const random = (n) => globalThis.crypto.getRandomValues(new Uint8Array(n));

export function b64(bytes) {
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
}

export const unb64 = (s) => Uint8Array.from(atob(s.replace(/\s/g, "")), (c) => c.charCodeAt(0));

// ---- a batch: records {k, n, f: {field: [stamp, value]}}, laid out by columns, then deflated

async function through(bytes, stream, most = Infinity) {
  const w = stream.writable.getWriter();
  w.write(bytes).catch(() => {});
  w.close().catch(() => {});
  const parts = [];
  let size = 0;
  for (const r = stream.readable.getReader(); ; ) {
    const { done, value } = await r.read();
    if (done) break;
    size += value.length;
    if (size > most) {
      r.cancel().catch(() => {});
      throw new Error("too big");
    }
    parts.push(value);
  }
  const out = new Uint8Array(size);
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }
  return out;
}

const whole = (v) => Number.isSafeInteger(v);
const deltas = (v) => v.map((x, i) => x - (i ? v[i - 1] : 0));

function sums(v) {
  let x = 0;
  return v.map((d) => {
    if (!whole(d) || !whole((x += d))) throw new Error("bad number");
    return x;
  });
}

/// [0, values] · [1, differences] when all are whole numbers · [2, columns] when all are lists of one length
function column(v) {
  if (v.length && v.every(whole)) return [1, deltas(v)];
  const n = Array.isArray(v[0]) ? v[0].length : 0;
  if (n && v.every((x) => Array.isArray(x) && x.length === n)) return [2, v[0].map((_, i) => column(v.map((x) => x[i])))];
  return [0, v];
}

function values(c, n, deep = 0) {
  if (!Array.isArray(c) || !Array.isArray(c[1]) || deep > 4) throw new Error("bad column");
  if (c[0] === 2) {
    const cols = c[1].map((x) => values(x, n, deep + 1));
    return Array.from({ length: n }, (_, i) => cols.map((x) => x[i]));
  }
  if (c[1].length !== n) throw new Error("bad column");
  if (c[0] === 1) return sums(c[1]);
  if (c[0] !== 0 || !c[1].every((x) => goodValue(x, 0))) throw new Error("bad column");
  return c[1];
}

/// The text of a batch, before it is deflated.
export function batchText(records) {
  const kinds = new Map();
  for (const r of records) {
    if (!kinds.has(r.k)) kinds.set(r.k, []);
    kinds.get(r.k).push(r);
  }
  // songs first, then playlists: the items point at them
  const order = [...kinds.keys()].sort((a, b) => ["item", "list", "song"].indexOf(b) - ["item", "list", "song"].indexOf(a) || (a < b ? -1 : 1));
  const at = { song: new Map(), list: new Map() };
  const t = order.map((k) => {
    const rs = kinds.get(k);
    at[k]?.clear();
    rs.forEach((r, i) => at[k]?.set(r.n, i));
    let names = rs.map((r) => r.n);
    if (k === "item") {
      const cut = names.map((n) => {
        const [a, b] = [n.indexOf("\n"), n.lastIndexOf("\n")];
        return [n.slice(0, a), n.slice(a + 1, b), Number(n.slice(b + 1))];
      });
      names = [cut.map((c) => at.list.get(c[0]) ?? c[0]), cut.map((c) => at.song.get(c[1]) ?? c[1]), cut.map((c) => c[2])];
    }
    const fields = {};
    for (const f of new Set(rs.flatMap((r) => Object.keys(r.f)))) {
      const own = rs.map((_, i) => i).filter((i) => Object.hasOwn(rs[i].f, f));
      fields[f] = [own.length === rs.length ? 0 : deltas(own), deltas(own.map((i) => rs[i].f[f][0])), column(own.map((i) => rs[i].f[f][1]))];
    }
    return [k, names, fields];
  });
  return JSON.stringify({ v: 1, t });
}

/// Sorted so that it packs well (any order is right).
export function sorted(records) {
  const key = (r) => (r.k === "song" ? [r.f.i?.[1]?.[1], r.f.i?.[1]?.[2], r.f.i?.[1]?.[5]] : r.k === "item" ? [r.n.split("\n")[0], r.f.o?.[1]] : [r.n]);
  return records
    .map((r) => [key(r), r])
    .sort(([a], [b]) => {
      for (let i = 0; i < Math.max(a.length, b.length); i++) if (a[i] !== b[i]) return (a[i] ?? "") < (b[i] ?? "") ? -1 : 1;
      return 0;
    })
    .map((x) => x[1]);
}

/// A batch as it is stored: 1, then the text deflated (raw).
export async function pack(records) {
  const body = await through(enc.encode(batchText(sorted(records))), new CompressionStream("deflate-raw"));
  const out = new Uint8Array(body.length + 1);
  out[0] = 1;
  out.set(body, 1);
  return out;
}

const has = (o, k) => Object.hasOwn(o, k);
const goodField = (s) => typeof s === "string" && /^[a-z][a-z0-9]{0,15}$/.test(s);

function goodValue(v, deep) {
  if (v === null || typeof v === "boolean") return true;
  if (typeof v === "string") return v.isWellFormed();
  if (typeof v === "number") return whole(v);
  return Array.isArray(v) && deep < 4 && v.every((x) => goodValue(x, deep + 1));
}

/// The records of a text. Throws when it is not one of ours: a batch is taken whole or not at all.
export function batchRecords(text) {
  const { v, t } = JSON.parse(text);
  if (v !== 1 || !Array.isArray(t)) throw new Error("not a batch");
  const names = {};
  const out = [];
  for (const [k, given, fields] of t) {
    if (!goodField(k) || !Array.isArray(given)) throw new Error("bad kind");
    let ns = given;
    if (k === "item") {
      const [lists, songs, copies] = given;
      if (!Array.isArray(lists) || songs?.length !== lists.length || copies?.length !== lists.length) throw new Error("bad items");
      const name = (x, of) => (typeof x === "string" ? x : names[of]?.[x]);
      ns = lists.map((l, i) => {
        const [a, b] = [name(l, "list"), name(songs[i], "song")];
        if (a === undefined || b === undefined || !whole(copies[i])) throw new Error("bad item");
        return `${a}\n${b}\n${copies[i]}`;
      });
    }
    if (out.length + ns.length > LIMITS.records || !ns.every((n) => typeof n === "string" && n && n.length <= LIMITS.name && n.isWellFormed())) throw new Error("bad names");
    names[k] = ns;
    const rs = ns.map((n) => ({ k, n, f: {} }));
    for (const [f, [where, stamps, col]] of Object.entries(fields)) {
      if (!goodField(f) || !Array.isArray(stamps)) throw new Error("bad field");
      const at = where === 0 ? rs.map((_, i) => i) : sums(where);
      const s = sums(stamps);
      const val = values(col, at.length);
      if (s.length !== at.length) throw new Error("bad field");
      at.forEach((i, j) => {
        if (!rs[i] || has(rs[i].f, f) || s[j] <= 0) throw new Error("bad field");
        rs[i].f[f] = [s[j], val[j]];
      });
    }
    out.push(...rs);
  }
  return out;
}

export async function unpack(bytes) {
  if (bytes[0] !== 1) throw new Error("not a batch");
  return batchRecords(dec.decode(await through(bytes.subarray(1), new DecompressionStream("deflate-raw"), LIMITS.plain)));
}

// ---- merge

const rank = (v) => (v === null ? 0 : v === false ? 1 : v === true ? 2 : typeof v === "number" ? 3 : typeof v === "string" ? 4 : 5);

function compareText(a, b) {
  const [x, y] = [enc.encode(a), enc.encode(b)];
  for (let i = 0; i < Math.min(x.length, y.length); i++) if (x[i] !== y[i]) return x[i] - y[i];
  return x.length - y.length;
}

/// null < false < true < numbers < texts (by their UTF-8 bytes) < lists (item by item, then the shorter first).
export function compareValues(a, b) {
  const d = rank(a) - rank(b);
  if (d) return d;
  if (typeof a === "number") return a - b;
  if (typeof a === "string") return compareText(a, b);
  if (!Array.isArray(a)) return 0;
  for (let i = 0; i < Math.min(a.length, b.length); i++) {
    const c = compareValues(a[i], b[i]);
    if (c) return c;
  }
  return a.length - b.length;
}

/// Field by field, the newest stamp wins; equal stamps, the greater value. The same whatever the order.
export function mergeFields(a, b) {
  const out = { ...a };
  for (const [name, reg] of Object.entries(b)) {
    const old = has(out, name) ? out[name] : null;
    if (!old || reg[0] > old[0] || (reg[0] === old[0] && compareValues(reg[1], old[1]) > 0)) out[name] = reg;
  }
  return out;
}

export function sameFields(a, b) {
  const [x, y] = [Object.keys(a), Object.keys(b)];
  return x.length === y.length && x.every((k) => has(b, k) && a[k][0] === b[k][0] && compareValues(a[k][1], b[k][1]) === 0);
}

/// The clock: steps of 16 ms, never goes back, always after everything seen.
export class Clock {
  constructor(last = 0) {
    this.last = last;
  }
  see(stamp) {
    if (stamp > this.last && stamp <= MAX_STAMP) this.last = stamp;
  }
  next(nowMs = Date.now()) {
    this.last = Math.min(Math.max(this.last + 1, Math.floor(nowMs / 16)), MAX_STAMP);
    return this.last;
  }
}

// ---- names of songs

/// A text as it is compared in the name of a song.
export function fold(s) {
  const t = s
    .normalize("NFC")
    .toLowerCase()
    .replace(/[\u0000-\u0020\u007f-\u00a0\u1680\u2000-\u200a\u2028\u2029\u202f\u205f\u3000]+/g, " ")
    .replace(/^ | $/g, "");
  return [...t].slice(0, 200).join("");
}

export const nameByTags = (title, artist, album) => `m:${fold(title)}\u001f${fold(artist)}\u001f${fold(album)}`;

// ---- order keys

const DIGITS = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/// A key strictly between two (a: "" for the start, b: null for the end). The answer never begins `b`.
export function between(a, b) {
  let out = "";
  for (let i = 0; ; i++) {
    const x = i < a.length ? DIGITS.indexOf(a[i]) : 0;
    const y = b !== null && i < b.length ? DIGITS.indexOf(b[i]) : 62;
    const m = (x + y) >> 1;
    if (m > x) return out + DIGITS[m];
    out += DIGITS[x];
    if (x !== y) b = null;
  }
}

/// `n` keys between two, in order, kept together even when another device puts songs at the same place.
export function run(a, b, n, dice = random(2)) {
  const HALF = 62 ** 4 * 31;
  let k = null;
  if (b === null) {
    // at the end: small steps, the keys stay short
    let at = a === "" ? HALF : 0;
    if (a !== "") for (let i = 0; i < 5; i++) at = at * 62 + (i < a.length ? DIGITS.indexOf(a[i]) : 0);
    at += a === "" ? 0 : 3844;
    if (at < 62 ** 5) k = digits(at, 5);
  }
  k = (k ?? between(a, b)) + DIGITS[dice[0] % 62] + DIGITS[1 + (dice[1] % 61)];
  if (n === 1) return [k];
  let w = 1;
  while (62 ** w < n + 1) w++;
  return Array.from({ length: n }, (_, i) => k + digits(i + 1, w) + "V");
}

function digits(x, w) {
  let s = "";
  for (let i = 0; i < w; i++) {
    s = DIGITS[x % 62] + s;
    x = Math.floor(x / 62);
  }
  return s;
}
