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
    kids: [], append(...k) { this.kids.push(...k); }, replaceChildren(...k) { this.kids = k; },
    getBoundingClientRect: () => ({ left: 0, top: 0, width: 100, height: 100 }), clientWidth: 100, clientHeight: 100,
  };
}

// a clock the test moves: the page's timers and its Date
function handClock() {
  const c = { now: 1_000_000, list: new Map(), n: 0 };
  c.set = (f, ms = 0) => (c.list.set(++c.n, { f, at: c.now + ms }), c.n);
  c.clear = (id) => c.list.delete(id);
  // `ms` later: what is due is called in its order (`asleep`: the page was frozen, everything is late at once)
  c.go = async (ms, asleep) => {
    const end = c.now + ms;
    if (asleep) c.now = end;
    for (;;) {
      const next = [...c.list].filter(([, t]) => t.at <= end).sort((a, b) => a[1].at - b[1].at)[0];
      if (!next) break;
      c.list.delete(next[0]);
      if (!asleep) c.now = Math.max(c.now, next[1].at);
      next[1].f();
      await tick();
    }
    c.now = end;
  };
  return c;
}

// one page load; `languages`: the browser's; `hash`: the QR code's part of the address; `clock`: one of `handClock`
async function load({ languages = ['en-US'], hash = '#123456789.abcd2345', file = viewerPath, clock = null } = {}) {
  const win = {};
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
    createDataChannel(label) { const ch = { label, readyState: 'connecting', sent: [], bufferedAmount: 0, send(m) { ch.sent.push(typeof m === 'string' ? JSON.parse(m) : m); }, close() {} }; (this.channels ||= {})[label] = ch; return ch; }
    async createOffer() { return { type: 'offer', sdp: 'v=0\r\n' }; }
    async setLocalDescription(d) { this.localDescription = d; }
    async setRemoteDescription(d) { this.remoteDescription = d; }
    close() {}
  }
  const sandbox = {
    document: doc, navigator: { languages, language: languages[0], userAgent: 'Test' },
    location: { hash, protocol: 'https:', host: 'relay.test', pathname: '/' }, history: { replaceState() {} },
    WebSocket: FakeWebSocket, RTCPeerConnection: FakePeer, TextEncoder, crypto, performance, console,
    setTimeout, clearTimeout, setInterval: () => 0, Blob, URL: { createObjectURL: (b) => b, revokeObjectURL() {} }, createImageBitmap: async () => ({ close() {} }),
    addEventListener: (t, f) => ((win[t] ||= []).push(f)),
    ...(clock ? { setTimeout: clock.set, clearTimeout: clock.clear, Date: { now: () => clock.now } } : {}),
  };
  const context = vm.createContext(sandbox);
  sandbox.window = vm.runInContext('this', context);
  const dir = new URL('../public/', import.meta.url);
  for (const f of ['words.js', 'choose.js', 'keys.js']) {
    try { vm.runInContext(src(new URL(f, dir)), context, { filename: f }); } catch { /* the page as it was had no words.js */ }
  }
  vm.runInContext(src(file), context, { filename: 'viewer.js' });
  return { els, sockets, peers, doc, context, win, view: () => context.__viewer() };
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

// ---- a session that is on, played by the test ----
const bytes = (...b) => new Uint8Array(b).buffer;
const until = async (f) => { for (let i = 0; i < 200 && !f(); i++) await new Promise((r) => setTimeout(r, 5)); return f(); };
const OPEN = { ...CHALLENGE, proof: true };
/// The relay's link `n` of the page, taken to the point named: "hello", "proof", "offer", "wait".
async function upTo(p, n, point) {
  const ws = p.sockets[n];
  const say = (m) => ws.onmessage({ data: JSON.stringify(m) });
  ws.onopen();
  if (point === 'hello') return ws;
  await say(OPEN);
  await until(() => ws.sent.some((m) => m.t === 'proof'));
  if (point === 'proof') return ws;
  await say({ t: 'go' });
  await until(() => ws.sent.some((m) => m.t === 'offer'));
  if (point === 'wait') await say({ t: 'wait' });
  return ws;
}
/// Link `n` on, with a picture of 100 × 100 (one pixel of the PC for one of the page).
async function link(p, n = 0, can = {}) {
  await upTo(p, n, 'offer');
  const { screen, input } = p.peers.at(-1).channels;
  input.readyState = 'open';
  input.onopen();
  input.onmessage({ data: JSON.stringify({ t: 'can', clip: true, ...can, back: '11'.repeat(32), secs: 180 }) });
  screen.onmessage({ data: bytes(2, 1, 0, 0, 0, 100, 0, 100, 0, 0, 0, 0, 0, 0) });
  await until(() => p.view().w === 100);
  input.sent.length = 0;
  return { screen, input };
}
const finger = (x, y) => ({ clientX: x, clientY: y });
const touchOn = (p, type, on, changed = on) => (p.els.screen.handlers[type] || []).forEach((f) => f({ preventDefault() {}, touches: on, changedTouches: changed }));
const buttonsOf = (input) => input.sent.filter((m) => m.t === 'mb').map((m) => `${m.b} ${m.d ? 'down' : 'up'} ${m.x},${m.y}`);

// a touch that the phone takes away (a call, the notifications): the drag ends where it began, nothing stays pressed
{
  const clock = handClock();
  const p = await load({ clock });
  const { input } = await link(p);
  touchOn(p, 'touchstart', [finger(20, 20)]);
  touchOn(p, 'touchmove', [finger(60, 60)]);
  touchOn(p, 'touchcancel', [], [finger(60, 60)]);
  ok(same(buttonsOf(input), ['0 down 20,20', '0 up 20,20']), 'a drag the phone interrupts is let go where it began', buttonsOf(input));
  input.sent.length = 0;
  touchOn(p, 'touchmove', [finger(70, 70)]);
  touchOn(p, 'touchstart', [finger(50, 50)]);
  touchOn(p, 'touchend', [], [finger(50, 50)]);
  ok(same(buttonsOf(input), ['0 down 50,50', '0 up 50,50']), 'the next tap is one click', buttonsOf(input));
  input.sent.length = 0;
  touchOn(p, 'touchstart', [finger(30, 30)]);
  touchOn(p, 'touchcancel', [], [finger(30, 30)]);
  await clock.go(1000);
  ok(buttonsOf(input).length === 0, 'a touch taken away is no long press', buttonsOf(input));
  // the same when the page loses the focus in the middle of a drag, and when the end of a touch was never told
  touchOn(p, 'touchstart', [finger(20, 20)]);
  touchOn(p, 'touchmove', [finger(60, 60)]);
  p.win.blur.forEach((f) => f({}));
  ok(same(buttonsOf(input), ['0 down 20,20', '0 up 20,20']), 'a page that loses the focus lets the drag go', buttonsOf(input));
  input.sent.length = 0;
  touchOn(p, 'touchstart', [finger(20, 20)]);
  touchOn(p, 'touchmove', [finger(60, 60)]);
  touchOn(p, 'touchstart', [finger(40, 40)]);
  ok(same(buttonsOf(input), ['0 down 20,20', '0 up 20,20']), 'a new touch never finds the button pressed', buttonsOf(input));
  touchOn(p, 'touchend', [], [finger(40, 40)]);
  input.sent.length = 0;
  // as before: an ordinary drag ends where the finger leaves, a second finger ends it where it began
  touchOn(p, 'touchstart', [finger(20, 20)]);
  touchOn(p, 'touchmove', [finger(60, 60)]);
  touchOn(p, 'touchend', [], [finger(60, 60)]);
  touchOn(p, 'touchstart', [finger(20, 20)]);
  touchOn(p, 'touchmove', [finger(60, 60)]);
  touchOn(p, 'touchstart', [finger(60, 60), finger(80, 60)]);
  touchOn(p, 'touchend', [], [finger(60, 60)]);
  ok(same(buttonsOf(input), ['0 down 20,20', '0 up 60,60', '0 down 20,20', '0 up 20,20']), 'the end of a drag and the second finger, as before', buttonsOf(input));
}

// the side buttons are for the PC: the browser does not go back at their release; its own bar keeps its clicks
{
  const p = await load();
  const { input } = await link(p);
  const mouse = (b) => ({ button: b, clientX: 10, clientY: 10, kept: true, preventDefault() { this.kept = false; } });
  p.els.screen.handlers.mousedown[0](mouse(3));
  const up = mouse(3), other = mouse(0);
  p.win.mouseup[0](up);
  p.win.mouseup[0](other);
  ok(!up.kept && other.kept && same(buttonsOf(input), ['3 down 10,10', '3 up 10,10']), 'the Back button is the PC\'s, press and release', [up.kept, other.kept, buttonsOf(input)]);
}

// "the PC shows its lock screen": gone with the link, said again by the PC when it still does
{
  const clock = handClock();
  const p = await load({ clock });
  let c = await link(p);
  c.screen.onmessage({ data: bytes(6, 1) });
  ok(p.view().covered, 'the lock screen of the PC is said');
  p.context.__cut();
  ok(!p.view().covered && p.view().coming, 'the link is cut: nothing is said of the PC\'s screen any more', p.view());
  await clock.go(400);
  c = await link(p, 1);
  ok(p.view().linked && !p.view().covered, 'back on a PC unlocked meanwhile: no banner', p.view());
  c.screen.onmessage({ data: bytes(6, 1) });
  ok(p.view().covered, 'back on a PC still locked: said again', p.view());
}

// the PC stops answering after a step: the page gives up, whatever the step
for (const [point, before, after] of [['hello', 11, 13], ['proof', 14, 16], ['offer', 19, 21], ['wait', 64, 76]]) {
  const clock = handClock();
  const p = await load({ clock });
  await upTo(p, 0, point);
  await clock.go(before * 1000);
  const el = (id) => p.doc.getElementById(id);
  const still = p.view().status, waiting = !!el('go').disabled;
  await clock.go((after - before) * 1000);
  ok(waiting && !el('go').disabled && !el('connect').hidden && /not reachable/.test(p.view().status), `silence after ${point}: still waiting at ${before} s, given up at ${after} s`, [still, waiting, p.view()]);
}
{
  // an answer in time ends that wait: only the 15 s of the link itself count
  const clock = handClock();
  const p = await load({ clock });
  const ws = await upTo(p, 0, 'wait');
  await clock.go(59_000);
  const key = await crypto.subtle.importKey('raw', await crypto.subtle.digest('SHA-256', new TextEncoder().encode('plume-viewer code\n123456789\nabcd2345')), { name: 'HMAC', hash: 'SHA-256' }, false, ['sign']);
  const nv = ws.sent.find((m) => m.t === 'hello').nv;
  const mac = Buffer.from(await crypto.subtle.sign('HMAC', key, new TextEncoder().encode(`answer\n${nv}\n${OPEN.nh}\nSDP`))).toString('hex');
  await ws.onmessage({ data: JSON.stringify({ t: 'answer', sdp: 'SDP', mac }) });
  ok(p.peers[0].remoteDescription, 'a yes after 59 s is still a yes', p.view());
  await clock.go(14_000);
  ok(p.view().waiting, 'the link has its 15 s', p.view());
  await clock.go(2000);
  ok(/direct|link|connect/i.test(p.view().status) && !/not reachable/.test(p.view().status), 'then the page says there is no link', p.view());
}
{
  // the phone slept while the person said yes: the message that waits is read before the page gives up
  const clock = handClock();
  const p = await load({ clock });
  const ws = await upTo(p, 0, 'wait');
  await clock.go(90_000, true);
  ok(!p.sockets[0].closed && p.view().waiting, 'a page that wakes up late looks first at what came', p.view());
  {
    const c2 = handClock(), q = await load({ clock: c2 });
    await upTo(q, 0, 'wait');
    await c2.go(90_000, true);
    await c2.go(20_000, true);
    ok(/not reachable/.test(q.view().status), 'nothing came: it gives up, even late again', q.view());
  }
  await ws.onmessage({ data: JSON.stringify({ t: 'refused', why: 'denied' }) });
  ok(/refused|said no|declined|denied/i.test(p.view().status), 'and reads it', p.view());
}
{
  // coming back after a cut: a try nobody answers makes place for the next one
  const clock = handClock();
  const p = await load({ clock });
  await link(p);
  p.context.__cut();
  await clock.go(400);
  await upTo(p, 1, 'proof');
  await clock.go(16_000);
  await clock.go(5000);
  ok(p.sockets.length === 3 && p.view().coming, 'a silent try to come back is followed by another', [p.sockets.length, p.view()]);
  await link(p, 2);
  ok(p.view().linked, 'which links', p.view());
}

// ---- files ----
{
  // an app that does not know them: no channel, no button
  const p = await load();
  await link(p);
  ok(!p.peers[0].channels.files && (p.els.filesbtn?.hidden ?? true), 'a PC that cannot exchange files: nothing of it shows', Object.keys(p.peers[0].channels));
}
const sheet = (p, f) => p.els.files.handlers.click[0]({ target: { closest: () => ({ dataset: { f } }) } });
const pick = (p, files) => { p.els.filepick.files = files; p.els.filepick.handlers.change[0]({}); };
const saidOn = (p) => p.els.filesay.textContent;
async function withFiles(p, n = 0) {
  await link(p, n, { files: true });
  const c = p.peers.at(-1).channels.files;
  c.readyState = 'open';
  c.onopen();
  c.say = (m) => c.onmessage({ data: JSON.stringify(m) });
  c.texts = () => c.sent.filter((m) => m.t);
  c.count = () => c.sent.filter((m) => !m.t).reduce((a, m) => a + m.byteLength, 0);
  return c;
}
{
  // to the PC: asked first, never far ahead of what the PC wrote, whole
  const p = await load();
  const c = await withFiles(p);
  ok(p.els.filesbtn.hidden === false, 'the button shows once the channel is open');
  const data = new Uint8Array(3_000_000).map((_, i) => i * 7);
  pick(p, [new File([data], 'a.bin'), new File([], 'empty.txt'), new File(['end'], 'b.txt')]);
  ok(same(c.sent, [{ t: 'put', id: 'p1', files: [{ n: 'a.bin', s: 3_000_000 }, { n: 'empty.txt', s: 0 }, { n: 'b.txt', s: 3 }] }]) && /accept/.test(saidOn(p)), 'files are announced, nothing leaves before the yes', c.sent);
  c.say({ t: 'take', id: 'other' });
  await tick();
  ok(c.count() === 0, 'an answer about another transfer changes nothing');
  c.say({ t: 'take', id: 'p1' });
  await until(() => c.count() > 1 << 20);
  await new Promise((r) => setTimeout(r, 40));
  ok(c.count() <= (1 << 20) + 16384, 'at most 1 MB ahead of the PC', c.count());
  for (let n = 0; n < 3_000_003 && c.count() < 3_000_003;) { n = c.count(); c.say({ t: 'got', id: 'p1', n }); await until(() => c.count() > n); }
  const all = Buffer.concat(c.sent.filter((m) => !m.t).map((b) => Buffer.from(b)));
  ok(all.length === 3_000_003 && all.subarray(0, 3_000_000).equals(Buffer.from(data)) && all.subarray(3_000_000).toString() === 'end', 'then every byte, in order', all.length);
  ok(c.sent.filter((m) => !m.t).every((m) => m.byteLength <= 16384), 'in small pieces');
  c.say({ t: 'done', id: 'p1' });
  ok(/Downloads.*a\.bin, empty\.txt \+1 \(2\.9 MB\)/.test(saidOn(p)), 'and it says where they are', saidOn(p));
  // a no, a stop on either side
  pick(p, [new File(['x'], 'x')]);
  c.say({ t: 'no', id: 'p2', why: 'denied' });
  ok(/did not take/.test(saidOn(p)) && p.els.filesend.hidden === false, 'a no is said, and another try is possible', saidOn(p));
  pick(p, [new File([data], 'x')]);
  c.say({ t: 'take', id: 'p3' });
  await until(() => c.count() > 3_100_000);
  sheet(p, 'stop');
  const n = c.count();
  c.say({ t: 'got', id: 'p3', n: 500_000 });
  await new Promise((r) => setTimeout(r, 40));
  ok(c.texts().at(-1).t === 'stop' && c.count() === n, 'Stop stops at once', c.texts().at(-1));
  pick(p, [new File(['x'], 'x'), ...Array(50).fill(new File(['x'], 'x'))]);
  ok(/50/.test(saidOn(p)) && c.texts().at(-1).t === 'stop', 'too many are not even asked about', saidOn(p));
}
{
  // from the PC: nothing without a yes here, then a name to tap for each file
  const p = await load();
  const c = await withFiles(p);
  p.els.files.hidden = true;
  c.say({ t: 'give', id: 'pc1', files: [{ n: 'photo.jpg', s: 5 }, { n: 'none', s: 0 }, { n: 'b', s: 20_000 }] });
  ok(!p.els.files.hidden && /photo\.jpg, none \+1/.test(saidOn(p)) && c.sent.length === 0, 'what the PC offers is shown, and waits', saidOn(p));
  c.onmessage({ data: new ArrayBuffer(9) });
  sheet(p, 'take');
  ok(same(c.sent, [{ t: 'ok', id: 'pc1' }]), 'a yes', c.sent);
  const all = Buffer.concat([Buffer.from('hello'), Buffer.alloc(20_000, 7)]);
  for (let i = 0; i < all.length; i += 3_000) c.onmessage({ data: new Uint8Array(all.subarray(i, i + 3_000)).buffer });
  const links = p.els.filelist.kids.map((li) => li.kids[0]);
  ok(same(c.sent.at(-1), { t: 'have', id: 'pc1' }) && same(links.map((a) => a.download), ['photo.jpg', 'none', 'b']), 'all came: said to the PC, one link per file', links.map((a) => a.download));
  const got = await Promise.all(links.map((a) => a.href.arrayBuffer()));
  ok(Buffer.from(got[0]).toString() === 'hello' && got[1].byteLength === 0 && Buffer.from(got[2]).equals(all.subarray(5)), 'each with its own bytes');
  // the session ends: what is not saved yet stays in sight
  p.peers[0].channels.screen.onmessage({ data: bytes(4) });
  ok(!p.els.files.hidden && !p.els.connect.hidden, 'the end of the session does not lose them');
}
{
  // a no; a link that is cut in the middle; files picked while it is away leave once it is back
  const clock = handClock();
  const p = await load({ clock });
  let c = await withFiles(p);
  c.say({ t: 'give', id: 'pc1', files: [{ n: 'a', s: 5 }] });
  sheet(p, 'close');
  ok(same(c.sent, [{ t: 'no', id: 'pc1' }]), 'closing what is offered is a no', c.sent);
  c.say({ t: 'give', id: 'pc2', files: [{ n: 'a', s: 5 }] });
  sheet(p, 'take');
  p.context.__cut();
  ok(/stopped/.test(saidOn(p)) && p.els.filesbtn.hidden, 'a cut link stops the transfer, and says so', saidOn(p));
  pick(p, [new File(['late'], 'late.txt')]);
  await clock.go(400);
  c = await withFiles(p, 1);
  ok(same(c.sent.map((m) => [m.t, m.files.length]), [['put', 1]]), 'files picked meanwhile are announced once back', c.sent);
}

console.log(`\n${pass} passed, ${fail} failed`);
process.exit(fail ? 1 : 0);
