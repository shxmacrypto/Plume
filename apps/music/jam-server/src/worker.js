// Plume Music Jam (Cloudflare Worker + Durable Object): the routes. The Jam itself is in jam.js, the protocol in README.md.
//
//   GET /new       WebSocket: starts a Jam (its code is in the first answer)
//   GET /ws        WebSocket: joins the Jam of the header `x-jam-code` (never in the address, which may be logged)
//   GET /j/<code>  the page behind an invite link
//   /link/...      Plume Music on a phone, fed by its own PC (link.js)
//
// Nothing is logged here: no console, no analytics, observability off.

import { CODE, newCode } from "./limits.js";
import { invite, pick } from "./page.js";
import { linkRoute } from "./link.js";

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
  if (!limit) return true;
  let who = request.headers.get("CF-Connecting-IP") || "unknown";
  // the tests play several people from one PC (`--var JAM_TEST:1`, never set when deployed)
  if (env.JAM_TEST) who = request.headers.get("x-test-ip") || who;
  // an IPv6 home has 2^64 addresses: counted as one
  if (who.includes(":")) who = who.split(":").slice(0, 4).join(":");
  return (await limit.limit({ key: who })).success;
}

const room = (env, code) => env.JAMS.get(env.JAMS.idFromName(code));

async function socket(request, env, path) {
  // a web page always sends an Origin, Plume Music never does: a site cannot use its visitors to open Jams
  if (request.headers.has("Origin")) return plain(403, "not for web pages");
  if ((request.headers.get("Upgrade") || "").toLowerCase() !== "websocket") return plain(426, "websocket only");
  if (path === "/new") {
    if (!(await allowed(env.NEW_LIMIT, request, env))) return plain(429, "too many, wait a minute");
    const code = newCode();
    return room(env, code).fetch(new Request("https://jam/new", { headers: { Upgrade: "websocket", "x-jam-code": code } }));
  }
  if (!(await allowed(env.JOIN_LIMIT, request, env))) return plain(429, "too many, wait a minute");
  const code = request.headers.get("x-jam-code") || "";
  if (!CODE.test(code)) return plain(400, "bad code");
  return room(env, code).fetch(new Request("https://jam/ws", { headers: { Upgrade: "websocket" } }));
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
