// The Worker on this PC only (Miniflare, the engine of `wrangler dev`), for the tests. Nothing goes to Cloudflare.
//   node test/dev.mjs [port]    a server to try by hand, with a photo and a video in it when `media` has some
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { Log, LogLevel, Miniflare } from "miniflare";

export const here = resolve(dirname(fileURLToPath(import.meta.url)), "..");
export const ADMIN = "ab".repeat(32);
const LIMITS = { UPLOAD_LIMIT: 10, PAGE_LIMIT: 60, FILE_LIMIT: 300, API_LIMIT: 30, REPORT_LIMIT: 5 };

/// `vars`: the SNAP_ variables of limits.js. `rates: false` leaves out the limits per minute.
export async function start({ port = 0, vars = {}, rates = true, more = {} } = {}) {
  const dir = mkdtempSync(join(tmpdir(), "plume-snap-"));
  const mf = new Miniflare({
    host: "127.0.0.1", port, log: new Log(LogLevel.ERROR),
    name: "plume-snap", rootPath: here, modulesRoot: join(here, "src"),
    modules: ["worker", "limits", "ledger", "file", "page"].map((f) => ({ type: "ESModule", path: join(here, `src/${f}.js`) })),
    compatibilityDate: "2025-10-01",
    bindings: { SNAP_TEST: "1", ADMIN_KEY: ADMIN, ...vars },
    durableObjects: { FILES: { className: "SnapFile", useSQLite: true }, LEDGER: { className: "SnapLedger", useSQLite: true } },
    durableObjectsPersist: join(dir, "do"),
    assets: { directory: join(here, "public"), routerConfig: { has_user_worker: true } },
    ratelimits: rates ? Object.fromEntries(Object.entries(LIMITS).map(([k, limit]) => [k, { simple: { limit, period: 60 } }])) : {},
    ...more,
  });
  const base = String(await mf.ready).replace(/\/$/, "");
  const stop = async () => {
    await mf.dispose();
    rmSync(dir, { recursive: true, force: true, maxRetries: 20, retryDelay: 200 });
  };
  return { mf, base, dir, stop };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const s = await start({ port: Number(process.argv[2] || 8797) });
  console.log(s.base);
  process.on("SIGINT", async () => (await s.stop(), process.exit(0)));
}
