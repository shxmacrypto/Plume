// Plume Music Jam (Cloudflare Worker + Durable Object): the routes. The Jam itself is in jam.js, the protocol in README.md.
//
//   GET /new       WebSocket: starts a Jam (its code is in the first answer)
//   GET /ws        WebSocket: joins the Jam of the header `x-jam-code` (never in the address, which may be logged)
//                  The web player of the site cannot set a header: it says `plume-jam-v1, code.<code>` as subprotocols
//   GET /j/<code>  the page behind an invite link
//   /link/...      Plume Music on a phone, fed by its own PC (link.js)
//
// Nothing is logged here: no console, no analytics, observability off.

import { CODE, newCode } from "./limits.js";
import { invite, pick } from "./page.js";
import { closed, linkRoute, origins, source } from "./link.js";

export { Jam } from "./jam.js";
export { LinkAddr, LinkRoom } from "./link.js";

const SAFE = {
  "Content-Security-Policy": "default-src 'none'; style-src 'self'; img-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
  "X-Content-Type-Options": "nosniff",
  "Referrer-Policy": "no-referrer",
  "X-Frame-Options": "DENY",
  "Cross-Origin-Opener-Policy": "same-origin",
  "Cross-Origin-Resource-Policy": "cross-origin", // the picture is shown by Discord's preview
  "Strict-Transport-Security": "max-age=31536000",
  "Permissions-Policy": "camera=(), microphone=(), geolocation=()",
  "X-Robots-Tag": "noindex, nofollow",
};

function plain(status, text) {
  return new Response(text, { status, headers: { ...SAFE, "Content-Type": "text/plain; charset=utf-8", "Cache-Control": "no-store" } });
}

async function allowed(limit, request, env) {
  return !limit || (await limit.limit({ key: source(request, env) })).success;
}

const room = (env, code) => env.JAMS.get(env.JAMS.idFromName(code));

/// What a page speaks; the server repeats it, or the browser hangs up.
const WEB = "plume-jam-v1";

async function socket(request, env, path) {
  // Plume Music never sends an Origin, a web page always does: only those of the site may come in, so that no other
  // site can use its visitors to open Jams
  const web = request.headers.has("Origin");
  if (web && !origins(env.JAM_ORIGINS).includes(request.headers.get("Origin"))) return plain(403, "not for web pages");
  if ((request.headers.get("Upgrade") || "").toLowerCase() !== "websocket") return plain(426, "websocket only");
  let code = request.headers.get("x-jam-code") || "";
  if (web) {
    const said = (request.headers.get("Sec-WebSocket-Protocol") || "").split(",").map((s) => s.trim());
    if (said[0] !== WEB) return plain(400, "bad protocol");
    code = said[1]?.startsWith("code.") ? said[1].slice(5) : "";
  }
  const headers = web ? { "Sec-WebSocket-Protocol": WEB } : undefined;
  // a browser cannot read an HTTP status: the same number as a close code (4404 for 404)
  const refuse = (status, text) => (web ? closed(4000 + status, text, headers) : plain(status, text));
  const fresh = path === "/new";
  if (!(await allowed(fresh ? env.NEW_LIMIT : env.JOIN_LIMIT, request, env))) return refuse(429, "too many, wait a minute");
  if (fresh) code = newCode();
  else if (!CODE.test(code)) return refuse(400, "bad code");
  const inner = fresh ? { Upgrade: "websocket", "x-jam-code": code } : { Upgrade: "websocket" };
  const r = await room(env, code).fetch(new Request(`https://jam${path}`, { headers: inner }));
  if (!web) return r;
  return r.status === 101 ? new Response(null, { status: 101, webSocket: r.webSocket, headers }) : refuse(r.status, await r.text());
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    const path = url.pathname;
    if (request.method !== "GET" && request.method !== "HEAD") return plain(405, "GET only");
    if (path === "/new" || path === "/ws") return socket(request, env, path);
    // a phone and its own PC (link.js): their own routes, limits and origin rules
    if (path.startsWith("/link/")) return linkRoute(request, env, path);
    if (path === "/health") return plain(200, "ok");
    if (path.startsWith("/j/")) {
      if (!(await allowed(env.PAGE_LIMIT, request, env))) return plain(429, "too many, wait a minute");
      const code = path.slice(3);
      const info = CODE.test(code) ? await room(env, code).info() : null;
      const lang = pick(request.headers.get("Accept-Language"));
      const html = invite({ code: info ? code : null, song: info?.song || null, origin: url.origin, lang });
      return new Response(request.method === "HEAD" ? null : html, {
        status: info ? 200 : 404,
        headers: { ...SAFE, "Content-Type": "text/html; charset=utf-8", "Cache-Control": "no-store", Vary: "Accept-Language" },
      });
    }
    if (path === "/robots.txt") return plain(200, "User-agent: *\nAllow: /j/\nDisallow: /\n");
    if (path === "/og.png" || path === "/jam.css" || path === "/icon.png") {
      const r = await env.ASSETS.fetch(new Request(url.origin + path, { method: request.method }));
      const out = new Response(r.body, r);
      for (const [k, v] of Object.entries(SAFE)) out.headers.set(k, v);
      out.headers.set("Cache-Control", "public, max-age=3600");
      return out;
    }
    return plain(404, "not found");
  },
};
