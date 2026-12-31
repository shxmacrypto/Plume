// The server of the Jam, tried against `wrangler dev` on this PC (started and stopped here).  node test/jam.test.mjs
import { request } from "node:http";
import { start } from "./dev.mjs";
import { ALPHABET, Bucket, CODE, clean, position, track } from "../src/limits.js";
import { esc, invite } from "../src/page.js";

let pass = 0;
let fail = 0;
const ok = (c, name, extra) => {
  if (c) pass++;
  else {
    fail++;
    console.log("FAIL", name, extra === undefined ? "" : JSON.stringify(extra));
  }
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const hex = () => [...crypto.getRandomValues(new Uint8Array(16))].map((b) => b.toString(16).padStart(2, "0")).join("");
let ipn = 0;
const ip = () => `10.1.${ipn >> 8}.${ipn++ & 255}`;

// ───────────────────────── a person ─────────────────────────

class P {
  static open(base, path, headers = {}) {
    const p = new P();
    p.all = [];
    p.wait = [];
    return new Promise((res) => {
      const { protocols, ...more } = headers;
      const ws = new WebSocket(base.replace("http", "ws") + path, { protocols, headers: { "x-test-ip": ip(), ...more } });
      p.ws = ws;
      p.closed = new Promise((r) => (ws.onclose = (e) => ((p.code = e.code), r(e.code))));
      ws.onmessage = (e) => {
        if (e.data === "p") return;
        const m = JSON.parse(e.data);
        p.all.push(m);
        p.wait = p.wait.filter((w) => !w(m));
      };
      ws.onopen = () => ((p.up = true), res(p));
      ws.onerror = () => ((p.up = false), res(p));
    });
  }
  raw(s) {
    this.ws.send(s);
  }
  send(t, o = {}) {
    this.ws.send(JSON.stringify({ t, ...o }));
  }
  /// The first message (already there, or to come) that fits; consumed with everything before it.
  until(f, ms = 4000) {
    const test = typeof f === "string" ? (m) => m.t === f : f;
    const i = this.all.findIndex(test);
    if (i >= 0) {
      const m = this.all[i];
      this.all.splice(0, i + 1);
      return Promise.resolve(m);
    }
    const err = new Error("timeout waiting for " + f);
    this.all = [];
    return new Promise((res, rej) => {
      const t = setTimeout(() => ((err.message += " got " + JSON.stringify(this.all).slice(0, 600)), rej(err)), ms);
      this.wait.push((m) => {
        if (!test(m)) return false;
        clearTimeout(t);
        const j = this.all.indexOf(m);
        this.all.splice(0, j + 1);
        res(m);
        return true;
      });
    });
  }
  async hello(name, more = {}) {
    this.dev ??= hex();
    this.send("hello", { v: 1, name, dev: this.dev, ...more });
    const w = await this.until("welcome");
    Object.assign(this, { me: w.you, key: w.key, welcome: w });
    if (w.code) this.jam = w.code;
    return w;
  }
  play(f, ms) {
    return this.until((m) => m.t === "play" && f(m), ms);
  }
  close() {
    this.ws.close();
  }
}

/// The HTTP status of a refused socket.
function status(url, headers) {
  return new Promise((res, rej) => {
    const r = request(url, { headers: { Connection: "Upgrade", Upgrade: "websocket", "Sec-WebSocket-Key": "AAAAAAAAAAAAAAAAAAAAAA==", "Sec-WebSocket-Version": "13", ...headers } });
    r.on("response", (a) => (a.resume(), res(a.statusCode)));
    r.on("upgrade", (a, s) => (s.destroy(), res(101)));
    r.on("error", rej);
    r.end();
  });
}

async function create(base, name = "Ana") {
  const p = await P.open(base, "/new");
  await p.hello(name);
  return p;
}
async function join(base, code, name, headers) {
  const p = await P.open(base, "/ws", { "x-jam-code": code, ...headers });
  if (p.up) await p.hello(name);
  return p;
}
const SITE = "https://plumeweb.netlify.app";
/// What the web player of the site sends.
const web = (code) => ({ Origin: SITE, protocols: code ? ["plume-jam-v1", "code." + code] : ["plume-jam-v1"] });
const song = (n, o = {}) => ({ title: "Song " + n, artist: "Band", album: "Disc", dur: 200, yt: "abcdefghi" + String(n).padStart(2, "0"), ...o });

// ───────────────────────── without the network ─────────────────────────

ok(clean("  a\u0000b\n\tc  ", 24) === "a b c", "control characters");
ok(clean("\u202eevil\u2066x\u200b", 24) === "evilx", "direction and invisible characters", clean("\u202eevil\u2066x\u200b", 24));
ok([...clean("é".repeat(60), 24)].length === 24, "cut at 24");
ok(clean("👨‍👩‍👧", 24) === "👨‍👩‍👧", "compound emoji kept");
ok(clean("a\u0301\u0301\u0301\u0301\u0301\u0301b", 24).length <= 5, "accents piled up");
ok(clean("\ud800x", 24) === "x" || clean("\ud800x", 24) === " x".trim(), "broken text");
ok(clean(42, 24) === "" && clean(null, 24) === "" && clean({}, 24) === "", "not text");
ok(clean("<b>x</b>", 24) === "<b>x</b>" && esc("<b>\"'&`") === "&#60;b&#62;&#34;&#39;&#38;&#96;", "markup stays text, escaped in the page");
ok(track(song(1))?.yt === "abcdefghi01", "a YouTube song");
ok(track({ ...song(1), path: "C:\\x", cover: "http://evil/x.png", id: "zz" }) && !("path" in track({ ...song(1), path: "x" })) && !("cover" in track({ ...song(1), cover: "x" })), "unknown fields dropped");
for (const bad of ["-o/../../x1", "abc", "abcdefghijkl", "abcdefghi 1", "../../../aa"].filter((x) => !/^[A-Za-z0-9_-]{11}$/.test(x))) ok(track(song(1, { yt: bad })) === null, "bad video id " + bad);
ok(track(song(1, { yt: undefined, sc: "https://soundcloud.com/some-one/a_song" }))?.sc, "a SoundCloud song");
ok(track(song(1, { yt: undefined, sc: "https://soundcloud.com/some-one/a_song/s-AbC12" }))?.sc, "a private SoundCloud link");
for (const bad of ["http://soundcloud.com/a/b", "https://soundcloud.com.evil.com/a/b", "https://soundcloud.com@evil.com/a/b", "https://soundcloud.com/a/sets/b", "https://soundcloud.com/a/b?x=1", "https://soundcloud.com/a/b#x", "https://soundcloud.com/a/../b", "--exec=calc", "file:///c:/x", "https://soundcloud.com/a/b\nhttps://x"]) ok(track(song(1, { yt: undefined, sc: bad })) === null, "bad SoundCloud link " + bad);
ok(track({ title: "T", artist: "A", dur: 10 })?.title === "T", "a song that is only a file");
ok(track({ title: "T" }) === null, "a file without artist cannot be found by the others");
for (const bad of [null, [], 3, "x", {}, { title: "" }, { title: "  \u0000 ", artist: "a" }, song(1, { dur: -1 }), song(1, { dur: Infinity }), song(1, { dur: "3" }), song(1, { dur: 1e9 }), song(1, { yt: 4 })]) ok(track(bad) === null, "not a song " + JSON.stringify(bad));
ok(position(3.14159) === 3.142 && position(-1) === null && position(NaN) === null && position("1") === null && position(1e9) === null, "positions");
{
  const b = new Bucket(3, 1, 0);
  ok([b.take(0), b.take(0), b.take(0), b.take(0), b.take(1000), b.take(1000)].join() === "true,true,true,false,true,false", "bucket");
}
ok(ALPHABET.length === 31 && new Set(ALPHABET).size === 31 && !/[01ilo]/.test(ALPHABET) && CODE.test(ALPHABET.slice(0, 12)) && CODE.test(ALPHABET.slice(-12)), "alphabet");
ok(!CODE.test("abcdefgh234") && !CODE.test("abcdefgh2345x") && !CODE.test("ABCDEFGH2345") && !CODE.test("abcdefgh234i") && !CODE.test("abcdefgh2345\n"), "bad codes");
{
  const h = invite({ code: "abcdefgh2345", song: { title: '"><script>alert(1)</script>', artist: "<img src=x onerror=1>" }, origin: "https://x.test", french: false });
  ok(!/<script/i.test(h) && !/<img src=x/i.test(h) && !/ on[a-z]+=/i.test(h.replace(/&#\d+;/g, "").replace(/onerror=1/g, "")) , "the page cannot be broken by a title");
}

// ───────────────────────── the Worker, with its real times ─────────────────────────

const PORT = Number(process.env.JAM_TEST_PORT || 8795);
const VARS = { JAM_TEST: 1, JAM_QUORUM_MS: 900, JAM_SLOW_MS: 2500, JAM_SKIP_MS: 500 };
let A = await start(PORT, VARS);
const B = await start(PORT + 1, { JAM_TEST: 1, JAM_HARD_MS: 6000, JAM_EMPTY_MS: 1500, JAM_GRACE_MS: 1000, JAM_HELLO_MS: 800, JAM_TAIL_MS: 300, JAM_DEAD_MS: 60000, JAM_GIVEUP_MS: 1500, JAM_QUORUM_MS: 300, JAM_SLOW_MS: 700, JAM_SKIP_MS: 300 });
console.log(`Worker pids ${A.pid} ${B.pid}`);

async function tests() {
  const base = A.base;

  // ── routes and headers
  const safe = (r) => r.headers.get("x-content-type-options") === "nosniff" && r.headers.get("referrer-policy") === "no-referrer" && /default-src 'none'/.test(r.headers.get("content-security-policy") || "");
  const health = await fetch(base + "/health");
  ok((await health.text()) === "ok" && safe(health), "health");
  ok((await fetch(base + "/")).status === 404, "root");
  ok((await fetch(base + "/health", { method: "POST" })).status === 405, "POST refused");
  for (const [p, type] of [["/og.png", "image/png"], ["/jam.css", "text/css"], ["/icon.png", "image/png"]]) {
    const r = await fetch(base + p);
    ok(r.status === 200 && r.headers.get("content-type").startsWith(type) && safe(r), "served " + p);
  }
  ok((await fetch(base + "/package.json")).status === 404 && (await fetch(base + "/src/jam.js")).status === 404, "nothing else served");
  ok((await fetch(base + "/new")).status === 426 && (await fetch(base + "/ws")).status === 426, "websocket only");
  ok((await fetch(base + "/new", { headers: { Origin: "https://evil.test" } })).status === 403, "a web page cannot start a Jam");
  ok(!(await P.open(base, "/new", { Origin: "https://evil.test" })).up, "nor open its socket");
  for (const o of ["https://evil.test", "null", "http://plumeweb.netlify.app", "https://plumeweb.netlify.app.evil.test", "https://x.plumeweb.netlify.app"])
    ok((await status(base + "/new", { Origin: o, "Sec-WebSocket-Protocol": "plume-jam-v1" })) === 403 && (await status(base + "/ws", { Origin: o, "Sec-WebSocket-Protocol": "plume-jam-v1, code.abcdefgh2345" })) === 403, "refused from " + o);
  ok((await status(base + "/new", { Origin: SITE })) === 400 && (await status(base + "/ws", { Origin: SITE, "x-jam-code": "abcdefgh2345" })) === 400, "the site must say plume-jam-v1");
  ok(!(await P.open(base, "/ws", { "x-jam-code": "short" })).up, "bad code refused");
  ok(!(await P.open(base, "/ws", { "x-jam-code": "abcdefgh2345" })).up, "unknown code refused");
  const none = await fetch(base + "/j/abcdefgh2345");
  ok(none.status === 404 && /This Jam is over/.test(await none.text()) && safe(none), "page of an unknown Jam");
  ok((await fetch(base + "/j/<script>")).status === 404 && (await fetch(base + "/j/../../x")).status === 404 && (await fetch(base + "/j/")).status === 404, "page of nonsense");

  // a Jam nobody touches while everything else is tried (it hibernates after 10 s)
  const z = await create(base, "Zoe");
  z.send("add", { items: [song(1), song(2)] });
  z.send("pause");
  await z.play((m) => m.phase === "paused");
  const zt = Date.now();

  // ── start, join, the page
  const a = await create(base, "  Ana\u0007 ");
  ok(CODE.test(a.jam), "code given to the one who starts");
  ok(a.welcome.host === a.me && a.welcome.people[0].name === "Ana" && a.welcome.queue.length === 0 && a.welcome.play.phase === "stopped", "welcome", a.welcome);
  ok(a.welcome.end - a.welcome.now > 11.9 * 3600_000 && a.welcome.end - a.welcome.now <= 12 * 3600_000 + 5, "ends within 12 hours");
  const b = await join(base, a.jam, "");
  ok(b.welcome.people.length === 2 && b.welcome.people[1].name === "Guest" && b.welcome.host === a.me && !b.welcome.code, "a friend joins as Guest");
  ok((await a.until("people")).list.length === 2, "told that someone came");
  const page = await fetch(`${base}/j/${a.jam}`);
  const html = await page.text();
  ok(page.status === 200 && page.headers.get("cache-control") === "no-store" && safe(page), "invite page");
  ok(html.includes(`href="plume-music://jam/${a.jam}"`) && html.includes(`/musique#jam=${a.jam}"`) && html.includes("PlumeSetup.exe") && /og:title" content="Listen together on Plume Music"/.test(html) && html.includes(`${base}/og.png`), "invite page content");
  ok(!/<script/i.test(html) && !/style=/.test(html) && !html.includes("Ana"), "no script, no inline style, no names");
  ok(/Rejoindre|invité/.test(await (await fetch(`${base}/j/${a.jam}`, { headers: { "Accept-Language": "fr-CA,fr;q=0.9" } })).text()), "French page");
  // the other languages of the apps, from the browser's list
  for (const [al, lang, head] of [["de-DE,de;q=0.9,en;q=0.8", "de", "Sie sind zu einer Jam eingeladen"], ["ko-KR,ja;q=0.8", "ja", "Jam に招待されています"], ["zh-CN", "zh-Hans", "你受邀加入一个 Jam"], ["zh-TW,zh-HK;q=0.9", "en", "You are invited to a Jam"], ["pl;q=0.5,tr;q=0.9", "tr", "Bir Jam'e davet edildiniz"]]) {
    const r = await fetch(`${base}/j/${a.jam}`, { headers: { "Accept-Language": al } });
    const t = await r.text();
    ok(r.status === 200 && t.includes(`<html lang="${lang}">`) && t.includes(`<h1>${head}</h1>`) && /accept-language/i.test(r.headers.get("vary") || ""), "page in " + lang + " for " + al);
  }
  const overEs = await fetch(base + "/j/abcdefgh2345", { headers: { "Accept-Language": "es-MX" } });
  ok(overEs.status === 404 && (await overEs.text()).includes("<h1>Esta Jam ha terminado</h1>"), "the page of a Jam that is over, in Spanish");
  ok((await (await fetch(`${base}/j/${a.jam}`, { method: "HEAD" })).text()) === "", "HEAD");

  // ── the web player of the site: the code among the subprotocols, the refusals as close codes
  {
    const w = await P.open(base, "/new", web());
    ok(w.up && w.ws.protocol === "plume-jam-v1", "the site starts a Jam", w.ws.protocol);
    await w.hello("Web");
    ok(CODE.test(w.jam) && w.welcome.host === w.me, "it has its code");
    const w2 = await P.open(base, "/ws", web(w.jam));
    await w2.hello("Web two");
    const app = await join(base, w.jam, "App");
    ok(w2.ws.protocol === "plume-jam-v1" && app.welcome.people.map((p) => p.name).join() === "Web,Web two,App", "two pages and Plume Music in one Jam", app.welcome.people);
    app.send("add", { items: [song(1)] });
    const id = (await w.until("queue")).items[0].id;
    for (const p of [w, w2, app]) p.send("ready", { id });
    const at = await Promise.all([w, w2, app].map((p) => p.play((m) => m.phase === "playing")));
    ok(new Set(at.map((m) => m.at)).size === 1, "the same moment for the pages and the app");
    w.send("rules", { locked: true });
    await w2.until("rules");
    const late = await P.open(base, "/ws", web(w.jam));
    late.send("hello", { v: 1, name: "Late", dev: hex() });
    ok((await late.closed) === 4012, "a locked Jam says so to a page", late.code);
    w.send("end");
    ok((await w2.closed) === 4001, "the end, on a page");
    await sleep(200);
    ok((await (await P.open(base, "/ws", web(w.jam))).closed) === 4404, "a Jam that is over: 4404");
    ok((await (await P.open(base, "/ws", web("short"))).closed) === 4400 && (await (await P.open(base, "/ws", web())).closed) === 4400, "a wrong code: 4400");
    const net = ip();
    const codes = [];
    for (let i = 0; i < 7; i++) {
      const p = await P.open(base, "/new", { ...web(), "x-test-ip": net });
      codes.push(await Promise.race([p.closed, sleep(i < 6 ? 60 : 3000).then(() => 0)]));
    }
    ok(codes.join() === "0,0,0,0,0,0,4429", "a page has the same limits: 4429", codes);
  }

  // ── clock
  a.send("ping", { c: 12.5 });
  const pong = await a.until("pong");
  ok(pong.c === 12.5 && Math.abs(pong.s - Date.now()) < 500, "clock");
  a.raw("p"); // keepalive, answered by the runtime

  // ── the queue, starting a song
  a.send("add", { items: [song(1), { junk: 1 }, song(2)] });
  const q = await b.until("queue");
  ok(q.op === "add" && q.items.length === 2 && q.items[0].by === a.me && q.qv === 1, "queue, the junk left out", q);
  const load = await b.play((m) => m.phase === "loading");
  const s1 = q.items[0].id;
  const s2 = q.items[1].id;
  ok(load.cur === s1 && load.pos === 0, "the first song loads");
  a.send("ready", { id: s1 });
  ok((await b.until((m) => m.t === "people" && m.list[0].st === "ok")).list[1].st === "load", "who is ready is shown");
  await sleep(150);
  ok(!b.all.some((m) => m.t === "play"), "waits for the other");
  const t0 = Date.now();
  b.send("ready", { id: s1 });
  const go = await a.play((m) => m.phase === "playing");
  ok(go.at > go.now && go.at - go.now === 700 && Date.now() - t0 < 400, "starts as soon as everyone is ready", go);
  const bgo = await b.play((m) => m.phase === "playing");
  ok(bgo.at === go.at && bgo.rev === go.rev, "the same moment for everyone");

  // ── the page shows the song only if the host wants
  ok(!(await (await fetch(`${base}/j/${a.jam}`)).text()).includes("Song 1"), "song hidden by default");
  b.send("rules", { preview: true });
  ok((await b.until("err")).why === "host", "only the host changes the rules");
  a.send("rules", { preview: true, control: "nonsense", locked: "yes", other: 1 });
  const rules = (await b.until("rules")).rules;
  ok(rules.preview === true && rules.control === "all" && rules.locked === false && !("other" in rules), "rules", rules);
  ok((await (await fetch(`${base}/j/${a.jam}`)).text()).includes("Song 1"), "song shown when the host allows it");

  // ── pause, play, seek, a late joiner
  await sleep(800);
  b.send("pause", { cur: s1 });
  const pa = await a.play((m) => m.phase === "paused");
  ok(pa.pos > 0 && pa.pos < 3, "paused where it was", pa);
  a.send("seek", { pos: 100 });
  ok((await b.play((m) => m.pos === 100)).phase === "paused", "seek while paused");
  a.send("play");
  const re = await b.play((m) => m.phase === "playing");
  ok(re.pos === 100 && re.at > re.now, "plays again from there");
  await sleep(1000);
  const c = await join(base, a.jam, "Late");
  const at = c.welcome.play.pos + (c.welcome.now - c.welcome.play.at) / 1000;
  ok(c.welcome.play.phase === "playing" && at > 100.1 && at < 101.5, "a late joiner lands in the right place", at);
  a.send("seek", { pos: 5000 });
  ok((await b.play(() => true)).pos === 200, "seek stops at the end of the song");
  await b.play((m) => m.phase === "loading" && m.cur === s2, 6000); // the tail: over, next
  ok(true, "a song that is over is followed by the next, by the server's clock");
  for (const p of [a, b]) p.send("ready", { id: s2 });
  const slow0 = Date.now();
  await b.play((m) => m.phase === "playing");
  ok(Date.now() - slow0 >= 0 && Date.now() - slow0 < 2300, "most are ready: the slow one does not block", Date.now() - slow0);

  // ── two people press next together
  a.send("add", { items: [song(3), song(4)] });
  const added = await b.until("queue");
  a.send("next", { cur: s2 });
  b.send("next", { cur: s2 });
  const nx = await c.play((m) => m.phase === "loading" && m.cur !== s2);
  ok(nx.cur === added.items[0].id, "next");
  await sleep(300);
  ok(!c.all.some((m) => m.t === "play" && m.cur === added.items[1].id), "pressed twice, skipped once");
  a.send("prev", { cur: nx.cur });
  ok((await c.play((m) => m.phase === "loading")).cur === s2, "previous");

  // ── ends by the majority only
  a.all = [];
  for (const p of [a, b, c]) p.send("ready", { id: s2 });
  await a.play((m) => m.phase === "playing");
  c.send("ended", { id: s2 });
  await sleep(250);
  ok(!a.all.some((m) => m.t === "play" && m.cur !== s2), "one guest cannot skip by saying it ended");
  a.send("ended", { id: s2 }); // the host, far from the end, and one guest: 2 of 3
  ok((await b.play((m) => m.cur !== s2)).phase === "loading", "most say it ended: next");

  // ── move, delete, clear
  const ids = (await (b.send("sync"), b.until("sync"))).queue.map((x) => x.id);
  ok(ids.length === 4, "sync gives everything", ids);
  a.send("move", { id: ids[3], to: 0 });
  ok((await b.until((m) => m.op === "move")).to === 0, "move");
  a.send("move", { id: ids[3], to: 99 });
  ok((await a.until("err")).why === "bad", "a bad place is refused");
  a.send("del", { id: ids[3] });
  ok((await b.until((m) => m.op === "del")).id === ids[3], "delete");
  a.send("del", { id: ids[3] });
  a.send("del", { id: "__proto__" });
  a.send("del", {});
  a.send("clear");
  ok((await b.until((m) => m.op === "set")).items.length === 0 && (await b.play(() => true)).phase === "stopped", "clear stops");
  a.send("set", { items: [song(5), song(6), song(7)], start: 1 });
  const st = await b.until((m) => m.op === "set" && m.items.length === 3);
  ok((await b.play((m) => m.phase === "loading")).cur === st.items[1].id, "set plays from the song asked");

  // ── nobody can play it: the next one
  for (const p of [a, b, c]) p.send("cannot", { id: st.items[1].id });
  ok((await b.play((m) => m.cur === st.items[2].id, 3000)).phase === "loading", "a song nobody can play is skipped");
  b.send("cannot", { id: st.items[2].id });
  for (const p of [a, c]) p.send("ready", { id: st.items[2].id });
  await b.play((m) => m.phase === "playing");
  ok((await (b.send("sync"), b.until("sync"))).people.map((p) => p.st).join() === "ok,no,ok", "the one who cannot waits and is shown, the others play");

  // ── only the host controls
  a.send("rules", { control: "host" });
  await b.until("rules");
  for (const t of ["pause", "next", "clear"]) {
    b.send(t);
    const e = await b.until("err");
    ok(e.why === "host" && e.of === t, "host only: " + t, e);
    await sleep(2100);
  }
  b.send("kick", { id: c.me });
  ok((await b.until("err")).why === "host", "only the host removes people");
  a.send("kick", { id: a.me });
  a.send("kick", { id: "nobody" });
  a.send("kick", { id: c.me });
  ok((await c.until("ended")).why === "removed" && (await c.closed) === 4003, "removed");
  ok((await b.until((m) => m.t === "people" && m.list.length === 2)).host === a.me, "the others see it");
  const c2 = await P.open(base, "/ws", { "x-jam-code": a.jam });
  c2.send("hello", { v: 1, name: "Late", dev: c.dev, resume: { id: c.me, key: c.key } });
  ok((await c2.until("ended")).why === "removed" && (await c2.closed) === 4003, "removed stays removed");
  // (the app started again: the same `dev` for this Jam, and nothing to come back with)
  const c3 = await P.open(base, "/ws", { "x-jam-code": a.jam });
  c3.send("hello", { v: 1, name: "New", dev: c.dev });
  ok((await c3.until("ended")).why === "removed" && (await c3.closed) === 4003, "removed, without the key either");

  // ── locked
  a.send("rules", { locked: true });
  await b.until("rules");
  const d = await P.open(base, "/ws", { "x-jam-code": a.jam });
  d.send("hello", { v: 1, name: "D", dev: hex() });
  ok((await d.until("ended")).why === "locked" && (await d.closed) === 4012, "locked: nobody new");

  // ── reconnect and resume (even when locked), a stolen key
  b.close();
  await a.until((m) => m.t === "people" && m.list.length === 1);
  const b2 = await P.open(base, "/ws", { "x-jam-code": a.jam });
  b2.dev = b.dev;
  const w2 = await b2.hello("Ben", { resume: { id: b.me, key: b.key } });
  ok(w2.you === b.me && w2.people.map((p) => p.name).join() === "Ana,Ben", "back as the same person");
  const thief = await P.open(base, "/ws", { "x-jam-code": a.jam });
  thief.send("hello", { v: 1, name: "T", dev: hex(), resume: { id: a.me, key: "0".repeat(32) } });
  ok((await thief.until("ended")).why === "locked", "a wrong key gives nothing");
  a.send("rules", { locked: false, control: "all" });
  await b2.until("rules");
  const proto = await P.open(base, "/ws", { "x-jam-code": a.jam });
  const wp = await proto.hello("Pr", { resume: { id: "__proto__", key: "x" } });
  ok(/^p[0-9a-z]+$/.test(wp.you), "a resume with a strange id is a new person");
  proto.send("bye");
  await proto.closed;
  // the same person connects while the old connection still looks open
  const b3 = await P.open(base, "/ws", { "x-jam-code": a.jam });
  b3.dev = b.dev;
  await b3.hello("Ben", { resume: { id: b.me, key: b.key } });
  ok((await b2.closed) === 4000 && b3.welcome.people.length === 2, "the old connection is replaced");

  // ── the role is given
  a.send("host", { id: b3.me });
  ok((await b3.until((m) => m.t === "people" && m.host === b3.me)).host === b3.me, "the host gives the role");
  a.all = [];
  b3.send("bye");
  ok((await a.until((m) => m.t === "people" && m.host === a.me)).list.length === 1, "the host leaves: the next person leads at once");

  // ── bad input: nothing breaks
  const e = await join(base, a.jam, "E");
  for (const bad of ["", "{", "null", "[]", "3", '"x"', "{}", '{"t":5}', '{"t":"nope"}', '{"t":"__proto__"}', '{"t":"constructor"}', '{"t":"add"}', '{"t":"add","items":[]}', '{"t":"add","items":{"length":3}}', '{"t":"seek","pos":"1"}', '{"t":"ping","c":"x"}', '{"t":"ready","id":{}}', '{"t":"ready","id":"nothing"}', '{"t":"hello","v":1}', "[".repeat(5000)]) e.raw(bad);
  e.send("add", { items: Array.from({ length: 101 }, (_, i) => song(i)) });
  await sleep(300);
  e.send("ping", { c: 1 });
  ok((await e.until("pong")).c === 1 && e.all.length < 10, "bad messages are refused and forgotten");
  e.ws.send(new Uint8Array([1, 2, 3]));
  ok((await e.closed) === 1003, "binary refused");
  const f = await join(base, a.jam, "F");
  f.raw('{"t":"name","name":"' + "x".repeat(70_000) + '"}');
  ok((await f.closed) === 1009, "a message too big");
  const g = await P.open(base, "/ws", { "x-jam-code": a.jam });
  g.send("add", { items: [song(1)] });
  ok((await g.until("err")).why === "hello", "nothing before hello");
  g.send("hello", { v: 99, name: "G", dev: hex() });
  ok((await g.until("ended")).why === "version" && (await g.closed) === 4009, "another protocol version");
  const g2 = await P.open(base, "/ws", { "x-jam-code": a.jam });
  g2.send("hello", { v: 1, name: "G", dev: "short" });
  ok((await g2.until("err")).why === "bad", "hello without a device");
  g2.close();

  // ── limits
  const fl = await join(base, a.jam, "Flood");
  for (let i = 0; i < 300; i++) fl.send("ping", { c: i });
  ok((await fl.closed) === 4008, "flooding closes the connection");
  ok(fl.all.filter((m) => m.t === "pong").length <= 60 && fl.all.filter((m) => m.t === "err").length <= 5, "and is not answered", fl.all.length);
  const h = await join(base, a.jam, "H");
  a.send("clear");
  await h.until((m) => m.op === "set" && m.items.length === 0);
  await sleep(6000);
  h.send("add", { items: Array.from({ length: 100 }, (_, i) => song(i)) });
  h.send("add", { items: Array.from({ length: 90 }, (_, i) => song(i)) });
  h.send("add", { items: Array.from({ length: 30 }, (_, i) => song(i)) });
  ok((await h.until("err")).why === "full", "the queue stops at 200");
  h.send("sync");
  const full = await h.until("sync");
  ok(full.queue.length === 200 && full.qv >= 3, "200 songs", full.queue.length);
  h.send("go", { id: full.queue[150].id });
  await h.play((m) => m.cur === full.queue[150].id);
  h.send("add", { items: [song(77, { title: "Fresh" })], at: "next" });
  await h.until((m) => m.op === "add");
  h.send("sync");
  const trimmed = await h.until((m) => m.t === "sync" || m.t === "err");
  ok(trimmed.queue?.length === 200 && trimmed.queue[150].title === "Fresh" && trimmed.queue[149].id === trimmed.play.cur, "songs already played make room", trimmed.t);
  const net = ip();
  let opened = 0;
  for (let i = 0; i < 9; i++) if ((await P.open(base, "/new", { "x-test-ip": net })).up) opened++;
  ok(opened === 6, "6 Jams a minute from one address", opened);
  const net2 = ip();
  let tries = 0;
  for (let i = 0; i < 50; i++) if ((await fetch(base + "/j/abcdefgh2345", { headers: { "x-test-ip": net2 } })).status === 404) tries++;
  ok(tries === 50, "pages under the limit", tries);
  const net3 = ip();
  const seen = {};
  for (let i = 0; i < 45; i++) {
    const st = await status(base + "/ws", { "x-test-ip": net3, "x-jam-code": "abcdefgh2345" });
    seen[st] = (seen[st] || 0) + 1;
  }
  ok(seen[404] === 40 && seen[429] === 5, "40 codes tried a minute from one address, then refused", seen);

  // ── the end by the host
  a.send("end");
  ok((await h.until("ended")).why === "host" && (await h.closed) === 4001, "the host ends the Jam");
  await sleep(200);
  ok((await fetch(`${base}/j/${a.jam}`)).status === 404 && !(await P.open(base, "/ws", { "x-jam-code": a.jam })).up, "nothing left after the end");

  // ── 20 people
  const host = await create(base, "Host");
  const crowd = [host];
  for (let i = 1; i < 20; i++) crowd.push(await join(base, host.jam, "P" + i));
  ok(crowd.every((p) => p.up) && crowd[19].welcome.people.length === 20, "20 people");
  const extra = await P.open(base, "/ws", { "x-jam-code": host.jam });
  extra.send("hello", { v: 1, name: "21", dev: hex() });
  ok((await extra.until("ended")).why === "full" && (await extra.closed) === 4004, "not 21");
  host.send("add", { items: [song(1), song(2)] });
  const cq = await crowd[19].until("queue");
  for (const p of crowd.slice(0, 15)) p.send("ready", { id: cq.items[0].id });
  const c0 = Date.now();
  const starts = await Promise.all(crowd.map((p) => p.play((m) => m.phase === "playing", 5000)));
  ok(new Set(starts.map((s) => s.at)).size === 1 && Date.now() - c0 >= 300, "15 of 20 ready: the same start for all 20", Date.now() - c0);
  crowd[5].close(); // one leaves, the 21st gets the place
  await host.until((m) => m.t === "people" && m.list.length === 19);
  const again = await join(base, host.jam, "21");
  ok(again.up && again.welcome.people.length === 20, "a place freed is a place to take");
  const back = await P.open(base, "/ws", { "x-jam-code": host.jam });
  back.send("hello", { v: 1, name: "P5", dev: crowd[5].dev, resume: { id: crowd[5].me, key: crowd[5].key } });
  ok((await back.until((m) => m.t === "welcome" || m.t === "ended")).t === "welcome", "someone coming back is not locked out by the limit of 20");
  host.send("end");
  await Promise.all(crowd.filter((_, i) => i !== 5).map((p) => p.closed));
  for (const p of [back, again]) await p.closed;

  // ───────────────────────── short times ─────────────────────────
  const b0 = B.base;
  // nobody says hello
  const mute = await P.open(b0, "/new");
  ok((await mute.closed) === 4010, "no hello: closed");
  // host lost: the role waits, then moves
  const h1 = await create(b0, "H1");
  const g1 = await join(b0, h1.jam, "G1");
  const g3 = await join(b0, h1.jam, "G2");
  h1.close();
  const ho1 = await g1.until((m) => m.t === "people" && m.list.length === 2);
  ok(ho1.host === h1.me, "a host who lost the connection keeps the role a moment");
  const l0 = Date.now();
  const ho2 = await g3.until((m) => m.t === "people" && m.host === g1.me, 3000);
  ok(ho2.host === g1.me && Date.now() - l0 > 500, "then the next person leads");
  const h1b = await P.open(b0, "/ws", { "x-jam-code": h1.jam });
  h1b.dev = h1.dev;
  ok((await h1b.hello("H1", { resume: { id: h1.me, key: h1.key } })).host === g1.me, "the old host comes back as a guest");
  // host back in time
  g1.close();
  await g3.until((m) => m.t === "people" && m.list.length === 2 && m.host === g1.me);
  const g1b = await P.open(b0, "/ws", { "x-jam-code": h1.jam });
  g1b.dev = g1.dev;
  ok((await g1b.hello("G1", { resume: { id: g1.me, key: g1.key } })).host === g1.me, "a host back in time is still the host");
  await sleep(1300);
  g1b.send("sync");
  ok((await g1b.until("sync")).host === g1.me, "and stays so");
  // the hard end
  const end = await g3.until("ended", 8000);
  ok(end.why === "time" && (await g3.closed) === 4001 && (await fetch(`${b0}/j/${h1.jam}`)).status === 404, "the hard end");

  // empty: kept a moment, then over
  const k = await create(b0, "K");
  k.send("add", { items: [song(1)] });
  await k.until("queue");
  k.close();
  await sleep(600);
  const k2 = await P.open(b0, "/ws", { "x-jam-code": k.jam });
  k2.dev = k.dev;
  const kw = await k2.hello("K", { resume: { id: k.me, key: k.key } });
  ok(kw.you === k.me && kw.queue.length === 1 && kw.host === k.me, "alone and cut: back in the same Jam");
  k2.close();
  await sleep(2300);
  ok(!(await P.open(b0, "/ws", { "x-jam-code": k.jam })).up && (await fetch(`${b0}/j/${k.jam}`)).status === 404, "empty too long: over");
  // the last person says goodbye, someone new comes
  const m1 = await create(b0, "M");
  m1.send("bye");
  await m1.closed;
  const m2 = await join(b0, m1.jam, "N");
  ok(m2.welcome.host === m2.me, "a newcomer leads a Jam left empty");

  // a song without end from anyone: the server's clock
  m2.send("add", { items: [song(1, { dur: 1 }), song(2, { dur: 0 })] });
  const mq = await m2.until("queue");
  m2.send("ready", { id: mq.items[0].id });
  await m2.play((m) => m.phase === "playing");
  const m0 = Date.now();
  await m2.play((m) => m.cur === mq.items[1].id, 5000);
  ok(Date.now() - m0 > 1500 && Date.now() - m0 < 3200, "a one second song ends by the clock", Date.now() - m0);
  m2.send("ready", { id: mq.items[1].id });
  await m2.play((m) => m.phase === "playing");
  m2.send("ended", { id: mq.items[1].id });
  ok((await m2.play(() => true)).phase === "stopped", "a song of unknown length ends by the host's word");

  // loading never ends: nobody is ready
  const n = await create(b0, "Nobody");
  n.send("add", { items: [song(1)] });
  await n.play((m) => m.phase === "loading");
  ok((await n.play((m) => m.phase !== "loading", 4000)).phase === "paused", "nobody could load it: paused, not stuck");
  // one slow person alone does not block the one who is ready
  const n2 = await join(b0, n.jam, "Slow");
  n.send("play");
  const ln = await n.play((m) => m.phase === "loading");
  n.send("ready", { id: ln.cur });
  ok((await n.play((m) => m.phase === "playing", 3000)).phase === "playing", "1 of 2 ready: starts after the timeout");
  n2.close();

  // ── asleep for a while, then used again
  const zc = await P.open(base, "/ws", { "x-jam-code": z.jam });
  const zw = await zc.hello("Yan");
  ok(Date.now() - zt > 15_000 && zw.queue.length === 2 && zw.play.phase === "paused" && zw.host === z.me && zw.people.map((p) => p.name).join() === "Zoe,Yan", "a Jam that slept remembers everything", Date.now() - zt);
  z.send("sync");
  ok((await z.until("sync")).people.length === 2, "and its sockets still work");

  // ── the server restarts (an update): everybody comes back
  const before = A.log();
  const state = A.stop(true);
  await Promise.all([z.closed, zc.closed]);
  A = await start(PORT, VARS, state);
  const zb = await P.open(base, "/ws", { "x-jam-code": z.jam });
  const zz = zb.up ? await zb.hello("Zoe", { resume: { id: z.me, key: z.key } }) : null;
  ok(zz && zz.you === z.me && zz.host === z.me && zz.queue.length === 2 && zz.play.phase === "paused", "after a restart of the server, back in the same Jam", zz);
  if (zb.up) {
    zb.send("end");
    await zb.closed;
  }
  const logs = before + A.log() + B.log();
  return { logs, codes: [a.jam, host.jam, h1.jam, k.jam, m1.jam, n.jam] };
}

try {
  const { logs, codes } = await tests();
  const leaked = codes.filter((c) => logs.includes(c)).length;
  ok(leaked === 0, "no code in the Worker's output", leaked);
  if (/error/i.test(logs)) console.log("Worker output:\n" + logs.slice(-2000));
} catch (e) {
  fail++;
  console.log("FAIL", e.stack);
  console.log(A.log().slice(-1500), B.log().slice(-1500));
} finally {
  A.stop();
  B.stop();
}
console.log(`${pass}/${pass + fail}`);
process.exit(fail ? 1 : 0);
