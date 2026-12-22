// The viewer page itself (viewer.js), run in Node with a stand-in for the browser: its language, the ICE servers its
// WebRTC link uses. Run: node test/page.test.mjs [path of viewer.js]
import { readFileSync } from 'node:fs';
import vm from 'node:vm';

const viewerPath = process.argv[2] || new URL('../public/viewer.js', import.meta.url);
const src = (p) => readFileSync(p, 'utf8');
let pass = 0, fail = 0;
const ok = (c, name, got) => { if (c) { pass++; console.log('ok  ', name); } else { fail++; console.log('FAIL', name, got === undefined ? '' : JSON.stringify(got)); } };
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const tick = () => new Promise((r) => setTimeout(r, 0));

function element(id) {
  const handlers = {};
  const classes = new Set();
  const noop = () => {};
  const ctx2d = new Proxy({}, { get: (o, k) => (k in o ? o[k] : noop), set: (o, k, v) => ((o[k] = v), true) });
  return {
    id, value: '', textContent: '', title: '', hidden: false, disabled: false, dataset: {}, attrs: {}, handlers,
    classList: { add: (c) => classes.add(c), remove: (c) => classes.delete(c), toggle: (c, on) => (on ?? !classes.has(c)) ? classes.add(c) : classes.delete(c), contains: (c) => classes.has(c) },
    addEventListener: (t, f) => ((handlers[t] ||= []).push(f)),
    setAttribute(k, v) { this.attrs[k] = String(v); },
    getContext: () => ctx2d, focus: noop, click: noop, closest: () => null, querySelector: () => null,
    getBoundingClientRect: () => ({ left: 0, top: 0, width: 100, height: 100 }), clientWidth: 100, clientHeight: 100,
  };
}

// one page load; `languages`: the browser's; `hash`: the QR code's part of the address
async function load({ languages = ['en-US'], hash = '#123456789.abcd2345', file = viewerPath } = {}) {
  const els = {};
  const sockets = [];
  const peers = [];
  const doc = {
    documentElement: { lang: '', style: { setProperty() {} } }, visibilityState: 'visible', fullscreenElement: null,
    getElementById: (id) => (els[id] ||= element(id)),
    createElement: () => element('canvas'),
    querySelectorAll: () => [], querySelector: () => element('q'), addEventListener: () => {},
  };
  class FakeWebSocket {
    constructor(url) { this.url = url; this.sent = []; sockets.push(this); }
    send(s) { this.sent.push(JSON.parse(s)); }
    close() { this.closed = true; }
  }
  class FakePeer {
    constructor(config) { this.config = config; this.iceGatheringState = 'complete'; peers.push(this); }
    createDataChannel(label) { const ch = { label, readyState: 'connecting', sent: [], send(m) { ch.sent.push(JSON.parse(m)); }, close() {} }; (this.channels ||= {})[label] = ch; return ch; }
    async createOffer() { return { type: 'offer', sdp: 'v=0\r\n' }; }
    async setLocalDescription(d) { this.localDescription = d; }
    async setRemoteDescription(d) { this.remoteDescription = d; }
    close() {}
  }
  const sandbox = {
    document: doc, navigator: { languages, language: languages[0], userAgent: 'Test' },
    location: { hash, protocol: 'https:', host: 'relay.test', pathname: '/' }, history: { replaceState() {} },
    WebSocket: FakeWebSocket, RTCPeerConnection: FakePeer, TextEncoder, crypto, performance, console,
    setTimeout, clearTimeout, setInterval: () => 0, Blob, createImageBitmap: async () => ({ close() {} }),
    addEventListener: () => {},
  };
  const context = vm.createContext(sandbox);
  sandbox.window = vm.runInContext('this', context);
  const dir = new URL('../public/', import.meta.url);
  for (const f of ['words.js', 'choose.js', 'keys.js']) {
    try { vm.runInContext(src(new URL(f, dir)), context, { filename: f }); } catch { /* the page as it was had no words.js */ }
  }
  vm.runInContext(src(file), context, { filename: 'viewer.js' });
  return { els, sockets, peers, doc, context };
}

// the relay and the PC, played by the test
async function signal(page, ...msgs) {
  const ws = page.sockets[0];
  ws.onopen && ws.onopen();
  for (const m of msgs) { await ws.onmessage({ data: JSON.stringify(m) }); await tick(); }
  for (let i = 0; i < 50 && !ws.sent.some((m) => m.t === 'offer'); i++) await new Promise((r) => setTimeout(r, 10));
  return ws;
}
const CHALLENGE = { t: 'challenge', nh: 'ab'.repeat(16), salt: '', modes: ['code'] };
const TURN = [{ urls: ['stun:stun.example.test:3478', 'turn:turn.example.test:3478?transport=udp'], username: 'u', credential: 'c' }];

// languages
for (const [langs, lang, word] of [[['de-DE', 'en'], 'de', 'Verbindung mit 123 456 789'], [['ja-JP'], 'ja', '123 456 789 に接続'], [['pt-BR'], 'pt', 'Conectando a 123 456 789'], [['fr-FR'], 'fr', 'Connexion à 123 456 789'], [['ru-RU'], 'en', 'Connecting to 123 456 789']]) {
  const p = await load({ languages: langs });
  ok(p.doc.documentElement.lang === lang && p.els.status.textContent.startsWith(word), `${langs[0]}: page in ${lang}`, [p.doc.documentElement.lang, p.els.status.textContent]);
}

// ICE servers
{
  const p = await load();
  const ws = await signal(p, { t: 'ice', iceServers: TURN }, CHALLENGE);
  ok(ws.url === 'wss://relay.test/ws/join?id=123456789', 'joins the ID of the QR code', ws.url);
  ok(p.peers.length === 1 && same(p.peers[0].config.iceServers, TURN), 'the relay\'s TURN servers are used', p.peers[0] && p.peers[0].config);
  ok(ws.sent.some((m) => m.t === 'offer' && m.mode === 'code' && /^[0-9a-f]{64}$/.test(m.mac)), 'a signed offer is sent', ws.sent);
}
{
  const p = await load();
  await signal(p, CHALLENGE);
  const cfg = p.peers[0] && p.peers[0].config;
  ok(cfg && cfg.iceServers.length === 1 && cfg.iceServers[0].urls.every((u) => u.startsWith('stun:')), 'no ice message: STUN alone, as before', cfg);
}
{
  const p = await load();
  await signal(p, { t: 'ice', iceServers: 'junk' }, CHALLENGE);
  const cfg = p.peers[0] && p.peers[0].config;
  ok(cfg && cfg.iceServers[0].urls.every((u) => u.startsWith('stun:')), 'a bad ice message is ignored', cfg);
}

// a PC that asks for a proof first: no offer before its "go"; the TURN servers come with it
{
  const p = await load();
  const ws = p.sockets[0];
  ws.onopen && ws.onopen();
  await ws.onmessage({ data: JSON.stringify({ ...CHALLENGE, proof: true }) });
  for (let i = 0; i < 50 && !ws.sent.some((m) => m.t === 'proof'); i++) await new Promise((r) => setTimeout(r, 10));
  ok(ws.sent.some((m) => m.t === 'proof' && m.mode === 'code' && /^[0-9a-f]{64}$/.test(m.mac)), 'the secret is proved first', ws.sent);
  ok(!ws.sent.some((m) => m.t === 'offer') && p.peers.length === 0, 'no offer and no link before the PC says go', ws.sent);
  await signal(p, { t: 'ice', iceServers: TURN }, { t: 'go' });
  ok(ws.sent.some((m) => m.t === 'offer'), 'then the signed offer', ws.sent);
  ok(p.peers.length === 1 && same(p.peers[0].config.iceServers, TURN), 'with the TURN servers given after the proof', p.peers[0] && p.peers[0].config);
}

// the PC's screens: "Next screen" shows only when it has several, and asks the PC for the next one
{
  const p = await load();
  await signal(p, CHALLENGE);
  const { screen, input } = p.peers[0].channels;
  input.readyState = 'open';
  const msg = (...b) => new Uint8Array(b).buffer;
  screen.onmessage({ data: msg(5, 0, 1) });
  const btn = p.els.screens;
  ok(btn !== undefined, 'the page has a screens button');
  ok(btn && btn.hidden === true, 'one screen: no "Next screen"', btn && btn.hidden);
  screen.onmessage({ data: msg(5, 0, 2) });
  ok(btn && btn.hidden === false && btn.textContent === '1/2', 'two screens: "Next screen" shows 1/2', btn && [btn.hidden, btn.textContent]);
  const handler = p.els.bar.handlers.click && p.els.bar.handlers.click[0];
  handler && handler({ target: { closest: () => ({ dataset: { a: 'screen' }, classList: { toggle() {} } }) } });
  ok(input.sent.some((m) => m.t === 'screen'), 'a tap asks the PC for the next screen', input.sent);
  screen.onmessage({ data: msg(5, 1, 2) });
  ok(btn && btn.textContent === '2/2', 'then shows 2/2', btn && btn.textContent);
}

console.log(`\n${pass} passed, ${fail} failed`);
process.exit(fail ? 1 : 0);
