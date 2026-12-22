// Starts the relay on this PC only (wrangler dev, 127.0.0.1) for the tests, and stops it by PID.
// `node test/dev.mjs [port] [NAME:value…] -- program args…` runs a program against it, then stops it.
import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = resolve(dirname(fileURLToPath(import.meta.url)), "..");

function wrangler() {
  // its own node_modules, or the wrangler.js named by WRANGLER_JS (another copy of the project)
  for (const p of [join(here, "node_modules/wrangler/bin/wrangler.js"), process.env.WRANGLER_JS]) {
    if (p && existsSync(p)) return p;
  }
  throw new Error("npm install first");
}

/// `state`: the folder of a Worker stopped with `stop(true)`, to start it again where it was.
export async function start(port, vars = {}, state = null) {
  const tmp = state || mkdtempSync(join(tmpdir(), "plume-viewer-relay-"));
  // (the inspector's port: 100 above, or `DEV_INSPECTOR_SHIFT` above when the tests must stay in a range of ports)
  const shift = Number(process.env.DEV_INSPECTOR_SHIFT || 100);
  const args = [wrangler(), "dev", "--ip", "127.0.0.1", "--port", String(port), "--inspector-port", String(port + shift), "--persist-to", join(tmp, "state"), "--show-interactive-dev-session=false", "--log-level", "warn"];
  for (const [k, v] of Object.entries(vars)) args.push("--var", `${k}:${v}`);
  const env = { ...process.env, WRANGLER_SEND_METRICS: "false", WRANGLER_LOG_PATH: join(tmp, "logs"), CI: "1" };
  const child = spawn(process.execPath, args, { cwd: here, env, stdio: ["ignore", "pipe", "pipe"] });
  let out = "";
  child.stdout.on("data", (d) => (out += d));
  child.stderr.on("data", (d) => (out += d));
  const base = `http://127.0.0.1:${port}`;
  const stop = (keep) => {
    spawnSync("taskkill", ["/PID", String(child.pid), "/T", "/F"], { stdio: "ignore" });
    if (keep === true) return tmp;
    try {
      rmSync(tmp, { recursive: true, force: true, maxRetries: 20, retryDelay: 200 });
    } catch {
      // still held for a moment
    }
  };
  for (let i = 0; i < 120; i++) {
    if (child.exitCode !== null) break;
    try {
      if ((await fetch(base + "/health")).ok) return { base, pid: child.pid, stop, log: () => out };
    } catch {
      // not yet
    }
    await new Promise((r) => setTimeout(r, 500));
  }
  stop();
  throw new Error("the Worker did not start:\n" + out);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  const cut = args.indexOf("--");
  const run = cut < 0 ? [] : args.splice(cut).slice(1);
  const w = await start(Number(args[0] || 8787), Object.fromEntries(args.slice(1).map((a) => [a.slice(0, a.indexOf(":")), a.slice(a.indexOf(":") + 1)])));
  console.log(`${w.base} pid ${w.pid}`);
  const stop = (code) => (w.stop(), process.exit(code));
  process.on("SIGINT", () => stop(0));
  if (run.length) spawn(run[0], run.slice(1), { stdio: "inherit" }).on("exit", (code) => stop(code ?? 1));
}
