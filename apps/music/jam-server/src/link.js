// Link rooms: a phone finds its own PC's Plume Music, and the two exchange the first WebRTC messages here. After that
// the songs go straight between them; nothing of them passes here. Protocol: PlumeSite/tools/LINK-PROTOCOL.md.
//
//   GET /link/pc      WebSocket of a PC: headers x-link-room (32 hex), x-link-token (64 hex), x-link-kind home|pair
//   GET /link/phone   WebSocket of a phone: ?room=<32 hex>, from a page of the site (Origin checked)
//
// A room has exactly one PC and at most one phone. Text messages are passed on as they are, to the other end only.
// Nothing is logged. The Jam (jam.js) does not use the rooms.
//
// Protocol 1.1: when the phone and its PC cannot reach each other directly, their session goes on through the room's
// WebSockets in sealed frames (text starting with "~", AES-GCM end to end: the relay cannot read, change or replay
// them). Those frames cost the owner's Cloudflare plan, so they have hard limits: 16 KB each, a rate per connection,
// bytes per room per day, and rooms per PC address per day (LinkAddr). WebSockets hibernate: an idle link costs nothing.

import { DurableObject } from "cloudflare:workers";
import { Bucket } from "./limits.js";

export const ROOM = /^[0-9a-f]{32}$/;
const TOKEN = /^[0-9a-f]{64}$/;
const CLOSE = { replaced: 4000, over: 4001, nopc: 4004, flood: 4008, dead: 4011, rate: 4029, cap: 4030 };
const MAX = 16 * 1024;
const DEFAULT_ORIGINS = ["https://plumeweb.netlify.app"];

/// Times (ms); `wrangler dev` tests may shorten them (`--var LINK_PAIR_MS:3000`), never set when deployed.
export function linkTimes(env) {
  const n = (name, def) => {
    const v = Number(env[name]);
    return Number.isFinite(v) && v > 0 ? Math.min(v, def) : def;
  };
  return {
    pair: n("LINK_PAIR_MS", 10 * 60_000), // a pairing room ends this long after it was made
    home: n("LINK_HOME_MS", 30 * 24 * 3600_000), // a home room forgets its PC's token this long after it was last there
    dead: n("LINK_DEAD_MS", 100_000), // silent this long: closed (both ends send "p" every 25 s)
  };
}

/// The limits of sealed frames (protocol 1.1). Tests may lower them (`--var LINK_DAY_BYTES:200000`), never raise them.
export function tunnelLimits(env) {
  const n = (name, def) => {
    const v = Number(env[name]);
    return Number.isFinite(v) && v > 0 ? Math.min(v, def) : def;
  };
  return {
    day: n("LINK_DAY_BYTES", 300 * 1024 * 1024), // a home room, per UTC day (about 60 songs)
    pairDay: n("LINK_PAIR_BYTES", 256 * 1024), // a pairing room: a few messages only
    rooms: n("LINK_ROOMS_PER_ADDR", 3), // home rooms carrying frames, per PC address and UTC day
    step: 4 * 1024 * 1024, // the count is written down every 4 MB (storage writes are counted too)
  };
}

function plain(status, text) {
  return new Response(text, { status, headers: { "Content-Type": "text/plain; charset=utf-8", "Cache-Control": "no-store", "X-Content-Type-Options": "nosniff" } });
}

/// A WebSocket accepted and closed at once: a browser cannot read an HTTP status, it can read a close code.
export function closed(code, why, headers) {
  const [client, server] = Object.values(new WebSocketPair());
  server.accept();
  server.close(code, why);
  return new Response(null, { status: 101, webSocket: client, headers });
}

/// Where a request comes from, as counted: an IPv4 address, or the /64 of an IPv6 one.
export function source(request, env) {
  let who = request.headers.get("CF-Connecting-IP") || "unknown";
  if (env.JAM_TEST) who = request.headers.get("x-test-ip") || who;
  if (who.includes(":")) who = who.split(":").slice(0, 4).join(":");
  return who;
}

/// The sites whose pages may connect: `list` (a test's variable), or the site of Plume.
export function origins(list) {
  const v = typeof list === "string" && list.trim() ? list.split(",") : DEFAULT_ORIGINS;
  return v.map((s) => s.trim()).filter(Boolean);
}

async function sha256hex(s) {
  const d = new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(s)));
  return [...d].map((b) => b.toString(16).padStart(2, "0")).join("");
}

function same(a, b) {
  const e = new TextEncoder();
  const [x, y] = [e.encode(a), e.encode(b)];
  return x.byteLength === y.byteLength && crypto.subtle.timingSafeEqual(x, y);
}

/// The routes under /link/ (called by worker.js).
export async function linkRoute(request, env, path) {
  if (path === "/link/health") return plain(200, "ok");
  const upgrade = (request.headers.get("Upgrade") || "").toLowerCase() === "websocket";
  const src = source(request, env);
  const limited = env.LINK_LIMIT ? !(await env.LINK_LIMIT.limit({ key: src })).success : false;
  if (path === "/link/pc") {
    // Plume Music never sends an Origin: a web page cannot pretend to be a PC
    if (request.headers.has("Origin")) return plain(403, "not for web pages");
    if (!upgrade) return plain(426, "websocket only");
    if (limited) return plain(429, "too many, wait a minute");
    const room = request.headers.get("x-link-room") || "";
    const token = request.headers.get("x-link-token") || "";
    const kind = request.headers.get("x-link-kind") || "";
    if (!ROOM.test(room) || !TOKEN.test(token) || (kind !== "home" && kind !== "pair")) return plain(400, "bad room");
    const stub = env.LINKS.get(env.LINKS.idFromName(room));
    return stub.fetch(new Request("https://link/pc", { headers: { Upgrade: "websocket", "x-link-token": token, "x-link-kind": kind, "x-link-src": src } }));
  }
  if (path === "/link/phone") {
    const origin = request.headers.get("Origin") || "";
    if (!origins(env.LINK_ORIGINS).includes(origin)) return plain(403, "not from the site");
    if (!upgrade) return plain(426, "websocket only");
    if (limited) return closed(CLOSE.rate, "too many");
    const room = new URL(request.url).searchParams.get("room") || "";
    if (!ROOM.test(room)) return closed(CLOSE.nopc, "no such room");
    const stub = env.LINKS.get(env.LINKS.idFromName(room));
    return stub.fetch(new Request("https://link/phone", { headers: { Upgrade: "websocket", "x-link-src": src } }));
  }
  return plain(404, "not found");
}

export class LinkRoom extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.T = linkTimes(env);
    this.L = tunnelLimits(env);
    this.buckets = new Map();
    this.day = null; // { d, bytes, saved, allowed, capped } of sealed frames today, loaded when first needed
    ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair("p", "p"));
  }

  async fetch(request) {
    const now = Date.now();
    const path = new URL(request.url).pathname;
    let meta = (await this.ctx.storage.get("meta")) ?? null;
    if (meta && meta.kind === "pair" && now >= meta.made + this.T.pair) {
      await this.end();
      meta = null;
      if (path === "/phone") return closed(CLOSE.nopc, "over");
    }
    if (path === "/pc") {
      const token = await sha256hex(request.headers.get("x-link-token") || "");
      const kind = request.headers.get("x-link-kind");
      if (meta && (!same(meta.token, token) || meta.kind !== kind)) return plain(403, "room taken");
      if (!meta) meta = { token, kind, made: now };
      meta.lastPc = now;
      await this.ctx.storage.put("meta", meta);
      for (const old of this.ctx.getWebSockets("pc")) this.drop(old, CLOSE.replaced, "replaced");
      const [client, server] = Object.values(new WebSocketPair());
      this.ctx.acceptWebSocket(server, ["pc"]);
      server.serializeAttachment({ role: "pc", seen: now, src: request.headers.get("x-link-src") || "" });
      // a phone already waiting hears nothing: phones only stay while a PC is there
      await this.plan(now, meta);
      return new Response(null, { status: 101, webSocket: client });
    }
    // a phone
    const pc = this.ctx.getWebSockets("pc")[0];
    if (!meta || !pc) return closed(CLOSE.nopc, "the PC is not there");
    for (const old of this.ctx.getWebSockets("phone")) this.drop(old, CLOSE.replaced, "replaced");
    const [client, server] = Object.values(new WebSocketPair());
    this.ctx.acceptWebSocket(server, ["phone"]);
    server.serializeAttachment({ role: "phone", seen: now });
    const src = request.headers.get("x-link-src") || "";
    this.say(pc, JSON.stringify({ relay: "phone", src }));
    this.say(server, JSON.stringify({ relay: "ready" }));
    await this.plan(now, meta);
    return new Response(null, { status: 101, webSocket: client });
  }

  say(ws, text) {
    try {
      ws.send(text);
    } catch {
      // gone meanwhile
    }
  }

  /// Closes a socket, and says it first in a message: a close started here (from an alarm, or after the other end
  /// left) may reach the other side's WebSocket object only when the connection itself ends.
  drop(ws, code, why) {
    this.buckets.delete(ws);
    try {
      const a = ws.deserializeAttachment() || {};
      ws.serializeAttachment({ ...a, gone: true });
      ws.send(JSON.stringify({ relay: "closed", code }));
      ws.close(code, why);
    } catch {
      // already closed
    }
  }

  live(role) {
    return this.ctx.getWebSockets(role).filter((w) => w.readyState === 1 && !(w.deserializeAttachment() || {}).gone);
  }

  async webSocketMessage(ws, message) {
    const now = Date.now();
    const a = ws.deserializeAttachment() || {};
    if (a.gone) return;
    if (typeof message !== "string") return this.drop(ws, 1003, "text only");
    if (message.length > MAX || new TextEncoder().encode(message).byteLength > MAX) return this.drop(ws, 1009, "too big");
    // sealed frames one after the other, in order, even while one waits for the storage or the address count
    if (message.charCodeAt(0) === 126) return (this.chain = (this.chain ?? Promise.resolve()).then(() => this.frame(ws, a, message, now)).catch(() => {}));
    let b = this.buckets.get(ws);
    if (!b) this.buckets.set(ws, (b = new Bucket(20, 2, now)));
    if (!b.take(now)) return this.drop(ws, CLOSE.flood, "too many messages");
    ws.serializeAttachment({ ...a, seen: now });
    if (message === "p") return this.say(ws, "p");
    const other = this.live(a.role === "pc" ? "phone" : "pc");
    for (const o of other) this.say(o, message);
  }

  /// A sealed frame (protocol 1.1): passed on as it is, within the limits. Its content is never looked at.
  async frame(ws, a, message, now) {
    // (a bucket of its own: 400 frames, then 150 a second, about 1.6 MB/s)
    if (!this.tbuckets) this.tbuckets = new Map();
    let b = this.tbuckets.get(ws);
    if (!b) this.tbuckets.set(ws, (b = new Bucket(400, 150, now)));
    if (!b.take(now)) return this.drop(ws, CLOSE.flood, "too many frames");
    if (now - (a.seen || 0) > 10_000) ws.serializeAttachment({ ...a, seen: now });
    const meta = await this.ctx.storage.get("meta");
    if (!meta) return this.drop(ws, CLOSE.over, "over");
    const d = Math.floor(now / 86_400_000);
    if (!this.day || this.day.d !== d) {
      const kept = await this.ctx.storage.get("day");
      this.day = kept && kept.d === d ? { ...kept, saved: kept.bytes } : { d, bytes: 0, saved: 0, allowed: false, capped: false };
    }
    const day = this.day;
    const cap = meta.kind === "pair" ? this.L.pairDay : this.L.day;
    // a home room carries frames only if its PC's address has not used too many rooms today
    if (!day.capped && !day.allowed && meta.kind === "home") {
      const pc = this.live("pc")[0];
      const src = (pc && (pc.deserializeAttachment() || {}).src) || "unknown";
      const r = await this.env.LINK_ADDRS.get(this.env.LINK_ADDRS.idFromName(src)).fetch(`https://addr/use?d=${d}&max=${this.L.rooms}&room=${this.ctx.id.toString()}`);
      if (r.ok) day.allowed = true;
      else {
        day.capped = "rooms";
        await this.ctx.storage.put("day", { d, bytes: day.bytes, allowed: false, capped: "rooms" });
      }
    }
    if (!day.capped && day.bytes + message.length > cap) {
      day.capped = "bytes";
      await this.ctx.storage.put("day", { d, bytes: day.bytes, allowed: day.allowed, capped: "bytes" });
    }
    if (day.capped) {
      // said to both ends, plainly; the phone's connection goes (direct connections still work)
      const said = JSON.stringify({ relay: "cap", why: day.capped });
      for (const w of this.live("pc")) this.say(w, said);
      for (const w of this.live("phone")) {
        this.say(w, said);
        this.drop(w, CLOSE.cap, "daily limit");
      }
      return;
    }
    day.bytes += message.length;
    if (day.bytes - day.saved >= this.L.step) {
      day.saved = day.bytes;
      await this.ctx.storage.put("day", { d, bytes: day.bytes, allowed: day.allowed, capped: false });
    }
    for (const o of this.live(a.role === "pc" ? "phone" : "pc")) this.say(o, message);
  }

  async webSocketClose(ws) {
    await this.lost(ws);
  }

  async webSocketError(ws) {
    await this.lost(ws);
  }

  async lost(ws) {
    const a = ws.deserializeAttachment() || {};
    this.buckets.delete(ws);
    this.tbuckets?.delete(ws);
    // the other end closed: the close is answered (the runtime does not do it for us)
    try {
      ws.close(1000, "bye");
    } catch {
      // already closed
    }
    if (a.role === "phone" && !a.gone) {
      for (const pc of this.live("pc")) this.say(pc, JSON.stringify({ relay: "gone" }));
    }
    if (a.role === "pc") {
      // the PC went: the phone cannot do anything here
      const others = this.live("pc").filter((w) => w !== ws);
      if (!others.length) for (const p of this.live("phone")) this.drop(p, CLOSE.nopc, "the PC left");
      const meta = await this.ctx.storage.get("meta");
      if (meta) {
        meta.lastPc = Date.now();
        await this.ctx.storage.put("meta", meta);
      }
    }
    try {
      ws.serializeAttachment({ ...a, gone: true });
    } catch {
      // closed
    }
    await this.plan(Date.now());
  }

  async end() {
    for (const w of this.ctx.getWebSockets()) this.drop(w, CLOSE.over, "over");
    await this.ctx.storage.deleteAlarm();
    await this.ctx.storage.deleteAll();
  }

  /// The next alarm: the end of a pairing room, the next silent socket, or forgetting a home room.
  async plan(now, meta) {
    meta = meta ?? (await this.ctx.storage.get("meta"));
    if (!meta) return;
    let at = meta.kind === "pair" ? meta.made + this.T.pair : meta.lastPc + this.T.home;
    const open = this.ctx.getWebSockets();
    if (open.length) at = Math.min(at, now + Math.min(30_000, this.T.dead / 2));
    await this.ctx.storage.setAlarm(Math.max(at, now + 50));
  }

  async alarm() {
    const now = Date.now();
    const meta = await this.ctx.storage.get("meta");
    if (!meta) return;
    if (meta.kind === "pair" && now >= meta.made + this.T.pair) return this.end();
    for (const w of this.ctx.getWebSockets()) {
      const a = w.deserializeAttachment() || {};
      const auto = this.ctx.getWebSocketAutoResponseTimestamp(w);
      const seen = Math.max(a.seen || 0, auto ? auto.getTime() : 0);
      if (now - seen > this.T.dead) {
        this.drop(w, CLOSE.dead, "silent");
        await this.lost(w);
      }
    }
    const pcs = this.live("pc");
    if (meta.kind === "home" && !pcs.length && now >= meta.lastPc + this.T.home) return this.end();
    await this.plan(now, meta);
  }
}

/// One per PC address: which home rooms carried sealed frames today (at most `max`). Only random room ids are kept,
/// and only for the day.
export class LinkAddr extends DurableObject {
  async fetch(request) {
    const u = new URL(request.url);
    const d = Number(u.searchParams.get("d"));
    const max = Number(u.searchParams.get("max")) || 3;
    const room = u.searchParams.get("room") || "";
    let day = (await this.ctx.storage.get("day")) ?? null;
    if (!day || day.d !== d) day = { d, rooms: [] };
    if (day.rooms.includes(room)) return new Response("ok");
    if (day.rooms.length >= max) return new Response("too many rooms", { status: 429 });
    day.rooms.push(room);
    await this.ctx.storage.put("day", day);
    // forgotten the next day
    await this.ctx.storage.setAlarm(Date.now() + 2 * 86_400_000);
    return new Response("ok");
  }

  async alarm() {
    await this.ctx.storage.deleteAll();
  }
}
