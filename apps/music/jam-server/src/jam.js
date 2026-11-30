// One Jam = one Durable Object: who is here, the queue, and what plays where. No sound goes through it.
//
// WebSockets hibernate: a paused Jam costs nothing. What must survive hibernation is in the storage (queue, position,
// rules, the keys to come back after a cut); the names live only in the attachment of each open socket and go with it.
// At the end the storage is emptied. Nothing is logged.

import { DurableObject } from "cloudflare:workers";
import { Bucket, LIMITS, PROTOCOL, clean, position, randomHex, times, track } from "./limits.js";

/// Close codes (README.md).
const CLOSE = { replaced: 4000, ended: 4001, removed: 4003, full: 4004, flood: 4008, version: 4009, slow: 4010, dead: 4011, locked: 4012 };

const bytes = (s) => new TextEncoder().encode(s);

function same(a, b) {
  const [x, y] = [bytes(a), bytes(b)];
  return x.byteLength === y.byteLength && crypto.subtle.timingSafeEqual(x, y);
}

export class Jam extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.T = times(env);
    this.forget();
    // the keepalive is answered without waking the Jam
    ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair("p", "p"));
    ctx.blockConcurrencyWhile(async () => {
      const s = await ctx.storage.get(["meta", "queue", "play"]);
      this.meta = s.get("meta") ?? null;
      if (this.meta) {
        this.queue = s.get("queue") ?? [];
        this.play = s.get("play") ?? this.play;
        this.alarmAt = await ctx.storage.getAlarm();
      }
    });
  }

  forget() {
    this.meta = null;
    this.queue = [];
    this.play = { cur: null, phase: "stopped", pos: 0, at: 0, since: 0, rev: 0 };
    this.alarmAt = null;
    this.buckets = new Map(); // socket -> its rate limits
    this.seen = new Map(); // socket -> last time heard
    this.done = new Set(); // who reached the end of the current song
  }

  // ───────────────────────── in and out ─────────────────────────

  async fetch(request) {
    const now = Date.now();
    const fresh = new URL(request.url).pathname === "/new";
    if (fresh) {
      if (this.meta) return new Response("taken", { status: 409 });
      this.meta = { made: now, end: now + this.T.hard, empty: now, host: null, lost: 0, rules: { control: "all", preview: false, locked: false }, banned: [], keys: {}, n: 0, item: 0, qv: 0 };
      this.save("meta", "queue", "play");
    } else {
      if (this.meta) await this.turn(now);
      if (!this.meta) return new Response("no such Jam", { status: 404 });
      const open = this.sockets();
      if (open.filter(([, a]) => !a.id).length >= LIMITS.pending) return new Response("try again", { status: 503 });
    }
    const [client, server] = Object.values(new WebSocketPair());
    this.ctx.acceptWebSocket(server);
    server.serializeAttachment({ at: now, maker: fresh ? request.headers.get("x-jam-code") : undefined });
    this.seen.set(server, now);
    await this.plan(now);
    return new Response(null, { status: 101, webSocket: client });
  }

  /// For the invite page: null when there is no such Jam; the song only when the host shows it.
  async info() {
    const now = Date.now();
    if (!this.meta || now >= this.meta.end) return null;
    if (!this.meta.rules.preview || this.play.phase === "stopped") return {};
    const s = this.item(this.play.cur);
    return s ? { song: { title: s.title, artist: s.artist } } : {};
  }

  async webSocketMessage(ws, message) {
    const now = Date.now();
    this.seen.set(ws, now);
    if (typeof message !== "string") return this.drop(ws, 1003, "text only", now);
    if (message.length > LIMITS.message || bytes(message).byteLength > LIMITS.message) return this.drop(ws, 1009, "too big", now);
    if (!this.meta) return this.drop(ws, CLOSE.ended, "ended", now);
    await this.turn(now);
    if (!this.meta) return;
    const a = ws.deserializeAttachment() || {};
    if (a.gone) return;
    if (!this.allowed(ws, "all", now)) return;
    let m;
    try {
      m = JSON.parse(message);
    } catch {
      return this.error(ws, "bad");
    }
    if (m === null || typeof m !== "object" || Array.isArray(m) || typeof m.t !== "string") return this.error(ws, "bad");
    if (!a.id) {
      if (m.t === "hello") this.hello(ws, a, m, now);
      else this.error(ws, "hello");
    } else {
      await this.handle(ws, a, m, now);
    }
    await this.plan(now);
  }

  async webSocketClose(ws) {
    await this.lost(ws);
  }

  async webSocketError(ws) {
    await this.lost(ws);
  }

  async alarm() {
    this.alarmAt = null;
    if (!this.meta) return;
    const now = Date.now();
    await this.turn(now);
    await this.plan(now);
  }

  /// Every open socket and what we know of it.
  sockets() {
    const out = [];
    for (const ws of this.ctx.getWebSockets()) {
      const a = ws.deserializeAttachment() || {};
      if (!a.gone && ws.readyState === 1) out.push([ws, a]);
    }
    return out;
  }

  /// The people here, the one who came first first.
  here() {
    return this.sockets().filter(([, a]) => a.id).sort((x, y) => x[1].o - y[1].o);
  }

  send(ws, m) {
    try {
      ws.send(JSON.stringify(m));
    } catch {
      // closing
    }
  }

  all(m) {
    const s = JSON.stringify(m);
    for (const [ws] of this.here()) {
      try {
        ws.send(s);
      } catch {
        // closing
      }
    }
  }

  error(ws, why, of) {
    const b = this.bucket(ws, "err", Date.now());
    if (b.take(Date.now())) this.send(ws, { t: "err", why, of });
  }

  save(...what) {
    for (const k of what) this.ctx.storage.put(k, this[k]);
  }

  // ───────────────────────── limits ─────────────────────────

  bucket(ws, kind, now) {
    const SIZES = { all: [40, 8], queue: [12, 1.5], play: [12, 2.5], rare: [6, 0.5], err: [3, 0.5] };
    let b = this.buckets.get(ws);
    if (!b) this.buckets.set(ws, (b = { over: 0 }));
    b[kind] ??= new Bucket(...SIZES[kind], now);
    return b[kind];
  }

  allowed(ws, kind, now) {
    if (this.bucket(ws, kind, now).take(now)) return true;
    const b = this.buckets.get(ws);
    b.over += 1;
    if (b.over > 200) this.drop(ws, CLOSE.flood, "too many messages", now);
    else this.error(ws, "rate");
    return false;
  }

  // ───────────────────────── people ─────────────────────────

  hello(ws, a, m, now) {
    if (m.v !== PROTOCOL) {
      this.send(ws, { t: "ended", why: "version" });
      return this.drop(ws, CLOSE.version, "version", now);
    }
    if (typeof m.dev !== "string" || !/^[0-9a-f]{32}$/.test(m.dev)) return this.error(ws, "bad");
    if (this.meta.banned.includes(m.dev)) {
      this.send(ws, { t: "ended", why: "removed" });
      return this.drop(ws, CLOSE.removed, "removed", now);
    }
    const name = clean(m.name, LIMITS.name) || "Guest";
    let id = null;
    const r = m.resume;
    if (r && typeof r === "object" && typeof r.id === "string" && typeof r.key === "string" && Object.hasOwn(this.meta.keys, r.id) && same(this.meta.keys[r.id].k, r.key)) {
      // the same person back after a cut: the old connection, if still there, goes
      id = r.id;
      for (const [old, b] of this.here()) if (b.id === id) this.drop(old, CLOSE.replaced, "replaced", now, true);
    } else {
      if (this.meta.rules.locked && !a.maker) {
        this.send(ws, { t: "ended", why: "locked" });
        return this.drop(ws, CLOSE.locked, "locked", now);
      }
      if (this.here().length >= LIMITS.people) {
        this.send(ws, { t: "ended", why: "full" });
        return this.drop(ws, CLOSE.full, "full", now);
      }
      this.meta.n += 1;
      id = "p" + this.meta.n.toString(36);
      this.meta.keys[id] = { k: randomHex(16), o: this.meta.n };
      this.trimKeys();
    }
    const key = this.meta.keys[id];
    const was = this.here();
    ws.serializeAttachment({ id, name, dev: m.dev, o: key.o, ok: [], no: [] });
    this.meta.empty = 0;
    // nobody leads (the first person, or the host went while the Jam was empty)
    const hostHere = was.some(([, b]) => b.id === this.meta.host);
    if (!this.meta.host || (!hostHere && this.meta.host !== id && was.length === 0 && now - this.meta.lost > this.T.grace)) this.meta.host = id;
    if (this.meta.host === id) this.meta.lost = 0;
    this.save("meta");
    this.send(ws, {
      t: "welcome", v: PROTOCOL, code: a.maker, you: id, key: key.k, now, end: this.meta.end, host: this.meta.host, rules: this.meta.rules,
      people: this.list(), queue: this.queue, qv: this.meta.qv, play: this.shown(),
    });
    this.people(ws);
    this.check(now);
  }

  /// Keys to come back are kept for the 40 most recent people who are not here.
  trimKeys() {
    const here = new Set(this.here().map(([, a]) => a.id));
    const gone = Object.entries(this.meta.keys).filter(([id]) => !here.has(id)).sort((x, y) => y[1].o - x[1].o);
    for (const [id] of gone.slice(40)) if (id !== this.meta.host) delete this.meta.keys[id];
  }

  list() {
    const cur = this.play.cur;
    return this.here().map(([, a]) => ({ id: a.id, name: a.name, st: cur && a.no.includes(cur) ? "no" : cur && a.ok.includes(cur) ? "ok" : "load" }));
  }

  people(except) {
    const s = JSON.stringify({ t: "people", host: this.meta.host, list: this.list() });
    for (const [ws] of this.here()) {
      if (ws === except) continue;
      try {
        ws.send(s);
      } catch {
        // closing
      }
    }
  }

  /// Closes a connection now. `quiet`: the person is back on another one, nobody is told.
  drop(ws, code, why, now, quiet = false) {
    const a = ws.deserializeAttachment() || {};
    ws.serializeAttachment({ gone: true });
    this.buckets.delete(ws);
    this.seen.delete(ws);
    try {
      ws.close(code, why);
    } catch {
      // already closed
    }
    if (a.id && !quiet && this.meta) this.left(a, now);
  }

  async lost(ws) {
    const a = ws.deserializeAttachment() || {};
    const now = Date.now();
    this.drop(ws, 1000, "bye", now, !a.id);
    if (this.meta) {
      await this.turn(now);
      await this.plan(now);
    }
  }

  /// Someone is no longer connected.
  left(a, now) {
    const here = this.here();
    if (this.meta.host === a.id) {
      this.meta.lost = now;
      if (!Object.hasOwn(this.meta.keys, a.id)) {
        this.meta.host = null; // said goodbye: the next person leads at once
        this.handOver(here);
      }
    }
    if (!here.length) this.meta.empty = now;
    this.save("meta");
    this.people();
    this.check(now);
  }

  handOver(here) {
    if (here.length) {
      this.meta.host = here[0][1].id;
      this.meta.lost = 0;
    }
  }

  // ───────────────────────── the queue ─────────────────────────

  item(id) {
    return id ? this.queue.find((q) => q.id === id) : undefined;
  }

  index(id) {
    return this.queue.findIndex((q) => q.id === id);
  }

  queued(op) {
    this.meta.qv += 1;
    this.save("meta", "queue");
    this.all({ t: "queue", qv: this.meta.qv, ...op });
  }

  /// Songs as people sent them: the acceptable ones, numbered. null: not a list, or too long.
  songs(list, by) {
    if (!Array.isArray(list) || !list.length || list.length > LIMITS.perAdd) return null;
    const out = [];
    for (const v of list) {
      const t = track(v);
      if (!t) continue;
      this.meta.item += 1;
      out.push({ id: "s" + this.meta.item.toString(36), by, ...t });
    }
    return out;
  }

  // ───────────────────────── playing ─────────────────────────

  shown() {
    const { cur, phase, pos, at, rev } = this.play;
    return { cur, phase, pos, at, rev };
  }

  set(p, now) {
    this.play = { ...this.play, ...p, rev: this.play.rev + 1 };
    if (p.cur !== undefined) this.done.clear();
    this.save("play");
    this.all({ t: "play", now, ...this.shown() });
  }

  /// Where the song is, in seconds.
  where(now) {
    if (this.play.phase !== "playing") return this.play.pos;
    const p = this.play.pos + Math.max(0, now - this.play.at) / 1000;
    const d = this.item(this.play.cur)?.dur;
    return Math.round((d ? Math.min(p, d) : p) * 1000) / 1000;
  }

  /// To this song: everybody loads it, it starts when most are ready.
  go(id, now, pos = 0) {
    this.set({ cur: id, phase: "loading", pos, at: now, since: now }, now);
    this.people();
    this.check(now);
  }

  stop(now) {
    this.set({ cur: null, phase: "stopped", pos: 0, at: now }, now);
    this.people();
  }

  next(now) {
    const n = this.queue[this.index(this.play.cur) + 1];
    if (n) this.go(n.id, now);
    else this.stop(now);
  }

  /// Can the song that loads start? Is the song over?
  check(now) {
    const here = this.here();
    if (!here.length) return;
    if (this.play.phase === "loading") {
      const can = here.filter(([, a]) => !a.no.includes(this.play.cur));
      const ready = can.filter(([, a]) => a.ok.includes(this.play.cur)).length;
      const age = now - this.play.since;
      if (!can.length) {
        if (age >= this.T.skip) this.next(now);
      } else if (ready === can.length || (ready * 2 > can.length && age >= this.T.quorum) || (ready && age >= this.T.slow)) {
        this.set({ phase: "playing", at: now + this.T.lead }, now);
      } else if (age >= this.T.giveup) {
        this.set({ phase: "paused", at: now }, now);
      }
    } else if (this.play.phase === "playing") {
      const s = this.item(this.play.cur);
      const ms = now - this.play.at;
      const over = s?.dur ? this.play.pos * 1000 + ms >= s.dur * 1000 + this.T.tail : false;
      const ok = here.filter(([, a]) => a.ok.includes(this.play.cur));
      const done = ok.filter(([, a]) => this.done.has(a.id)).length;
      if (over || (done && done * 2 > ok.length)) this.next(now);
    }
  }

  // ───────────────────────── what people ask ─────────────────────────

  handle(ws, a, m, now) {
    switch (m.t) {
      case "ping":
        if (typeof m.c === "number" && Number.isFinite(m.c)) this.send(ws, { t: "pong", c: m.c, s: Date.now() });
        return;
      case "ready":
      case "cannot":
      case "ended":
        return this.report(ws, a, m, now);
      case "sync":
        if (!this.allowed(ws, "rare", now)) return;
        return this.send(ws, { t: "sync", now, host: this.meta.host, rules: this.meta.rules, people: this.list(), queue: this.queue, qv: this.meta.qv, play: this.shown() });
      case "name": {
        if (!this.allowed(ws, "rare", now)) return;
        a.name = clean(m.name, LIMITS.name) || "Guest";
        ws.serializeAttachment(a);
        return this.people();
      }
      case "bye":
        delete this.meta.keys[a.id]; // not coming back on this key
        return this.drop(ws, 1000, "bye", now);
      case "rules":
      case "kick":
      case "host":
      case "end":
        if (a.id !== this.meta.host) return this.error(ws, "host", m.t);
        if (!this.allowed(ws, "rare", now)) return;
        return this.lead(a, m, now);
    }
    const QUEUE = ["add", "set", "del", "move", "clear"];
    const PLAY = ["play", "pause", "seek", "go", "next", "prev"];
    const kind = QUEUE.includes(m.t) ? "queue" : PLAY.includes(m.t) ? "play" : null;
    if (!kind) return this.error(ws, "bad", undefined);
    if (this.meta.rules.control === "host" && a.id !== this.meta.host) return this.error(ws, "host", m.t);
    if (!this.allowed(ws, kind, now)) return;
    if (kind === "queue") this.onQueue(ws, a, m, now);
    else this.onPlay(ws, m, now);
  }

  report(ws, a, m, now) {
    if (typeof m.id !== "string" || !this.item(m.id)) return; // a song removed meanwhile: nothing to say
    if (m.t === "ended") {
      if (m.id !== this.play.cur || this.play.phase !== "playing") return;
      const d = this.item(m.id).dur;
      // the host's word is enough near the end (the host could skip anyway); the others', when most say so
      this.done.add(a.id);
      if (a.id === this.meta.host && (!d || this.where(now) >= d - 10)) return this.next(now);
      return this.check(now);
    }
    const [yes, no] = m.t === "ready" ? [a.ok, a.no] : [a.no, a.ok];
    if (yes.includes(m.id) && !no.includes(m.id)) return;
    if (no.includes(m.id)) no.splice(no.indexOf(m.id), 1);
    if (!yes.includes(m.id)) yes.push(m.id);
    while (yes.length > 6) yes.shift();
    ws.serializeAttachment(a);
    if (m.id === this.play.cur) this.people();
    this.check(now);
  }

  lead(a, m, now) {
    if (m.t === "end") return this.finish("host");
    if (m.t === "rules") {
      const r = this.meta.rules;
      if (m.control === "all" || m.control === "host") r.control = m.control;
      if (typeof m.preview === "boolean") r.preview = m.preview;
      if (typeof m.locked === "boolean") r.locked = m.locked;
      this.save("meta");
      return this.all({ t: "rules", rules: r });
    }
    const who = this.here().find(([, b]) => b.id === m.id);
    if (!who || who[1].id === a.id) return;
    if (m.t === "host") {
      this.meta.host = who[1].id;
      this.save("meta");
      return this.people();
    }
    delete this.meta.keys[who[1].id];
    this.meta.banned.push(who[1].dev);
    if (this.meta.banned.length > 200) this.meta.banned.shift();
    this.send(who[0], { t: "ended", why: "removed" });
    this.drop(who[0], CLOSE.removed, "removed", now);
  }

  onQueue(ws, a, m, now) {
    const cur = this.index(this.play.cur);
    if (m.t === "add" || m.t === "set") {
      const list = this.songs(m.items, a.id);
      if (!list) return this.error(ws, "bad", m.t);
      if (!list.length) return this.error(ws, "track", m.t);
      if (m.t === "set") {
        this.queue = list;
        this.queued({ op: "set", items: this.queue });
        const start = Number.isInteger(m.start) && m.start >= 0 && m.start < list.length ? m.start : 0;
        return this.go(list[start].id, now);
      }
      // room: the oldest songs already played go first
      let over = this.queue.length + list.length - LIMITS.queue;
      const played = Math.max(0, cur);
      if (over > 0 && played > 0) {
        for (const q of this.queue.splice(0, Math.min(over, played))) this.queued({ op: "del", id: q.id });
        over = this.queue.length + list.length - LIMITS.queue;
      }
      if (over > 0) {
        list.splice(list.length - over);
        this.error(ws, "full", m.t);
        if (!list.length) return;
      }
      const at = m.at === "next" && this.index(this.play.cur) >= 0 ? this.index(this.play.cur) + 1 : this.queue.length;
      this.queue.splice(at, 0, ...list);
      this.queued({ op: "add", at, items: list });
      if (this.play.phase === "stopped") this.go(list[0].id, now);
      return;
    }
    if (m.t === "clear") {
      this.queue = [];
      this.queued({ op: "set", items: [] });
      return this.stop(now);
    }
    const i = typeof m.id === "string" ? this.index(m.id) : -1;
    if (i < 0) return; // already removed by someone else
    if (m.t === "del") {
      const after = this.queue[i + 1];
      this.queue.splice(i, 1);
      this.queued({ op: "del", id: m.id });
      if (i === cur) {
        if (after) this.go(after.id, now);
        else this.stop(now);
      }
      return;
    }
    if (!Number.isInteger(m.to) || m.to < 0 || m.to >= this.queue.length) return this.error(ws, "bad", m.t);
    const [q] = this.queue.splice(i, 1);
    this.queue.splice(m.to, 0, q);
    this.queued({ op: "move", id: m.id, to: m.to });
  }

  onPlay(ws, m, now) {
    // `cur`: the song the person saw. Two people pressing "next" together skip one song, not two.
    if (m.cur !== undefined && m.cur !== this.play.cur) return;
    const p = this.play;
    if (m.t === "go") {
      if (typeof m.id === "string" && this.item(m.id)) this.go(m.id, now);
      return;
    }
    if (m.t === "next") {
      if (p.cur) this.next(now);
      return;
    }
    if (m.t === "prev") {
      if (p.cur) this.go(this.queue[Math.max(0, this.index(p.cur) - 1)].id, now);
      return;
    }
    if (m.t === "pause") {
      if (p.phase === "playing" || p.phase === "loading") this.set({ phase: "paused", pos: this.where(now), at: now }, now);
      return;
    }
    if (m.t === "play") {
      if (p.phase === "paused") this.go(p.cur, now, p.pos);
      else if (p.phase === "stopped" && this.queue.length) this.go(this.queue[0].id, now);
      return;
    }
    const pos = position(m.pos);
    if (pos === null) return this.error(ws, "bad", m.t);
    if (!p.cur) return;
    const d = this.item(p.cur)?.dur;
    this.done.clear();
    this.set({ pos: d ? Math.min(pos, d) : pos, at: p.phase === "playing" ? now + this.T.lead : now }, now);
  }

  // ───────────────────────── time ─────────────────────────

  /// Everything that is due.
  async turn(now) {
    if (!this.meta) return;
    if (now >= this.meta.end) return this.finish("time");
    const heard = (ws, a) => Math.max(this.seen.get(ws) ?? a.at ?? 0, this.ctx.getWebSocketAutoResponseTimestamp?.(ws)?.getTime?.() ?? 0);
    for (const [ws, a] of this.sockets()) {
      if (!a.id) {
        if (now - a.at >= this.T.hello) this.drop(ws, CLOSE.slow, "no hello", now);
        continue;
      }
      const last = heard(ws, a);
      // after a hibernation we do not know when we last heard someone: counted from now
      if (!last) this.seen.set(ws, now);
      else if (now - last >= this.T.dead) this.drop(ws, CLOSE.dead, "silent", now);
    }
    const here = this.here();
    if (!here.length) {
      if (this.meta.empty && now - this.meta.empty >= this.T.empty) return this.finish("empty");
    } else if (this.meta.lost && now - this.meta.lost >= this.T.grace) {
      this.handOver(here);
      this.save("meta");
      this.people();
    }
    this.check(now);
  }

  /// The next moment something is due, as the object's alarm.
  async plan(now) {
    if (!this.meta) return;
    const t = [this.meta.end];
    for (const [, a] of this.sockets()) if (!a.id) t.push(a.at + this.T.hello);
    const here = this.here();
    if (!here.length) {
      if (this.meta.empty) t.push(this.meta.empty + this.T.empty);
    } else {
      if (this.meta.lost) t.push(this.meta.lost + this.T.grace);
      const p = this.play;
      if (p.phase === "loading") {
        const age = now - p.since;
        for (const d of [this.T.quorum, this.T.skip, this.T.slow, this.T.giveup]) if (d > age) t.push(p.since + d);
      } else if (p.phase === "playing") {
        const d = this.item(p.cur)?.dur;
        if (d) t.push(p.at + (d - p.pos) * 1000 + this.T.tail);
      }
    }
    const at = Math.max(Math.ceil(Math.min(...t)), now + 1);
    if (at !== this.alarmAt) {
      this.alarmAt = at;
      await this.ctx.storage.setAlarm(at);
    }
  }

  /// The end: everybody is told, and nothing stays.
  async finish(why) {
    const open = this.sockets();
    for (const [ws] of open) this.send(ws, { t: "ended", why });
    this.forget();
    for (const [ws] of open) {
      ws.serializeAttachment({ gone: true });
      try {
        ws.close(CLOSE.ended, why);
      } catch {
        // already closed
      }
    }
    await this.ctx.storage.deleteAlarm();
    await this.ctx.storage.deleteAll();
  }
}
