// Every limit of the sharing server, and the checks on what people send. README.md, "The free plan", has the arithmetic.

export const DAY = 86_400_000;

/// 26 letters and digits that cannot be confused (no 0/o, 1/i/l): 31^26 is a little over 2^128.
export const ALPHABET = "23456789abcdefghjkmnpqrstuvwxyz";
export const ID = /^[2-9a-hjkmnp-z]{26}$/;

export function newId() {
  let out = "";
  while (out.length < 26) {
    for (const b of crypto.getRandomValues(new Uint8Array(40))) {
      // 248 = 8 × 31: the bytes above would favour some letters
      if (b < 248 && out.length < 26) out += ALPHABET[b % 31];
    }
  }
  return out;
}

const hex = (bytes) => [...bytes].map((b) => b.toString(16).padStart(2, "0")).join("");
export const randomHex = (bytes) => hex(crypto.getRandomValues(new Uint8Array(bytes)));
export const sha256 = async (text) => hex(new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text))));

/// What is accepted: the type, and the ending of its address. Nothing a browser could run (no SVG, no HTML).
export const TYPES = {
  "image/png": "png",
  "image/jpeg": "jpg",
  "image/webp": "webp",
  "image/gif": "gif",
  "video/mp4": "mp4",
};

/// The limits. A variable of the same name with `SNAP_` in front can only make one smaller: the tests use it, and the
/// owner may (`[vars]` of wrangler.toml), for instance SNAP_VIDEO after the measures of test/live.mjs.
export const DEFAULTS = {
  LIFE_MS: 7 * DAY,
  PHOTO: 10_000_000, // bytes
  VIDEO: 50_000_000, // Discord reads at most 50 MB for a preview
  POSTER: 1_048_576,

  // Plume Snap's own part of what one Free account may use (Plume Music Jam and the Viewer relay use the same account)
  STORED: 3_000_000_000, // bytes at any moment, of 5 GB
  // each UTC day:
  INTAKE: 1_000_000_000, // new bytes: one bad day cannot fill the whole week
  REQUESTS: 40_000, // to the Durable Objects, of 100,000
  ROWS: 40_000, // written, of 100,000
  SECONDS: 39_000, // objects at work: × 0.128 GB = 4,992 GB-s, of 13,000
  // and one internet address, each day, counted in memory only
  WHO_INTAKE: 250_000_000,
  WHO_REQUESTS: 10_000,
  WHO_SECONDS: 8_000,

  PIECE: 8 * 1024 * 1024, // the most one answer to a Range request carries: the browser asks for the rest when it needs it
  GRACE_MS: 30_000, // what a transfer gets on top of its size at the slowest speed below
  UP_RATE: 125_000, // bytes a second: 1 Mbit/s
  DOWN_RATE: 200_000,
};

export function limits(env) {
  const out = {};
  for (const [name, def] of Object.entries(DEFAULTS)) {
    const v = Number(env[`SNAP_${name}`]);
    out[name] = Number.isFinite(v) && v > 0 ? Math.min(v, def) : def;
  }
  return out;
}

/// New files are refused from this part of a daily budget on; what is already shared may use the rest.
export const NEAR = 0.75;
/// The place a file takes: its bytes, and what SQLite adds (measured: 74 KB for 48 MB, about 25 KB for a small one).
export const chargeFor = (bytes) => bytes + Math.ceil(bytes / 500) + 65_536;
/// Bytes in one row (a row may have 8 MB; small ones keep the memory low and make a range cheap to read).
export const CHUNK = 1_048_576;

/// The rows written for a file, its arrival and its removal together. Counted with SQLite's `rowsWritten`: one per piece,
/// its tables 3, its alarm 1, the ledger 5 to 9; removing is billed like writing, so the pieces count twice.
export const rowsFor = (bytes) => 2 * Math.ceil(bytes / CHUNK) + 16;

const ascii = (b, from, to) => String.fromCharCode(...b.subarray(from, to));
// the kinds of MP4 that Plume Snap's recorder, FFmpeg and the like write (not QuickTime, not HEIC, not an M4A song)
const BRANDS = /^(isom|iso[2-9]|mp4[12]|avc1|M4V |MSNV|dash)$/;

/// The type told by the first bytes, or null. What the sender claims is only compared with it.
export function sniff(b) {
  if (b.length < 24) return null;
  if (hex(b.subarray(0, 8)) === "89504e470d0a1a0a" && ascii(b, 12, 16) === "IHDR") return "image/png";
  if (b[0] === 0xff && b[1] === 0xd8 && b[2] === 0xff) return "image/jpeg";
  if (/^GIF8[79]a$/.test(ascii(b, 0, 6))) return "image/gif";
  if (ascii(b, 0, 4) === "RIFF" && ascii(b, 8, 12) === "WEBP") return "image/webp";
  if (ascii(b, 4, 8) === "ftyp" && BRANDS.test(ascii(b, 8, 12))) return "video/mp4";
  return null;
}

/// "1920x1080", or null.
export function size(text) {
  const m = /^([1-9]\d{0,4})x([1-9]\d{0,4})$/.exec(text || "");
  return m && +m[1] <= 65535 && +m[2] <= 65535 ? { w: +m[1], h: +m[2] } : null;
}

/// The length of a video in seconds (up to a day), or null.
export function duration(text) {
  if (!/^\d{1,5}(\.\d{1,6})?$/.test(text || "")) return null;
  const v = Number(text);
  return v > 0 && v <= 86_400 ? v : null;
}

/// What a `Range` header asks of `size` bytes: null (everything), "bad" (nothing there), or the first and last byte.
/// Several ranges at once are answered with everything, which HTTP allows.
export function range(header, size) {
  const m = /^bytes=(\d*)-(\d*)$/.exec((header || "").trim());
  if (!m || (m[1] === "" && m[2] === "")) return null;
  if (m[1] === "") {
    const n = Number(m[2]);
    return n === 0 ? "bad" : { from: Math.max(0, size - n), to: size - 1 };
  }
  const from = Number(m[1]);
  const to = m[2] === "" ? size - 1 : Math.min(Number(m[2]), size - 1);
  if (m[2] !== "" && Number(m[2]) < from) return null; // not a range at all: ignored
  return from >= size ? "bad" : { from, to };
}

/// Does an `If-None-Match` header name this tag?
export const matches = (header, etag) => !!header && (header.trim() === "*" || header.split(",").some((t) => t.trim().replace(/^W\//, "") === etag));

/// One home: a whole /64 for IPv6 (2^64 addresses), the address itself for IPv4.
export function home(address) {
  if (!address.includes(":")) return address;
  const [a, b = ""] = address.split("::");
  const left = a.split(":").filter(Boolean);
  const right = b.split(":").filter(Boolean);
  const all = address.includes("::") ? [...left, ...Array(Math.max(0, 8 - left.length - right.length)).fill("0"), ...right] : left;
  return all.slice(0, 4).map((x) => x.toLowerCase().replace(/^0+(?=.)/, "")).join(":");
}
