// One shared file: its bytes in rows of 1 MB (SQLite of a Durable Object), written and read as they pass, never whole in
// memory. An alarm empties the object when the 7 days are over. Who may read it is decided before, by ledger.js.

import { DurableObject } from "cloudflare:workers";
import { CHUNK, limits, sniff } from "./limits.js";

// the first row of the poster (a file has 48 rows at most)
const POSTER = 1000;

const answer = (status, error) => Response.json(error ? { error } : {}, { status });

export class SnapFile extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.sql = ctx.storage.sql;
    this.ledger = () => env.LEDGER.get(env.LEDGER.idFromName("ledger"));
  }

  /// PUT stores, GET reads; only the Worker can call it, with `x-do` (JSON): what the ledger allowed.
  async fetch(request) {
    const todo = JSON.parse(request.headers.get("x-do"));
    return request.method === "PUT" ? this.store(request, todo) : this.serve(todo);
  }

  async store(request, { id, ticket, type, bytes, poster, expires }) {
    const start = Date.now();
    const first = poster ? POSTER : 0;
    let error = "bad";
    let stored = false;
    const reader = request.body?.getReader({ mode: "byob" });
    const { late, stop } = timer(limits(this.env), bytes, "UP_RATE");
    try {
      let got = 0;
      for (let n = first; reader && got < bytes; n++) {
        const want = Math.min(CHUNK, bytes - got);
        const { value } = await Promise.race([reader.readAtLeast(want, new Uint8Array(want)), late]);
        if (value?.byteLength !== want) break; // cut on the way
        if (n === first) {
          if (sniff(value) !== type) {
            error = "type";
            break;
          }
          if (!poster) {
            this.sql.exec("CREATE TABLE part (n INTEGER PRIMARY KEY, data BLOB NOT NULL); CREATE TABLE about (id TEXT NOT NULL);");
            this.sql.exec("INSERT INTO about VALUES (?)", id);
            await this.ctx.storage.setAlarm(expires);
          }
        }
        this.sql.exec("INSERT INTO part VALUES (?, ?)", n, value);
        got += want;
        // the disk keeps up with the network, so that waiting writes do not fill the memory
        if ((n - first) % 8 === 7) await this.ctx.storage.sync();
      }
      await this.ctx.storage.sync();
      stored = got === bytes;
    } catch {
      stored = false; // the sender left, was too slow, or the file was removed meanwhile
    }
    stop();
    if (!stored) reader?.cancel().catch(() => {});
    const kept = await this.ledger().arrived({ id, ticket, poster, stored, ms: Date.now() - start });
    if (kept) return answer(200);
    if (poster) this.forget();
    else await this.wipe();
    return answer(400, error);
  }

  forget() {
    try {
      this.sql.exec("DELETE FROM part WHERE n >= ?", POSTER);
    } catch {
      // the whole file is gone
    }
  }

  serve({ ticket, from, to, poster }) {
    const first = poster ? POSTER : 0;
    const read = (n) => {
      try {
        return this.sql.exec("SELECT data FROM part WHERE n = ?", first + n).toArray()[0]?.data;
      } catch {
        return undefined; // emptied meanwhile
      }
    };
    const start = Date.now();
    const { readable, writable } = new FixedLengthStream(to - from + 1);
    const pump = async () => {
      const writer = writable.getWriter();
      writer.closed.catch(() => {});
      const { late, stop } = timer(limits(this.env), to - from + 1, "DOWN_RATE");
      try {
        for (let n = Math.floor(from / CHUNK); n * CHUNK <= to; n++) {
          const data = read(n);
          if (!data) throw new Error("gone");
          const a = Math.max(0, from - n * CHUNK);
          const b = Math.min(CHUNK, to + 1 - n * CHUNK);
          await Promise.race([writer.write(new Uint8Array(data, a, b - a)), late]);
        }
        await Promise.race([writer.close(), late]);
      } catch (e) {
        writer.abort(e).catch(() => {}); // the reader left, is too slow, or the file is gone
      }
      stop();
      await this.ledger().settle(ticket, Date.now() - start);
    };
    this.ctx.waitUntil(pump().catch(() => {}));
    return new Response(readable);
  }

  /// Everything goes: the bytes, the tables, the alarm.
  async wipe() {
    await this.ctx.storage.deleteAlarm();
    await this.ctx.storage.deleteAll();
  }

  /// The 7 days are over.
  async alarm() {
    let id = null;
    try {
      id = this.sql.exec("SELECT id FROM about").toArray()[0]?.id;
    } catch {
      // already empty
    }
    await this.wipe();
    // (if this fails, the sweep of ledger.js does it within the hour)
    if (id) await this.ledger().gone(id).catch(() => {});
  }
}

/// `late` fails when a transfer takes longer than its size allows: a very slow reader would keep the object at work,
/// and that time is counted by Cloudflare.
function timer(L, bytes, rate) {
  let handle;
  const late = new Promise((_, no) => (handle = setTimeout(() => no(new Error("slow")), L.GRACE_MS + (bytes / L[rate]) * 1000)));
  late.catch(() => {});
  return { late, stop: () => clearTimeout(handle) };
}
