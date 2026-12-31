// After a deploy: a Jam of two people for a few seconds, then ended.  node test/live.mjs https://…
const base = (process.argv[2] || "http://127.0.0.1:8795").replace(/\/$/, "");
let bad = 0;
const ok = (c, name) => {
  if (!c) bad++;
  console.log(c ? "ok  " : "FAIL", name);
};
function open(path, headers, protocols) {
  return new Promise((res) => {
    const ws = new WebSocket(base.replace("http", "ws") + path, { headers, protocols });
    const p = { ws, got: [], wait: null };
    ws.onmessage = (e) => (p.got.push(JSON.parse(e.data)), p.wait?.());
    p.until = async (f, ms = 8000) => {
      const end = Date.now() + ms;
      for (;;) {
        const i = p.got.findIndex(f);
        if (i >= 0) return p.got.splice(0, i + 1).pop();
        if (Date.now() > end) throw new Error("timeout " + f);
        await new Promise((r) => ((p.wait = r), setTimeout(r, 200)));
      }
    };
    p.send = (t, o = {}) => ws.send(JSON.stringify({ t, ...o }));
    p.closed = new Promise((r) => (ws.onclose = (e) => r(e.code)));
    ws.onopen = () => res(p);
    ws.onerror = () => res(null);
  });
}
const dev = () => crypto.randomUUID().replaceAll("-", "");
ok((await (await fetch(base + "/health")).text()) === "ok", "health");
ok((await fetch(base + "/og.png")).headers.get("content-type") === "image/png", "picture");
const a = await open("/new");
ok(a, "a Jam starts");
a.send("hello", { v: 1, name: "A", dev: dev() });
const w = await a.until((m) => m.t === "welcome");
const page = await fetch(`${base}/j/${w.code}`);
ok(page.status === 200 && (await page.text()).includes("plume-music://jam/"), "invite page");
const b = await open("/ws", { "x-jam-code": w.code });
b.send("hello", { v: 1, name: "B", dev: dev() });
ok((await b.until((m) => m.t === "welcome")).people.length === 2, "a friend joins");
const site = { Origin: "https://plumeweb.netlify.app" };
const c = await open("/ws", site, ["plume-jam-v1", "code." + w.code]);
ok(c?.ws.protocol === "plume-jam-v1", "the web player of the site comes in");
c.send("hello", { v: 1, name: "C", dev: dev() });
ok((await c.until((m) => m.t === "welcome")).people.length === 3, "and is with the others");
c.send("bye");
ok(!(await open("/ws", { Origin: "https://example.org" }, ["plume-jam-v1", "code." + w.code])), "another site does not");
a.send("add", { items: [{ title: "Test", artist: "Test", dur: 5, yt: "abcdefghijk" }] });
const q = await b.until((m) => m.t === "queue");
for (const p of [a, b]) p.send("ready", { id: q.items[0].id });
ok((await b.until((m) => m.t === "play" && m.phase === "playing")).at > 0, "a song starts for both");
const t = Date.now();
a.send("ping", { c: 1 });
const pong = await a.until((m) => m.t === "pong");
console.log(`     round trip ${Date.now() - t} ms, server clock ${Math.round(pong.s - Date.now())} ms from this PC's`);
a.send("end");
ok((await b.closed) === 4001, "the end");
ok((await fetch(`${base}/j/${w.code}`)).status === 404, "nothing left");
setTimeout(() => process.exit(bad ? 1 : 0), 100);
