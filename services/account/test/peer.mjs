// Another device, for the tests of the Windows client: signs in to the false server as this person, reads everything,
// does one thing, and prints what the account holds.
//   node test/peer.mjs <url> <key> <e-mail> [like <name> <title> | unlike <name> | list <title> <name,name…>]
import { createHash, randomBytes } from "node:crypto";
import * as L from "../client/plume-library.mjs";

const [url, key, email, what, one, two] = process.argv.slice(2);
if (!url.startsWith("http://127.0.0.1:")) throw new Error("only the false server of this PC");
const call = async (path, body, bearer, method = "POST") => {
  const r = await fetch(url + path, { method, redirect: "manual", headers: { apikey: key, "content-type": "application/json", ...(bearer ? { authorization: `Bearer ${bearer}` } : {}) }, body: method === "GET" ? undefined : JSON.stringify(body) });
  if (r.status === 302) return r.headers.get("location");
  if (!r.ok) throw new Error(`${path} ${r.status} ${await r.text()}`);
  return r.json();
};
await call("/fake/person", { email });
const v = randomBytes(32).toString("base64url");
const q = new URLSearchParams({ provider: "google", redirect_to: "http://127.0.0.1:1/peer", code_challenge: createHash("sha256").update(v).digest("base64url"), code_challenge_method: "s256" });
const code = new URL(await call(`/auth/v1/authorize?${q}`, null, null, "GET")).searchParams.get("code");
const me = (await call("/auth/v1/token?grant_type=pkce", { auth_code: code, code_verifier: v })).access_token;
await call("/rest/v1/rpc/plume_hello", { label: "Phone", kind: "web" }, me);
const doc = new Map();
const take = (r) => doc.set(`${r.k}\t${r.n}`, { k: r.k, n: r.n, f: L.mergeFields(doc.get(`${r.k}\t${r.n}`)?.f ?? {}, r.f) });
let seq = 0;
for (let after = [0, -1]; after; ) {
  const r = await call("/rest/v1/rpc/plume_read", { app: "music", since: 0, after_seq: after[0], after_part: after[1] }, me);
  for (const p of r.parts) (await L.unpack(L.unb64(p[3]))).forEach(take);
  [after, seq] = [r.next, r.seq];
}
const last = Math.max(0, ...[...doc.values()].flatMap((r) => Object.values(r.f).map((f) => f[0])));
const at = Math.max(last + 1, Math.floor(Date.now() / 16));
const send = [];
if (what === "like") send.push({ k: "song", n: one, f: { i: [at, [two, "Peer", "", 60000, 0, 0, 0]], a: [at, 1700000000], l: [at, true] } });
if (what === "unlike") send.push({ k: "song", n: one, f: { l: [at, false] } });
if (what === "list") {
  const id = randomBytes(8).toString("hex");
  send.push({ k: "list", n: id, f: { n: [at, one], o: [at, "z"], a: [at, 1700000000] } });
  const names = two.split(",");
  L.run("", null, names.length).forEach((o, i) => send.push({ k: "item", n: `${id}\n${names[i]}\n0`, f: { o: [at, o] } }));
}
if (send.length) {
  await call("/rest/v1/rpc/plume_push", { app: "music", body: L.b64(await L.pack(send)) }, me);
  send.forEach(take);
}
const all = [...doc.values()];
const list = Object.fromEntries(all.filter((r) => r.k === "list" && !r.f.x?.[1]).map((r) => [r.f.n[1], all.filter((i) => i.k === "item" && i.n.startsWith(`${r.n}\n`) && !i.f.x?.[1]).sort((a, b) => (a.f.o[1] < b.f.o[1] ? -1 : 1)).map((i) => i.n.split("\n")[1])]));
console.log(JSON.stringify({ seq, records: all.length, liked: all.filter((r) => r.k === "song" && r.f.l?.[1]).map((r) => r.n).sort(), lists: list, plays: all.filter((r) => r.k === "plays" && r.f.p[1]).flatMap((r) => r.f.p[1]).length }));
