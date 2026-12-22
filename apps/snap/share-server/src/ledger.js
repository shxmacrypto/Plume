// The ledger: one object for the whole server. It knows every shared file (never its bytes), decides what may come in and
// go out, and counts what Plume Snap uses of the account's free allowance, so that it never takes the part of the others.
//
// Internet addresses only pass through its memory (`who`): none is ever written.

import { DurableObject } from "cloudflare:workers";
import { DAY, NEAR, TYPES, chargeFor, limits, matches, range, rowsFor } from "./limits.js";

const ARRIVING = 0;
const HERE = 1;
const LEAVING = 2;
const HOUR = 3_600_000;

export class SnapLedger extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.sql = ctx.storage.sql;
    this.L = limits(env);
    this.sql.exec(`
      CREATE TABLE IF NOT EXISTS file (
        id TEXT PRIMARY KEY, state INTEGER, type TEXT, bytes INTEGER, charge INTEGER, w INTEGER, h INTEGER, seconds REAL,
        made INTEGER, expires INTEGER, busy INTEGER, token TEXT, poster INTEGER, poster_bytes INTEGER, hidden INTEGER, cleared INTEGER
      ) WITHOUT ROWID;
      CREATE TABLE IF NOT EXISTS report (id TEXT, mark INTEGER, PRIMARY KEY (id, mark)) WITHOUT ROWID;
      CREATE TABLE IF NOT EXISTS book (
        one INTEGER PRIMARY KEY, closed INTEGER, stored INTEGER, day INTEGER, requests INTEGER, rows INTEGER, ms INTEGER, intake INTEGER
      );
      INSERT OR IGNORE INTO book VALUES (1, 0, 0, 0, 0, 0, 0, 0);`);
    this.book = this.sql.exec("SELECT * FROM book").one();
    this.saved = { ...this.book };
    this.ahead = 0.5;
    this.who = new Map(); // address -> what it used today
    this.held = new Map(); // ticket -> the time a transfer may still take
    this.tickets = 0;
  }

  // ---- the budgets of the day

  /// A new UTC day starts from zero, like Cloudflare's own counters.
  today(now) {
    const day = Math.floor(now / DAY);
    if (day <= this.book.day) return;
    Object.assign(this.book, { day, requests: 0, rows: 0, ms: 0, intake: 0 });
    this.who.clear();
    this.save();
  }

  /// Written before it is reached: what was not used is lost when the object sleeps, so the count is never too low. The
  /// step doubles from one save to the next, hence few rows on a busy day and a small loss on a quiet one.
  save() {
    this.ahead = Math.min(64, this.ahead * 2);
    const b = this.book;
    b.rows += 1;
    this.saved = { ...b, requests: b.requests + this.ahead, rows: b.rows + this.ahead, ms: b.ms + this.ahead * 200 };
    const s = this.saved;
    this.sql.exec(
      "UPDATE book SET closed = ?, stored = ?, day = ?, requests = ?, rows = ?, ms = ?, intake = ?",
      s.closed, s.stored, s.day, Math.ceil(s.requests), Math.ceil(s.rows), Math.ceil(s.ms), s.intake,
    );
  }

  spend(who, { requests = 0, rows = 0, ms = 0, intake = 0 }) {
    const b = this.book;
    b.requests += requests;
    b.rows += rows;
    b.ms += ms;
    b.intake += intake;
    if (who) {
      const w = this.used(who);
      w.requests += requests;
      w.ms += ms;
      w.intake += intake;
    }
    if (intake || b.requests > this.saved.requests || b.rows > this.saved.rows || b.ms > this.saved.ms) this.save();
  }

  used(who) {
    let w = this.who.get(who);
    if (!w) {
      if (this.who.size >= 20_000) this.who.clear();
      this.who.set(who, (w = { requests: 0, ms: 0, intake: 0 }));
    }
    return w;
  }

  /// Time promised to the transfers under way. One that never came back is counted in full.
  holding(now) {
    let ms = 0;
    for (const [ticket, h] of this.held) {
      if (h.until < now) {
        this.held.delete(ticket);
        this.spend(h.who, { ms: h.ms });
      } else ms += h.ms;
    }
    return ms;
  }

  hold(now, who, ms) {
    const ticket = `${now}-${++this.tickets}`;
    this.held.set(ticket, { ms, who, until: now + ms + 60_000 });
    return ticket;
  }

  /// The part of the day's budgets already used, 1 = all of it. `held`: with the time promised to transfers under way.
  part(held = 0) {
    const { book: b, L } = this;
    return Math.max(b.requests / L.REQUESTS, b.rows / L.ROWS, (b.ms + held) / 1000 / L.SECONDS);
  }

  /// May new files come in?
  open(now, bytes = 0, charge = 0) {
    const { book: b, L } = this;
    if (b.closed) return "closed";
    if (this.part(this.holding(now)) >= NEAR || b.stored + charge > L.STORED || b.intake + bytes > L.INTAKE) return "full";
    return null;
  }

  /// May what is already here be read? `rest`: the answer will not change soon, the Worker stops asking for a while
  /// ("all": for everybody, "who": for this address), so that a flood does not eat the account's requests.
  shut(now, who) {
    if (this.book.closed) return { error: "closed" };
    if (this.part() >= 1) return { error: "full", rest: "all" };
    const w = this.used(who);
    return w.requests >= this.L.WHO_REQUESTS || w.ms / 1000 >= this.L.WHO_SECONDS ? { error: "rate", rest: "who" } : null;
  }

  row(id) {
    return this.sql.exec("SELECT * FROM file WHERE id = ?", id).toArray()[0];
  }

  // ---- what the Worker asks

  status(now) {
    this.today(now);
    this.spend(null, { requests: 1 });
    // open: there is room for the largest photo
    return { open: !this.open(now, this.L.PHOTO, chargeFor(this.L.PHOTO)) };
  }

  /// A file wants to come in: its place, its rows and its time are counted before the first byte.
  reserve({ id, type, bytes, w, h, seconds, token, who, now }) {
    this.today(now);
    this.spend(who, { requests: 1 });
    const charge = chargeFor(bytes) + (type === "video/mp4" ? this.L.POSTER : 0);
    const no = this.shut(now, who) || this.open(now, bytes, charge);
    if (no) return no.error ? no : { error: no };
    const mine = this.used(who);
    if (mine.intake + bytes > this.L.WHO_INTAKE) return { error: "rate" };
    const ms = this.L.GRACE_MS + (bytes / this.L.UP_RATE) * 1000;
    const expires = Math.floor(now / 1000) * 1000 + this.L.LIFE_MS;
    this.sql.exec(
      "INSERT INTO file VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, 0, 0, 0)",
      id, ARRIVING, type, bytes, charge, w, h, seconds, now, expires, now + ms + 60_000, token,
    );
    this.book.stored += charge;
    // the object of the file, its answer, its alarm, its goodbye
    this.spend(who, { requests: 4, rows: rowsFor(bytes), intake: bytes });
    return { ticket: this.hold(now, who, ms), expires };
  }

  /// The object of a file says how its arrival went. False: it must not keep it.
  arrived({ id, ticket, poster, stored, ms }) {
    this.settle(ticket, ms);
    const f = this.row(id);
    if (poster) {
      if (!f || f.state !== HERE) return false;
      this.sql.exec("UPDATE file SET poster = ? WHERE id = ?", stored ? 1 : 0, id);
      return stored;
    }
    if (!f || f.state !== ARRIVING) return false;
    if (stored) this.sql.exec("UPDATE file SET state = ? WHERE id = ?", HERE, id);
    else this.free(f);
    return stored;
  }

  /// A transfer is over: the time it took replaces the time it was promised.
  settle(ticket, ms) {
    const h = this.held.get(ticket);
    this.held.delete(ticket);
    this.spend(h?.who, { ms: ms + 10 });
  }

  free(f) {
    this.sql.exec("DELETE FROM file WHERE id = ?", f.id);
    this.sql.exec("DELETE FROM report WHERE id = ?", f.id);
    this.book.stored = Math.max(0, this.book.stored - f.charge);
    this.save();
  }

  /// What is behind a link, for its page.
  look(id, who, now) {
    this.today(now);
    this.spend(who, { requests: 1 });
    const no = this.shut(now, who);
    if (no) return no;
    const f = this.row(id);
    if (!f || f.state !== HERE || f.hidden || now >= f.expires) return { error: "gone", known: !!f };
    return { type: f.type, bytes: f.bytes, w: f.w, h: f.h, seconds: f.seconds, expires: f.expires, poster: f.poster === 1 ? f.poster_bytes : 0 };
  }

  /// The bytes: which ones to send, under which status, and a ticket for the time it takes.
  read({ id, ext, poster, head, ranges, ifRange, ifNone, who, now }) {
    const f = this.look(id, who, now);
    if (f.error) return f;
    if (poster ? !f.poster || ext !== "jpg" : TYPES[f.type] !== ext) return { error: "gone", known: false };
    const bytes = poster ? f.poster : f.bytes;
    const etag = `"${id}${poster ? "-p" : ""}"`;
    const out = { status: 200, type: poster ? "image/jpeg" : f.type, bytes, etag, expires: f.expires, from: 0, to: bytes - 1 };
    if (matches(ifNone, etag)) return { ...out, status: 304 };
    const r = ranges && (!ifRange || ifRange === etag) ? range(ranges, bytes) : null;
    if (r === "bad") return { ...out, status: 416 };
    if (r) Object.assign(out, { status: 206, from: r.from, to: Math.min(r.to, r.from + this.L.PIECE - 1) });
    if (head) return out;
    const ms = this.L.GRACE_MS + ((out.to - out.from + 1) / this.L.DOWN_RATE) * 1000;
    // (with this one, no more than the budget can be at work at the same moment)
    if ((this.book.ms + this.holding(now) + ms) / 1000 > this.L.SECONDS) return { error: "full" };
    this.spend(who, { requests: 2 });
    return { ...out, ticket: this.hold(now, who, ms) };
  }

  /// The first frame of a video, once.
  poster({ id, bytes, token, who, now }) {
    this.today(now);
    this.spend(who, { requests: 1 });
    if (this.book.closed) return { error: "closed" };
    const f = this.row(id);
    if (!f || f.state !== HERE || now >= f.expires) return { error: "gone", known: !!f };
    if (f.token !== token) return { error: "auth" };
    if (f.type !== "video/mp4" || f.poster) return { error: "bad" };
    if (this.part() >= 1) return { error: "full" };
    this.sql.exec("UPDATE file SET poster = 2, poster_bytes = ? WHERE id = ?", bytes, id);
    this.spend(who, { requests: 2, rows: 6 });
    return { ticket: this.hold(now, who, this.L.GRACE_MS + (bytes / this.L.UP_RATE) * 1000), expires: f.expires };
  }

  /// The person who shared it (`token`) or the owner of the server (`token` null) takes it away.
  async remove(id, token, who, now) {
    this.today(now);
    this.spend(who, { requests: 2 });
    const f = this.row(id);
    if (!f || f.state !== HERE || (token !== null && now >= f.expires)) return { error: "gone", known: !!f };
    if (token !== null && f.token !== token) return { error: "auth" };
    await this.evict(f);
    return {};
  }

  /// Unreachable at once, then emptied, then its place is free. If emptying fails, the sweep tries again.
  async evict(f) {
    this.sql.exec("UPDATE file SET state = ? WHERE id = ?", LEAVING, f.id);
    await this.env.FILES.get(this.env.FILES.idFromName(f.id)).wipe();
    const still = this.row(f.id);
    if (still) this.free(still);
  }

  /// The alarm of a file emptied it.
  gone(id) {
    const f = this.row(id);
    if (f) this.free(f);
  }

  /// `mark`: one byte made from the address and the file. The same address always gives the same byte, and 1 address in
  /// 256 gives it too: it stops one person from counting twice and says nothing about who it was.
  report(id, mark, who, now) {
    const f = this.look(id, who, now);
    if (f.error) return f;
    const before = this.sql.exec("SELECT COUNT(*) AS n FROM report WHERE id = ?", id).one().n;
    if (before < 3) this.sql.exec("INSERT OR IGNORE INTO report VALUES (?, ?)", id, mark);
    const count = this.sql.exec("SELECT COUNT(*) AS n FROM report WHERE id = ?", id).one().n;
    const hidden = count >= 3 && !this.row(id).cleared;
    if (hidden) this.sql.exec("UPDATE file SET hidden = 1 WHERE id = ?", id);
    this.spend(null, { rows: 2 });
    return { news: count > before && (count === 1 || hidden) };
  }

  // ---- the owner (tools/owner.mjs)

  async owner(what, id, now) {
    this.today(now);
    this.spend(null, { requests: 1 });
    const f = id ? this.row(id) : null;
    const set = (sql) => (this.sql.exec(`UPDATE file SET ${sql} WHERE id = ?`, id), this.spend(null, { rows: 1 }));
    switch (what) {
      case "close":
      case "open":
        this.book.closed = what === "close" ? 1 : 0;
        this.save();
        break;
      case "remove":
        return this.remove(id, null, null, now);
      case "hide":
        if (!f) return { error: "gone" };
        set("hidden = 1");
        break;
      case "restore":
        if (!f) return { error: "gone" };
        // reviewed: other reports are still counted, but no longer hide it by themselves
        set("hidden = 0, cleared = 1");
        this.sql.exec("DELETE FROM report WHERE id = ?", id);
        break;
      case "show":
        return f ? { file: { id, type: f.type, bytes: f.bytes, made: f.made, expires: f.expires, hidden: f.hidden } } : { error: "gone" };
      case "reports":
        return {
          reports: this.sql
            .exec("SELECT f.id, f.type, f.bytes, f.made, f.expires, f.hidden, COUNT(r.mark) AS count FROM file f LEFT JOIN report r ON r.id = f.id GROUP BY f.id HAVING count > 0 OR f.hidden = 1")
            .toArray(),
        };
      case "status":
        break;
      default:
        return { error: "bad" };
    }
    const { stored, requests, rows, ms, intake, closed } = this.book;
    const { STORED, REQUESTS, ROWS, SECONDS, INTAKE } = this.L;
    const files = this.sql.exec("SELECT COUNT(*) AS n FROM file").one().n;
    return {
      closed: !!closed, takes: this.open(now) || "yes", files,
      stored: [stored, STORED], requests: [requests, REQUESTS], rows: [rows, ROWS], seconds: [Math.round(ms / 1000), SECONDS], intake: [intake, INTAKE],
    };
  }

  /// Every hour: what its own alarm did not remove (an alarm gives up after 7 tries), what never finished arriving, and the
  /// count of the stored bytes made again from the files.
  async sweep(now) {
    this.today(now);
    const old = this.sql
      .exec("SELECT * FROM file WHERE expires <= ? OR state = ? OR (state = ? AND busy < ?) LIMIT 40", now, LEAVING, ARRIVING, now)
      .toArray();
    this.spend(null, { requests: 1 + old.length });
    for (const f of old) {
      try {
        await this.evict(f);
      } catch {
        // next hour
      }
    }
    // a poster that never finished arriving may be sent again
    this.sql.exec("UPDATE file SET poster = 0 WHERE poster = 2 AND made < ?", now - HOUR);
    const real = this.sql.exec("SELECT COALESCE(SUM(charge), 0) AS n FROM file").one().n;
    if (real !== this.book.stored) {
      this.book.stored = real;
      this.save();
    }
    return old.length;
  }
}
