// A stand-in for Discord's preview, after docs.discord.com/developers/link-previews (read 2026-12-22): one GET of the page,
// no script, 2xx, text/html, not an attachment, 5 redirects, 50 MB and 10 seconds for everything, picture and video
// included. The real one can only be tried once the server is on the internet: discord.com/developers/embeds.
const AGENT = "Mozilla/5.0 (compatible; Discordbot/2.0; +https://discordapp.com)";
const TITLE = 70;
const DESC = 350;

/// name first, then property; content first, then value.
function metas(html) {
  const out = [];
  for (const [, inside] of html.matchAll(/<meta\s+([^>]*)>/g)) {
    const a = Object.fromEntries([...inside.matchAll(/([\w:-]+)="([^"]*)"/g)].map(([, k, v]) => [k, v.replace(/&#(\d+);/g, (_, c) => String.fromCharCode(c))]));
    const k = a.name || a.property;
    if (k) out.push([k, a.content ?? a.value]);
  }
  return out;
}

/// Width and height read in the file itself.
function measure(b) {
  if (b.readUInt32BE(0) === 0x89504e47) return [b.readUInt32BE(16), b.readUInt32BE(20)];
  if (b[0] === 0xff) {
    for (let i = 2; i < b.length; i += 2 + b.readUInt16BE(i + 2)) if (b[i + 1] >= 0xc0 && b[i + 1] <= 0xc3) return [b.readUInt16BE(i + 7), b.readUInt16BE(i + 5)];
  }
  const t = b.indexOf("tkhd"); // MP4: the size of the first track, 16.16 numbers at the end of its header
  if (t > 0) {
    const end = t - 4 + b.readUInt32BE(t - 4);
    return [b.readUInt32BE(end - 8) >>> 16, b.readUInt32BE(end - 4) >>> 16];
  }
  return null;
}

/// Reads `/<id>` and says what Discord would show; `ok(condition, name)` counts.
export async function bot(base, id, { ok, video, file, image }) {
  const start = Date.now();
  let read = 0;
  const get = async (url, headers = {}) => {
    const r = await fetch(url, { headers: { "user-agent": AGENT, connection: "close", ...headers }, signal: AbortSignal.timeout(10_000) });
    const b = Buffer.from(await r.arrayBuffer());
    read += b.length;
    return { r, b };
  };
  const { r, b } = await get(`${base}/${id}`);
  const all = metas(b.toString());
  const first = (...k) => all.find(([n, v]) => k.includes(n) && v)?.[1];
  const last = (...k) => all.findLast(([n]) => k.includes(n))?.[1];
  const what = video ? "video" : "photo";
  ok(r.ok && /^text\/html/.test(r.headers.get("content-type")) && !r.headers.get("content-disposition"), `${what}: a page it accepts`);
  ok(Buffer.byteLength(first("og:title", "twitter:title")) <= TITLE && Buffer.byteLength(first("og:description")) <= DESC && first("og:site_name") === "Plume Snap", `${what}: title, description, site`);
  ok(/^#[0-9a-f]{6}$/i.test(last("theme-color")), `${what}: accent colour`);
  ok(all.every(([, v]) => v.length < 2048), `${what}: no address too long`);
  const layout = last("og:type", "twitter:card");
  ok(all.filter(([k]) => k === "og:image").length === 1, `${what}: one og:image`);
  const pic = await get(first("og:image"));
  const said = [Number(last("og:image:width")), Number(last("og:image:height"))];
  ok(pic.r.ok && pic.r.headers.get("content-type") === last("og:image:type"), `${what}: the picture and its type`);
  ok(JSON.stringify(measure(pic.b)) === JSON.stringify(said), `${what}: the picture has the size it says`, `${measure(pic.b)} ${said}`);
  if (video) {
    ok(layout === "player" && last("og:type") === "video.other", "video: layout with a player");
    ok(pic.b.equals(image), "video: og:image is its first frame");
    ok(last("og:video:type") === "video/mp4", "video: a type it plays");
    const src = first("og:video");
    ok(/\.mp4$/.test(src), "video: straight to the file");
    const start = await get(src, { range: "bytes=0-65535" });
    ok(start.r.status === 206 && /^bytes 0-\d+\/\d+$/.test(start.r.headers.get("content-range")), "video: it can read the beginning only");
    const v = await get(src);
    ok(v.r.ok && v.r.headers.get("content-type") === "video/mp4" && v.b.equals(file) && Number(v.r.headers.get("content-length")) === file.length, "video: the file");
    ok(JSON.stringify(measure(v.b)) === JSON.stringify([Number(last("og:video:width")), Number(last("og:video:height"))]), "video: it has the size it says");
  } else {
    ok(layout === "summary_large_image", "photo: layout with the large picture");
    ok(pic.b.equals(file), "photo: the picture is the file");
  }
  ok(read < 50e6 && Date.now() - start < 10_000, `${what}: under 50 MB and 10 seconds`, `${read} bytes, ${Date.now() - start} ms`);
}
