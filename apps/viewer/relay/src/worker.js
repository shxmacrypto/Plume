// Plume Viewer relay (Cloudflare Worker + Durable Object).
//
// A PC running Plume Viewer keeps a WebSocket open on /ws/host?id=<its 9-digit ID>&token=<its secret>.
// A viewer (phone, browser) opens /ws/join?id=<ID>. The room of that ID forwards their messages, nothing else
// (and TURN servers, when a key is configured, to a viewer only once the PC says it proved its code or password):
// the screen and the keyboard go directly from device to device (WebRTC, encrypted end to end). The code and the
// password are not sent through it: the viewer proves it knows them by signing its offer. That is not secrecy from
// the relay itself: whoever runs it serves the viewer page (it could change it to read what is typed), and from one
// signed offer it could search all one-time codes offline (they are short), or try passwords from a list. The relay
// is trusted; it is not a stranger in the middle.
//
// The first PC to claim an ID keeps it: the room remembers a hash of its token and refuses any other.
// Each viewer's address (a whole /64 for IPv6, which one device can rotate through) goes to the PC with its
// messages: the PC counts wrong codes per address, so a stranger who knows the ID locks out only themselves.

import { DurableObject } from "cloudflare:workers";
import { sourceOf } from "./source.js";
import { iceServers } from "./ice.js";

const MAX = 64 * 1024; // a signalling message is small (an SDP is a few KB)
const JOINS_PER_SOURCE = 10; // per address and minute: guesses are throttled here too, the PC also locks after failures
const JOINS_PER_MINUTE = 120; // per ID and minute, all addresses together
const SILENT_MS = 100_000; // a PC says something every 30 s: past this, its connection is dead even if nobody closed it

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (url.pathname === "/ws/host" || url.pathname === "/ws/join") {
      const id = url.searchParams.get("id") || "";
      if (!/^\d{9}$/.test(id)) return new Response("bad id", { status: 400 });
      if (request.headers.get("Upgrade") !== "websocket") return new Response("websocket only", { status: 426 });
      return env.ROOMS.get(env.ROOMS.idFromName(id)).fetch(request);
    }
    if (url.pathname === "/health") return new Response("ok");
    return env.ASSETS.fetch(request);
  },
};

async function sha256hex(text) {
  const d = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return [...new Uint8Array(d)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

export class Room extends DurableObject {
  // The PC's connection. After a sleep or a change of network the PC opens a new one while the old one still looks
  // open here: the newest counts, and one that has been silent for too long does not.
  host(except) {
    let best = null;
    let at = 0;
    for (const h of this.ctx.getWebSockets("host")) {
      if (h === except || h.readyState !== WebSocket.READY_STATE_OPEN) continue;
      const a = h.deserializeAttachment() || {};
      if (Date.now() - (a.heard || 0) > SILENT_MS) continue;
      if ((a.at || 0) >= at) {
        best = h;
        at = a.at || 0;
      }
    }
    return best;
  }

  async fetch(request) {
    const url = new URL(request.url);
    const [client, server] = Object.values(new WebSocketPair());
    if (url.pathname === "/ws/host") {
      const token = url.searchParams.get("token") || "";
      if (token.length < 32 || token.length > 128) return new Response("bad token", { status: 400 });
      const hash = await sha256hex(token);
      const known = await this.ctx.storage.get("host");
      if (known && known !== hash) return new Response("this ID belongs to another PC", { status: 403 });
      if (!known) await this.ctx.storage.put("host", hash);
      for (const old of this.ctx.getWebSockets("host")) old.close(4000, "replaced");
      this.ctx.acceptWebSocket(server, ["host"]);
      server.serializeAttachment({ at: Date.now(), heard: Date.now() });
      return new Response(null, { status: 101, webSocket: client });
    }
    // a viewer: throttled per address (and all together), then announced to the PC
    const now = Date.now();
    const src = sourceOf(request.headers.get("CF-Connecting-IP") || "");
    const recent = ((await this.ctx.storage.get("joins")) || []).filter((j) => now - (j.t ?? j) < 60_000).map((j) => (typeof j === "number" ? { t: j, s: "" } : j));
    if (recent.length >= JOINS_PER_MINUTE || recent.filter((j) => j.s === src).length >= JOINS_PER_SOURCE) {
      return new Response("too many attempts, wait a minute", { status: 429 });
    }
    recent.push({ t: now, s: src });
    await this.ctx.storage.put("joins", recent);
    const tag = "c-" + crypto.randomUUID().replaceAll("-", "").slice(0, 16);
    this.ctx.acceptWebSocket(server, ["viewer", tag, "src:" + src]);
    const host = this.host();
    if (host) {
      // no TURN servers yet: only a viewer the PC says has proved its code or password gets them (see below)
      host.send(JSON.stringify({ t: "join", from: tag }));
    } else {
      server.send(JSON.stringify({ t: "offline" }));
      server.close(4004, "offline");
    }
    return new Response(null, { status: 101, webSocket: client });
  }

  async webSocketMessage(ws, message) {
    if (typeof message !== "string" || message.length > MAX) return;
    let msg;
    try {
      msg = JSON.parse(message);
    } catch {
      return;
    }
    const tags = this.ctx.getTags(ws);
    if (tags.includes("host")) {
      // { to: <viewer>, m: <message>, close?: true }
      if (msg.t === "ping") {
        ws.serializeAttachment({ ...(ws.deserializeAttachment() || {}), heard: Date.now() });
        return ws.send('{"t":"pong"}');
      }
      if (typeof msg.to !== "string" || !msg.to.startsWith("c-")) return;
      for (const v of this.ctx.getWebSockets(msg.to)) {
        // { ice: true }: the PC checked this viewer's proof of the code or the password; its TURN servers (when a
        // key is configured, ice.js) go first, once per viewer
        if (msg.ice === true && !(v.deserializeAttachment() || {}).ice) {
          v.serializeAttachment({ ice: true });
          const ice = await iceServers(this.env);
          if (ice) v.send(JSON.stringify({ t: "ice", iceServers: ice }));
        }
        if (msg.m !== undefined) v.send(JSON.stringify(msg.m));
        if (msg.close) v.close(4001, "closed by the PC");
      }
      return;
    }
    const from = tags.find((t) => t.startsWith("c-"));
    const src = (tags.find((t) => t.startsWith("src:")) || "src:").slice(4);
    const host = this.host();
    if (!host) {
      ws.send(JSON.stringify({ t: "offline" }));
      return;
    }
    host.send(JSON.stringify({ from, src, m: msg }));
  }

  async webSocketClose(ws, code) {
    const tags = this.ctx.getTags(ws);
    if (tags.includes("host")) {
      // (an old connection that ends while the PC is here with a newer one: nothing changed)
      if (!this.host(ws)) for (const v of this.ctx.getWebSockets("viewer")) v.send(JSON.stringify({ t: "offline" }));
    } else {
      const from = tags.find((t) => t.startsWith("c-"));
      this.host()?.send(JSON.stringify({ t: "gone", from }));
    }
    try {
      ws.close(code === 1005 ? 1000 : code, "bye");
    } catch {
      // already closed
    }
  }

  async webSocketError(ws) {
    await this.webSocketClose(ws, 1011);
  }
}
