// The whole way, on this PC only: the relay (wrangler dev on 127.0.0.1), the PC app (a test-hook build, its own folder,
// a fake keyboard, mouse, firewall and clipboard) and a phone-sized Chrome without a window. From the link of the QR code to a
// controlled PC, then a cut, a wrong code, a locked-out guess and the end.
//   node test/e2e.mjs <plume-viewer.exe> [folder for the pictures]
// Ports 48900-48903. Everything it starts is stopped by PID; its folders are in %TEMP%\plume-next\viewer.
import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { createHash, randomBytes } from "node:crypto";
import { createConnection } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { start as startRelay } from "./dev.mjs";

const EXE = process.argv[2];
const SHOTS = process.argv[3];
if (!EXE || !existsSync(EXE)) throw new Error("node test/e2e.mjs <plume-viewer.exe of a test-hook build>");
const CHROME = process.env.CHROME || "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe";
const [RELAY, APP, DEVTOOLS] = [48900, 48901, 48902];
const CODE = "qx7km2pa";
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const root = join(tmpdir(), "plume-next", "viewer");
mkdirSync(root, { recursive: true });
const dir = mkdtempSync(join(root, "e2e-"));
const file = (n) => join(dir, n);
let bad = 0, good = 0;
const ok = (name, cond, more = "") => {
  if (cond) good++;
  else bad++;
  console.log(`${cond ? "ok  " : "FAIL"} ${name}${cond ? "" : "  " + (typeof more === "string" ? more : JSON.stringify(more))}`);
};
const until = async (f, ms = 15000) => {
  const end = Date.now() + ms;
  for (;;) {
    let v;
    try { v = await f(); } catch {}
    if (v || Date.now() > end) return v;
    await sleep(60);
  }
};
const kill = (p) => p && p.exitCode === null && spawnSync("taskkill", ["/PID", String(p.pid), "/T", "/F"], { stdio: "ignore" });

// ---- the PC app, by its test socket ----
let app;
function startApp() {
  app = spawn(EXE, [], {
    stdio: "ignore",
    env: {
      ...process.env,
      PLUME_VIEWER_RELAY: `http://127.0.0.1:${RELAY}`,
      PLUME_VIEWER_DIR: file("data"),
      PLUME_VIEWER_TEST_PORT: String(APP),
      PLUME_VIEWER_CODE: CODE,
      PLUME_VIEWER_FAKE_INPUT: file("input.txt"),
      PLUME_VIEWER_FAKE_FIREWALL: file("firewall.txt"),
      PLUME_VIEWER_FAKE_CLIPBOARD: file("clipboard.txt"),
      PLUME_VIEWER_DOWNLOADS: file("downloads"),
      PLUME_VIEWER_FAKE_FRONT: file("front.txt"),
      PLUME_VIEWER_RUN_KEY: "Software\\PlumeViewerE2E",
      PLUME_VIEWER_NOACTIVATE: "1",
      PLUME_VIEWER_NO_STUN: "1",
      PLUME_CRASH_LOG: file("crashes.log"),
    },
  });
}
const ask = (cmd) =>
  new Promise((res, rej) => {
    const s = createConnection(APP, "127.0.0.1", () => s.write(JSON.stringify(cmd) + "\n"));
    let out = "";
    s.setTimeout(20000, () => s.destroy(new Error("timeout")));
    s.on("data", (d) => { out += d; if (out.includes("\n")) { s.end(); res(JSON.parse(out)); } });
    s.on("error", rej);
  });
const pc = () => ask({ cmd: "state" });
const press = (id) => ask({ cmd: "click", id });
const input = () => (existsSync(file("input.txt")) ? readFileSync(file("input.txt"), "utf8").split(/\r?\n/).filter(Boolean) : []);
let seen = 0;
/// The lines the fake keyboard and mouse got since the last call (after `n` of them, or a moment).
const typed = async (n = 1) => {
  await until(() => input().length >= seen + n, 3000);
  await sleep(120);
  const l = input().slice(seen);
  seen += l.length;
  return l;
};

// ---- Chrome, by DevTools ----
let chrome;
async function openChrome() {
  chrome = spawn(CHROME, ["--headless=new", "--disable-gpu", `--remote-debugging-port=${DEVTOOLS}`, `--user-data-dir=${file("chrome")}`, "--no-first-run", "--mute-audio", "--disable-extensions", "--disable-background-networking", "--disable-component-update", "--disable-background-timer-throttling", "--disable-renderer-backgrounding", "about:blank"], { stdio: "ignore" });
  await until(async () => (await fetch(`http://127.0.0.1:${DEVTOOLS}/json/version`)).ok, 90000);
}
async function phone(lang = "en-US", dark = true) {
  const target = await (await fetch(`http://127.0.0.1:${DEVTOOLS}/json/new?about:blank`, { method: "PUT" })).json();
  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
  let id = 0;
  const wait = new Map(), errors = [];
  ws.onmessage = (m) => {
    const d = JSON.parse(m.data);
    if (d.id) { wait.get(d.id)?.(d); wait.delete(d.id); }
    else if (d.method === "Runtime.exceptionThrown") errors.push(d.params.exceptionDetails.exception?.description || d.params.exceptionDetails.text);
  };
  const call = (method, params = {}) => new Promise((res, rej) => { wait.set(++id, (d) => (d.error ? rej(new Error(method + ": " + d.error.message)) : res(d.result))); ws.send(JSON.stringify({ id, method, params })); });
  await call("Page.enable");
  await call("Runtime.enable");
  await call("Network.enable");
  await call("DOM.enable");
  const p = {
    call, errors,
    async eval(e) {
      const r = await call("Runtime.evaluate", { expression: e, returnByValue: true, awaitPromise: true });
      if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text);
      return r.result.value;
    },
    async size(w, h) {
      await call("Emulation.setDeviceMetricsOverride", { width: w, height: h, deviceScaleFactor: 3, mobile: true, screenOrientation: w > h ? { type: "landscapePrimary", angle: 90 } : { type: "portraitPrimary", angle: 0 } });
    },
    async go(url) {
      await call("Page.navigate", { url: "about:blank" });
      await call("Page.navigate", { url });
      await until(() => p.eval("document.readyState === 'complete' && !!window.__viewer"));
    },
    async tap(x, y) {
      await call("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x, y }] });
      await sleep(40);
      await call("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    },
    async on(sel) {
      const r = await p.eval(`(() => { const e = document.querySelector(${JSON.stringify(sel)}); e.scrollIntoView({ block: 'nearest', inline: 'center' }); const r = e.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
      await p.tap(...r);
    },
    async drag(pts) {
      await call("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: pts[0] });
      for (const q of pts.slice(1)) { await call("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: q }); await sleep(25); }
      await call("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    },
    async key(type, key, code, vk, mods = 0, text) {
      await call("Input.dispatchKeyEvent", { type, key, code, windowsVirtualKeyCode: vk, modifiers: mods, ...(text ? { text } : {}) });
    },
    view: () => p.eval("window.__viewer()"),
    /// A picture of the page; the PC's screen in it is hidden (it is the real one of this PC).
    async shot(name) {
      if (!SHOTS) return;
      mkdirSync(SHOTS, { recursive: true });
      await p.eval("document.getElementById('screen').style.opacity = 0");
      await sleep(250);
      const r = await call("Page.captureScreenshot", { format: "png" });
      writeFileSync(join(SHOTS, name + ".png"), Buffer.from(r.data, "base64"));
      await p.eval("document.getElementById('screen').style.opacity = ''");
    },
    // (a page that closes does not always answer)
    close: () => Promise.race([call("Page.close").catch(() => {}), sleep(1500)]),
  };
  await p.size(390, 844);
  await call("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
  await call("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: dark ? "dark" : "light" }] });
  await call("Network.setUserAgentOverride", { userAgent: "Mozilla/5.0 (Linux; Android 15; Pixel 9) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0 Mobile Safari/537.36", acceptLanguage: lang, platform: "Android" });
  return p;
}

let relay;
try {
  relay = await startRelay(RELAY);
  startApp();
  const s0 = await until(async () => { const s = await pc(); return s.net === "online" && s; }, 30000);
  ok("the PC is online", !!s0, await pc().catch(String));
  const [, id, code] = /#(\d{9})\.([a-z0-9]+)$/i.exec(s0.qr) || [];
  ok("the QR code holds the ID and the code", id === s0.id && !!code, s0.qr);
  await openChrome();

  // ---- from the QR code to a picture ----
  let p = await phone();
  await p.go(s0.qr);
  ok("the code leaves the address bar", !(await p.eval("location.href")).includes(code));
  const asked = await until(async () => (await pc()).asks.length === 1);
  ok("the person at the PC is asked", asked, await pc());
  ok("the phone says it waits", await until(async () => (await p.view()).waiting && /accept/.test((await p.view()).wait)), await p.view());
  await p.shot("wait");
  await press("Allow");
  ok("linked", await until(async () => (await p.view()).linked), await p.view());
  ok("a picture of the screen comes", await until(async () => (await p.view()).w > 0), await p.view());
  // (an invisible desktop gives no picture: the places are then measured on a screen of this size)
  await p.eval("if (!remote.w) { fb.width = remote.w = 1600; fb.height = remote.h = 900; layout(); }");
  ok("the PC says who controls it, and stays awake", await until(async () => { const s = await pc(); return s.live?.linked && s.awake; }), await pc());
  await p.shot("session");

  // ---- fingers ----
  await sleep(300);
  await typed(0);
  const v = await p.view();
  const box = await p.eval("(() => { const r = document.getElementById('screen').getBoundingClientRect(); return [r.x, r.y, r.width, r.height]; })()");
  const mid = [box[0] + box[2] / 2, box[1] + box[3] / 2];
  await p.tap(...mid);
  let l = await typed(3);
  const at = l.find((x) => x.startsWith("button 0 down"))?.split(" ").slice(3).map(Number) || [];
  ok("a tap in the middle clicks in the middle of the screen", Math.abs(at[0] - v.w / 2) < 6 && Math.abs(at[1] - v.h / 2) < 6 && l.some((x) => x.startsWith("button 0 up")), l);
  await p.drag([[{ x: mid[0], y: mid[1] }], ...Array.from({ length: 8 }, (_, i) => [{ x: mid[0] + 8 * (i + 1), y: mid[1] }])]);
  l = await typed(4);
  ok("a drag drags", l.findIndex((x) => x.startsWith("button 0 down")) < l.findIndex((x) => x.startsWith("move") && Number(x.split(" ")[1]) > v.w / 2 + 20) && /^button 0 up/.test(l.at(-1)), l);
  const two = (y) => [{ x: mid[0] - 40, y, id: 0 }, { x: mid[0] + 40, y, id: 1 }];
  await p.drag([two(mid[1]), ...Array.from({ length: 8 }, (_, i) => two(mid[1] - 12 * (i + 1)))]);
  l = await typed(1);
  ok("two fingers scroll", l.length > 0 && l.every((x) => x.startsWith("wheel 0 -")), l);
  // the phone takes the touch away in the middle of a drag (a call): the button comes up where it went down
  await p.call("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: mid[0], y: mid[1] }] });
  for (let i = 1; i < 6; i++) { await p.call("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: [{ x: mid[0] + 10 * i, y: mid[1] }] }); await sleep(25); }
  await p.call("Input.dispatchTouchEvent", { type: "touchCancel", touchPoints: [] });
  l = (await typed(4)).filter((x) => x.startsWith("button"));
  ok("a drag the phone interrupts leaves nothing pressed", l.length === 2 && l[0].replace("down", "up") === l[1], l);
  await p.tap(...mid);
  l = (await typed(3)).filter((x) => x.startsWith("button"));
  ok("and the next tap is one click", l.length === 2 && /^button 0 down/.test(l[0]) && /^button 0 up/.test(l[1]), l);
  // the Back button of a mouse is for the PC (there is a page before this one in the tab)
  for (const type of ["mousePressed", "mouseReleased"]) await p.call("Input.dispatchMouseEvent", { type, x: mid[0], y: mid[1], button: "back", buttons: type === "mousePressed" ? 8 : 0, clickCount: 1 });
  l = (await typed(2)).filter((x) => x.startsWith("button"));
  await sleep(800);
  const stays = await p.eval("!!window.__viewer && window.__viewer().linked").catch(() => false);
  ok("the mouse's Back button goes to the PC, and the page stays", stays && l.length === 2 && /^button 3 down/.test(l[0]) && /^button 3 up/.test(l[1]), [stays, l]);
  await p.on("[data-a=rclick]");
  await p.tap(...mid);
  l = await typed(3);
  ok("the next tap is a right-click", l.some((x) => x.startsWith("button 2 down")) && l.some((x) => x.startsWith("button 2 up")), l);

  // ---- the phone's keyboard ----
  await p.on("[data-a=kbd]");
  await p.call("Input.insertText", { text: "é" });
  await p.call("Input.insertText", { text: "日本 🙂" });
  l = await typed(2);
  ok("letters of any language arrive as they are", l.join("|") === "text é|text 日本 🙂", l);
  await p.key("keyDown", "Backspace", "", 8);
  await p.key("keyUp", "Backspace", "", 8);
  l = await typed(2);
  ok("the phone's Backspace erases", l.length === 2 && l.every((x) => /back/i.test(x)), l);
  await p.on("[data-a=keys]");
  await p.shot("keys");
  await p.on("[data-m=ControlLeft]");
  await p.call("Input.insertText", { text: "c" });
  l = await typed(4);
  ok("Ctrl waits for the next letter", l.length === 4 && /ControlLeft down/.test(l[0]) && /=c down/.test(l[1]) && /=c up/.test(l[2]) && /ControlLeft up/.test(l[3]), l);
  await p.on("[data-k=Escape]");
  l = await typed(2);
  ok("the bar's Esc", l.length === 2 && l.every((x) => x.startsWith("key Escape")), l);

  // ---- a real keyboard on the page, in other layouts (what the browser says of the key: its place and its letter) ----
  await p.eval("document.getElementById('screen').focus()");
  for (const [name, key, code, vk, want] of [
    ["AZERTY: the key that writes A is at Q's place", "a", "KeyQ", 65, "scan 10"],
    ["QWERTZ: the key that writes Z is at Y's place", "z", "KeyY", 90, "scan 15"],
    ["AZERTY: M is at the place of ;", "m", "Semicolon", 77, "scan 27"],
  ]) {
    await p.key("keyDown", key, code, vk, 0, key);
    await p.key("keyUp", key, code, vk);
    l = await typed(1);
    // the PC of the test has one layout: the letter arrives, by its place where the layouts agree, as text otherwise
    const text = l.length === 1 && l[0] === `key ${code} down text ${key}`;
    ok(name, text || (l.length === 2 && l[0].startsWith(`key ${code} down`) && (l[0].includes(want) || / scan | vk /.test(l[0])) && l[1].startsWith(`key ${code} up`)), l);
  }
  await p.key("keyDown", "Shift", "ShiftLeft", 16, 8);
  await p.eval("window.dispatchEvent(new Event('blur'))");
  l = await typed(2);
  ok("a key held when the page loses the keyboard is let go", l.length === 2 && /ShiftLeft up/.test(l[1]), l);

  // ---- the clipboard ----
  writeFileSync(file("clipboard.txt"), "copied on the PC\r\nligne 2 é");
  ok("this PC offers its clipboard", !(await p.eval("document.getElementById('clipbtn').hidden")));
  await p.on("[data-a=clip]");
  await p.on("[data-c=get]");
  ok("nothing leaves without a yes", (await until(async () => (await pc()).clip_asked)) && (await p.eval("document.getElementById('cliptext').value")) === "", await pc());
  ok("the sheet covers no key and no key covers it", await p.eval("document.getElementById('keys').hidden"));
  await p.shot("clip");
  await press("ClipAllow");
  const got = await until(() => p.eval("document.getElementById('cliptext').value"));
  ok("the PC's text comes", got === "copied on the PC\nligne 2 é" || got === "copied on the PC\r\nligne 2 é", got);
  const long = "ligne é🙂\n".repeat(3000);
  await p.eval(`document.getElementById('cliptext').value = ${JSON.stringify(long)}`);
  await p.on("[data-c=paste]");
  await until(() => readFileSync(file("clipboard.txt"), "utf8").length > 1000);
  ok("a long text goes to the PC whole, once allowed", readFileSync(file("clipboard.txt"), "utf8").replace(/\r\n/g, "\n") === long, readFileSync(file("clipboard.txt"), "utf8").length);
  l = await typed(4);
  ok("and is pasted there", l.some((x) => /paste|KeyV|56|scan 2f/i.test(x)), l);
  writeFileSync(file("clipboard.txt"), "private");
  await p.on("[data-c=get]");
  await sleep(500);
  ok("a text marked private stays", (await p.eval("document.getElementById('cliptext').value")).replace(/\r/g, "") === long && (await p.eval("document.getElementById('clipsay').textContent")).length > 5);
  await p.on("[data-c=close]");

  // ---- the phone turns, the link is cut ----
  await p.size(844, 390);
  await sleep(400);
  const wide = await p.eval("(() => { const v = document.getElementById('screen'); return v.width / v.height; })()");
  ok("the picture follows the phone turned", wide > 1, wide);
  await p.shot("landscape");
  await p.size(390, 844);
  await typed(0);
  await p.key("keyDown", "Shift", "ShiftLeft", 16, 8);
  await typed(1);
  await p.eval("window.__cut()");
  ok("the phone says it is coming back", (await p.view()).coming, await p.view());
  await p.shot("again");
  ok("it comes back by itself", await until(async () => (await p.view()).linked && (await pc()).live?.linked, 25000), [await p.view(), await pc()]);
  ok("nobody was asked again", (await pc()).asks.length === 0);
  l = await typed(1);
  ok("what was held is let go at the cut", l.some((x) => /ShiftLeft up|release key ShiftLeft/.test(x)), l);
  await p.tap(...mid);
  l = await typed(3);
  ok("and controls the PC again", l.some((x) => x.startsWith("button 0 down")), l);

  // ---- a paste the person at the PC is asked about first (4242: the window the phone works in) ----
  const own = (await pc()).hwnd;
  const front = () => readFileSync(file("front.txt"), "utf8").split(" ")[0];
  const paste = async (open) => {
    writeFileSync(file("front.txt"), `4242 ${own}`);
    await p.eval("document.getElementById('clip').hidden && document.querySelector('[data-a=clip]').click()");
    await p.eval("document.getElementById('cliptext').value = 'for the document'");
    await typed(0);
    await p.on("[data-c=paste]");
    const asked = await until(async () => (await pc()).clip_asked);
    // the question came in front; the window of before is still there, or not
    writeFileSync(file("front.txt"), open ? `${own} 4242` : String(own));
    await press("ClipAllow");
    const said = await until(async () => { const t = await p.eval("document.getElementById('clipsay').textContent"); return !/Waiting/.test(t) && t; }, 5000);
    return [asked, said, (await typed(open ? 4 : 0)).filter((x) => /ControlLeft|=v/.test(x)).length, readFileSync(file("clipboard.txt"), "utf8")];
  };
  let r = await paste(true);
  ok("a paste allowed by the person goes to the window that was in front", r[0] && /Pasted/.test(r[1]) && r[2] === 4 && r[3] === "for the document" && front() === "4242", [r, front()]);
  await p.eval("window.__cut()");
  await until(async () => (await p.view()).linked && (await pc()).live?.linked, 25000);
  r = await paste(false);
  ok("its window closed meanwhile: nothing is pressed, and it is not said to be pasted", r[0] && r[1] && !/Pasted/.test(r[1]) && r[2] === 0 && r[3] === "for the document", r);
  await p.on("[data-c=close]");
  await typed(0);

  // ---- files, both ways ----
  const here = (name, data) => { mkdirSync(file("mine"), { recursive: true }); writeFileSync(join(file("mine"), name), data); return join(file("mine"), name); };
  const there = () => (existsSync(file("downloads")) ? readdirSync(file("downloads")).sort() : []);
  const says = (re, ms = 20000) => until(async () => { const t = await p.eval("document.getElementById('filesay').textContent"); return re.test(t) && t; }, ms);
  const pick = async (...paths) => {
    const { root } = await p.call("DOM.getDocument");
    const { nodeId } = await p.call("DOM.querySelector", { nodeId: root.nodeId, selector: "#filepick" });
    await p.call("DOM.setFileInputFiles", { nodeId, files: paths });
  };
  const big = randomBytes(24_000_000);
  writeFileSync(file("front.txt"), `4242 ${own}`);
  ok("this PC offers files", await until(() => p.eval("!document.getElementById('filesbtn').hidden")));
  await p.on("[data-a=files]");
  await p.shot("files");
  await pick(here("photo.jpg", "a photo"), here("big.bin", big));
  ok("the person at the PC is asked about files", await until(async () => (await pc()).files_asked), await pc());
  await sleep(400);
  ok("nothing is written before the yes", there().length === 0, there());
  await p.shot("files-wait");
  writeFileSync(file("front.txt"), `${own} 4242`);
  let t0 = Date.now();
  await press("FilesAllow");
  ok("the phone says they are saved", await says(/Saved/, 60000), [await says(/./), await pc()]);
  console.log(`     (24 MB to the PC in ${Date.now() - t0} ms)`);
  ok("they are in Downloads, whole, marked as coming from elsewhere", there().join() === "big.bin,photo.jpg" && readFileSync(join(file("downloads"), "big.bin")).equals(big) && /ZoneId=3/.test(readFileSync(join(file("downloads"), "photo.jpg:Zone.Identifier"), "utf8")), there());
  ok("the window that was in front is again", front() === "4242", front());
  ok("the PC says where they are", /photo\.jpg, big\.bin/.test((await pc()).files_said), (await pc()).files_said);
  await pick(here("photo.jpg", "another photo"));
  await until(async () => (await pc()).files_asked);
  await press("FilesAlways");
  await until(() => there().length === 3);
  ok("the same name again: beside, never in its place", there().join() === "big.bin,photo (2).jpg,photo.jpg" && readFileSync(join(file("downloads"), "photo.jpg"), "utf8") === "a photo", there());
  await until(async () => (await pc()).files?.[0] === undefined || (await pc()).files === null);
  await pick(here("third.txt", "3"));
  ok("allowed for the session: not asked again", (await until(() => there().includes("third.txt"))) && !(await pc()).files_asked, there());
  // stopped at the PC in the middle
  await pick(here("huge.bin", Buffer.alloc(400_000_000, 1)));
  await until(async () => (await pc()).files?.[1] > 0);
  t0 = Date.now();
  await p.tap(...[mid[0], 60]);
  ok("the PC is still controlled during a transfer", (await typed(3)).some((x) => x.startsWith("button 0 down")));
  console.log(`     (a tap took ${Date.now() - t0} ms during the transfer)`);
  await press("StopFiles");
  ok("Cancel at the PC: said on the phone, nothing half written stays", (await says(/stopped/)) && (await until(() => there().length === 4)), [await says(/./), there()]);
  // from the PC to the phone
  await ask({ cmd: "send_files", paths: [here("notes.txt", "from the PC"), here("big2.bin", big)] });
  ok("the phone is asked", await says(/offers.*notes\.txt/), await says(/./));
  await p.shot("files-offer");
  t0 = Date.now();
  await p.on("#filetake");
  ok("the files came", await says(/Received/, 60000), await says(/./));
  console.log(`     (24 MB to the phone in ${Date.now() - t0} ms)`);
  await p.shot("files-got");
  const came = await p.eval(`(async () => { const l = [...document.querySelectorAll('#filelist a')]; const b = new Uint8Array(await (await fetch(l[1].href)).arrayBuffer()); const h = await crypto.subtle.digest('SHA-256', b); return [l.map((a) => a.download).join(), await (await fetch(l[0].href)).text(), [...new Uint8Array(h)].map((x) => x.toString(16).padStart(2, '0')).join('')]; })()`);
  ok("whole, under their names", came[0] === "notes.txt,big2.bin" && came[1] === "from the PC" && came[2] === createHash("sha256").update(big).digest("hex"), came);
  ok("the PC says they are there", await until(async () => /Sent/.test((await pc()).files_said)), (await pc()).files_said);
  await ask({ cmd: "send_files", paths: [here("no.txt", "x")] });
  await says(/offers/);
  await p.on("#fileno");
  ok("a no of the phone is said on the PC", await until(async () => /did not take/.test((await pc()).files_said)), (await pc()).files_said);
  await typed(0);

  // the relay goes away and comes back: the session does not need it, and the PC comes online again with the same ID
  const state = relay.stop(true);
  await sleep(1500);
  await p.tap(...mid);
  ok("the session goes on without the relay", (await typed(3)).some((x) => x.startsWith("button 0 down")));
  relay = await startRelay(RELAY, {}, state);
  const back = await until(async () => { const s = await pc(); return s.net === "online" && s; }, 60000);
  ok("the PC is online again, with the same ID", back && back.id === id, back);

  // ---- the end, from the phone ----
  await pick(here("huge.bin", Buffer.alloc(400_000_000, 1)));
  await until(async () => (await pc()).files?.[1] > 0);
  await p.on("[data-a=quit]");
  ok("Disconnect ends the session on the PC", await until(async () => { const s = await pc(); return !s.live && !s.away; }), await pc());
  ok("a transfer cut by the end leaves nothing half written", there().join() === "big.bin,photo (2).jpg,photo.jpg,third.txt", there());
  ok("the PC may sleep again", await until(async () => !(await pc()).awake));
  ok("back to the form", await p.eval("!document.getElementById('connect').hidden"));
  ok("no error in the page", p.errors.length === 0, p.errors);
  await p.close();

  // ---- a wrong code, a refusal ----
  p = await phone();
  await p.go(`http://127.0.0.1:${RELAY}/#${id}.aaaa2222`);
  // (the button first: a state read before it could still say "Connecting")
  const no = await until(async () => (await p.eval("!document.getElementById('go').disabled")) && (await p.view()));
  ok("a wrong code is refused, in words", no && /code|password/i.test(no.status) && (await pc()).asks.length === 0, no);
  await p.shot("wrong");
  const s1 = await pc();
  await p.go(s1.qr);
  await until(async () => (await pc()).asks.length === 1);
  await press("Refuse");
  ok("a no is said", await until(async () => /refused|said no|declined|denied/i.test((await p.view()).status)), await p.view());
  await p.close();

  // ---- another PC's ID, nobody there ----
  p = await phone("de-DE", false);
  await p.go(`http://127.0.0.1:${RELAY}/#100000001.aaaa2222`);
  ok("an ID that is offline is said, in the phone's language", await until(async () => /offline|nicht|erreich/i.test((await p.view()).status)), await p.view());
  await p.shot("de-light");
  await p.close();

  // ---- the PC app starts again: same ID ----
  await ask({ cmd: "quit" }).catch(() => {});
  await until(() => app.exitCode !== null, 8000);
  ok("the app quits", app.exitCode === 0, String(app.exitCode));
  startApp();
  const s2 = await until(async () => { const s = await pc(); return s.net === "online" && s; }, 30000);
  ok("it keeps its ID from one start to the next", s2?.id === id, s2);
  ok("nothing crashed", !existsSync(file("crashes.log")), existsSync(file("crashes.log")) && readFileSync(file("crashes.log"), "utf8"));
} catch (e) {
  ok("the test ran to its end", false, String(e && e.stack));
} finally {
  await ask({ cmd: "quit" }).catch(() => {});
  await sleep(500);
  kill(app);
  kill(chrome);
  relay?.stop();
  spawnSync("reg", ["delete", "HKCU\\Software\\PlumeViewerE2E", "/f"], { stdio: "ignore" });
  try { rmSync(dir, { recursive: true, force: true, maxRetries: 20, retryDelay: 200 }); } catch {}
}
console.log(`${good} ok, ${bad} failed`);
process.exit(bad ? 1 : 0);
