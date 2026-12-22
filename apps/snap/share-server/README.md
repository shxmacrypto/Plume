# Plume Snap sharing: the server

A photo or a video of Plume Snap behind a link, for 7 days, with a preview on Discord. One Cloudflare Worker and
Durable Objects with SQLite, on the **Workers Free** plan: no R2, no payment card.

```
src/worker.js   the routes, the limits per internet address, the safe headers
src/ledger.js   one object for everything: which files exist, the budgets, the reports, the switch
src/file.js     one object per shared file: its bytes, and its own alarm at the end of the 7 days
src/limits.js   every limit, and the checks on what people send
src/page.js     the page behind a link (the eleven languages of the apps, from the browser's) and its preview tags
public/         its style, its script and its pictures
tools/owner.mjs the owner's commands
test/           limits, page, share (starts its own local server), live.mjs (after a deployment), dev.mjs, discordbot.mjs
```

The client is `apps/snap/src/share`. Nothing is sent unless the person presses Share.

## What is kept, and for how long

- For each shared file: its bytes, type, size in pixels, length in seconds, the first frame of a video, the dates it
  arrived and ends, the SHA-256 of its delete key, and its number of reports.
- **7 days, to the second.** After that the server refuses it, even if its bytes were still there. Its alarm then
  erases its storage; a sweep every hour does it if the alarm failed. Copies kept by a browser are told to end no later
  than the file (one hour at most).
- No account, no cookie, no tracker, no log: observability is off. `wrangler tail` would show the addresses of the
  links, so do not leave it running. Internet addresses are counted in memory only. For reports, one byte of
  `sha256(file + address)` is kept to tell three addresses apart; no address can be found from it.
- The server does not remove what is written inside a file (place, camera, name). **The app does**: it draws a photo
  again before sending it. A video is sent as the app recorded it.

Two things this server cannot erase:

- **Cloudflare's recovery copy.** Durable Objects can be restored "to any point in time in the past 30 days"
  ([SQLite storage API](https://developers.cloudflare.com/durable-objects/api/sqlite-storage-api/)). Nobody can reach the
  file by its link, but Cloudflare may hold the erased bytes for up to 30 days.
- **Discord's copy.** Discord keeps its own copy of a preview it has shown. Deleting the message removes it from the chat.

## Routes

| | |
|---|---|
| `GET /api/status` | `{"open":true,"max_photo":10000000,"max_video":50000000}`: the app asks before each upload and follows these sizes |
| `POST /api/upload` | raw body; `Content-Type` image/png, image/jpeg, image/webp, image/gif or video/mp4; `Content-Length`; `X-Plume-Snap: 1`; `X-Size: 1920x1080`; for a video `X-Duration` in seconds. 201 `{"id","url","delete","expires"}` (unix seconds) |
| `PUT /api/<id>/poster` | JPEG up to 1 MB, `Authorization: Bearer <delete>`, once. 204 |
| `DELETE /api/<id>` | `Authorization: Bearer <delete>`. 204 |
| `GET /<id>` | the page |
| `GET /<id>.<ext>`, `/<id>.poster.jpg` | the file and the first frame: `Range` (206, 8 MB at most per answer), `ETag`, `HEAD` |
| `POST /api/<id>/report` | the button of the page |
| `POST /api/owner` | `tools/owner.mjs` |

Errors are `{"error":"…"}`: `type` 415, `too_big` 413, `rate` 429, `full` and `closed` 503, `gone` 404 (never existed) or
410 (over, erased or hidden), `auth` 401, `bad` 400, 403, 405 or 411.

The type is read from the first bytes, not from the header; SVG and HTML are never taken. An id is 26 letters out of
31 (over 128 random bits), there is no list, and everything is `noindex`. Files are served with `nosniff` and a policy
which lets nothing run.

For good previews, the app must send an MP4 in H.264 with its index first, and **the first frame before it shows the
link**: Discord keeps a preview about 30 minutes.

## The free plan

Read on 2026-12-22. These are for **the whole account**, so Plume Music Jam and the Viewer relay share them.

| Free, per account | Official page | At the limit | Plume Snap's own part |
|---|---|---|---|
| 100,000 Worker requests a day | [Workers limits](https://developers.cloudflare.com/workers/platform/limits/): "resetting at midnight UTC" | every Worker of the account answers "Error 1027" until midnight UTC | see "What no code can prevent" |
| 100,000 Durable Object requests a day | [Durable Objects pricing](https://developers.cloudflare.com/durable-objects/platform/pricing/) | "further operations on your Durable Objects may fail with an error" | **40,000** |
| 13,000 GB-s a day of objects at work | same | same | **4,992** (39,000 s × 0.128 GB) |
| 100,000 rows written a day | same | same | **40,000** |
| 5,000,000 rows read a day | same | same | not counted: the sweep reads the list of files 3 times an hour, under 900,000 rows a day with the most files possible (11,700); a view reads a few |
| 5 GB stored in all | [Durable Objects limits](https://developers.cloudflare.com/durable-objects/platform/limits/) | writing fails | **3 GB** |
| 8 MB per row, 1 GB per object | same | writing fails | rows of 1 MB, 51 MB per object |
| 100 MB per request | [Workers limits](https://developers.cloudflare.com/workers/platform/limits/) | refused by Cloudflare | 10 MB a photo, 50 MB a video |

Static files (`public/`) are "free and unlimited"
([static assets](https://developers.cloudflare.com/workers/static-assets/billing-and-limitations/)). About storage in
Durable Objects, Cloudflare writes "Developers on the Workers Free plan will not be charged"
([changelog](https://developers.cloudflare.com/changelog/post/2025-12-12-durable-objects-sqlite-storage-billing/)).

**What it holds.** 3 GB is about 2,800 photos of 1 MB, or 58 videos of 50 MB, at the same moment. At most 1 GB of new
files a day (about 20 such videos), so one bad day cannot fill the week; steadily, about 8 such videos a day.
Small files are limited by the rows instead: each counts 18 (arrival and removal), so about 1,660 uploads a day.

**What it serves.** Requests to objects: a page 1, a file 3, an upload 5, a first frame 3, a removal 2. A photo looked at
once is about 4, so about 10,000 views a day.

**What gives way first.** New files are refused (`full`) once 75 % of a daily budget is used, or when the 3 GB would be
passed. What is already shared goes on until 100 %; then it answers `full` until midnight UTC, and Jam and the relay
still have their 60 %. One internet address may use, each day, 250 MB of new files, 10,000 requests and 8,000 s, and
each minute 10 uploads, 60 pages, 300 files, 30 other calls and 5 reports. The limits per minute are
[approximate](https://developers.cloudflare.com/workers/runtime-apis/bindings/rate-limit/) and counted per Cloudflare location.

`SNAP_<NAME>` in `[vars]` of `wrangler.toml` makes a limit of `src/limits.js` smaller, never larger.

### What could cost money

- **On Workers Free: nothing.** At a limit Cloudflare refuses; it does not bill.
- **On Workers Paid (from $5 a month) the promise no longer holds.** These budgets stay inside what that plan includes,
  except about 1.2 million object requests in a full month for 1 million included (about $0.15). But a flood of Worker
  requests, which no budget here can stop, would be billed. If the account ever moves to Paid, look at this again.

### What no code can prevent

Every request to a Worker counts in the 100,000 a day of the account, even one that is refused. Somebody flooding this
server, or any other Worker of the account, can stop them all until midnight UTC. It costs nothing, but Jam and the
Viewer relay would stop too. The only real separation is another Cloudflare account for Plume Snap.

## Put it online

1. **Check that the account is on Workers Free, before anything else.** In https://dash.cloudflare.com open
   *Workers & Pages* and look for the plan, then *Manage account > Billing > Subscriptions*: there must be no
   "Workers Paid". (Cloudflare's docs do not say where the plan is shown, so the names may differ a little.) If it is
   Paid, stop and read "What could cost money". Do not enable R2: it is not used.
2. In this folder:

   ```
   npm install
   npm test
   npx wrangler login
   npx wrangler deploy
   ```

   The login opens the browser: the owner signs in and accepts there. The deployment ends with the address,
   `https://plume-snap.<account>.workers.dev`.
3. The owner's key (kept in `%USERPROFILE%\.plume\snap-share.json`, outside the project):

   ```
   node tools/owner.mjs setup https://plume-snap.<account>.workers.dev
   node tools/owner.mjs key | npx wrangler secret put ADMIN_KEY
   node tools/owner.mjs status
   ```

4. To be told of reports on Discord (the message gives no link): `npx wrangler secret put ALERT_WEBHOOK`, then paste the
   address of a webhook of a **private** channel. Without it, look at `node tools/owner.mjs reports` often.
5. **Measure the real server:** `node test/live.mjs https://plume-snap.<account>.workers.dev`. It sends about 92 MB,
   removes it all, and says which `SNAP_VIDEO` to set if the largest files do not pass. Then deploy again.
6. Share a photo and a video, and put both links in https://discord.com/developers/embeds and in a real Discord chat.
7. Only then turn sharing on in the app (`SHARE_LIVE` in `apps/snap/src/share/mod.rs`).

## Close it

- `node tools/owner.mjs close`: nothing in, nothing out, within seconds. `open` undoes it. Files still end at 7 days.
- If that does not answer: `SNAP_CLOSED = "1"` under `[vars]` in `wrangler.toml`, then `npx wrangler deploy`.
- `npx wrangler delete` removes the server **and every shared file**. This cannot be undone.

## When a report arrives

Three reports from different addresses hide a file by themselves, until the owner decides.

```
node tools/owner.mjs reports          the reported files: type, size, dates, never the picture
node tools/owner.mjs hide <link>      nobody can open it any more; the file is kept
node tools/owner.mjs restore <link>   it was fine
node tools/owner.mjs remove <link>    erased
```

**Ordinary case** (somebody's private picture, a password, an insult, a copyright notice): `remove` it. When in doubt,
`remove` it too: whoever shared it still has it on their PC.

**A sexual picture of a minor, or anything that looks like one:**

1. `hide` it at once. Do not open it to check, copy it, take a screenshot of it, or send it to anybody, even to ask
   for advice.
2. Report the link at https://www.cybertip.ca and to the police. Canada's law on this
   ([Mandatory Reporting Act](https://laws-lois.justice.gc.ca/eng/acts/I-20.7/FullText.html)) seems to cover
   whoever hosts content for the public as well: report it, and keep the related data for a time after telling the police.
3. Ask them what to do with the file, then `remove` it when they say so. A hidden file still ends at 7 days: tell them
   that date (`show <link>`) at once.
4. Write down the date, the link and the number of the report. Do not talk about it publicly.

The server has no name and no address of who shared the file, and can only say so. This is general information, not
legal advice: read the current text of the law (the time to keep data was being changed in 2026) or ask a lawyer.

This server does not look inside pictures. If Plume Snap gets many users, reports alone will not be enough.

## Tests

`npm test` takes 40 seconds (5 minutes on a busy PC), stays on this PC, and starts and stops its own server. It covers the contract, forged
types, cut and slow uploads, 12 uploads at once, wrong keys, ranges, the end of the 7 days (one second before, at the
end, the alarm, the sweep, and the bytes really gone from the disk), every budget and limit, reports, the owner's
commands, both switches, and a Discordbot which reads the page and fetches the picture, the first frame and the video as
[Discord's page](https://docs.discord.com/developers/link-previews) describes.

`node test/dev.mjs 8797` starts a server to try by hand. `npx wrangler dev` works too, but its own proxy is slow on
Windows: 50 MB come back in 16 to 43 s, against 0.6 to 0.8 s from the engine itself.

## What only a real deployment can tell

- **Whether the largest files pass on Free.** An object needs about 12 ms of processor per MB received and 4 to 9 ms per MB
  sent (measured here): 0.6 s for 50 MB. Cloudflare gives objects "30 seconds" of processor per request, but the same page
  also says objects "have the same per invocation CPU limits as any Workers do", and a Free Worker has 10 ms. If the
  second one is what applies, **even a photo of 1 MB may be cut (Error 1102)** and this server cannot work on Free.
  Step 5 answers that in two minutes.
- The real speed: Discord wants everything within 10 seconds.
- How Discord really shows the photo and the video.
- That the limits per minute hold at Cloudflare.
