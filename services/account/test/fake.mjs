// A false Supabase on 127.0.0.1 for the tests of the clients: Auth as its documentation says (PKCE, refresh tokens that
// serve once, sessions), the calls of the account answered by the real SQL in PGlite, the real function that deletes.
//   node test/fake.mjs [port]     prints {"url","key"} on one line, ends when its input closes
// Only for tests:  POST /fake/person {"email","name"}             who signs in next (at once, no page to click)
//                  POST /fake/say    {"status","times","path"}    the next answers fail
//                  POST /fake/providers {"google"}                GET /fake/seen  calls made so far
import { createServer } from "node:http";
import { createHash, randomBytes, randomUUID } from "node:crypto";
import { pathToFileURL } from "node:url";
import { open } from "./db.mjs";
import { handle } from "../supabase/functions/delete-account/handler.js";

export const KEY = "sb_publishable_test_0123456789";
const SECRET = "sb_secret_test_0123456789";

export async function serve(port = 0, { mayEnd = true, life = 3600 } = {}) {
  const { db, rpc } = await open({ mayEnd });
  const on = { google: true };
  let person = { email: "ana@example.com", name: "Ana Quill" };
  let fail = { status: 0, times: 0, path: "" };
  const seen = [];
  const codes = new Map(), refresh = new Map(), access = new Map(), identities = [];
  const sessions = async (user) => (await db.query("select id from auth.sessions where user_id = $1", [user])).rows.map((r) => r.id);

  const grant = (user, session, parent) => {
    const token = randomBytes(9).toString("base64url"), bearer = `fake.${randomBytes(24).toString("base64url")}`;
    refresh.set(token, { user, session, used: 0, child: null });
    if (parent) refresh.get(parent).child = token;
    access.set(bearer, { user, session, until: Date.now() + life * 1000 });
    return { access_token: bearer, token_type: "bearer", expires_in: life, expires_at: Math.floor(Date.now() / 1000) + life, refresh_token: token, user: userOf(user) };
  };
  const userOf = (id) => {
    const mine = identities.filter((i) => i.user === id);
    return { id, aud: "authenticated", email: mine[0]?.email ?? "", user_metadata: { full_name: mine[0]?.name, avatar_url: "https://lh3.example/x" }, identities: mine.map((i) => ({ identity_id: i.id, provider: i.provider, user_id: id })) };
  };
  const caller = async (req) => {
    const a = access.get((req.headers.authorization ?? "").replace("Bearer ", ""));
    if (!a || a.until < Date.now()) return null;
    return a;
  };
  const alive = async (a) => a && (await sessions(a.user)).includes(a.session);
  const no = (status, error_code, msg = error_code) => [status, { code: status, error_code, msg }];

  async function auth(req, path, q, body) {
    if (path === "settings") return [200, { external: { ...on, email: false }, disable_signup: false }];
    if (path === "authorize") return begin(q);
    if (path === "token") {
      if (q.get("grant_type") === "pkce") {
        const c = codes.get(body.auth_code);
        codes.delete(body.auth_code);
        if (!c) return no(404, "flow_state_not_found");
        if (createHash("sha256").update(body.code_verifier ?? "").digest("base64url") !== c.challenge) return no(400, "bad_code_verifier");
        const session = randomUUID();
        await db.query("insert into auth.sessions (id, user_id) values ($1, $2)", [session, c.user]);
        await db.query("update auth.users set last_sign_in_at = now() where id = $1", [c.user]);
        return [200, grant(c.user, session)];
      }
      if (q.get("grant_type") === "refresh_token") {
        let t = body.refresh_token, r = refresh.get(t);
        if (!r) return no(400, "refresh_token_not_found");
        if (!(await sessions(r.user)).includes(r.session)) return no(400, "session_not_found");
        if (r.used) {
          if (r.child && !refresh.get(r.child).used) { t = r.child; r = refresh.get(t); return [200, { ...grant(r.user, r.session), refresh_token: t }]; }
          if (Date.now() - r.used > 10000) { await db.query("delete from auth.sessions where id = $1", [r.session]); return no(400, "refresh_token_already_used"); }
        }
        r.used = Date.now();
        return [200, grant(r.user, r.session, t)];
      }
      return no(400, "validation_failed");
    }
    if (path.startsWith("admin/users/") && req.method === "DELETE") {
      if (req.headers.apikey !== SECRET) return no(401, "not_admin");
      const id = path.slice(12);
      await db.query("delete from auth.users where id = $1", [id]);
      for (let i = identities.length; i--; ) if (identities[i].user === id) identities.splice(i, 1);
      return [200, {}];
    }
    const me = await caller(req);
    if (!me) return no(403, "bad_jwt");
    if (!(await alive(me))) return no(403, "session_not_found");
    if (path === "user") return [200, userOf(me.user)];
    if (path === "logout") {
      const scope = q.get("scope") ?? "global";
      const where = { local: "id = $2", others: "id <> $2", global: "$2::uuid is not null" }[scope];
      await db.query(`delete from auth.sessions where user_id = $1 and ${where}`, [me.user, me.session]);
      return [204, null];
    }
    return no(404, "not_found");
  }

  // the page of Google, answered at once by the next person
  async function begin(q) {
    const provider = q.get("provider");
    if (!on[provider]) return no(400, "validation_failed", "Unsupported provider: provider is not enabled");
    const to = new URL(q.get("redirect_to"));
    const back = (o) => { for (const [k, v] of Object.entries(o)) to.searchParams.set(k, v); return [302, null, { location: to.href }]; };
    if (person.no) return back({ error: "access_denied", error_code: "access_denied", error_description: "The user denied" });
    if (q.get("code_challenge_method")?.toLowerCase() !== "s256" || !q.get("code_challenge")) return no(400, "validation_failed");
    let user = identities.find((i) => i.provider === provider && i.email === person.email)?.user;
    if (!user) {
      user = identities.find((i) => i.email === person.email)?.user;
      if (!user) { user = randomUUID(); await db.query("insert into auth.users (id, email) values ($1, $2)", [user, person.email]); }
      identities.push({ id: randomUUID(), provider, email: person.email, name: person.name, user });
    }
    const code = randomUUID();
    codes.set(code, { user, challenge: q.get("code_challenge") });
    return back({ code });
  }

  async function answer(req, body) {
    const url = new URL(req.url, "http://x"), path = url.pathname, q = url.searchParams;
    const data = () => { try { return JSON.parse(body || "{}"); } catch { return {}; } };
    if (path === "/fake/person") { person = { ...person, no: false, ...data() }; return [200, {}]; }
    if (path === "/fake/say") { fail = { path: "", ...data() }; return [200, {}]; }
    if (path === "/fake/providers") { Object.assign(on, data()); return [200, {}]; }
    if (path === "/fake/seen") return [200, seen];
    seen.push(`${req.method} ${path}`);
    if (req.method === "OPTIONS" && !path.startsWith("/functions")) return [204, null, { "access-control-allow-headers": "*, authorization, apikey, content-type", "access-control-allow-methods": "*" }];
    if (fail.times > 0 && path.includes(fail.path)) { fail.times--; return [fail.status, { message: "test" }]; }
    if (path === "/functions/v1/delete-account") {
      const env = { SUPABASE_URL: `http://127.0.0.1:${server.address().port}`, SUPABASE_SECRET_KEYS: JSON.stringify({ default: SECRET }) };
      const r = await handle(new Request(`http://x${path}`, { method: req.method, headers: req.headers, body: body || undefined }), (n) => env[n]);
      return [r.status, await r.text(), Object.fromEntries(r.headers)];
    }
    if (path === "/auth/v1/authorize") return auth(req, "authorize", q);
    if (req.headers.apikey !== KEY && req.headers.apikey !== SECRET) return [401, { message: "No API key found in request" }];
    if (path.startsWith("/auth/v1/")) return auth(req, path.slice(9), q, data());
    if (path.startsWith("/rest/v1/rpc/") && req.method === "POST") {
      const who = await caller(req);
      if (req.headers.authorization && !who) return [401, { code: "PGRST303", message: "JWT expired" }];
      try {
        return [200, await rpc(who, path.slice(13).replace(/\W/g, ""), data())];
      } catch (e) {
        const status = /^PT\d{3}$/.test(e.code) ? Number(e.code.slice(2)) : e.code === "42501" ? (who ? 403 : 401) : 400;
        return [status, { code: e.code, message: e.message }];
      }
    }
    return [404, { message: "no such path" }];
  }

  const server = createServer((req, res) => {
    const parts = [];
    req.on("data", (d) => parts.push(d));
    req.on("end", async () => {
      let r;
      try { r = await answer(req, Buffer.concat(parts).toString()); } catch (e) { r = [500, { message: String(e) }]; }
      res.writeHead(r[0], { "content-type": "application/json", "access-control-allow-origin": "*", ...r[2] });
      res.end(r[1] === null ? undefined : typeof r[1] === "string" ? r[1] : JSON.stringify(r[1]));
    });
  });
  await new Promise((ok) => server.listen(port, "127.0.0.1", ok));
  return { url: `http://127.0.0.1:${server.address().port}`, key: KEY, db, close: () => { server.closeAllConnections(); server.close(); } };
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  const s = await serve(Number(process.argv[2] ?? 0), { life: Number(process.env.FAKE_LIFE ?? 3600), mayEnd: process.env.FAKE_MAY_END !== "0" });
  console.log(JSON.stringify({ url: s.url, key: s.key }));
  process.stdin.resume();
  process.stdin.on("end", () => process.exit(0));
}
