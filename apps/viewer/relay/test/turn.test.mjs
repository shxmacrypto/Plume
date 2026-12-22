// The relay hands TURN servers, when a key is configured, to a viewer the PC says proved its secret. Against a local relay started with a fake
// TURN service (never Cloudflare's):
//   wrangler dev --port 48980 --var TURN_KEY_ID:fake-key --var TURN_KEY_API_TOKEN:fake-token \
//                --var TURN_API:http://127.0.0.1:48981/v1/turn/keys
//   node test/turn.test.mjs http://127.0.0.1:48980
// The fake TURN service is this script (127.0.0.1:48981).
import { createServer } from 'node:http';

const base = process.argv[2] || 'http://127.0.0.1:48980';
const wsBase = base.replace(/^http/, 'ws');
let pass = 0, fail = 0;
const ok = (c, name, got) => { if (c) { pass++; console.log('ok  ', name); } else { fail++; console.log('FAIL', name, got === undefined ? '' : JSON.stringify(got)); } };

let mode = 'ok';
const seen = [];
const SERVERS = [{ urls: ['stun:stun.example.test:3478', 'turn:turn.example.test:3478?transport=udp', 'turn:turn.example.test:53?transport=udp'], username: 'fake-user', credential: 'fake-pass' }];
const fake = createServer((req, res) => {
  let body = '';
  req.on('data', (d) => (body += d));
  req.on('end', () => {
    seen.push({ url: req.url, auth: req.headers.authorization });
    if (mode === 'fail') { res.writeHead(503); return res.end(); }
    res.writeHead(201, { 'content-type': 'application/json' });
    res.end(JSON.stringify({ iceServers: SERVERS }));
  });
});
await new Promise((r) => fake.listen(48981, '127.0.0.1', r));

function open(path) {
  return new Promise((res) => {
    const ws = new WebSocket(wsBase + path);
    const inbox = [];
    const waiters = [];
    ws.onmessage = (e) => { const m = JSON.parse(e.data); const w = waiters.shift(); w ? w(m) : inbox.push(m); };
    ws.next = (ms = 3000) => new Promise((r, j) => { if (inbox.length) return r(inbox.shift()); const t = setTimeout(() => j(new Error('timeout')), ms); waiters.push((m) => { clearTimeout(t); r(m); }); });
    ws.onopen = () => res({ ws, ok: true });
    ws.onerror = () => res({ ws, ok: false });
  });
}
const id = String(100000000 + Math.floor(Math.random() * 899999999));
const token = 'a'.repeat(40) + Math.random().toString(16).slice(2);
const want = [{ urls: ['stun:stun.example.test:3478', 'turn:turn.example.test:3478?transport=udp'], username: 'fake-user', credential: 'fake-pass' }];
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

// nobody home: offline, and no credentials are made for nothing
const lone = await open('/ws/join?id=' + id);
ok((await lone.ws.next()).t === 'offline', 'offline when no PC');
ok(seen.length === 0, 'no PC: the TURN service is not asked', seen);

const host = await open('/ws/host?id=' + id + '&token=' + token);
ok(host.ok, 'host claims the ID');
const v = await open('/ws/join?id=' + id);
const join = await host.ws.next().catch((e) => ({ error: e.message }));
ok(join.t === 'join' && typeof join.from === 'string' && !('ice' in join), 'a plain join: no TURN servers for anyone yet', join);
ok(seen.length === 0, 'joining alone never asks the TURN service', seen);
// the viewer is only greeted by the PC: no ice before the PC says it proved its secret
v.ws.send(JSON.stringify({ t: 'hello', name: 'test', nv: '00' }));
const hello = await host.ws.next();
ok(hello.from === join.from && hello.m.t === 'hello', 'messages still forwarded', hello);
host.ws.send(JSON.stringify({ to: join.from, m: { t: 'challenge' } }));
const c = await v.ws.next().catch((e) => ({ error: e.message }));
ok(c.t === 'challenge', 'the challenge comes without TURN servers', c);
// the PC checked the proof: the TURN servers first, then its message, once per viewer
host.ws.send(JSON.stringify({ to: join.from, m: { t: 'go' }, ice: true }));
const first = await v.ws.next().catch((e) => ({ error: e.message }));
ok(first.t === 'ice' && same(first.iceServers, want), 'after the proof, the viewer gets the TURN servers', first);
const go = await v.ws.next().catch((e) => ({ error: e.message }));
ok(go.t === 'go', 'then the PC\'s message', go);
ok(seen.length === 1 && seen[0].url === '/v1/turn/keys/fake-key/credentials/generate-ice-servers' && seen[0].auth === 'Bearer fake-token', 'asked with the configured key', seen);
host.ws.send(JSON.stringify({ to: join.from, m: { t: 'go' }, ice: true }));
const again = await v.ws.next().catch((e) => ({ error: e.message }));
ok(again.t === 'go' && seen.length === 1, 'asked twice: no second set of credentials', again);

// the TURN service fails: the viewer goes on with STUN alone
mode = 'fail';
const v2 = await open('/ws/join?id=' + id);
const join2 = await host.ws.next().catch((e) => ({ error: e.message }));
host.ws.send(JSON.stringify({ to: join2.from, m: { t: 'go' }, ice: true }));
const c2 = await v2.ws.next().catch((e) => ({ error: e.message }));
ok(c2.t === 'go', 'service down: no ice message, the PC\'s message comes', c2);

for (const s of [lone, host, v, v2]) try { s.ws.close(); } catch {}
fake.closeAllConnections();
fake.close();
console.log(`\n${pass} passed, ${fail} failed`);
// let the sockets close before leaving (Node on Windows aborts when it exits in the middle of a close)
setTimeout(() => process.exit(fail ? 1 : 0), 300);
