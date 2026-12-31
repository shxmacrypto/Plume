/* Plume Viewer, the viewer side (phone or browser).
 *
 * 1. The relay (this site) puts us in touch with the PC whose ID was given.
 * 2. We prove to the PC that we know its one-time code or its password, without sending it: both sides derive a key
 *    from it and sign the WebRTC offer and answer with it (HMAC-SHA256). The relay passes the signatures along.
 *    It is trusted all the same: it serves this very page (a changed page could read what is typed), and one signed
 *    offer lets whoever runs it search the one-time codes offline (they are short) or try passwords from a list.
 * 3. WebRTC then links us directly (encrypted with DTLS, whose fingerprints are in the signed offer and answer).
 *    The PC sends its screen as JPEG tiles of what changed; we send the mouse, the touches and the keyboard.
 */
'use strict';
const $ = (id) => document.getElementById(id);
// the texts, in the browser's language (words.js: the eleven languages of Plume)
const LANG = pickLang(navigator.languages && navigator.languages.length ? navigator.languages : [navigator.language]);
const T = WORDS.en;
const t = (k, v = {}) => textOf(LANG, k, v);
document.documentElement.lang = LANG;
document.querySelectorAll('[data-i]').forEach((e) => (e.textContent = t(e.dataset.i)));
document.querySelectorAll('[data-i-title]').forEach((e) => e.setAttribute('aria-label', (e.title = t(e.dataset.iTitle))));
document.querySelectorAll('[data-i-aria]').forEach((e) => e.setAttribute('aria-label', t(e.dataset.iAria)));
document.querySelectorAll('[data-i-hint]').forEach((e) => (e.placeholder = t(e.dataset.iHint)));
const MAC = /Mac|iPhone|iPad/.test(navigator.userAgent);

/* ---------- small crypto helpers (WebCrypto) ---------- */
const enc = new TextEncoder();
const hex = (buf) => [...new Uint8Array(buf)].map((b) => b.toString(16).padStart(2, '0')).join('');
const unhex = (h) => new Uint8Array((h.match(/../g) || []).map((x) => parseInt(x, 16)));
const rand = (n) => hex(crypto.getRandomValues(new Uint8Array(n)));
async function keyFor(mode, id, secret, saltHex) {
  let raw;
  if (mode === 'back') {
    raw = unhex(secret); // the ticket this PC gave us over the link that was cut
  } else if (mode === 'password') {
    const base = await crypto.subtle.importKey('raw', enc.encode(secret), 'PBKDF2', false, ['deriveBits']);
    raw = await crypto.subtle.deriveBits({ name: 'PBKDF2', hash: 'SHA-256', salt: unhex(saltHex), iterations: 100000 }, base, 256);
  } else {
    raw = await crypto.subtle.digest('SHA-256', enc.encode('plume-viewer code\n' + id + '\n' + secret.toLowerCase().replace(/[\s-]/g, '')));
  }
  return crypto.subtle.importKey('raw', raw, { name: 'HMAC', hash: 'SHA-256' }, false, ['sign', 'verify']);
}
const mac = async (key, text) => hex(await crypto.subtle.sign('HMAC', key, enc.encode(text)));

/* ---------- the form ---------- */
const digits = (s) => s.replace(/\D/g, '').slice(0, 9);
const pretty = (d) => d.replace(/(\d{3})(?=\d)/g, '$1 ');
$('pcid').addEventListener('input', (e) => (e.target.value = pretty(digits(e.target.value))));
function say(text, err) { $('status').textContent = text; $('status').classList.toggle('err', !!err); }
$('form').addEventListener('submit', (e) => {
  e.preventDefault();
  const id = digits($('pcid').value);
  if (id.length !== 9) return say(t('badId'), true);
  connect(id, $('secret').value);
});

/* ---------- the session ---------- */
let S = null; // { ws, pc, screen, input, key, ... }
const PC_CONFIG = { iceServers: [{ urls: ['stun:stun.cloudflare.com:3478', 'stun:stun.l.google.com:19302'] }] };

function deviceName() {
  const ua = navigator.userAgent;
  const os = /iPhone/.test(ua) ? 'iPhone' : /iPad/.test(ua) ? 'iPad' : /Android/.test(ua) ? 'Android' : /Windows/.test(ua) ? 'Windows' : /Mac OS/.test(ua) ? 'Mac' : /Linux/.test(ua) ? 'Linux' : '?';
  const br = /Edg\//.test(ua) ? 'Edge' : /Plume/.test(ua) ? 'Plume' : /Firefox\//.test(ua) ? 'Firefox' : /Chrome\//.test(ua) ? 'Chrome' : /Safari\//.test(ua) ? 'Safari' : 'Browser';
  return os + ' · ' + br;
}

/* `back`: the ticket of a session whose link was cut (the PC gave it over that link): nobody is asked again. */
function connect(id, secret, back) {
  if (S) return;
  $('go').disabled = true;
  if (!back) say(t('connecting', { id: pretty(id) }));
  const nv = rand(16);
  const ws = new WebSocket((location.protocol === 'https:' ? 'wss://' : 'ws://') + location.host + '/ws/join?id=' + id);
  const s = (S = { id, ws, nv, secret, back });
  // neither the relay nor the PC may leave us waiting for ever: each step sets the limit of the next one
  const limit = (text, ms = 12000, woke = false) => {
    clearTimeout(s.limit);
    const due = Date.now() + ms;
    s.limit = setTimeout(() => {
      if (S !== s) return;
      // (well past its time: this page was asleep, what came meanwhile is read first)
      if (!woke && Date.now() - due > 1000) return limit(text, 3000, true);
      fail(text());
    }, ms);
  };
  s.patience = (ms) => limit(() => (s.hidden ? t('asleep') : t('offline')), ms);
  limit(() => t('relay'));
  ws.onerror = () => { if (S === s && !s.linked) fail(t('relay')); };
  ws.onclose = () => { if (S === s && !s.linked) fail(s.lastErr || (s.hidden ? t('asleep') : t('relay'))); };
  awake(true);
  ws.onopen = () => {
    limit(() => t('offline'));
    ws.send(JSON.stringify({ t: 'hello', name: deviceName(), nv, ...(back ? { back: true } : {}) }));
  };
  ws.onmessage = async (ev) => {
    let m;
    try { m = JSON.parse(ev.data); } catch { return; }
    if (S !== s) return;
    try { await onSignal(m); } catch (e) { if (S === s) fail(String(e && e.message || e)); }
  };
}

// the screen stays on while we wait and while the session lasts (otherwise a phone that locks drops the connection)
let wake = null;
async function awake(on) {
  try {
    if (on && !wake && navigator.wakeLock && document.visibilityState === 'visible') {
      wake = await navigator.wakeLock.request('screen');
      wake.addEventListener('release', () => { wake = null; });
    } else if (!on && wake) {
      const w = wake; wake = null; await w.release();
    }
  } catch { wake = null; }
}
document.addEventListener('visibilitychange', () => {
  if (!S && again && document.visibilityState === 'visible') comeBack(0); // the phone wakes up: at once
  if (!S) return;
  if (document.visibilityState === 'hidden') { S.hidden = true; letGo(); }
  else awake(true); // the lock is released while hidden: take it again
});

// drops the connection, whatever its state
function drop(said) {
  const s = S;
  S = null;
  letGo();
  if (!s) return;
  for (const k of ['limit', 'linkTimer', 'lostTimer']) clearTimeout(s[k]);
  if (s.pc) s.pc.onconnectionstatechange = null;
  if (job) endJob('f_stopped'); // (it does not go on over another link)
  filesOn(false);
  try { s.ws.close(); } catch {}
  // (after a goodbye: a moment for it to leave)
  const close = () => { try { s.pc && s.pc.close(); } catch {} };
  if (said) setTimeout(close, 400); else close();
}

// the end: back to the form (or, for a try to come back, another try)
function fail(text, final, said) {
  if (!final && S && S.back && again) { drop(); return comeBack(); }
  drop(said);
  again = null;
  clearTimeout(backTimer);
  awake(false);
  closeClip();
  chosen = null;
  if (!kept.length) closeFiles(); // (files that came and are not saved yet stay in sight)
  $('covered').hidden = true;
  $('session').hidden = true;
  $('connect').hidden = false;
  $('go').disabled = false;
  say(text, true);
}

/* The link was cut (the phone changed network, or slept) and nobody ended the session: we come back by ourselves, with
 * the ticket the PC gave us, for as long as it waits for us. */
let again = null; // { id, key, secs, until, tries }
let backTimer = 0;
const WAITS = [300, 2000, 4000, 7000, 10000];
function lost() {
  if (!S || !S.linked) return;
  drop();
  $('covered').hidden = true; // (the PC says it again if its lock screen is still there when we are back)
  if (!again) return fail(t('ended'));
  again.until = Date.now() + again.secs * 1000;
  again.tries = 0;
  comeBack();
}
function comeBack(ms) {
  clearTimeout(backTimer);
  if (!again || Date.now() > again.until) return fail(t('ended'), true);
  showWait(t('again'));
  awake(true);
  backTimer = setTimeout(() => { if (again && !S) connect(again.id, again.key, true); }, ms ?? WAITS[Math.min(again.tries++, WAITS.length - 1)]);
}

async function onSignal(m) {
  if (!S) return;
  const s = S;
  if (m.t === 'offline') return (S.lastErr = t('offline'), fail(t('offline')));
  // the relay's TURN servers (when it has a key): they reach the PC from networks where STUN alone fails
  if (m.t === 'ice') {
    const list = Array.isArray(m.iceServers) ? m.iceServers.filter((s) => s && s.urls) : [];
    if (list.length) S.ice = list;
    return;
  }
  if (m.t === 'challenge') {
    clearTimeout(s.limit);
    s.nh = m.nh; s.salt = m.salt; s.modes = m.modes || ['code'];
    // a secret shaped like a code may also be the password: both are signed in the same offer (choose.js)
    const plan = s.back ? { modes: ['back'], secret: s.secret } : secretPlan(s.secret, s.modes);
    if (!plan.modes.length) return fail(t('noPassword'));
    s.mode = plan.modes[0];
    s.key = await keyFor(s.mode, s.id, plan.secret, s.salt);
    s.alt = plan.modes[1] ? { mode: plan.modes[1], key: await keyFor(plan.modes[1], s.id, plan.secret, s.salt) } : null;
    if (S !== s) return;
    // a PC that asks for it: the secret is proved first, and the relay's TURN servers come with its "go"
    if (m.proof) {
      const text = 'proof\n' + S.nh + '\n' + S.nv;
      const msg = { t: 'proof', mode: s.mode, mac: await mac(s.key, text) };
      if (s.alt) msg.alt = { mode: s.alt.mode, mac: await mac(s.alt.key, text) };
      s.ws.send(JSON.stringify(msg));
      return s.patience(15000);
    }
    return offer();
  }
  if (m.t === 'go') { clearTimeout(s.limit); return offer(); }
  // (the person at the PC has 60 s to answer)
  if (m.t === 'wait') { s.patience(75000); return showWait(t('wait')); }
  // (a PC that is still busy with the link that was cut, or that did not hear us: another try; else its word is final)
  if (m.t === 'refused') return fail(t(m.why in T ? m.why : 'denied'), m.why !== 'busy');
  if (m.t === 'answer') {
    clearTimeout(s.limit);
    // the PC signs with the key that was right (the code's or the password's)
    const text = 'answer\n' + S.nv + '\n' + S.nh + '\n' + m.sdp;
    const ok = m.mac === (await mac(s.key, text)) || (s.alt && m.mac === (await mac(s.alt.key, text)));
    if (S !== s) return;
    if (!ok) return fail(t('forged'), true);
    showWait(t(s.back ? 'again' : 'linking'));
    s.linkTimer = setTimeout(() => { if (S === s && !s.linked) fail(t('noLink')); }, 15000);
    await s.pc.setRemoteDescription({ type: 'answer', sdp: m.sdp });
  }
}

async function offer() {
  const s = S;
  const pc = new RTCPeerConnection(s.ice ? { iceServers: s.ice } : PC_CONFIG);
  s.pc = pc;
  s.screen = pc.createDataChannel('screen', { ordered: true });
  s.input = pc.createDataChannel('input', { ordered: true });
  s.screen.binaryType = 'arraybuffer';
  s.screen.onmessage = (e) => { if (S === s) onScreen(e.data); };
  s.input.onmessage = (e) => { if (S === s) onSaid(e.data); };
  s.input.onopen = () => { if (S === s) started(); };
  // (the PC says goodbye when it ends the session: a channel that closes without it was cut)
  s.input.onclose = s.screen.onclose = () => { if (S === s) s.linked ? lost() : fail(t('noLink')); };
  pc.onconnectionstatechange = () => {
    if (S !== s) return;
    const st = pc.connectionState;
    clearTimeout(s.lostTimer);
    if (st === 'failed' || st === 'closed') s.linked ? lost() : fail(t('noLink'));
    // a short silence often heals by itself
    else if (st === 'disconnected' && s.linked) s.lostTimer = setTimeout(() => { if (S === s) lost(); }, 5000);
  };
  await pc.setLocalDescription(await pc.createOffer());
  // the whole offer at once (with our addresses): the PC answers with all of its own
  await new Promise((done) => {
    if (pc.iceGatheringState === 'complete') return done();
    const tm = setTimeout(done, s.ice ? 4000 : 2500); // a TURN address takes a little longer to get
    pc.onicegatheringstatechange = () => { if (pc.iceGatheringState === 'complete') { clearTimeout(tm); done(); } };
  });
  if (S !== s) return;
  const sdp = pc.localDescription.sdp;
  const text = 'offer\n' + s.nh + '\n' + s.nv + '\n' + sdp;
  const msg = { t: 'offer', mode: s.mode, sdp, mac: await mac(s.key, text) };
  if (s.alt) msg.alt = { mode: s.alt.mode, mac: await mac(s.alt.key, text) };
  s.ws.send(JSON.stringify(msg));
  s.patience(20000); // (the PC may look for its own public address before it answers)
}

function showWait(text) {
  $('connect').hidden = true;
  $('session').hidden = false;
  $('wait').hidden = false;
  $('waittext').textContent = text;
}

function started() {
  S.linked = true;
  clearTimeout(S.linkTimer);
  $('wait').hidden = true;
  $('clipbtn').hidden = true; // until this PC says it can (an older Plume Viewer cannot)
  pending = [];
  try { S.ws.close(); } catch {} // the relay is no longer needed
  layout();
  $('screen').focus();
}

// what the PC says on the "input" channel (JSON)
function onSaid(data) {
  let m;
  try { m = JSON.parse(typeof data === 'string' ? data : new TextDecoder().decode(data)); } catch { return; }
  if (m.t === 'can') {
    $('clipbtn').hidden = !m.clip;
    if (m.files && !S.files) openFiles(S);
    if (typeof m.back === 'string' && m.secs > 0) again = { id: S.id, key: m.back, secs: m.secs, until: 0, tries: 0 };
  } else if (m.t === 'clip') onClip(m);
}

// leaving the page ends the session (a reload could not come back: the ticket goes with the page)
window.addEventListener('pagehide', (e) => { if (!e.persisted) send({ t: 'bye' }); });

/* ---------- the screen: JPEG tiles of what changed, then "frame done" ---------- */
const view = $('screen');
const ctx = view.getContext('2d');
const fb = document.createElement('canvas'); // the remote screen, full size
const fctx = fb.getContext('2d');
let pending = []; // tile decodings of the frame being received
let painting = Promise.resolve(); // the frames are drawn one after the other, in the order they came
const remote = { w: 0, h: 0, cx: -1, cy: -1, cursor: false };
const camera = { zoom: 1, x: 0, y: 0 }; // zoom on the phone: a part of the fitted picture

function onScreen(buf) {
  const d = new DataView(buf);
  const kind = d.getUint8(0);
  if (kind === 1) {
    const x = d.getUint16(5, true), y = d.getUint16(7, true);
    const blob = new Blob([new Uint8Array(buf, 13)], { type: 'image/jpeg' });
    pending.push(createImageBitmap(blob).then((img) => ({ img, x, y })).catch(() => null));
  } else if (kind === 2) {
    const frame = d.getUint32(1, true);
    const w = d.getUint16(5, true), h = d.getUint16(7, true);
    remote.cx = d.getInt16(9, true); remote.cy = d.getInt16(11, true); remote.cursor = !!d.getUint8(13);
    const tiles = pending, s = S;
    pending = [];
    painting = painting.then(() => Promise.all(tiles)).then((list) => {
      if (S !== s) return list.forEach((tile) => tile && tile.img.close());
      if (fb.width !== w || fb.height !== h) { fb.width = w; fb.height = h; remote.w = w; remote.h = h; layout(); }
      for (const tile of list) if (tile) { fctx.drawImage(tile.img, tile.x, tile.y); tile.img.close(); }
      draw();
      if (s && s.input && s.input.readyState === 'open') s.input.send(JSON.stringify({ t: 'ack', f: frame }));
    }).catch(() => {});
  } else if (kind === 5) {
    // the PC's screens: which one is shown, among how many ("Next screen" only when there are several)
    const shown = d.getUint8(1), count = d.getUint8(2);
    const b = $('screens');
    b.hidden = count < 2;
    (b.querySelector('b') || b).textContent = (shown + 1) + '/' + count;
    if (remote.shown !== undefined && remote.shown !== shown) { camera.zoom = 1; camera.x = 0; camera.y = 0; }
    remote.shown = shown;
  } else if (kind === 4) {
    fail(t('ended'), true); // the PC ended the session
  } else if (kind === 6) {
    $('covered').hidden = !d.getUint8(1); // Windows' lock screen or an administrator's question: nobody can show it
  } else if (kind === 3) {
    remote.cx = d.getInt16(1, true); remote.cy = d.getInt16(3, true); remote.cursor = !!d.getUint8(5);
    draw();
  }
}

// fit the remote screen in the window (letterbox), then the phone's zoom
let fit = { s: 1, ox: 0, oy: 0 };
function layout() {
  const dpr = window.devicePixelRatio || 1;
  view.width = Math.round(view.clientWidth * dpr);
  view.height = Math.round(view.clientHeight * dpr);
  if (remote.w) {
    const s = Math.min(view.width / remote.w, view.height / remote.h);
    fit = { s, ox: (view.width - remote.w * s) / 2, oy: (view.height - remote.h * s) / 2 };
  }
  draw();
}
window.addEventListener('resize', layout);
// the phone's keyboard covers the bottom of the page: the picture and the bars go above it
if (window.visualViewport) {
  const vv = window.visualViewport;
  const above = () => {
    const kb = Math.max(0, Math.round(window.innerHeight - vv.height - vv.offsetTop));
    document.documentElement.style.setProperty('--kb', (kb > 60 && vv.scale < 1.05 ? kb : 0) + 'px');
    layout();
  };
  vv.addEventListener('resize', above);
  vv.addEventListener('scroll', above);
}

function transform() {
  const s = fit.s * camera.zoom;
  return { s, ox: fit.ox * camera.zoom - camera.x, oy: fit.oy * camera.zoom - camera.y };
}

// the mouse of this computer, over the screen (a phone has none)
let mouseOver = false, lastMouse = 0;
setInterval(() => { if (mouseOver && remote.cursor && performance.now() - lastMouse > 1500 && performance.now() - lastMouse < 1700) draw(); }, 200);

function draw() {
  ctx.fillStyle = '#000';
  ctx.fillRect(0, 0, view.width, view.height);
  if (!remote.w) return;
  const { s, ox, oy } = transform();
  ctx.imageSmoothingQuality = 'high';
  ctx.drawImage(fb, ox, oy, remote.w * s, remote.h * s);
  // with a mouse, your own pointer shows; the PC's one is drawn when yours rests or is elsewhere
  const ownPointer = mouseOver && performance.now() - lastMouse < 1500;
  if (remote.cursor && remote.cx >= 0 && !ownPointer) drawCursor(ox + remote.cx * s, oy + remote.cy * s, Math.max(1, s * 1.1) * (window.devicePixelRatio || 1) * 0.9);
}

function drawCursor(x, y, k) {
  k = Math.min(Math.max(k, 0.9), 2.2);
  ctx.save();
  ctx.translate(x, y);
  ctx.scale(k, k);
  ctx.beginPath();
  ctx.moveTo(0, 0); ctx.lineTo(0, 17); ctx.lineTo(4.2, 13); ctx.lineTo(7.2, 19.5); ctx.lineTo(10, 18.3); ctx.lineTo(7.1, 12); ctx.lineTo(12.5, 12); ctx.closePath();
  ctx.fillStyle = '#fff'; ctx.strokeStyle = '#000'; ctx.lineWidth = 1.2;
  ctx.fill(); ctx.stroke();
  ctx.restore();
}

// a point of the window -> a pixel of the remote screen
function toRemote(clientX, clientY) {
  const r = view.getBoundingClientRect();
  const dpr = window.devicePixelRatio || 1;
  const { s, ox, oy } = transform();
  const x = Math.round(((clientX - r.left) * dpr - ox) / s), y = Math.round(((clientY - r.top) * dpr - oy) / s);
  return { x: Math.max(0, Math.min(remote.w - 1, x)), y: Math.max(0, Math.min(remote.h - 1, y)) };
}

const say2pc = (m) => { if (S && S.input && S.input.readyState === 'open') S.input.send(JSON.stringify(m)); };
// the pointer's moves go once per image (a fast mouse says a thousand a second), the last one before anything else
let moveTo = null;
const frameSoon = window.requestAnimationFrame ? (f) => window.requestAnimationFrame(f) : (f) => setTimeout(f, 16);
function flushMove() { const p = moveTo; moveTo = null; if (p) say2pc({ t: 'mm', x: p.x, y: p.y }); }
function send(m) {
  if (m.t === 'mm') { if (!moveTo) frameSoon(flushMove); moveTo = m; return; }
  flushMove();
  say2pc(m);
}

/* ---------- mouse (PC) ---------- */
let rightNext = false;
const buttons = new Set(); // held
view.addEventListener('mousemove', (e) => { mouseOver = true; lastMouse = performance.now(); const p = toRemote(e.clientX, e.clientY); send({ t: 'mm', x: p.x, y: p.y }); });
view.addEventListener('mouseleave', () => { mouseOver = false; draw(); });
view.addEventListener('mousedown', (e) => {
  e.preventDefault(); view.focus();
  const p = toRemote(e.clientX, e.clientY);
  buttons.add(e.button);
  send({ t: 'mb', b: e.button, d: true, x: p.x, y: p.y });
});
// a drag goes on, and ends, outside the picture too
window.addEventListener('mousemove', (e) => { if (buttons.size && e.target !== view) { const p = toRemote(e.clientX, e.clientY); send({ t: 'mm', x: p.x, y: p.y }); } });
window.addEventListener('mouseup', (e) => {
  if (!buttons.delete(e.button)) return;
  e.preventDefault(); // the side buttons: this browser would go back or forward, and leave the session
  const p = toRemote(e.clientX, e.clientY);
  send({ t: 'mb', b: e.button, d: false, x: p.x, y: p.y });
});
view.addEventListener('contextmenu', (e) => e.preventDefault());
view.addEventListener('wheel', (e) => { e.preventDefault(); const w = wheelPixels(e); send({ t: 'wh', dx: w.dx, dy: w.dy }); }, { passive: false });

/* ---------- keyboard (PC, and the phone's keyboard through the hidden field); keys.js says what a key means ---------- */
const PASS = new Set(['F5', 'F11', 'F12']); // left to this browser
const kbd = $('kbd');
const downKeys = new Map(); // held: place -> what it typed
function keyDown(m) { downKeys.set(m.c, m.k); send({ t: 'kd', ...m }); }
function keyUp(c) { if (downKeys.has(c)) { send({ t: 'ku', c, k: downKeys.get(c) }); downKeys.delete(c); } }
// everything held is let go (this page loses the keyboard: Alt+Tab, another tab, the end)
function letGo() {
  for (const c of [...downKeys.keys()]) keyUp(c);
  const p = moveTo || { x: Math.max(0, remote.cx), y: Math.max(0, remote.cy) };
  for (const b of buttons) send({ t: 'mb', b, d: false, x: p.x, y: p.y });
  buttons.clear();
  dropTouch();
}
window.addEventListener('blur', letGo);
const elsewhere = (e) => !S || !S.linked || !!(e.target && e.target.closest && e.target.closest('#clip, #files'));
document.addEventListener('keydown', (e) => {
  if (elsewhere(e)) return;
  const m = keyMessage(e, MAC);
  // in the phone's field, letters come as text (its "input" event); keys and shortcuts of a real keyboard as keys
  if (e.target === kbd && (e.isComposing || m.x || !m.k || (e.keyCode === 229 && !e.code))) return;
  if (PASS.has(e.code) && !e.ctrlKey) return;
  if (!m.c && [...m.k].length !== 1) return;
  e.preventDefault();
  if (e.repeat && /^(Control|Shift|Alt|Meta)/.test(m.c)) return;
  if (armed.size && !/^(Control|Shift|Alt|Meta)/.test(m.c)) return tapKey(m.c, m.k);
  if (!m.c) return tapKey('', m.k);
  keyDown(m);
  // (a Mac never says that a key came up while Cmd was held)
  if (MAC && e.metaKey && !/^Control/.test(m.c)) keyUp(m.c);
});
document.addEventListener('keyup', (e) => {
  if (elsewhere(e)) return;
  const c = keyMessage(e, MAC).c;
  if (!downKeys.has(c)) return;
  e.preventDefault();
  keyUp(c);
});

/* The bar of special keys. Ctrl, Alt, Shift and Windows wait for the next key (a second tap lets them go). */
const armed = new Set();
function arm(code, on) {
  if (on) armed.add(code); else armed.delete(code);
  const b = document.querySelector('[data-m=' + code + ']');
  if (b) { b.classList.toggle('on', on); b.setAttribute('aria-pressed', String(on)); }
}
// a key pressed and let go, with the ones that wait; `c`: its place, or '' for a letter of the phone's keyboard
function tapKey(c, k) {
  const mods = [...armed];
  for (const m of mods) keyDown({ c: m, k: '' });
  send({ t: 'kd', c, k, x: false });
  send({ t: 'ku', c, k });
  for (const m of mods.reverse()) { keyUp(m); arm(m, false); }
}
function typeText(s) {
  if (armed.size && [...s].length === 1) return tapKey('', s);
  send({ t: 'tx', s });
}

/* The phone's keyboard writes in a hidden field, always filled with a few characters so that it has something to erase:
 * what changes there is what was typed (corrected words and erased letters included). */
const PAD = '_'.repeat(40);
const SLOW = waitsForEnd(navigator.languages && navigator.languages.length ? navigator.languages : [navigator.language]);
let written = PAD;
function refill() { kbd.value = written = PAD; try { kbd.setSelectionRange(PAD.length, PAD.length); } catch {} }
function readField(composing) {
  const { del, ins } = typedChange(written, kbd.value, PAD.length);
  written = kbd.value;
  for (let i = 0; i < Math.min(del, 200); i++) tapKey('Backspace', 'Backspace');
  for (let i = 0; i < ins.length; i += 400) typeText(ins.slice(i, i + 400));
  // (its place lost, or too much or too little in it: it starts again)
  if (written.length < 8 || (!composing && (Math.abs(written.length - PAD.length) > 120 || kbd.selectionEnd < written.length))) refill();
}
kbd.addEventListener('focus', refill);
kbd.addEventListener('input', (e) => { if (!(SLOW && e.isComposing)) readField(!!e.isComposing); });
kbd.addEventListener('compositionend', () => { if (SLOW) readField(false); });
kbd.addEventListener('beforeinput', (e) => { if (/^insert(LineBreak|Paragraph)$/.test(e.inputType)) { e.preventDefault(); tapKey('Enter', 'Enter'); } });

// the keys of the bar: held, they repeat
let holdTimer = 0;
$('keys').addEventListener('mousedown', (e) => e.preventDefault()); // the phone's keyboard stays open
$('keys').addEventListener('click', (e) => {
  const b = e.target.closest('button');
  if (!b) return;
  if (b.dataset.m) {
    // Windows alone opens the Start menu: a second tap presses it
    if (b.dataset.m === 'MetaLeft' && armed.has('MetaLeft')) { arm('MetaLeft', false); return send({ t: 'combo', k: 'win' }); }
    return arm(b.dataset.m, !armed.has(b.dataset.m));
  }
  if (holdTimer !== -1) tapKey(b.dataset.k, b.dataset.k);
  holdTimer = 0;
});
$('keys').addEventListener('pointerdown', (e) => {
  const b = e.target.closest('button[data-k]');
  clearInterval(holdTimer); holdTimer = 0;
  if (!b || !/^(Arrow|Delete|Page|Tab)/.test(b.dataset.k)) return;
  let n = 0;
  const id = (holdTimer = setInterval(() => { if (++n > 7) tapKey(b.dataset.k, b.dataset.k); }, 60));
  const stop = () => { clearInterval(id); if (holdTimer === id) holdTimer = n > 7 ? -1 : 0; ['pointerup', 'pointercancel', 'blur'].forEach((x) => window.removeEventListener(x, stop)); };
  ['pointerup', 'pointercancel', 'blur'].forEach((x) => window.addEventListener(x, stop));
});

/* ---------- the clipboard: texts, when asked; the person at the PC says yes once per session ---------- */
let clipIn = '';
const clipSay = (k) => { $('clipsay').textContent = k ? t(k) : ''; };
function closeClip() { $('clip').hidden = true; clipIn = ''; }
function onClip(m) {
  if (typeof m.s === 'string') {
    clipIn += m.s;
    if (m.more) return;
    $('cliptext').value = clipIn; clipIn = '';
    return clipSay('c_got');
  }
  if (m.ok) return clipSay('c_done');
  const why = { wait: 'c_wait', denied: 'c_denied', empty: 'c_empty', private: 'c_private', long: 'c_long', busy: 'c_busy' }[m.no];
  if (why) clipSay(why);
}
function giveClip(text) {
  const all = [...text], n = Math.max(1, Math.ceil(all.length / 8000));
  if (all.length > 200000) return clipSay('c_long');
  for (let i = 0; i < n; i++) send({ t: 'cs', s: all.slice(i * 8000, (i + 1) * 8000).join(''), more: i + 1 < n, paste: true });
}
$('clip').addEventListener('click', async (e) => {
  const b = e.target.closest('button[data-c]');
  if (!b) return;
  const area = $('cliptext');
  if (b.dataset.c === 'close') { closeClip(); view.focus(); }
  if (b.dataset.c === 'get') { clipSay(''); clipIn = ''; send({ t: 'cg' }); }
  if (b.dataset.c === 'paste' && area.value) { clipSay(''); giveClip(area.value); }
  if (b.dataset.c === 'copy' && area.value) {
    try { await navigator.clipboard.writeText(area.value); } catch { area.select(); document.execCommand('copy'); }
    clipSay('c_copied');
  }
});

/* ---------- files, both ways, on a channel of their own (src/files.rs on the PC says the same words) ----------
 * One transfer at a time, and the PC decides which. What we send is asked about there; what the PC offers waits for a yes
 * here, stays in this page's memory, and is saved by a tap on its name. */
const FILES_MAX = 50, BYTES_MAX = 2 ** 31, PIECE = 16384, AHEAD = 1 << 20;
let job = null; // { id, dir: 'out' | 'in', state: 'ask' | 'go', files, total, n (bytes done), … }
let jobs = 0;
let chosen = null; // files picked while the link was away: sent once it is back
let kept = []; // files that came and were not saved yet: { name, size, url }
const fileSay = (k, v) => { $('filesay').textContent = t(k, v); };
const fileSize = (n) => {
  let u = 0;
  while (n >= 1000 && u < 3) { n /= 1024; u++; }
  const unit = [['B', 'o'], ['KB', 'Ko'], ['MB', 'Mo'], ['GB', 'Go']][u][LANG === 'fr' ? 1 : 0];
  return n.toLocaleString(LANG, { maximumFractionDigits: u && n < 10 ? 1 : 0 }) + ' ' + unit;
};
const fileWords = (l) => l.slice(0, 2).map((f) => f.name).join(', ') + (l.length > 2 ? ' +' + (l.length - 2) : '') + ' (' + fileSize(l.reduce((a, f) => a + f.size, 0)) + ')';
const say2files = (m) => { const c = S && S.files; if (c && c.readyState === 'open') c.send(typeof m === 'string' || m.byteLength !== undefined ? m : JSON.stringify(m)); };

function openFiles(s) {
  const c = (s.files = s.pc.createDataChannel('files', { ordered: true }));
  c.binaryType = 'arraybuffer';
  c.bufferedAmountLowThreshold = 65536;
  c.onopen = () => { if (S !== s) return; filesOn(true); if (chosen) putFiles(chosen); };
  c.onbufferedamountlow = () => wakeJob();
  c.onmessage = (e) => { if (S === s) onFiles(e.data); };
}
function filesOn(on) { $('filesbtn').hidden = !on; $('filesend').disabled = !on; }
function showFiles() {
  closeClip();
  if (!$('keys').hidden) document.querySelector('[data-a=keys]').click();
  if (!job && !kept.length) fileSay('f_hint');
  drawFiles();
  $('files').hidden = false;
}
// (a transfer goes on behind; what is only offered is declined)
function closeFiles() {
  $('files').hidden = true;
  if (job && job.dir === 'in' && job.state === 'ask') { say2files({ t: 'no', id: job.id }); job = null; }
}
function drawFiles() {
  const offer = !!job && job.dir === 'in' && job.state === 'ask', going = !!job && !offer;
  $('filetake').hidden = $('fileno').hidden = !offer;
  $('filestop').hidden = !going;
  $('filesend').hidden = !!job;
  $('filebar').hidden = !(job && job.state === 'go');
  $('filelist').hidden = !kept.length || !!job;
  $('filesbtn').classList.toggle('on', !!job);
  if (!job || job.state !== 'go') return;
  const n = job.total ? Math.floor((job.n / job.total) * 100) : 0;
  $('filebar').value = n;
  if (n !== job.said) { job.said = n; fileSay(job.dir === 'out' ? 'f_out' : 'f_in', { files: fileWords(job.files), n }); }
}
const wakeJob = () => { if (job && job.wake) { const w = job.wake; job.wake = null; w(); } };
function endJob(k, v) {
  const j = job;
  job = null;
  if (j && j.wake) j.wake();
  fileSay(k, v);
  drawFiles();
}

// to the PC
function putFiles(list) {
  chosen = null;
  if (!list.length || job) return;
  if (!S || !S.files || S.files.readyState !== 'open') { chosen = list; return; } // the link was cut meanwhile
  const total = list.reduce((a, f) => a + f.size, 0);
  if (list.length > FILES_MAX || total > BYTES_MAX) return fileSay('f_many');
  job = { id: 'p' + ++jobs, dir: 'out', state: 'ask', files: list, total, n: 0, sent: 0 };
  say2files({ t: 'put', id: job.id, files: list.map((f) => ({ n: f.name, s: f.size })) });
  fileSay('f_wait');
  drawFiles();
}
async function pour(j) {
  const c = S.files;
  for (const f of j.files) {
    for (let at = 0; at < f.size; at += PIECE * 16) {
      let part;
      try { part = await f.slice(at, Math.min(at + PIECE * 16, f.size)).arrayBuffer(); } catch { part = null; }
      if (job !== j) return;
      // (the file changed, or this browser may not read it any more)
      if (!part || part.byteLength !== Math.min(PIECE * 16, f.size - at)) { say2files({ t: 'stop', id: j.id }); return endJob('f_read'); }
      for (let i = 0; i < part.byteLength; i += PIECE) {
        // what is on its way stays small: the mouse and the keys pass
        while (job === j && (c.bufferedAmount > 131072 || j.sent - j.n > AHEAD)) await new Promise((r) => { j.wake = r; });
        if (job !== j || c.readyState !== 'open') return;
        const piece = part.slice(i, i + PIECE);
        c.send(piece);
        j.sent += piece.byteLength;
      }
    }
  }
}

// from the PC
function takeBytes(buf) {
  const j = job;
  if (!j || j.dir !== 'in' || j.state !== 'go') return; // (stopped: what was still on its way)
  for (let a = new Uint8Array(buf); a.length;) {
    nextFile(j);
    const f = j.files[j.at];
    if (!f) { say2files({ t: 'stop', id: j.id }); return endJob('f_stopped'); }
    const p = a.slice(0, f.size - f.n);
    f.parts.push(p); f.n += p.length; j.n += p.length;
    a = a.subarray(p.length);
    // (many small pieces weigh more than one: a phone's browser may put a big one on its disk)
    if (f.parts.length > 512) f.parts = [new Blob(f.parts)];
  }
  drawFiles();
  allCame(j);
}
function nextFile(j) { while (j.at < j.files.length && j.files[j.at].n === j.files[j.at].size) j.at++; }
function allCame(j) {
  if (j.n < j.total) return;
  for (const f of j.files) kept.push({ name: f.name, size: f.size, url: URL.createObjectURL(new Blob(f.parts, { type: 'application/octet-stream' })) });
  say2files({ t: 'have', id: j.id });
  drawKept();
  endJob('f_got');
}
function drawKept() {
  $('filelist').replaceChildren(...kept.map((f) => {
    const li = document.createElement('li'), a = document.createElement('a'), name = document.createElement('span'), size = document.createElement('span');
    name.textContent = f.name; size.textContent = fileSize(f.size);
    a.href = f.url; a.download = f.name; a.append(name, size); li.append(a);
    return li;
  }));
}

function onFiles(data) {
  if (typeof data !== 'string') return takeBytes(data);
  let m;
  try { m = JSON.parse(data); } catch { return; }
  if (m.t === 'give' && Array.isArray(m.files)) {
    // (the files of before leave this page's memory)
    for (const f of kept) URL.revokeObjectURL(f.url);
    kept = [];
    if (job) endJob('f_stopped');
    const files = m.files.map((f) => ({ name: String(f.n), size: Number(f.s) || 0, n: 0, parts: [] }));
    job = { id: m.id, dir: 'in', state: 'ask', files, total: files.reduce((a, f) => a + f.size, 0), n: 0, at: 0 };
    showFiles();
    return fileSay('f_offer', { files: fileWords(files) });
  }
  if (!job || m.id !== job.id) return;
  if (m.t === 'take' && job.dir === 'out' && job.state === 'ask') { job.state = 'go'; drawFiles(); pour(job); }
  else if (m.t === 'got' && job.dir === 'out') { job.n = Math.min(Number(m.n) || 0, job.sent); wakeJob(); drawFiles(); }
  else if (m.t === 'done' && job.dir === 'out') endJob('f_done', { files: fileWords(job.files) });
  else if (m.t === 'no') endJob({ denied: 'f_denied', many: 'f_many', space: 'f_space', busy: 'f_busy', disk: 'f_disk' }[m.why] || 'f_stopped');
  else if (m.t === 'stop') endJob('f_stopped');
}
$('files').addEventListener('click', (e) => {
  const b = e.target.closest('button[data-f]');
  if (!b) return;
  const f = b.dataset.f;
  if (f === 'close') { closeFiles(); view.focus(); }
  if (f === 'pick') { $('filepick').value = ''; $('filepick').click(); }
  if (f === 'no') { closeFiles(); view.focus(); }
  if (f === 'stop' && job) { say2files({ t: 'stop', id: job.id }); endJob('f_stopped'); }
  if (f === 'take' && job) { const j = job; j.state = 'go'; say2files({ t: 'ok', id: j.id }); drawFiles(); allCame(j); }
});
$('filepick').addEventListener('change', () => putFiles([...$('filepick').files]));

/* ---------- touch (phone): tap = click, long press = right click, drag = drag, two fingers = zoom / scroll ---------- */
const touch = { start: null, moved: false, long: null, down: false, pinch: null };
// a touch that does not end as one (a second finger, a call, the notifications): what was dragged goes back where it was
function dropTouch() {
  clearTimeout(touch.long);
  if (touch.down && touch.start) { const r = toRemote(touch.start.x, touch.start.y); send({ t: 'mb', b: 0, d: false, x: r.x, y: r.y }); }
  touch.start = null; touch.down = false; touch.pinch = null;
}
view.addEventListener('touchcancel', dropTouch);
view.addEventListener('touchstart', (e) => {
  e.preventDefault();
  if (e.touches.length === 1) {
    dropTouch();
    const p = e.touches[0];
    touch.start = { x: p.clientX, y: p.clientY, t: Date.now() };
    touch.moved = false;
    touch.long = setTimeout(() => {
      if (touch.moved || !touch.start) return;
      const r = toRemote(touch.start.x, touch.start.y);
      send({ t: 'mm', x: r.x, y: r.y });
      send({ t: 'mb', b: 2, d: true, x: r.x, y: r.y }); send({ t: 'mb', b: 2, d: false, x: r.x, y: r.y });
      touch.start = null;
      if (navigator.vibrate) navigator.vibrate(15);
    }, 550);
  } else if (e.touches.length === 2) {
    dropTouch();
    const [a, b] = e.touches;
    touch.pinch = { d: Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY), mx: (a.clientX + b.clientX) / 2, my: (a.clientY + b.clientY) / 2, zoom: camera.zoom, cam: { ...camera }, scrolled: 0 };
  }
}, { passive: false });
view.addEventListener('touchmove', (e) => {
  e.preventDefault();
  if (e.touches.length === 1 && touch.start) {
    const p = e.touches[0];
    if (!touch.moved && Math.hypot(p.clientX - touch.start.x, p.clientY - touch.start.y) < 8) return;
    clearTimeout(touch.long);
    const r0 = toRemote(touch.start.x, touch.start.y);
    if (!touch.moved) { touch.moved = true; send({ t: 'mm', x: r0.x, y: r0.y }); send({ t: 'mb', b: 0, d: true, x: r0.x, y: r0.y }); touch.down = true; }
    const r = toRemote(p.clientX, p.clientY);
    send({ t: 'mm', x: r.x, y: r.y });
  } else if (e.touches.length === 2 && touch.pinch) {
    const [a, b] = e.touches;
    const dpr = window.devicePixelRatio || 1;
    const d = Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY);
    const mx = (a.clientX + b.clientX) / 2, my = (a.clientY + b.clientY) / 2;
    const P = touch.pinch;
    const ratio = d / P.d;
    if (Math.abs(ratio - 1) > 0.08 || camera.zoom > 1.01) {
      // zoom around the middle of the fingers, and pan with them
      const z = Math.max(1, Math.min(6, P.zoom * ratio));
      const r = view.getBoundingClientRect();
      const ax = (P.mx - r.left) * dpr, ay = (P.my - r.top) * dpr;
      const wx = (ax + P.cam.x) / P.zoom, wy = (ay + P.cam.y) / P.zoom; // the point under the fingers, unzoomed
      camera.zoom = z;
      camera.x = wx * z - (mx - r.left) * dpr;
      camera.y = wy * z - (my - r.top) * dpr;
      if (z <= 1.001) { camera.x = 0; camera.y = 0; }
      draw();
    } else {
      // two fingers up or down: the mouse wheel
      const dy = my - P.my - P.scrolled;
      if (Math.abs(dy) >= 12) { send({ t: 'wh', dx: 0, dy: Math.round(dy * 6) }); P.scrolled += dy; }
    }
  }
}, { passive: false });
view.addEventListener('touchend', (e) => {
  e.preventDefault();
  clearTimeout(touch.long);
  if (e.touches.length === 0) {
    if (touch.start && !touch.moved) {
      const r = toRemote(touch.start.x, touch.start.y);
      const b = rightNext ? 2 : 0;
      send({ t: 'mm', x: r.x, y: r.y });
      send({ t: 'mb', b, d: true, x: r.x, y: r.y }); send({ t: 'mb', b, d: false, x: r.x, y: r.y });
      if (rightNext) { rightNext = false; document.querySelector('[data-a=rclick]').classList.remove('on'); }
    } else if (touch.down && touch.start) {
      const p = e.changedTouches[0];
      const r = toRemote(p.clientX, p.clientY);
      send({ t: 'mb', b: 0, d: false, x: r.x, y: r.y });
    }
    touch.start = null; touch.down = false; touch.pinch = null;
  }
}, { passive: false });

/* ---------- the bar ---------- */
// (the phone's keyboard stays open while the special keys open)
$('bar').addEventListener('mousedown', (e) => { if (document.activeElement === kbd && e.target.closest('[data-a=keys], [data-a=screen], [data-a=rclick]')) e.preventDefault(); });
$('bar').addEventListener('click', (e) => {
  const b = e.target.closest('button[data-a]');
  if (!b) return;
  const a = b.dataset.a;
  if (a === 'kbd') { closeClip(); closeFiles(); kbd.focus(); kbd.click(); }
  if (a === 'keys') { const k = $('keys'); closeClip(); closeFiles(); k.hidden = !k.hidden; b.classList.toggle('on', !k.hidden); if (k.hidden) [...armed].forEach((m) => arm(m, false)); }
  // (its sheet takes the place of the special keys)
  if (a === 'files') { if ($('files').hidden) showFiles(); else closeFiles(); }
  if (a === 'clip') { if ($('clip').hidden) { closeFiles(); if (!$('keys').hidden) document.querySelector('[data-a=keys]').click(); clipSay(''); $('clip').hidden = false; } else closeClip(); }
  if (a === 'screen') send({ t: 'screen' });
  if (a === 'rclick') { rightNext = !rightNext; b.classList.toggle('on', rightNext); }
  if (a === 'fs') {
    if (document.fullscreenElement) document.exitFullscreen();
    // (in full screen, Chrome and Edge can also leave Esc, Alt+Tab and the Windows key to the PC)
    else document.documentElement.requestFullscreen().then(() => navigator.keyboard && navigator.keyboard.lock && navigator.keyboard.lock()).catch(() => {});
  }
  if (a === 'quit') { send({ t: 'bye' }); fail(t('ended'), true, true); }
});
if (!document.documentElement.requestFullscreen) $('full').hidden = true; // iPhone: no such thing for a page
// the bar fades while the pointer is on the screen (PC)
let barTimer = 0;
view.addEventListener('mousemove', () => { $('bar').classList.add('dim'); clearTimeout(barTimer); barTimer = setTimeout(() => $('bar').classList.remove('dim'), 1500); });

// tests: the state of the page
window.__viewer = () => ({ linked: !!(S && S.linked), w: remote.w, h: remote.h, status: $('status').textContent, waiting: !$('wait').hidden, wait: $('waittext').textContent, coming: !!again && !(S && S.linked), covered: !$('covered').hidden, shown: remote.shown });
// tests: the link is cut, as when the network goes away
window.__cut = () => { if (S && S.pc) { const pc = S.pc; pc.onconnectionstatechange = null; pc.close(); lost(); } };

// the QR code of the PC: #<ID>.<code>  (after #, so it never reaches the server)
(() => {
  const m = /^#(\d{9})\.([a-z0-9]+)$/i.exec(location.hash);
  if (!m) return;
  history.replaceState(null, '', location.pathname);
  $('pcid').value = pretty(m[1]);
  $('secret').value = m[2];
  connect(m[1], m[2]);
})();
