// After a deploy: everything the app and Discord need, against the real server, then the sizes it can really carry.
//   node test/live.mjs https://plume-snap.<account>.workers.dev
// Sends about 92 MB and removes every file it made. This is the only way to know if the Free plan lets an object work long
// enough for the largest files (README.md, "What only a real deployment can tell").
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { here } from "./dev.mjs";
import { bot } from "./discordbot.mjs";

const base = (process.argv[2] || "").replace(/\/$/, "");
if (!/^https?:\/\//.test(base)) throw new Error("usage: node test/live.mjs <address of the server>");
let bad = 0;
const ok = (c, name, more = "") => {
  if (!c) bad++;
  console.log(c ? "ok  " : "FAIL", name, c ? "" : more);
};
const media = (f) => readFileSync(join(here, "test/media", f));
const made = [];
async function up(body, headers) {
  const r = await fetch(`${base}/api/upload`, { method: "POST", headers: { "x-plume-snap": "1", ...headers }, body });
  const j = await r.json().catch(() => ({ error: `HTTP ${r.status}` }));
  if (r.status === 201) made.push(j);
  return { ...j, status: r.status };
}
const film = { "content-type": "video/mp4", "x-size": "1920x1080", "x-duration": "6" };

try {
  const status = await (await fetch(`${base}/api/status`)).json();
  ok(status.open, "open", JSON.stringify(status));
  const p = await up(media("photo.png"), { "content-type": "image/png", "x-size": "1600x1000" });
  ok(p.status === 201, "a photo", p.error);
  await bot(base, p.id, { ok, video: false, file: media("photo.png") });
  const v = await up(media("clip.mp4"), film);
  const r = await fetch(`${base}/api/${v.id}/poster`, { method: "PUT", headers: { authorization: `Bearer ${v.delete}`, "content-type": "image/jpeg" }, body: media("poster.jpg") });
  ok(v.status === 201 && r.status === 204, "a video and its first frame", v.error);
  await bot(base, v.id, { ok, video: true, file: media("clip.mp4"), image: media("poster.jpg") });

  let largest = 0;
  for (const mb of [1, 5, 10, 25, 50].filter((n) => n * 1e6 <= status.max_video)) {
    const b = Buffer.alloc(mb * 1e6);
    for (let i = 0; i < b.length; i += 4) b.writeUInt32LE((i * 2654435761) >>> 0, i);
    media("clip.mp4").copy(b, 0, 0, 32);
    let t = Date.now();
    const f = await up(b, film);
    const sent = Date.now() - t;
    t = Date.now();
    const back = f.status === 201 ? await fetch(`${f.url}.mp4`).then(async (a) => Buffer.from(await a.arrayBuffer())).catch(() => null) : null;
    const got = Date.now() - t;
    const good = !!back?.equals(b) && got < 10_000;
    ok(good, `${mb} MB: sent in ${sent} ms, read in ${got} ms`, f.error || (back ? "read too slowly for Discord (10 s)" : "cut while reading"));
    if (!good) break;
    largest = mb;
  }
  console.log(largest * 1e6 >= status.max_video ? "The largest size works." : `Largest size that works: ${largest} MB. Put SNAP_VIDEO (and SNAP_PHOTO when lower than 10 MB) in [vars] of wrangler.toml and deploy again: the app follows.`);
} finally {
  for (const f of made) {
    const r = await fetch(`${base}/api/${f.id}`, { method: "DELETE", headers: { authorization: `Bearer ${f.delete}` } }).catch(() => null);
    ok(r?.status === 204, `removed ${f.id.slice(0, 6)}…`);
  }
}
process.exit(bad ? 1 : 0);
