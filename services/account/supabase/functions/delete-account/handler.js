// Deletes the account of whoever calls, and everything it holds (the tables follow auth.users). No library: the caller
// is checked by Supabase Auth itself and by the database, never by reading the token here.

const SITE = "https://plumeweb.netlify.app";

const secretKey = (env) => {
  try {
    const keys = JSON.parse(env("SUPABASE_SECRET_KEYS") ?? "");
    const key = keys.default ?? Object.values(keys)[0];
    if (typeof key === "string") return key;
  } catch {}
  return env("SUPABASE_SERVICE_ROLE_KEY") ?? "";
};

export async function handle(req, env, ask = fetch) {
  const cors = { "access-control-allow-origin": SITE, "vary": "Origin" };
  const say = (status, body) => new Response(body ? JSON.stringify(body) : null, { status, headers: { ...cors, "content-type": "application/json", "cache-control": "no-store" } });
  if (req.method === "OPTIONS") {
    return new Response(null, { status: 204, headers: { ...cors, "access-control-allow-methods": "POST", "access-control-allow-headers": "authorization, apikey, content-type", "access-control-max-age": "86400" } });
  }
  if (req.method !== "POST") return say(405, { code: "method" });
  const authorization = req.headers.get("authorization") ?? "";
  const apikey = req.headers.get("apikey") ?? "";
  if (!/^Bearer [\w.-]{20,8000}$/.test(authorization) || !/^[\w.-]{10,1000}$/.test(apikey)) return say(401, { code: "PT401" });
  const text = await req.text();
  let confirm;
  try {
    confirm = text.length < 200 && JSON.parse(text).confirm;
  } catch {}
  if (confirm !== "delete") return say(400, { code: "confirm" });

  const url = env("SUPABASE_URL");
  const as = { apikey, authorization, "content-type": "application/json" };
  // the token is good and its session lives
  const who = await ask(`${url}/auth/v1/user`, { headers: as });
  if (who.status !== 200) return say(who.status >= 500 ? 503 : 401, { code: "PT401" });
  const id = (await who.json()).id;
  // and this device was not signed out from another one
  const devices = await ask(`${url}/rest/v1/rpc/plume_devices`, { method: "POST", headers: as, body: "{}" });
  if (devices.status !== 200) return say(503, { code: "later" });
  if (!(await devices.json()).some((d) => d.here === true)) return say(401, { code: "PT401" });
  if (!/^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/.test(id)) return say(503, { code: "later" });

  const secret = secretKey(env);
  const admin = { apikey: secret, "content-type": "application/json" };
  if (!secret.startsWith("sb_")) admin.authorization = `Bearer ${secret}`;
  const gone = await ask(`${url}/auth/v1/admin/users/${id}`, { method: "DELETE", headers: admin, body: '{"should_soft_delete":false}' });
  return gone.ok ? say(200, { deleted: true }) : say(503, { code: "later" });
}
