// The whole way of a client, as PROTOCOL.md says it, against the false server.
import { test, before, after } from "node:test";
import assert from "node:assert/strict";
import { randomBytes, createHash } from "node:crypto";
import { serve } from "./fake.mjs";
import * as L from "../client/plume-library.mjs";

let s;
before(async () => { s = await serve(0); });
after(() => s.close());

const call = async (path, { body, bearer, method = "POST", key = s.key, headers = {} } = {}) => {
  const r = await fetch(s.url + path, { method, redirect: "manual", headers: { apikey: key, "content-type": "application/json", ...(bearer ? { authorization: `Bearer ${bearer}` } : {}), ...headers }, body: method === "GET" ? undefined : JSON.stringify(body ?? {}) });
  const t = await r.text();
  return { status: r.status, body: t ? JSON.parse(t) : null, at: r.headers.get("location") };
};
const who = (p) => call("/fake/person", { body: p });
const pkce = () => { const v = randomBytes(32).toString("base64url"); return [v, createHash("sha256").update(v).digest("base64url")]; };
async function signIn(label = "PC") {
  const [v, c] = pkce();
  const q = new URLSearchParams({ provider: "google", redirect_to: "http://127.0.0.1:5555/st4te", code_challenge: c, code_challenge_method: "s256" });
  const r = await call(`/auth/v1/authorize?${q}`, { method: "GET" });
  const back = new URL(r.at);
  assert.equal(back.pathname, "/st4te");
  if (back.searchParams.get("error")) return { error: back.searchParams.get("error_code") };
  const t = await call("/auth/v1/token?grant_type=pkce", { body: { auth_code: back.searchParams.get("code"), code_verifier: v } });
  assert.equal(t.status, 200);
  await call("/rest/v1/rpc/plume_hello", { bearer: t.body.access_token, body: { label, kind: "pc" } });
  return t.body;
}
const rpc = (t, name, body) => call(`/rest/v1/rpc/${name}`, { bearer: t.access_token, body });

test("sign in, push, read on another device, sign that one out", async () => {
  await who({ email: "ana@example.com" });
  const pc = await signIn(), phone = await signIn("Phone");
  assert.equal(pc.user.id, phone.user.id, "same address: one account");
  const rec = { k: "song", n: "y:dQw4w9WgXcQ", f: { l: [5, true] } };
  const r = await rpc(pc, "plume_push", { app: "music", body: L.b64(await L.pack([rec])) });
  assert.deepEqual(r.body, { was: 0, seq: 1 });
  const got = (await rpc(phone, "plume_read", { app: "music", since: 0 })).body;
  assert.deepEqual(await L.unpack(L.unb64(got.parts[0][3])), [rec]);
  const list = (await rpc(pc, "plume_devices", {})).body;
  assert.equal(list.length, 2);
  await rpc(pc, "plume_sign_out", { device: list.find((d) => !d.here).id });
  assert.deepEqual([(await rpc(phone, "plume_read", { app: "music" })).status, (await rpc(phone, "plume_read", { app: "music" })).body.code], [401, "PT401"]);
  assert.equal((await call("/auth/v1/token?grant_type=refresh_token", { body: { refresh_token: phone.refresh_token } })).body.error_code, "session_not_found");
});

test("a code serves once, and only with its verifier; a refresh token serves once", async () => {
  await who({ email: "ana@example.com" });
  const [v, c] = pkce();
  const q = new URLSearchParams({ provider: "google", redirect_to: "http://127.0.0.1:1/x", code_challenge: c, code_challenge_method: "s256" });
  const code = async () => new URL((await call(`/auth/v1/authorize?${q}`, { method: "GET" })).at).searchParams.get("code");
  assert.equal((await call("/auth/v1/token?grant_type=pkce", { body: { auth_code: await code(), code_verifier: "wrong" } })).status, 400);
  const one = await code();
  const t = (await call("/auth/v1/token?grant_type=pkce", { body: { auth_code: one, code_verifier: v } })).body;
  assert.equal((await call("/auth/v1/token?grant_type=pkce", { body: { auth_code: one, code_verifier: v } })).status, 404);
  const next = (await call("/auth/v1/token?grant_type=refresh_token", { body: { refresh_token: t.refresh_token } })).body;
  assert.notEqual(next.refresh_token, t.refresh_token);
});

test("the function deletes the caller's account, only theirs, and only from a device still signed in", async () => {
  await who({ email: "cy@example.com" });
  const a = await signIn(), a2 = await signIn();
  await who({ email: "di@example.com" });
  const b = await signIn();
  for (const t of [a, b]) await rpc(t, "plume_push", { app: "music", body: L.b64(await L.pack([{ k: "song", n: "y:a", f: { l: [5, true] } }])) });
  const del = (t, body = { confirm: "delete" }) => call("/functions/v1/delete-account", { bearer: t?.access_token, body });
  assert.equal((await del(null)).status, 401);
  assert.equal((await del({ access_token: "x".repeat(40) })).status, 401);
  assert.equal((await del(a, {})).status, 400);
  await s.db.query("insert into public.plume_device (user_id, id, gone) select user_id, id, true from auth.sessions where user_id = $1 order by created_at limit 1 on conflict (user_id, id) do update set gone = true", [a.user.id]);
  assert.equal((await del(a)).status, 401, "a device signed out from another one cannot");
  assert.deepEqual((await del(a2)).body, { deleted: true });
  assert.equal((await rpc(a2, "plume_read", { app: "music" })).status, 401);
  assert.equal((await rpc(b, "plume_read", { app: "music" })).body.parts.length, 1);
  assert.equal((await s.db.query("select count(*)::int n from public.plume_batch where user_id = $1", [a.user.id])).rows[0].n, 0);
  const pre = await fetch(s.url + "/functions/v1/delete-account", { method: "OPTIONS", headers: { origin: "https://evil.example" } });
  assert.equal(pre.headers.get("access-control-allow-origin"), "https://plumeweb.netlify.app");
});

test("without the key, or without a sign-in: nothing", async () => {
  assert.equal((await call("/auth/v1/settings", { method: "GET", key: "x" })).status, 401);
  assert.equal((await call("/rest/v1/rpc/plume_read", { body: { app: "music" } })).status, 401);
});
