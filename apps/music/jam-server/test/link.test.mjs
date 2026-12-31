// The link rooms (a phone and its own PC), tried against `wrangler dev` on this PC (started and stopped here).
//   node test/link.test.mjs            one PASS/FAIL line per check, then the count
import { request } from "node:http";
import { start } from "./dev.mjs";

const PORT = Number(process.env.LINK_TEST_PORT || 8771);
const SITE = "http://127.0.0.1:9999";
let pass = 0;
let fail = 0;
const ok = (c, name, extra) => {
  if (c) pass++;
  else fail++;
  console.log(`${c ? "PASS" : "FAIL"} ${name}${!c && extra !== undefined ? " " + JSON.stringify(extra) : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const hex = (n) => [...crypto.getRandomValues(new Uint8Array(n))].map((b) => b.toString(16).padStart(2, "0")).join("");
let ipn = 0;
const ip = () => `10.9.${ipn >> 8}.${ipn++ & 255}`;

/// One end: every message kept, `until` waits for one.
function open(base, path, headers = {}) {
  return new Promise((res) => {
    const e = { all: [], waits: [], code: null };
    const ws = new WebSocket(base.replace("http", "ws") + path, { headers: { "x-test-ip": ip(), ...headers } });
    ws.binaryType = "arraybuffer";
    e.ws = ws;
    e.closed = new Promise((r) => (ws.onclose = (ev) => ((e.code = ev.code), r(ev.code))));
    ws.onmessage = (m) => {
      e.all.push(m.data);
      e.waits = e.waits.filter((w) => !w(m.data));
    };
    ws.onopen = () => ((e.up = true), res(e));
    ws.onerror = () => ((e.up = false), res(e));
  });
}
function until(e, f, ms = 3000) {
  const test = typeof f === "string" ? (d) => d === f : f;
  const i = e.all.findIndex(test);
  if (i >= 0) return Promise.resolve(e.all.splice(0, i + 1).pop());
  return new Promise((res) => {
    const t = setTimeout(() => res(null), ms);
    e.waits.push((d) => (test(d) ? (clearTimeout(t), (e.all = []), res(d), true) : false));
  });
}
const json = (d) => {
  try {
    return JSON.parse(d);
  } catch {
    return null;
  }
};
const relay = (what) => (d) => json(d)?.relay === what;
/// The close code: from the close itself, or from the relay's last message (which comes first).
const closedWithin = (e, ms) => {
  const said = e.all.map(json).find((m) => m?.relay === "closed");
  if (said) return Promise.resolve(said.code);
  return Promise.race([e.closed, until(e, relay("closed"), ms).then((d) => (d ? json(d).code : null)), sleep(ms).then(() => null)]);
};

/// The HTTP status of a WebSocket request (what a refused upgrade answers).
function status(base, path, headers) {
  return new Promise((res) => {
    const u = new URL(base + path);
    const r = request({ host: u.hostname, port: u.port, path: u.pathname + u.search, headers: { Connection: "Upgrade", Upgrade: "websocket", "Sec-WebSocket-Version": "13", "Sec-WebSocket-Key": "dGhlIHNhbXBsZSBub25jZQ==", "x-test-ip": ip(), ...headers } });
    r.on("upgrade", (resp, sock) => (sock.destroy(), res(resp.statusCode)));
    r.on("response", (resp) => (resp.resume(), res(resp.statusCode)));
    r.on("error", () => res(0));
    r.end();
  });
}

const pc = (base, room, token, kind = "home", more = {}) => open(base, "/link/pc", { "x-link-room": room, "x-link-token": token, "x-link-kind": kind, ...more });
const phone = (base, room, origin = SITE, more = {}) => open(base, `/link/phone?room=${room}`, { Origin: origin, ...more });

async function tests(base) {
  ok((await (await fetch(base + "/link/health")).text()) === "ok", "health");
  const room = hex(16);
  const tok = hex(32);
  // ── who may come
  ok((await status(base, "/link/pc", { "x-link-room": room, "x-link-token": tok, "x-link-kind": "home", Origin: SITE })) === 403, "a web page cannot be the PC (Origin: 403)");
  ok((await status(base, "/link/pc", { "x-link-room": "nothex", "x-link-token": tok, "x-link-kind": "home" })) === 400, "a bad room id: 400");
  ok((await status(base, "/link/pc", { "x-link-room": room, "x-link-token": "short", "x-link-kind": "home" })) === 400, "a bad token: 400");
  ok((await status(base, "/link/pc", { "x-link-room": room, "x-link-token": tok, "x-link-kind": "other" })) === 400, "a bad kind: 400");
  ok((await status(base, `/link/phone?room=${room}`, {})) === 403, "a phone without the site's Origin: 403");
  ok((await status(base, `/link/phone?room=${room}`, { Origin: "https://evil.example" })) === 403, "a phone from another site: 403");
  const lone = await phone(base, room);
  ok((await closedWithin(lone, 3000)) === 4004, "a phone in a room with no PC: closed 4004", lone.code);

  // ── the PC claims its home room
  const a = await pc(base, room, tok);
  ok(a.up, "the PC opens its home room");
  ok((await status(base, "/link/pc", { "x-link-room": room, "x-link-token": hex(32), "x-link-kind": "home" })) === 403, "another token for a taken room: 403");
  ok((await status(base, "/link/pc", { "x-link-room": room, "x-link-token": tok, "x-link-kind": "pair" })) === 403, "the same token as another kind: 403");

  // ── a phone comes; messages pass both ways, unchanged
  const p = await phone(base, room);
  ok(p.up && json(await until(p, relay("ready")))?.relay === "ready", "the phone is told it is in");
  const said = json(await until(a, relay("phone")));
  ok(said && /^10\.9\./.test(said.src), "the PC is told a phone came, and from where", said);
  const hello = JSON.stringify({ t: "hello", v: 1, who: "pair", np: hex(16) });
  p.ws.send(hello);
  ok((await until(a, (d) => d === hello)) === hello, "phone -> PC: passed on as it is");
  const ans = JSON.stringify({ t: "challenge", nc: hex(16), x: "é ✓" });
  a.ws.send(ans);
  ok((await until(p, (d) => d === ans)) === ans, "PC -> phone: passed on as it is");
  p.ws.send("p");
  ok((await until(p, "p")) === "p", "keepalive answered");
  const big = "x".repeat(16 * 1024);
  a.ws.send(JSON.stringify({ t: "ok", s: big.slice(0, 15000) }));
  ok(json(await until(p, (d) => d.length > 15000))?.t === "ok", "15 KB passes");

  // ── room isolation
  const room2 = hex(16);
  const a2 = await pc(base, room2, hex(32));
  const p2 = await phone(base, room2);
  await until(p2, relay("ready"));
  p.ws.send("{\"t\":\"secret\"}");
  ok((await until(a2, (d) => d.includes("secret"), 800)) === null, "another room hears nothing");

  // ── one phone at a time: a new one replaces the old one
  const p3 = await phone(base, room);
  ok((await closedWithin(p, 3000)) === 4000, "a second phone replaces the first (4000)", p.code);
  ok(json(await until(a, relay("phone")))?.relay === "phone", "the PC is told of the new phone");
  ok((await until(a, relay("gone"), 600)) === null, "a replaced phone does not say gone");
  p3.ws.close(1000);
  ok(json(await until(a, relay("gone")))?.relay === "gone", "the phone leaves: the PC is told");

  // ── sizes and floods
  const p4 = await phone(base, room);
  await until(p4, relay("ready"));
  p4.ws.send("y".repeat(16 * 1024 + 1));
  ok((await closedWithin(p4, 3000)) === 1009, "a message over 16 KB: closed 1009", p4.code);
  const p5 = await phone(base, room);
  await until(p5, relay("ready"));
  p5.ws.send(new Uint8Array([1, 2, 3]));
  ok((await closedWithin(p5, 3000)) === 1003, "binary: closed 1003", p5.code);
  const p6 = await phone(base, room);
  await until(p6, relay("ready"));
  for (let i = 0; i < 40; i++) p6.ws.send(`{"t":"n","i":${i}}`);
  ok((await closedWithin(p6, 3000)) === 4008, "a flood: closed 4008", p6.code);

  // ── the PC comes back with its token: the old connection goes; then it leaves: the phone goes too
  const p7 = await phone(base, room);
  await until(p7, relay("ready"));
  const b = await pc(base, room, tok);
  ok(b.up && (await closedWithin(a, 3000)) === 4000, "the same PC again replaces its old connection (4000)", a.code);
  b.ws.close(1000);
  ok((await closedWithin(p7, 3000)) === 4004, "the PC leaves: its phone is closed 4004", p7.code);
  const back = await pc(base, room, tok);
  ok(back.up, "the home room is still the PC's after it left (token kept)");
  back.ws.close(1000);
  a2.ws.close(1000);
}

async function timed(base) {
  // ── a pairing room ends by itself
  const room = hex(16);
  const tok = hex(32);
  const a = await pc(base, room, tok, "pair");
  const p = await phone(base, room);
  await until(p, relay("ready"));
  const t0 = Date.now();
  const [ca, cp] = await Promise.all([closedWithin(a, 8000), closedWithin(p, 8000)]);
  ok(ca === 4001 && cp === 4001 && Date.now() - t0 < 7000, "a pairing room ends after its time (4001 both)", [ca, cp]);
  const again = await pc(base, room, hex(32), "pair");
  ok(again.up, "an ended pairing room is forgotten (a new token may take it)");
  const lone = await phone(base, room);
  ok(lone.up && json(await until(lone, relay("ready")))?.relay === "ready", "…and works again");
  again.ws.close(1000);

  // ── silent: closed
  const r2 = hex(16);
  const s = await pc(base, r2, hex(32));
  ok((await closedWithin(s, 9000)) === 4011, "a silent connection is closed (4011)", s.code);

  // ── too many connections from one address (30 a minute; 65 tries span at most two of the limit's windows, so one
  //    window sees more than 30)
  const codes = [];
  const who = "10.250.0.1";
  for (let i = 0; i < 65; i++) codes.push(await status(base, "/link/pc", { "x-link-room": hex(16), "x-link-token": hex(32), "x-link-kind": "home", "x-test-ip": who }));
  const first = codes.indexOf(429);
  ok(first >= 30 && codes.slice(0, first).every((c) => c === 101), "past 30 connections a minute from one address: 429", { first, n429: codes.filter((c) => c === 429).length });

  // ── the Jam's routes are as before
  ok((await status(base, "/new", { Origin: "https://evil.example" })) === 403, "Jam: /new still refuses the pages of other sites");
  ok((await (await fetch(base + "/health")).text()) === "ok", "Jam: /health still ok");
}


// ── protocol 1.1: sealed frames through the relay (their content is opaque here: any text starting with "~")
const TVARS = { JAM_TEST: 1, LINK_ORIGINS: SITE, LINK_DAY_BYTES: 200000, LINK_PAIR_BYTES: 20000, LINK_ROOMS_PER_ADDR: 2 };
const frameOf = (n, c = "A") => "~" + c.repeat(n - 1);
async function tunnel(base, restart) {
  const pcIp = "10.77.0.1";
  const room = hex(16);
  const tok = hex(32);
  const a = await pc(base, room, tok, "home", { "x-test-ip": pcIp });
  const p = await phone(base, room);
  await until(p, relay("ready"));
  const f1 = frameOf(11000, "B");
  p.ws.send(f1);
  ok((await until(a, (d) => d === f1)) === f1, "a sealed frame passes phone -> PC as it is");
  const f2 = frameOf(15500, "C");
  a.ws.send(f2);
  ok((await until(p, (d) => d === f2)) === f2, "a sealed frame passes PC -> phone as it is (15.5 KB)");
  // order kept, even when the first frame of the day waits for the address count
  const r2 = hex(16);
  const a2 = await pc(base, r2, hex(32), "home", { "x-test-ip": "10.77.0.9" });
  const p2 = await phone(base, r2);
  await until(p2, relay("ready"));
  const seq = Array.from({ length: 30 }, (_, i) => `~${i}`);
  for (const f of seq) p2.ws.send(f);
  const got = [];
  await until(a2, (d) => (d.startsWith("~") && got.push(d), got.length === 30), 5000);
  ok(got.join() === seq.join(), "30 frames sent at once arrive in their order", got.slice(0, 5));
  // too big, too many
  p2.ws.send(frameOf(16 * 1024 + 1));
  ok((await closedWithin(p2, 3000)) === 1009, "a frame over 16 KB: closed 1009", p2.code);
  const p3 = await phone(base, r2);
  await until(p3, relay("ready"));
  for (let i = 0; i < 700; i++) p3.ws.send("~x");
  ok((await closedWithin(p3, 4000)) === 4008, "a flood of frames: closed 4008", p3.code);
  a2.ws.close(1000);

  // the daily bytes of a room (200 KB here): both ends are told, the phone's connection goes
  let sent = 11000 + 15500;
  while (sent < 200000 - 15000) {
    p.ws.send(frameOf(15000));
    sent += 15000;
  }
  await sleep(500);
  p.ws.send(frameOf(15000));
  const capA = json(await until(a, relay("cap"), 4000));
  const capP = json(await until(p, relay("cap"), 4000));
  ok(capA?.why === "bytes" && capP?.why === "bytes", "the daily limit: both ends are told (cap, bytes)", { capA, capP });
  ok((await closedWithin(p, 3000)) === 4030, "…and the phone is closed 4030", p.code);
  const p4 = await phone(base, room);
  await until(p4, relay("ready"));
  p4.ws.send("~x");
  ok(json(await until(p4, relay("cap"), 3000))?.why === "bytes", "the same day, a new connection: still capped");
  const hello = JSON.stringify({ t: "hello", v: 1, who: "pair", np: hex(16) });
  const p5 = await phone(base, room);
  await until(p5, relay("ready"));
  p5.ws.send(hello);
  ok((await until(a, (d) => d === hello)) === hello, "signalling still passes (a direct connection still works)");

  // the count survives a restart of the Worker (it is written down, not kept in memory only)
  const W2 = await restart();
  const a5 = await pc(W2.base, room, tok, "home", { "x-test-ip": pcIp });
  const p6 = await phone(W2.base, room);
  await until(p6, relay("ready"));
  p6.ws.send("~x");
  ok(json(await until(p6, relay("cap"), 3000))?.why === "bytes", "after a restart of the Worker: still capped");
  a5.ws.close(1000);

  // home rooms per PC address and day (2 here): the third one carries no frames
  const rooms = [];
  for (let i = 0; i < 3; i++) {
    const r = hex(16);
    const x = await pc(W2.base, r, hex(32), "home", { "x-test-ip": "10.77.0.50" });
    const y = await phone(W2.base, r);
    await until(y, relay("ready"));
    y.ws.send("~hi" + i);
    rooms.push({ x, y, got: await until(x, (d) => d.startsWith("~") || relay("cap")(d), 3000) });
  }
  ok(rooms[0].got === "~hi0" && rooms[1].got === "~hi1" && json(rooms[2].got)?.why === "rooms", "a third home room from one PC address: refused (cap, rooms)", rooms.map((r) => r.got));
  for (const r of rooms) r.x.ws.close(1000);

  // a pairing room carries a few frames only (20 KB here)
  const pr = hex(16);
  const px = await pc(W2.base, pr, hex(32), "pair", { "x-test-ip": "10.77.0.60" });
  const py = await phone(W2.base, pr);
  await until(py, relay("ready"));
  py.ws.send(frameOf(15000));
  ok((await until(px, (d) => d.startsWith("~"), 3000))?.length === 15000, "a pairing room passes a frame");
  py.ws.send(frameOf(15000));
  ok(json(await until(py, relay("cap"), 3000))?.why === "bytes", "…and stops at its small limit");
  px.ws.close(1000);
  return W2;
}

const W = await start(PORT, { JAM_TEST: 1, LINK_ORIGINS: SITE, LINK_PAIR_MS: 3000, LINK_DEAD_MS: 4000 });
try {
  await tests(W.base);
  await timed(W.base);
  // the relay path, on a Worker of its own (lower limits), restarted once in the middle
  let T = await start(PORT + 1, TVARS);
  try {
    T = await tunnel(T.base, async () => {
      const state = T.stop(true);
      T = await start(PORT + 1, TVARS, state);
      return T;
    });
    ok(!/\b[0-9a-f]{32}\b/.test(T.log()), "no room id in the output of the relay path's Worker");
  } finally {
    T.stop();
  }
  const logs = W.log();
  ok(!/\b[0-9a-f]{32}\b/.test(logs), "no room id in the Worker's output");
  if (/error/i.test(logs)) console.log("Worker output:\n" + logs.slice(-2000));
} catch (e) {
  fail++;
  console.log("FAIL", e.stack);
  console.log(W.log().slice(-1500));
} finally {
  W.stop();
}
console.log(`${pass}/${pass + fail}`);
process.exit(fail ? 1 : 0);
