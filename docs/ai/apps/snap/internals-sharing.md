# snap: sharing

Read this when you change the Share button, what is sent, or the client side of the server's contract. The server is `apps/snap/share-server` (see its own tests).

## When

Never by itself. `App::can_share`: `share::base()` exists (the constant `SHARE_LIVE`, or a local test server) and the setting `share` is on. The first press shows one explanation (`share_known`): the file goes to Plume's server, anyone with the link can see it, it is erased after 7 days, it can be erased before.

## Contract

| Request | Meaning |
|---|---|
| `GET /api/status` | `{open, max_photo, max_video}`: read before each sending; no limit is written in the app |
| `POST /api/upload` | the file; `Content-Type`, `X-Plume-Snap: 1`, `X-Size: WxH`, `X-Duration` for a video → 201 `{id, url, delete, expires}` |
| `PUT /api/<id>/poster` | JPEG of the first picture of a video, `Authorization: Bearer <delete>` |
| `DELETE /api/<id>` | erases it, same header |

Errors `{"error": "type|too_big|rate|full|closed|gone|auth|bad"}` → `share::Why` → one sentence each (`flow::why_not`).

## What is sent

- A picture is decoded and encoded again: only its pixels leave. A video has its index moved first (`front::index_first`).
- Too large: the card says its size and the limit and offers a lighter version (JPEG for a picture, `mf::lighter` for a video), then Plume Drop when installed.

## What is checked

HTTPS only (HTTP for `127.0.0.1` in test builds), no redirect, answers of 64 KB at most, the link must be on the server's own address with a plain identifier (`share::link`). The key that erases is sealed with DPAPI in the history (`seal`).
