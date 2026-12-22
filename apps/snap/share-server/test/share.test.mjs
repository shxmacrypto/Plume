// The whole server on this PC (Miniflare): uploads, reading, 7 days, limits, abuse, reports, the owner, Discord.
//   node test/share.test.mjs        about three minutes, nothing goes to Cloudflare
import { execFile } from "node:child_process";
import { readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import http from "node:http";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { ADMIN, here, start } from "./dev.mjs";
import { bot } from "./discordbot.mjs";
import { chargeFor } from "../src/limits.js";

let good = 0;
let bad = 0;
const ok = (c, name, more = "") => {
  c ? good++ : bad++;
  if (!c) console.log("FAIL", name, more);
  else if (process.env.VERBOSE) console.log("ok  ", name);
};
const part = (name) => console.log(`-- ${name}`);
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const DAY = 86_400_000;
const media = (f) => readFileSync(join(here, "test/media", f));
const PNG = media("photo.png");
const MP4 = media("clip.mp4");
const JPG = media("poster.jpg");

/// One request on its own connection. `cut`: the connection is broken after so many bytes of the body.
let base;
function ask(method, path, { headers = {}, body, ip = "203.0.113.1", now, cut } = {}) {
  return new Promise((res, no) => {
    const h = { "x-test-ip": ip, ...headers };
    if (now) h["x-test-now"] = String(now);
    if (body !== undefined && !("content-length" in h) && !("transfer-encoding" in h)) h["content-length"] = body.length;
    const r = http.request(base + path, { method, headers: h, agent: false }, (a) => {
      const parts = [];
      a.on("data", (d) => parts.push(d));
      a.on("error", () => res({ status: a.statusCode, headers: a.headers, body: Buffer.concat(parts), cut: true }));
      a.on("end", () => {
        const b = Buffer.concat(parts);
        res({ status: a.statusCode, headers: a.headers, body: b, get json() { return JSON.parse(b); }, get text() { return b.toString(); } });
      });
    });
    r.on("error", (e) => (cut ? res({ status: 0 }) : no(e)));
    if (cut) {
      r.write(body.subarray(0, cut));
      setTimeout(() => r.destroy(), 300);
    } else r.end(body);
  });
}
const photo = { "content-type": "image/png", "x-plume-snap": "1", "x-size": "1600x1000" };
const film = { "content-type": "video/mp4", "x-plume-snap": "1", "x-size": "1920x1080", "x-duration": "6" };
const up = (body, headers, more = {}) => ask("POST", "/api/upload", { body, headers, ...more });
const owner = async (what, id) => (await ask("POST", "/api/owner", { body: Buffer.from(JSON.stringify({ do: what, id })), headers: { authorization: `Bearer ${ADMIN}` } })).json;
const key = (t) => ({ authorization: `Bearer ${t}` });
const why = (r, status, error) => r.status === status && r.json.error === error;

/// The SQLite files of the shared files on the disk: how many rows of bytes are in each.
function disk(dir) {
  const d = join(dir, "do", "plume-snap-SnapFile");
  let rows = 0;
  let bytes = 0;
  for (const f of readdirSync(d).filter((f) => f.endsWith(".sqlite") && f !== "metadata.sqlite")) {
    const db = new DatabaseSync(join(d, f), { readOnly: true });
    if (db.prepare("SELECT 1 FROM sqlite_master WHERE name = 'part'").get()) {
      const r = db.prepare("SELECT COUNT(*) AS n, SUM(LENGTH(data)) AS b FROM part").get();
      rows += r.n;
      bytes += Number(r.b || 0);
    }
    db.close();
  }
  return { rows, bytes };
}

// ---------------------------------------------------------------- everyday use, without the limits per minute
let s = await start({ rates: false });
base = s.base;
try {
  part("a photo");
  let r = await up(PNG, photo);
  ok(r.status === 201, "upload", r.body);
  const p = r.json;
  ok(/^[2-9a-hjkmnp-z]{26}$/.test(p.id) && p.url === `${base}/${p.id}` && /^[0-9a-f]{64}$/.test(p.delete), "id, url, delete");
  ok(Object.keys(p).sort().join() === "delete,expires,id,url", "exactly the fields of the contract");
  ok(Math.abs(p.expires - (Date.now() / 1000 + 7 * 86400)) < 5, "expires in 7 days, in seconds");
  r = await ask("GET", `/${p.id}.png`);
  ok(r.status === 200 && r.body.equals(PNG), "the same bytes come back");
  ok(r.headers["content-type"] === "image/png" && r.headers["content-length"] === String(PNG.length) && r.headers["accept-ranges"] === "bytes", "type and length");
  ok(r.headers["x-content-type-options"] === "nosniff" && /sandbox allow-same-origin$/.test(r.headers["content-security-policy"]) && !/script-src/.test(r.headers["content-security-policy"]) && /noindex/.test(r.headers["x-robots-tag"]), "safe headers");
  ok(!r.headers["set-cookie"] && !/attachment/.test(r.headers["content-disposition"] || ""), "no cookie, not a download");
  const etag = r.headers.etag;
  ok((await ask("GET", `/${p.id}.png`, { headers: { "if-none-match": etag } })).status === 304, "304 with its tag");
  r = await ask("HEAD", `/${p.id}.png`);
  ok(r.status === 200 && r.body.length === 0 && r.headers["content-length"] === String(PNG.length), "HEAD");
  ok(why(await ask("GET", `/${p.id}.jpg`), 404, "gone") && why(await ask("GET", `/${p.id}.mp4`), 404, "gone") && why(await ask("GET", `/${p.id}.poster.jpg`), 404, "gone"), "only its own ending");
  r = await ask("GET", `/${p.id}`);
  ok(r.status === 200 && r.headers["cache-control"] === "no-store" && /script-src 'self'/.test(r.headers["content-security-policy"]) && !/unsafe/.test(r.headers["content-security-policy"]) && !r.headers["set-cookie"], "the page");
  ok(/7\u00a0days left/.test(r.text) && /1600 × 1000/.test(r.text), "days left and size", r.text);
  ok(!/https?:\/\/(?!127\.0\.0\.1|github\.com\/shxmacrypto)/.test(r.text), "the page calls nobody else");
  ok(/lang="fr"/.test((await ask("GET", `/${p.id}`, { headers: { "accept-language": "fr-CA" } })).text), "in French");
  for (const [f, type] of [["photo.jpg", "image/jpeg"], ["photo.webp", "image/webp"], ["photo.gif", "image/gif"]]) {
    const b = media(f);
    r = await up(b, { ...photo, "content-type": type, "x-size": "160x120" });
    const got = await ask("GET", `/${r.json.id}.${f.split(".")[1]}`);
    ok(r.status === 201 && got.body.equals(b) && got.headers["content-type"] === type, type);
  }

  part("a video, its poster, ranges");
  r = await up(MP4, film);
  ok(r.status === 201, "upload", r.body);
  const v = r.json;
  ok(why(await ask("PUT", `/api/${v.id}/poster`, { body: JPG }), 401, "auth"), "poster without a token");
  ok(why(await ask("PUT", `/api/${v.id}/poster`, { body: JPG, headers: key("0".repeat(64)) }), 401, "auth"), "poster with a wrong token");
  ok(why(await ask("PUT", `/api/${v.id}/poster`, { body: PNG, headers: key(v.delete) }), 415, "type"), "a poster which is not a JPEG");
  ok(why(await ask("PUT", `/api/${v.id}/poster`, { body: Buffer.concat([JPG, Buffer.alloc(1_048_576)]), headers: key(v.delete) }), 413, "too_big"), "a poster over 1 MB");
  ok((await ask("PUT", `/api/${v.id}/poster`, { body: JPG, headers: { ...key(v.delete), "content-type": "image/jpeg" } })).status === 204, "the poster (after two refused ones)");
  ok(why(await ask("PUT", `/api/${v.id}/poster`, { body: JPG, headers: key(v.delete) }), 400, "bad"), "only once");
  ok(why(await ask("PUT", `/api/${p.id}/poster`, { body: JPG, headers: key(p.delete) }), 400, "bad"), "not for a photo");
  r = await ask("GET", `/${v.id}.poster.jpg`);
  ok(r.body.equals(JPG) && r.headers["content-type"] === "image/jpeg", "the poster comes back");
  const n = MP4.length;
  for (const [range, a, b] of [["bytes=0-99", 0, 99], ["bytes=100-", 100, n - 1], ["bytes=-7", n - 7, n - 1], [`bytes=${n - 1}-${n + 50}`, n - 1, n - 1]]) {
    r = await ask("GET", `/${v.id}.mp4`, { headers: { range } });
    ok(r.status === 206 && r.headers["content-range"] === `bytes ${a}-${b}/${n}` && r.headers["content-length"] === String(b - a + 1) && r.body.equals(MP4.subarray(a, b + 1)), range, r.headers["content-range"]);
  }
  r = await ask("GET", `/${v.id}.mp4`, { headers: { range: `bytes=${n}-` } });
  ok(r.status === 416 && r.headers["content-range"] === `bytes */${n}`, "416 past the end");
  ok((await ask("GET", `/${v.id}.mp4`, { headers: { range: "bytes=0-1,5-6" } })).status === 200, "several ranges: everything");
  r = await ask("GET", `/${v.id}.mp4`);
  ok(r.status === 200 && r.body.equals(MP4) && r.headers["content-type"] === "video/mp4", "whole");
  const vtag = r.headers.etag;
  ok((await ask("GET", `/${v.id}.mp4`, { headers: { range: "bytes=0-9", "if-range": vtag } })).status === 206 && (await ask("GET", `/${v.id}.mp4`, { headers: { range: "bytes=0-9", "if-range": '"other"' } })).status === 200, "If-Range");

  part("as Discord reads it");
  await bot(base, v.id, { ok, video: true, file: MP4, image: JPG });
  await bot(base, p.id, { ok, video: false, file: PNG });

  part("a file of several rows, ranges across them, several answers");
  const big = Buffer.alloc(20_000_000);
  for (let i = 0; i < big.length; i += 4) big.writeUInt32LE((i * 2654435761) >>> 0, i);
  MP4.copy(big, 0, 0, 32);
  r = await up(big, film);
  ok(r.status === 201, "20 MB", r.body);
  const b20 = r.json;
  r = await ask("GET", `/${b20.id}.mp4`);
  ok(r.body.equals(big), "whole");
  r = await ask("GET", `/${b20.id}.mp4`, { headers: { range: "bytes=1048570-3145740" } });
  ok(r.status === 206 && r.body.equals(big.subarray(1048570, 3145741)), "across three rows");
  let at = 0;
  let answers = 0;
  const back = [];
  while (at < big.length && answers < 10) {
    r = await ask("GET", `/${b20.id}.mp4`, { headers: { range: `bytes=${at}-` } });
    back.push(r.body);
    at += r.body.length;
    answers++;
  }
  ok(answers === 3 && Buffer.concat(back).equals(big), "8 MB at most per range answer, and they join up", answers);

  part("what is refused");
  const wrong = async (body, headers, status, error, name) => {
    const a = await up(body, headers);
    ok(why(a, status, error), name, `${a.status} ${a.body}`);
  };
  const html = Buffer.from("<!doctype html><script>alert(1)</script>".padEnd(200));
  await wrong(html, { ...photo, "content-type": "text/html" }, 415, "type", "HTML");
  await wrong(Buffer.from("<svg xmlns='http://www.w3.org/2000/svg'/>".padEnd(99)), { ...photo, "content-type": "image/svg+xml" }, 415, "type", "SVG");
  await wrong(html, photo, 415, "type", "HTML that says PNG");
  await wrong(PNG, { ...photo, "content-type": "image/jpeg" }, 415, "type", "a PNG that says JPEG");
  await wrong(PNG, { ...film }, 415, "type", "a PNG that says MP4");
  await wrong(MP4, { ...photo }, 415, "type", "an MP4 that says PNG");
  await wrong(PNG, { ...photo, "x-plume-snap": "0" }, 403, "bad", "without X-Plume-Snap");
  await wrong(PNG, { ...photo, origin: "https://evil.example" }, 403, "bad", "from a web page");
  await wrong(PNG, { ...photo, "x-size": "big" }, 400, "bad", "without a size");
  await wrong(MP4, { ...film, "x-duration": "-1" }, 400, "bad", "a video without a length");
  await wrong(Buffer.alloc(0), photo, 400, "bad", "empty");
  await wrong(PNG, { ...photo, "transfer-encoding": "chunked" }, 411, "bad", "without its length");
  await wrong(Buffer.concat([PNG, Buffer.alloc(10_000_001 - PNG.length)]), photo, 413, "too_big", "a photo of 10 MB and a byte");
  ok((await ask("GET", "/api/upload")).status === 405 && (await ask("POST", `/${p.id}`)).status === 405, "wrong methods");
  for (const path of ["/", "/nothing", "/../x", `/${"a".repeat(26)}`, `/${"a".repeat(26)}.png`, `/${p.id}/`, `/${p.id}.svg`, `/${p.id}.html`, "/api/", "/api/list", `/api/${p.id}/x/y`]) {
    const a = await ask("GET", path);
    ok(path === "/" ? a.status === 302 : a.status === 404 || a.status === 405, `nothing at ${path}`, a.status);
  }
  const before = await owner("status");
  ok(before.files === 6, "refused uploads leave no file", before.files);

  part("an upload cut on the way");
  await up(big, film, { cut: 3_000_000 });
  await wait(1500);
  let st = await owner("status");
  ok(st.files === 6 && st.stored[0] === before.stored[0], "leaves nothing", JSON.stringify(st));
  ok(disk(s.dir).bytes === PNG.length + MP4.length + JPG.length + big.length + ["jpg", "webp", "gif"].reduce((a, e) => a + media(`photo.${e}`).length, 0), "nothing on the disk either");

  part("together");
  const many = await Promise.all(Array.from({ length: 12 }, (_, i) => up(i % 2 ? PNG : MP4, i % 2 ? photo : film, { ip: `198.51.100.${i}` })));
  ok(many.every((a) => a.status === 201) && new Set(many.map((a) => a.json.id)).size === 12, "12 uploads at once");
  const all = await Promise.all(many.map((a, i) => ask("GET", `/${a.json.id}.${i % 2 ? "png" : "mp4"}`)));
  ok(all.every((a, i) => a.body.equals(i % 2 ? PNG : MP4)), "each keeps its own bytes");
  const posters = await Promise.all([1, 2, 3].map(() => ask("PUT", `/api/${many[0].json.id}/poster`, { body: JPG, headers: key(many[0].json.delete) })));
  ok(posters.filter((a) => a.status === 204).length === 1, "three posters at once: one is taken", posters.map((a) => a.status).join());

  part("taking it away");
  ok(why(await ask("DELETE", `/api/${p.id}`), 401, "auth") && why(await ask("DELETE", `/api/${p.id}`, { headers: key(v.delete) }), 401, "auth") && why(await ask("DELETE", `/api/${p.id}`, { headers: key("x") }), 401, "auth"), "not without its own token");
  const was = disk(s.dir);
  ok((await ask("DELETE", `/api/${b20.id}`, { headers: key(b20.delete) })).status === 204, "with it");
  ok(why(await ask("GET", `/${b20.id}.mp4`), 404, "gone") && (await ask("GET", `/${b20.id}`)).status === 404, "gone at once");
  ok(why(await ask("DELETE", `/api/${b20.id}`, { headers: key(b20.delete) }), 404, "gone"), "a second time");
  const after = disk(s.dir);
  ok(was.bytes - after.bytes === big.length, "its bytes left the disk", was.bytes - after.bytes);
  const sizes = readdirSync(join(s.dir, "do", "plume-snap-SnapFile")).filter((f) => f.endsWith(".sqlite")).map((f) => statSync(join(s.dir, "do", "plume-snap-SnapFile", f)).size);
  ok(Math.max(...sizes) < 5_000_000, "and the database file shrank", Math.max(...sizes));

  part("7 days");
  const made = Date.UTC(2027, 0, 1, 10);
  const t = (await up(MP4, film, { now: made })).json;
  await ask("PUT", `/api/${t.id}/poster`, { body: JPG, headers: key(t.delete), now: made });
  const end = t.expires * 1000;
  ok(end === made + 7 * DAY, "exactly 7 days");
  r = await ask("GET", `/${t.id}.mp4`, { now: end - 1000 });
  ok(r.status === 200 && r.headers["cache-control"].startsWith("public, max-age=1,"), "one second before: there, and kept by no cache after the end", r.headers["cache-control"]);
  ok(/1\u00a0minute left/.test((await ask("GET", `/${t.id}`, { now: end - 1000 })).text), "the page says so");
  for (const path of [".mp4", ".poster.jpg", ""]) ok((await ask("GET", `/${t.id}${path}`, { now: end })).status === 410, `at the end: ${path || "page"} is over`);
  r = await ask("GET", `/${t.id}`, { now: end });
  ok(!/og:/.test(r.text) && /This link no longer works/.test(r.text) && !r.text.includes(t.id), "the page of the end has no preview");
  ok((await ask("GET", `/${t.id}.mp4`, { now: end, headers: { "if-none-match": `"${t.id}"` } })).status === 410 && (await ask("DELETE", `/api/${t.id}`, { headers: key(t.delete), now: end })).status === 410, "not even for its own tag or token");
  const worker = await s.mf.getWorker();
  await worker.scheduled({ scheduledTime: new Date(end - 1000), cron: "17 * * * *" });
  ok((await ask("GET", `/${t.id}.mp4`, { now: end - 1000 })).body.equals(MP4), "a sweep one second before the end does not touch it");
  await worker.scheduled({ scheduledTime: new Date(end), cron: "17 * * * *" });
  ok(why(await ask("GET", `/${t.id}.mp4`, { now: end }), 404, "gone"), "the sweep removed it");
  // (everything else on this server was made before: the same sweep took it)
  st = await owner("status");
  const left = disk(s.dir);
  ok(st.files === 0 && st.stored[0] === 0 && left.rows === 0, "nothing is left anywhere", JSON.stringify([st.files, st.stored, left]));

  part("what is written");
  const db = new DatabaseSync(join(s.dir, "do", "plume-snap-SnapLedger", readdirSync(join(s.dir, "do", "plume-snap-SnapLedger")).find((f) => f.endsWith(".sqlite") && f !== "metadata.sqlite")), { readOnly: true });
  const dump = JSON.stringify(db.prepare("SELECT name, sql FROM sqlite_master").all()) + JSON.stringify(db.prepare("SELECT * FROM book").all());
  db.close();
  ok(!/203\.0\.113|198\.51/.test(dump), "no address in the ledger");
} finally {
  await s.stop();
}

// ---------------------------------------------------------------- reports, the owner, the switch
const heard = [];
const hook = http.createServer((q, a) => {
  let b = "";
  q.on("data", (d) => (b += d));
  q.on("end", () => (heard.push(b), a.end("{}")));
});
await new Promise((r) => hook.listen(0, "127.0.0.1", r));
s = await start({ rates: false, vars: { ALERT_WEBHOOK: `http://127.0.0.1:${hook.address().port}/` } });
base = s.base;
try {
  part("reports");
  const p = (await up(PNG, photo)).json;
  const report = (ip, headers = { origin: base }) => ask("POST", `/api/${p.id}/report`, { ip, headers });
  ok(why(await report("192.0.2.1", {}), 403, "bad") && why(await report("192.0.2.1", { origin: "https://evil.example" }), 403, "bad"), "not from another site");
  for (let i = 0; i < 5; i++) await report("192.0.2.1");
  for (let i = 0; i < 5; i++) await report(`2001:db8:1:1::${i}`);
  ok((await ask("GET", `/${p.id}.png`)).status === 200, "one person (or one home) counts once");
  ok((await owner("reports")).reports[0].count === 2, "two so far");
  ok((await report("192.0.2.3")).status === 204, "a third address");
  ok((await ask("GET", `/${p.id}.png`)).status === 410 && (await ask("GET", `/${p.id}`)).status === 410, "hides it at once");
  await wait(300);
  ok(heard.length === 2 && heard.every((h) => !h.includes(p.id) && !h.includes("192.0.2")), "the owner is told twice, without the link", heard.join());
  let l = (await owner("reports")).reports;
  ok(l.length === 1 && l[0].id === p.id && l[0].hidden === 1 && l[0].count === 3, "the owner sees it");
  await owner("restore", p.id);
  ok((await ask("GET", `/${p.id}.png`)).status === 200, "restored");
  for (const ip of ["192.0.2.1", "192.0.2.2", "192.0.2.3", "192.0.2.4"]) await report(ip);
  ok((await ask("GET", `/${p.id}.png`)).status === 200, "reviewed: reports no longer hide it by themselves");
  await owner("hide", p.id);
  ok((await ask("GET", `/${p.id}.png`)).status === 410, "hidden by the owner");
  await owner("remove", p.id);
  ok((await owner("show", p.id)).error === "gone" && disk(s.dir).rows === 0, "removed by the owner, bytes included");
  ok(!(await owner("reports")).reports.length, "and its reports with it");

  part("the owner's tool");
  const place = join(s.dir, "owner.json");
  // (not spawnSync: Miniflare runs partly in this process)
  const tool = (...args) => new Promise((res) => execFile(process.execPath, [join(here, "tools/owner.mjs"), ...args], { env: { ...process.env, PLUME_SNAP_OWNER: place } }, (e, out, err) => res({ code: e ? e.code : 0, out: out + err })));
  ok((await tool("status")).code === 1, "nothing without a key");
  await tool("setup", base);
  const made = JSON.parse(readFileSync(place, "utf8"));
  await tool("setup", `${base}/x`);
  ok(/^[0-9a-f]{64}$/.test(made.key) && made.url === base && JSON.parse(readFileSync(place, "utf8")).key === made.key && (await tool("key")).out === made.key, "a key, made once");
  ok(/does not know this key/.test((await tool("status")).out), "a key the server does not have");
  writeFileSync(place, JSON.stringify({ url: base, key: ADMIN }));
  const o = (await up(PNG, photo)).json;
  ok(/Open, 1 file/.test((await tool("status")).out), "status");
  await ask("POST", `/api/${o.id}/report`, { ip: "192.0.2.8", headers: { origin: base } });
  ok((await tool("reports")).out.includes(`${o.id}\n`) && (await tool("show", o.url)).out.includes("image/png"), "reports, show");
  ok((await tool("remove", `${o.url}.png`)).out.includes("Removed") && /no such file/.test((await tool("remove", o.url)).out), "remove, by the link");
  ok(/CLOSED/.test((await tool("close")).out) && /^Open/.test((await tool("open")).out) && (await tool("remove", "nonsense")).code === 1, "close, open");

  part("the owner's key");
  const cmd = (h) => ask("POST", "/api/owner", { body: Buffer.from('{"do":"status"}'), headers: h });
  ok(why(await cmd({}), 401, "auth") && why(await cmd(key("cd".repeat(32))), 401, "auth"), "needed");
  ok((await ask("POST", "/api/owner", { body: Buffer.from('{"do":"list"}'), headers: key(ADMIN) })).status === 400, "unknown command");

  part("the switch");
  const q = (await up(PNG, photo)).json;
  await owner("close");
  ok((await ask("GET", "/api/status")).json.open === false, "status says closed");
  ok(why(await up(PNG, photo), 503, "closed") && why(await ask("GET", `/${q.id}.png`), 503, "closed"), "nothing in, nothing out");
  const a = await ask("GET", `/${q.id}`);
  ok(a.status === 503 && /closed for now/.test(a.text) && a.headers["retry-after"], "the page says so");
  ok((await ask("DELETE", `/api/${q.id}`, { headers: key(q.delete) })).status === 204, "taking away still works");
  await owner("open");
  const again = await ask("GET", "/api/status");
  ok(JSON.stringify(again.json) === '{"open":true,"max_photo":10000000,"max_video":50000000}', "open again", again.body);
} finally {
  await s.stop();
  hook.close();
}

s = await start({ rates: false, vars: { SNAP_CLOSED: "1", ADMIN_KEY: "" } });
base = s.base;
try {
  part("the switch of wrangler.toml, and no owner's key");
  ok((await ask("GET", "/api/status")).json.open === false && why(await up(PNG, photo), 503, "closed") && (await ask("GET", `/${"a".repeat(26)}`)).status === 503, "closed");
  ok((await ask("POST", "/api/owner", { body: Buffer.from('{"do":"status"}'), headers: key(ADMIN) })).status === 404, "without a key the command does not exist");
} finally {
  await s.stop();
}

// ---------------------------------------------------------------- its own alarm, slow people, budgets
s = await start({ rates: false, vars: { SNAP_LIFE_MS: 5000 } });
base = s.base;
try {
  part("the alarm of a file");
  const p = (await up(MP4, film)).json;
  ok(disk(s.dir).bytes === MP4.length, "there");
  await wait(7500);
  ok(disk(s.dir).rows === 0, "it emptied itself, without the sweep");
  const st = await owner("status");
  ok(st.files === 0 && st.stored[0] === 0 && (await ask("GET", `/${p.id}`)).status === 404, "and told the ledger", JSON.stringify(st));
} finally {
  await s.stop();
}

s = await start({ rates: false, vars: { SNAP_GRACE_MS: 1500, SNAP_UP_RATE: 125000 } });
base = s.base;
try {
  part("very slow people");
  // sends 100 bytes, says 100,000, then waits
  const t0 = Date.now();
  const a = await new Promise((res) => {
    const q = http.request(`${base}/api/upload`, { method: "POST", agent: false, headers: { ...photo, "x-test-ip": "192.0.2.9", "content-length": 100_000 } }, (r) => (r.resume(), r.on("end", () => res(r.statusCode))));
    q.on("error", () => res(0));
    q.write(PNG.subarray(0, 100));
  });
  ok(a === 400 && Date.now() - t0 < 8000, "an upload that stops is dropped", `${a} ${Date.now() - t0} ms`);
  const st = await owner("status");
  ok(st.files === 0 && st.stored[0] === 0, "and leaves nothing");
} finally {
  await s.stop();
}

const limited = async (vars, name, f) => {
  s = await start({ rates: false, vars });
  base = s.base;
  try {
    part(name);
    await f();
  } finally {
    await s.stop();
  }
};
const room = chargeFor(PNG.length);

await limited({ SNAP_STORED: room * 3 + 1000, SNAP_PHOTO: PNG.length }, "the budget of storage", async () => {
  // eight at once for three places: never one too many
  const a = await Promise.all(Array.from({ length: 8 }, () => up(PNG, photo)));
  const here3 = a.filter((x) => x.status === 201);
  ok(here3.length === 3 && a.filter((x) => why(x, 503, "full")).length === 5, "three come in, five are told it is full", a.map((x) => x.status).join());
  ok((await ask("GET", "/api/status")).json.open === false, "status says no");
  ok((await ask("GET", `/${here3[0].json.id}.png`)).status === 200, "reading goes on");
  await ask("DELETE", `/api/${here3[0].json.id}`, { headers: key(here3[0].json.delete) });
  ok((await up(PNG, photo)).status === 201, "a place that is free is used again");
});

await limited({ SNAP_INTAKE: PNG.length * 2 + 10 }, "the budget of new bytes in a day", async () => {
  const now = Date.UTC(2027, 0, 5, 23);
  ok((await up(PNG, photo, { now })).status === 201 && (await up(PNG, photo, { now })).status === 201 && why(await up(PNG, photo, { now }), 503, "full"), "two, then full");
  ok((await up(PNG, photo, { now: now + 2 * 3_600_000 })).status === 201, "open again the next day (UTC)");
});

await limited({ SNAP_WHO_INTAKE: PNG.length * 2 + 10 }, "one address cannot take it all", async () => {
  await up(PNG, photo);
  await up(PNG, photo);
  ok(why(await up(PNG, photo), 429, "rate") && (await up(PNG, photo, { ip: "192.0.2.77" })).status === 201, "refused, while others go on");
});

await limited({ SNAP_REQUESTS: 100 }, "the budget of requests", async () => {
  const p = (await up(PNG, photo)).json;
  let refusedAt = 0;
  let shutAt = 0;
  for (let i = 1; i <= 60 && !shutAt; i++) {
    if ((await ask("GET", `/${p.id}.png`)).status === 503) shutAt = i;
    if (!refusedAt && i % 3 === 0 && (await up(PNG, photo, { ip: `192.0.2.${i}` })).status === 503) refusedAt = i;
  }
  ok(refusedAt > 0 && shutAt > refusedAt, "new files are refused first, reading later", `${refusedAt} ${shutAt}`);
  const a = await ask("GET", `/${p.id}`);
  ok(a.status === 503 && /come back tomorrow/.test(a.text), "the page says to come back tomorrow");
  ok((await ask("DELETE", `/api/${p.id}`, { headers: key(p.delete) })).status === 204, "taking away still works");
  const st = await owner("status");
  ok(st.takes === "full" && st.requests[0] >= 100, "the owner sees it", JSON.stringify(st));
  const q = (await owner("status")).requests[0];
  await Promise.all(Array.from({ length: 40 }, (_, i) => ask("GET", i % 2 ? `/${p.id}` : `/${p.id}.png`, { ip: `192.0.2.${i}` })));
  const spent = (await owner("status")).requests[0] - q;
  ok(spent <= 5, "a crowd on such a day no longer costs requests to the objects", spent);
  ok((await ask("GET", "/api/status", { now: Date.now() + DAY })).json.open === true, "the next day it is open again");
});

await limited({ SNAP_WHO_REQUESTS: 20 }, "one address that asks too much", async () => {
  const p = (await up(PNG, photo)).json;
  let last;
  for (let i = 0; i < 20; i++) last = await ask("GET", `/${p.id}.png`);
  ok(why(last, 429, "rate"), "is told to wait");
  const q = (await owner("status")).requests[0];
  for (let i = 0; i < 10; i++) await ask("GET", `/${p.id}.png`);
  ok((await owner("status")).requests[0] - q <= 3, "and costs nothing more");
  ok((await ask("GET", `/${p.id}.png`, { ip: "192.0.2.99" })).status === 200, "the others go on");
});

await limited({ SNAP_SECONDS: 200 }, "the budget of time", async () => {
  // each read is promised 30 s and more until it is over: no more than 6 at the same moment
  const p = (await up(PNG, photo)).json;
  const a = await Promise.all(Array.from({ length: 30 }, () => ask("GET", `/${p.id}.png`)));
  ok(a.every((x) => x.status === 200 || why(x, 503, "full")) && a.some((x) => x.status === 200), "too many at once: the others wait", a.map((x) => x.status).join());
  ok((await ask("GET", `/${p.id}.png`)).status === 200, "the time that was not used is given back");
});

await limited({ SNAP_VIDEO: 1000, SNAP_PHOTO: 5000 }, "sizes lowered by the owner", async () => {
  const a = (await ask("GET", "/api/status")).json;
  ok(a.max_video === 1000 && a.max_photo === 5000 && why(await up(MP4, film), 413, "too_big"), "the app is told", JSON.stringify(a));
});

// ---------------------------------------------------------------- the limits per minute
s = await start();
base = s.base;
try {
  part("limits per minute and address");
  const ip = "192.0.2.50";
  const a = [];
  for (let i = 0; i < 12; i++) a.push(await up(PNG, photo, { ip }));
  ok(a.filter((x) => x.status === 201).length === 10 && why(a[11], 429, "rate") && a[11].headers["retry-after"] === "60", "10 uploads", a.map((x) => x.status).join());
  ok((await up(PNG, photo, { ip: "192.0.2.51" })).status === 201, "another address goes on");
  let n = 0;
  while (n < 80 && (await ask("GET", `/${a[0].json.id}`, { ip })).status === 200) n++;
  ok(n === 60, "60 pages", n);
  n = 0;
  while (n < 50 && (await ask("DELETE", `/api/${a[0].json.id}`, { ip, headers: key("0".repeat(64)) })).status === 401) n++;
  ok(n === 30, "30 tries at a token", n);
} finally {
  await s.stop();
}

console.log(`${good} checks passed, ${bad} failed`);
process.exit(bad ? 1 : 0);
