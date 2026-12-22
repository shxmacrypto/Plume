// The interface alone, assembled like build.rs does, in one headless Edge driven through its debug port: real keys and
// clicks, no window, a throwaway profile, one local page (127.0.0.1), nothing leaves the machine. Used by ui_home.test.js.
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const http = require('node:http');
const { spawn } = require('node:child_process');

const APP = path.join(__dirname, '..');
const EDGE = ['C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', 'C:/Program Files/Microsoft/Edge/Application/msedge.exe']
  .find((p) => fs.existsSync(p));
const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));

function uiHtml() {
  const rs = fs.readFileSync(path.join(APP, 'build.rs'), 'utf8');
  const list = rs.slice(rs.indexOf('const UI: &[&str] = &['), rs.indexOf('];', rs.indexOf('const UI: &[&str]')));
  const parts = [...list.matchAll(/^\s*"((?:[^"\\]|\\.)*)",\s*$/gm)].map((m) => m[1].replace(/\\"/g, '"'));
  return parts.map((p) => (p.startsWith('@') ? fs.readFileSync(path.join(APP, p.slice(1)), 'utf8') : p)).join('')
    .replace('<body>', '<body><script>window.__MSG=[];window.ipc={postMessage(m){try{__MSG.push(JSON.parse(m))}catch{}}};window.__ERR=[];addEventListener("error",(e)=>{if(e.message)__ERR.push(e.message)});</script>');
}
// the settings of a new profile in Full mode
function defaults() {
  const c = {};
  for (const i of JSON.parse(fs.readFileSync(path.join(APP, 'src/settings.json'), 'utf8')).items) { if (i.dm) c[i.k] = i.dm[1]; else if ('d' in i) c[i.k] = i.d; }
  return Object.assign(c, { mode: 'full', onboarded: true, lang: 'en', theme: 'dark', focusRings: false });
}

async function start() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'plume-ui-cdp-'));
  const html = uiHtml(), font = path.join(APP, '../../assets/fonts/InterVariable.ttf');
  const srv = http.createServer((q, r) => {
    const f = q.url === '/' ? [html, 'text/html; charset=utf-8'] : q.url === '/inter.ttf' && fs.existsSync(font) ? [fs.readFileSync(font), 'font/ttf'] : null;
    r.writeHead(f ? 200 : 404, f ? { 'content-type': f[1] } : {}); r.end(f ? f[0] : '');
  });
  await new Promise((ok) => srv.listen(0, '127.0.0.1', ok));
  const edge = spawn(EDGE, ['--headless=new', '--edge-skip-compat-layer-relaunch', '--no-first-run', '--no-default-browser-check', '--disable-extensions', '--mute-audio',
    '--remote-debugging-port=0', '--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1', `--user-data-dir=${dir}`, 'about:blank'], { windowsHide: true, stdio: 'ignore' });
  let ws = '';
  for (let i = 0; i < 400 && !ws; i++) {
    await sleep(50);
    try { const [p, u] = fs.readFileSync(path.join(dir, 'DevToolsActivePort'), 'utf8').split('\n'); if (u) ws = `ws://127.0.0.1:${p.trim()}${u.trim()}`; } catch {}
  }
  if (!ws) { edge.kill(); srv.close(); throw new Error('Edge did not start'); }
  const S = new WebSocket(ws);
  await new Promise((ok) => (S.onopen = ok));
  let n = 0;
  const wait = new Map(), dragData = new Map();
  S.onmessage = (e) => { const m = JSON.parse(e.data), w = wait.get(m.id); if (w) { wait.delete(m.id); if (m.error) w[1](new Error(m.error.message)); else w[0](m.result); } else if (m.method === 'Input.dragIntercepted') dragData.set(m.sessionId, m.params.data); };
  const cmd = (method, params, sessionId) => new Promise((ok, no) => { const id = ++n; wait.set(id, [ok, no]); S.send(JSON.stringify({ id, method, params: params || {}, sessionId })); });
  const KEYS = { Tab: 9, Enter: 13, Escape: 27, End: 35, Home: 36, ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40, Delete: 46, F2: 113 };
  return {
    // o: { w, h, calm }
    async page(o = {}) {
      const { targetId } = await cmd('Target.createTarget', { url: 'about:blank' });
      const { sessionId } = await cmd('Target.attachToTarget', { targetId, flatten: true });
      const c = (m, p) => cmd(m, p, sessionId);
      await c('Page.enable'); await c('Runtime.enable');
      const size = (w, h) => c('Emulation.setDeviceMetricsOverride', { width: w, height: h, deviceScaleFactor: 1, mobile: false });
      await size(o.w || 1280, o.h || 800);
      await c('Emulation.setFocusEmulationEnabled', { enabled: true });
      if (o.calm) await c('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'reduce' }] });
      await c('Page.navigate', { url: `http://127.0.0.1:${srv.address().port}/` });
      const ev = async (js) => {
        const r = await c('Runtime.evaluate', { expression: js, awaitPromise: true, returnByValue: true });
        if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text);
        return r.result.value;
      };
      for (let i = 0; i < 100; i++) { if (await ev('typeof U0 !== "undefined" && document.readyState === "complete"').catch(() => false)) break; await sleep(50); }
      const mouse = (type, x, y, more) => c('Input.dispatchMouseEvent', { type, x, y, button: type === 'mouseMoved' && !more ? 'none' : 'left', buttons: type === 'mouseReleased' ? 0 : more ? 1 : 0, clickCount: 1 });
      return {
        c, ev, size,
        // mod: 1 Alt, 2 Ctrl, 8 Shift
        async key(key, mod = 0) {
          const p = { key, code: key.length === 1 ? 'Key' + key.toUpperCase() : key, windowsVirtualKeyCode: KEYS[key] || key.toUpperCase().charCodeAt(0), modifiers: mod };
          if (key === 'Enter') p.text = '\r'; else if (key.length === 1 && !(mod & 3)) p.text = key;
          await c('Input.dispatchKeyEvent', { type: p.text ? 'keyDown' : 'rawKeyDown', ...p });
          await c('Input.dispatchKeyEvent', { type: 'keyUp', ...p, text: undefined });
          await sleep(60);
        },
        text: (s) => c('Input.insertText', { text: s }),
        async click(sel) {
          const [x, y] = await ev(`(() => { const r = document.querySelector(${JSON.stringify(sel)}).getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
          await mouse('mousePressed', x, y, true); await mouse('mouseReleased', x, y); await sleep(60);
        },
        async drag(from, to) {
          const at = (sel) => ev(`(() => { const r = document.querySelector(${JSON.stringify(sel)}).getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
          const a = await at(from), b = await at(to);
          dragData.delete(sessionId);
          await c('Input.setInterceptDrags', { enabled: true });
          await mouse('mousePressed', ...a, true);
          for (let i = 1; i <= 4 && !dragData.has(sessionId); i++) { await mouse('mouseMoved', a[0] + i * 6, a[1] + i * 3, true); await sleep(30); }
          const data = dragData.get(sessionId);
          if (data) for (const type of ['dragEnter', 'dragOver', 'dragOver', 'drop']) { await c('Input.dispatchDragEvent', { type, x: b[0], y: b[1], data }); await sleep(30); }
          await mouse('mouseReleased', ...b);
          await c('Input.setInterceptDrags', { enabled: false });
          await sleep(120);
          return !!data;
        },
        msgs: (name) => ev(`__MSG.filter((m) => m.c === ${JSON.stringify(name)})`),
        clear: () => ev('__MSG.length = 0'),
        errors: () => ev('__ERR'),
        close: () => cmd('Target.closeTarget', { targetId }),
      };
    },
    async stop() {
      try { await cmd('Browser.close'); } catch {}
      srv.close(); S.close();
      await sleep(500);
      try { fs.rmSync(dir, { recursive: true, force: true, maxRetries: 5 }); } catch {}
    },
  };
}
module.exports = { EDGE, start, defaults, sleep };
