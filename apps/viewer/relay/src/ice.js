// Plume Viewer relay: the ICE servers handed to both devices (kept apart so it can be tested with Node alone).
//
// Without a key, nothing is handed out and the devices use STUN alone, as before: a phone on a strict network (many
// mobile networks) then cannot reach the PC. With a TURN key of Cloudflare's (TURN_KEY_ID as a variable,
// TURN_KEY_API_TOKEN as a secret: see README.md), each viewer that joins a PC gets short-lived TURN credentials, and
// the PC is told the same list. One side on TURN is enough: the TURN server has a fixed public address that the PC's
// own checks reach, whatever its network.

const API = "https://rtc.live.cloudflare.com/v1/turn/keys";
const TTL = 24 * 3600; // seconds: a session may last hours, and the relay address must stay valid that long
const WAIT_MS = 3000; // past this, the viewer goes on with STUN alone rather than wait

// { urls, username?, credential? }[] or null (no key, or the TURN service did not answer)
export async function iceServers(env, fetchFn = globalThis.fetch) {
  const id = env && env.TURN_KEY_ID;
  const token = env && env.TURN_KEY_API_TOKEN;
  if (!id || !token) return null;
  const base = String(env.TURN_API || API).replace(/\/+$/, "");
  try {
    const r = await fetchFn(`${base}/${encodeURIComponent(id)}/credentials/generate-ice-servers`, {
      method: "POST",
      headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
      body: JSON.stringify({ ttl: TTL }),
      signal: AbortSignal.timeout(WAIT_MS),
    });
    if (!r.ok) return null;
    return clean((await r.json()).iceServers);
  } catch {
    return null;
  }
}

// What the service gave, reduced to what a browser and the PC accept: stun:, turn:, turns: addresses (an object or
// a list of them), without port 53 (browsers refuse it), username and credential kept as strings.
export function clean(given) {
  const list = Array.isArray(given) ? given : given && typeof given === "object" ? [given] : [];
  const out = [];
  for (const s of list) {
    if (!s || typeof s !== "object") continue;
    const urls = (Array.isArray(s.urls) ? s.urls : [s.urls]).filter(
      (u) => typeof u === "string" && /^(stun|turns?):/.test(u) && !/:53(\?|$)/.test(u),
    );
    if (!urls.length) continue;
    const e = { urls };
    if (typeof s.username === "string") e.username = s.username;
    if (typeof s.credential === "string") e.credential = s.credential;
    out.push(e);
  }
  return out.length ? out : null;
}
