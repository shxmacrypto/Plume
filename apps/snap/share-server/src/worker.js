// Plume Snap sharing (Cloudflare Worker + Durable Objects, Free plan): the routes. The counts and the decisions are in
// ledger.js, the bytes in file.js, the page in page.js, the limits in limits.js, the reasons in README.md.
//
//   POST   /api/upload        a photo or a video comes in
//   PUT    /api/<id>/poster   the first frame of a video
//   DELETE /api/<id>          its sender takes it away
//   POST   /api/<id>/report   someone who saw it reports it
//   GET    /api/status        may files come in, and how big
//   POST   /api/owner         the owner's commands (tools/owner.mjs)
//   GET    /<id>              the page        GET /<id>.<ext>  the file       GET /<id>.poster.jpg  the first frame
//
// Nothing is logged here: no console, no analytics, observability off.

import { DAY, ID, TYPES, duration, home, limits, newId, randomHex, sha256, size } from "./limits.js";
import { page, pick } from "./page.js";

export { SnapFile } from "./file.js";
export { SnapLedger } from "./ledger.js";

const SITE = "https://plumeweb.netlify.app";
const FILE = /^\/([2-9a-hjkmnp-z]{26})(\.poster)?\.(png|jpg|webp|gif|mp4)$/;

const SAFE = {
  "X-Content-Type-Options": "nosniff",
  "Referrer-Policy": "no-referrer",
  "X-Frame-Options": "DENY",
  "Cross-Origin-Opener-Policy": "same-origin",
  "Cross-Origin-Resource-Policy": "cross-origin", // the picture and the video are shown by Discord's preview
  "Strict-Transport-Security": "max-age=31536000",
  "Permissions-Policy": "camera=(), microphone=(), geolocation=()",
  "X-Robots-Tag": "noindex, nofollow, noarchive",
};
const PAGE_CSP = "default-src 'none'; style-src 'self'; script-src 'self'; img-src 'self'; media-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
// a file opened by itself: no script at all. The browser's own viewer needs its style, and its origin to load a video
const FILE_CSP = "default-src 'none'; img-src 'self'; media-src 'self'; style-src 'unsafe-inline'; frame-ancestors 'none'; sandbox allow-same-origin";

const STATUS = { type: 415, too_big: 413, rate: 429, full: 503, closed: 503, gone: 410, auth: 401, bad: 400 };

function json(status, body, more = {}) {
  return Response.json(body, { status, headers: { ...SAFE, "Content-Security-Policy": "default-src 'none'", "Cache-Control": "no-store", ...more } });
}

/// `{ error }` with its HTTP code. An address that never existed is a 404, one that is over a 410.
function no({ error, known }, status) {
  const more = {};
  if (error === "rate") more["Retry-After"] = "60";
  if (error === "full" || error === "closed") more["Retry-After"] = "3600";
  if (error === "auth") more["WWW-Authenticate"] = "Bearer";
  return json(status || (error === "gone" && known === false ? 404 : STATUS[error] || 400), { error }, more);
}

const ledger = (env) => env.LEDGER.get(env.LEDGER.idFromName("ledger"));
const file = (env, id) => env.FILES.get(env.FILES.idFromName(id));
const send = (env, id, todo, init = {}) => file(env, id).fetch("https://file/", { ...init, headers: { "x-do": JSON.stringify(todo) } });

/// Who asks (the tests play several addresses and another day with `--var SNAP_TEST:1`, never set when deployed).
function asker(request, env) {
  const test = env.SNAP_TEST ? request.headers : null;
  const who = home(test?.get("x-test-ip") || request.headers.get("CF-Connecting-IP") || "unknown");
  return { who, now: Number(test?.get("x-test-now")) || Date.now() };
}

const allowed = async (limit, who) => !limit || (await limit.limit({ key: who })).success;

// Who the ledger does not want to hear for a while ("" = everybody), in the memory of this instance only. Without it, each
// visitor of a day whose budget is used up would still cost the account a request to a Durable Object.
const resting = new Map();
const MINUTE = 60_000;

function rest(me) {
  for (const [who, error] of [["", "full"], [me.who, "rate"]]) {
    const until = resting.get(who);
    if (until > me.now && until - me.now <= 10 * MINUTE) return { error };
  }
  return null;
}

/// Asks the ledger, unless it said to wait; `r.rest` starts the wait.
async function decide(me, question) {
  const no = rest(me);
  if (no) return no;
  const r = await question();
  if (r.rest) {
    if (resting.size > 5000) resting.clear();
    // everybody: a minute, or less when the day (UTC) ends before
    if (r.rest === "all") resting.set("", Math.min(me.now + MINUTE, (Math.floor(me.now / DAY) + 1) * DAY));
    else resting.set(me.who, me.now + 10 * MINUTE);
  }
  return r;
}

const bearer = async (request) => {
  const m = /^Bearer ([0-9a-f]{64})$/.exec(request.headers.get("Authorization") || "");
  return m ? sha256(m[1]) : null;
};

const contentLength = (request) => {
  const v = request.headers.get("Content-Length") || "";
  return /^\d{1,12}$/.test(v) ? Number(v) : null;
};

async function upload(request, env, me) {
  const { who, now } = me;
  const L = limits(env);
  // a web page always sends an Origin, Plume Snap never does: a site cannot use its visitors to fill the server
  if (request.headers.get("X-Plume-Snap") !== "1" || request.headers.has("Origin")) return no({ error: "bad" }, 403);
  const type = (request.headers.get("Content-Type") || "").split(";")[0].trim().toLowerCase();
  if (!Object.hasOwn(TYPES, type)) return no({ error: "type" });
  const bytes = contentLength(request);
  if (bytes === null) return no({ error: "bad" }, 411);
  if (bytes < 24) return no({ error: "bad" });
  if (bytes > (type === "video/mp4" ? L.VIDEO : L.PHOTO)) return no({ error: "too_big" });
  const wh = size(request.headers.get("X-Size"));
  const seconds = type === "video/mp4" ? duration(request.headers.get("X-Duration")) : 0;
  if (!wh || seconds === null) return no({ error: "bad" });
  if (!(await allowed(env.UPLOAD_LIMIT, who))) return no({ error: "rate" });

  const id = newId();
  const secret = randomHex(32);
  const token = await sha256(secret);
  const place = await decide(me, () => ledger(env).reserve({ id, type, bytes, ...wh, seconds, token, who, now }));
  if (place.error) return no(place);
  const r = await send(env, id, { id, type, bytes, ...place }, { method: "PUT", body: request.body });
  if (!r.ok) return no(await r.json());
  return json(201, { id, url: `${new URL(request.url).origin}/${id}`, delete: secret, expires: Math.floor(place.expires / 1000) });
}

async function poster(request, env, id, { who, now }) {
  const token = await bearer(request);
  if (!token) return no({ error: "auth" });
  if ((request.headers.get("Content-Type") || "image/jpeg").split(";")[0].trim().toLowerCase() !== "image/jpeg") return no({ error: "type" });
  const bytes = contentLength(request);
  if (bytes === null) return no({ error: "bad" }, 411);
  if (bytes < 24) return no({ error: "bad" });
  if (bytes > limits(env).POSTER) return no({ error: "too_big" });
  const place = await ledger(env).poster({ id, bytes, token, who, now });
  if (place.error) return no(place);
  const r = await send(env, id, { id, type: "image/jpeg", bytes, poster: true, ...place }, { method: "PUT", body: request.body });
  return r.ok ? new Response(null, { status: 204, headers: SAFE }) : no(await r.json());
}

async function report(request, env, ctx, id, { who, now }) {
  // only from the page itself: another site cannot make its visitors report a file
  if (request.headers.get("Origin") !== new URL(request.url).origin) return no({ error: "bad" }, 403);
  if (!(await allowed(env.REPORT_LIMIT, who))) return no({ error: "rate" });
  const mark = parseInt((await sha256(`${id} ${who}`)).slice(0, 2), 16);
  const r = await ledger(env).report(id, mark, who, now);
  if (r.error) return no(r);
  // the owner is told, without the link: it would then be written in the place that receives the message
  if (r.news && env.ALERT_WEBHOOK) {
    const content = "Plume Snap: a shared file was reported. Look with: node tools/owner.mjs reports";
    ctx.waitUntil(fetch(env.ALERT_WEBHOOK, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ content }) }).catch(() => {}));
  }
  return new Response(null, { status: 204, headers: SAFE });
}

async function owner(request, env, { now }) {
  // (64 hexadecimal characters, made by tools/owner.mjs; without it on the server the command does not exist)
  const key = (env.ADMIN_KEY || "").trim();
  if (!/^[0-9a-f]{64}$/.test(key)) return no({ error: "gone", known: false });
  if ((await bearer(request)) !== (await sha256(key))) return no({ error: "auth" });
  const ask = await request.json().catch(() => null);
  if (!ask || typeof ask.do !== "string" || (ask.id !== undefined && !ID.test(ask.id))) return no({ error: "bad" });
  const r = await ledger(env).owner(ask.do, ask.id || null, now);
  return r.error ? no(r) : json(200, r);
}

async function bytes(request, env, [, id, isPoster, ext], me) {
  if (!(await allowed(env.FILE_LIMIT, me.who))) return no({ error: "rate" });
  const h = request.headers;
  const poster = !!isPoster;
  const head = request.method === "HEAD";
  const ask = { id, ext, poster, head, ranges: h.get("Range"), ifRange: h.get("If-Range"), ifNone: h.get("If-None-Match"), ...me };
  const r = await decide(me, () => ledger(env).read(ask));
  if (r.error) return no(r);
  const headers = {
    ...SAFE,
    "Content-Security-Policy": FILE_CSP,
    // never longer than the file itself; no copy is changed on the way
    "Cache-Control": `public, max-age=${Math.max(0, Math.min(3600, Math.floor((r.expires - me.now) / 1000)))}, no-transform`,
    "Accept-Ranges": "bytes",
    ETag: r.etag,
  };
  if (r.status === 304) return new Response(null, { status: 304, headers });
  if (r.status === 416) return json(416, { error: "bad" }, { "Content-Range": `bytes */${r.bytes}` });
  headers["Content-Type"] = r.type;
  headers["Content-Length"] = String(r.to - r.from + 1);
  headers["Content-Disposition"] = `inline; filename="plume-snap-${id.slice(0, 6)}${poster ? "-poster" : ""}.${ext}"`;
  if (r.status === 206) headers["Content-Range"] = `bytes ${r.from}-${r.to}/${r.bytes}`;
  if (head) return new Response(null, { status: r.status, headers });
  const { body } = await send(env, id, { ticket: r.ticket, from: r.from, to: r.to, poster });
  return new Response(body, { status: r.status, headers });
}

async function show(request, env, url, id, me) {
  const lang = pick(request.headers.get("Accept-Language"));
  let r = { error: "gone", known: false };
  if (id) r = (await allowed(env.PAGE_LIMIT, me.who)) ? await decide(me, () => ledger(env).look(id, me.who, me.now)) : { error: "rate" };
  const html = page({ id, file: r.error ? null : r, error: r.error, origin: url.origin, lang, now: me.now });
  const status = r.error ? (r.error === "gone" && !r.known ? 404 : STATUS[r.error]) : 200;
  const headers = { ...SAFE, "Content-Security-Policy": PAGE_CSP, "Content-Type": "text/html; charset=utf-8", "Cache-Control": "no-store", Vary: "Accept-Language" };
  if (r.error && r.error !== "gone") headers["Retry-After"] = r.error === "rate" ? "60" : "3600";
  return new Response(request.method === "HEAD" ? null : html, { status, headers });
}

// the answer of /api/status is kept this long in memory: the app may ask often
let last = { at: 0 };

async function route(request, env, ctx) {
  const url = new URL(request.url);
  const path = url.pathname;
  const me = asker(request, env);
  const read = request.method === "GET" || request.method === "HEAD";
  // the other switch, for when the ledger itself must rest (`[vars]` SNAP_CLOSED = "1", or in the dashboard)
  const closed = env.SNAP_CLOSED === "1";

  if (path === "/api/status") {
    if (!read) return no({ error: "bad" }, 405);
    const L = limits(env);
    if (env.SNAP_TEST || Date.now() - last.at > 15_000) last = { at: Date.now(), open: !closed && (await ledger(env).status(me.now)).open };
    return json(200, { open: last.open, max_photo: L.PHOTO, max_video: L.VIDEO });
  }
  if (closed && request.method !== "DELETE" && path !== "/api/owner") {
    if (path.startsWith("/api/") || FILE.test(path)) return no({ error: "closed" });
    return new Response(page({ error: "closed", origin: url.origin, lang: pick(request.headers.get("Accept-Language")) }), {
      status: 503,
      headers: { ...SAFE, "Content-Security-Policy": PAGE_CSP, "Content-Type": "text/html; charset=utf-8", "Cache-Control": "no-store" },
    });
  }
  if (path === "/api/upload") return request.method === "POST" ? upload(request, env, me) : no({ error: "bad" }, 405);

  if (path.startsWith("/api/")) {
    if (!(await allowed(env.API_LIMIT, me.who))) return no({ error: "rate" });
    if (path === "/api/owner") return request.method === "POST" ? owner(request, env, me) : no({ error: "bad" }, 405);
    const [, , id, what, ...rest] = path.split("/");
    if (!ID.test(id) || rest.length) return no({ error: "gone", known: false });
    if (what === "poster" && request.method === "PUT") return poster(request, env, id, me);
    if (what === "report" && request.method === "POST") return report(request, env, ctx, id, me);
    if (what === undefined && request.method === "DELETE") {
      const token = await bearer(request);
      const r = token ? await ledger(env).remove(id, token, me.who, me.now) : { error: "auth" };
      return r.error ? no(r) : new Response(null, { status: 204, headers: SAFE });
    }
    return no({ error: "bad" }, 405);
  }

  if (!read) return no({ error: "bad" }, 405);
  if (path === "/") return new Response(null, { status: 302, headers: { ...SAFE, Location: SITE } });
  const m = FILE.exec(path);
  if (m) return bytes(request, env, m, me);
  return show(request, env, url, ID.test(path.slice(1)) ? path.slice(1) : null, me);
}

export default {
  async fetch(request, env, ctx) {
    try {
      return await route(request, env, ctx);
    } catch {
      // the Durable Objects refuse to work (a daily limit of the account, a restart): the same answer as when it is full
      return no({ error: "full" });
    }
  },
  async scheduled(event, env) {
    await ledger(env).sweep(env.SNAP_TEST ? event.scheduledTime : Date.now());
  },
};
