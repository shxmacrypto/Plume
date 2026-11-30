// Every limit of a Jam, and the checks on what people send. Text from other people is data: cleaned, cut, never markup.

export const PROTOCOL = 1;

export const LIMITS = {
  people: 20,
  pending: 10, // connected, but did not say hello yet
  message: 64 * 1024, // bytes
  queue: 200,
  perAdd: 100,
  name: 24,
  title: 150,
  artist: 150,
  album: 120,
  duration: 12 * 3600, // seconds
};

/// Times (ms). In `wrangler dev` a test can shorten some of them (`--var JAM_HARD_MS:5000`); never set when deployed.
export function times(env) {
  const n = (name, def) => {
    const v = Number(env[name]);
    return Number.isFinite(v) && v > 0 ? Math.min(v, def) : def;
  };
  return {
    hard: n("JAM_HARD_MS", 12 * 3600_000), // the end, whatever happens
    empty: n("JAM_EMPTY_MS", 10 * 60_000), // the end after the last person left
    grace: n("JAM_GRACE_MS", 20_000), // a host who lost the connection keeps the role this long
    hello: n("JAM_HELLO_MS", 10_000),
    dead: n("JAM_DEAD_MS", 100_000), // silent this long (people send a keepalive every 25 s)
    lead: n("JAM_LEAD_MS", 700), // "start" reaches everybody before the moment to start
    quorum: n("JAM_QUORUM_MS", 1500), // most people are ready: the others get this long
    slow: n("JAM_SLOW_MS", 8000), // after this, the first person ready is enough
    giveup: n("JAM_GIVEUP_MS", 60_000), // nobody could load the song: paused
    skip: n("JAM_SKIP_MS", 2500), // nobody can play the song: the next one
    tail: n("JAM_TAIL_MS", 3000), // the song should be over: next, even if nobody said so
  };
}

/// 12 letters and digits that cannot be confused (no 0/o, 1/i/l): about 59 bits.
export const ALPHABET = "23456789abcdefghjkmnpqrstuvwxyz";
export const CODE = /^[2-9a-hjkmnp-z]{12}$/;

export function newCode() {
  let out = "";
  while (out.length < 12) {
    for (const b of crypto.getRandomValues(new Uint8Array(24))) {
      // 248 = 8 × 31: the bytes above would favour some letters
      if (b < 248 && out.length < 12) out += ALPHABET[b % 31];
    }
  }
  return out;
}

export function randomHex(bytes) {
  return [...crypto.getRandomValues(new Uint8Array(bytes))].map((b) => b.toString(16).padStart(2, "0")).join("");
}

/// Plain text on one line: no control or invisible direction characters, no pile of accents, at most `max` characters.
export function clean(v, max) {
  if (typeof v !== "string") return "";
  let s = v.slice(0, max * 8).toWellFormed().normalize("NFC");
  s = s.replace(/[\p{Cc}\p{Co}\p{Cn}\p{Zl}\p{Zp}�]/gu, " ");
  // invisible characters go (the joiner of compound emoji stays)
  s = s.replace(/\p{Cf}/gu, (c) => (c === "‍" ? c : ""));
  s = s.replace(/(\p{M}{2})\p{M}+/gu, "$1");
  s = s.replace(/\s+/gu, " ").trim();
  return [...s].slice(0, max).join("").trim();
}

export const YT = /^[A-Za-z0-9_-]{11}$/;
/// A song page of SoundCloud, nothing else (no list, no query).
export const SC = /^https:\/\/soundcloud\.com\/[a-z0-9_-]{1,64}\/(?!sets(?:\/|$))[a-z0-9_-]{1,128}(?:\/s-[A-Za-z0-9]{1,32})?$/;

const finite = (v) => typeof v === "number" && Number.isFinite(v);

/// A song as it is kept and sent on, or null when it is not acceptable. Unknown fields are dropped.
export function track(v) {
  if (v === null || typeof v !== "object" || Array.isArray(v)) return null;
  const t = { title: clean(v.title, LIMITS.title), artist: clean(v.artist, LIMITS.artist), album: clean(v.album, LIMITS.album), dur: 0 };
  if (!t.title) return null;
  if (v.dur !== undefined) {
    if (!finite(v.dur) || v.dur < 0 || v.dur > LIMITS.duration) return null;
    t.dur = Math.round(v.dur * 1000) / 1000;
  }
  if (v.yt !== undefined) {
    if (typeof v.yt !== "string" || !YT.test(v.yt)) return null;
    t.yt = v.yt;
  }
  if (v.sc !== undefined) {
    if (typeof v.sc !== "string" || !SC.test(v.sc)) return null;
    t.sc = v.sc;
  }
  // only a file on someone's PC: the others look for it, so it must at least say who plays it
  if (!t.yt && !t.sc && !t.artist) return null;
  return t;
}

/// A position in a song, in seconds (ms precision), or null.
export function position(v) {
  if (!finite(v) || v < 0 || v > LIMITS.duration) return null;
  return Math.round(v * 1000) / 1000;
}

/// A bucket of `burst` messages refilled at `rate` per second.
export class Bucket {
  constructor(burst, rate, now) {
    Object.assign(this, { burst, rate, left: burst, at: now });
  }
  take(now) {
    this.left = Math.min(this.burst, this.left + ((now - this.at) / 1000) * this.rate);
    this.at = now;
    if (this.left < 1) return false;
    this.left -= 1;
    return true;
  }
}
