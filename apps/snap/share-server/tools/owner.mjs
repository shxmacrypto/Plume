// The owner's commands. The key stays in %USERPROFILE%\.plume\snap-share.json, never in this folder.
//
//   node tools/owner.mjs setup https://plume-snap.<account>.workers.dev     makes the key and shows where to put it
//   node tools/owner.mjs status                 what is used of each budget today
//   node tools/owner.mjs reports                the files people reported
//   node tools/owner.mjs show|hide|restore|remove <link>
//   node tools/owner.mjs close | open           the switch: nothing in, nothing out
import { randomBytes } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join } from "node:path";

const PLACE = process.env.PLUME_SNAP_OWNER || join(homedir(), ".plume", "snap-share.json");
const [what, arg] = process.argv.slice(2);
const stop = (text) => (console.error(text), process.exit(1));
const load = () => {
  try {
    return JSON.parse(readFileSync(PLACE, "utf8"));
  } catch {
    return null;
  }
};

if (what === "setup") {
  const url = /^https?:\/\/[^/]+/.exec(arg || "")?.[0];
  if (!url) stop("Give the address of the server: node tools/owner.mjs setup https://plume-snap.<account>.workers.dev");
  // an existing key is kept: the server would no longer know a new one
  const key = load()?.key || randomBytes(32).toString("hex");
  mkdirSync(dirname(PLACE), { recursive: true });
  writeFileSync(PLACE, JSON.stringify({ url, key }, null, 2) + "\n");
  console.log(`Key kept in ${PLACE}. Give it to the server with:\n  node tools/owner.mjs key | npx wrangler secret put ADMIN_KEY`);
  process.exit(0);
}

const me = load() || stop(`No key yet. First: node tools/owner.mjs setup <address of the server>`);
if (what === "key") {
  process.stdout.write(me.key);
  process.exit(0);
}
if (!["status", "reports", "show", "hide", "restore", "remove", "close", "open"].includes(what)) stop(readFileSync(new URL(import.meta.url), "utf8").split("\nimport")[0].replace(/^\/\/ ?/gm, ""));

let id;
if (["show", "hide", "restore", "remove"].includes(what)) {
  // a link to the page, to the file or to the poster, or the id alone
  id = /(?:^|\/)([2-9a-hjkmnp-z]{26})(?:$|[./?#])/.exec(arg || "")?.[1];
  if (!id) stop("Give the whole link of the file.");
}
const r = await fetch(`${me.url}/api/owner`, { method: "POST", headers: { authorization: `Bearer ${me.key}`, "content-type": "application/json" }, body: JSON.stringify({ do: what, id }) }).catch((e) => stop(`No answer: ${e.cause?.code || e.message}`));
const a = await r.json().catch(() => ({}));
if (!r.ok) stop({ gone: "There is no such file (any more), or the server has no ADMIN_KEY.", auth: "The server does not know this key." }[a.error] || `Refused: ${a.error || r.status}`);

const day = (ms) => new Date(ms).toLocaleString();
const mb = (n) => `${(n / 1e6).toFixed(1)} MB`;
const line = (f) => `${me.url}/${f.id}\n   ${f.type}, ${mb(f.bytes)}, shared ${day(f.made)}, ends ${day(f.expires)}${f.count !== undefined ? `, ${f.count} report(s)` : ""}${f.hidden ? ", HIDDEN" : ""}`;
if (a.reports) console.log(a.reports.length ? a.reports.map(line).join("\n") : "No report.");
else if (a.file) console.log(line(a.file));
else if (what === "remove") console.log("Removed.");
else {
  const use = (name, [n, max], f = String) => console.log(`${name.padEnd(28)} ${f(n)} of ${f(max)} (${Math.round((n / max) * 100)} %)`);
  if (what === "hide" || what === "restore") console.log("Done.");
  console.log(`${a.closed ? "CLOSED" : "Open"}, ${a.files} file(s), new files: ${a.takes}`);
  use("Stored", a.stored, mb);
  use("New today", a.intake, mb);
  use("Requests to objects today", a.requests);
  use("Rows written today", a.rows);
  use("Objects at work today", a.seconds, (n) => `${n} s`);
}
