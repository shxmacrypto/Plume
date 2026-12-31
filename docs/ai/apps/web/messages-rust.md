# web: messages from Rust to the interface, and the state object

Read this when you change what Rust pushes to the interface (`U()` state, lists, results) or add a global function the interface exposes to Rust.

Rust calls interface functions with `evaluate_script`: `App::js` (current window, only once `ui_ready`), `App::js_win` (a given window), `App::js_all` (all windows). The functions are globals defined on `window` in `src/ui/*.js`. Arguments are JSON written with `serde_json` (never string-concatenated user text), so a page-controlled string is data. The interface must show such strings with `esc()` or `textContent` (checked by `tests/ui_inject.test.js`).

## State: `U(state)` (`App::push`)

Sent after nearly every change. Fields:

| Field | Meaning |
|---|---|
| `tabs` | Array of `{id, t title, u shown address (`about:blank` until the first document of a `window.open` tab), f favicon ("" for private tabs), l loading, p private, g group, pin, s asleep, ram bytes, ns never-sleep host, nt has note, c container, au audio 0/1/2, mu muted, pip, bc bad certificate}` |
| `a` | Active tab id |
| `back`, `fwd`, `star`, `z` zoom, `closed` (any closed tab) | Active tab state |
| `groups`, `bm` bookmarks, `cfg` all settings | |
| `eco`, `max`, `fs` (window fullscreen), `pageFs`, `zen` | Window state |
| `asleep` | Count of tabs without a page |
| `info` | The active tab's info bar (`k` = `save` `unlock` `choose` `gen` `site` `ext-ok` `store` `crash` `hung` `noview`) |
| `bar` | First message above the page: `{k, n}` or null, see [internals-engine-recovery.md](internals-engine-recovery.md) |
| `priv`, `blocked`, `speaking`, `host`, `abSite` (blocker on for host), `darkSite` | Active page |
| `vault` | `{exists, unlocked, n, hello}` |
| `dl` running count, `dlAny` | Downloads this window lists |
| `exts` (enabled ones), `extOn`, `ubol` `{note, on}`, `adlist` (domain count) | Extensions and blockers |
| `restart` | A `rs` setting differs from start |
| `dev`, `lang`, `hub` (`hub_look`: theme, accent, glass of Plume Suite), `version`, `repo`, `installed`, `isDefault`, `batt` | |
| `spaces`, `space`, `notesLocked` (vault exists and locked) | |
| `split` `{a, b, r}` | |
| `tint` (with `adaptive`), `daily` (picture of the day meta when `ntpBg = daily`), `ntpV` (cache buster), `ccList`, `focus` `{phase, end}`, `peek` (peek address) | |
| `lite` (bits for host), `liteSite`, `sidep`, `sideR`, `popup` | |

`push` returns at once while there is no tab (start on battery used to crash on index 0).

## Other pushed functions

| Function | Arg | Defined in | Sent by |
|---|---|---|---|
| `L` | `{hist}` (first 400 history entries) | app.js | `push_lists` |
| `HFOUND` | `{q, hist}`: at most 400 pages of the whole history whose title or address holds `q` | app.js (ignored when `q` is no longer what is asked) | `hist-find` |
| `D` | download list | app.js | `push_downloads` |
| `X` | `{list, rec, on, upd}` extensions, recommended, state of their updates | settings.js | `push_exts` |
| `P` | `[{i, o, u, s, t}]` vault items without passwords (`s`: `http` or `https`) | settings.js | `push_vault` (all windows), `vault-list` (the asking one) |
| `R` | `(i, password)` | settings.js | `vault-reveal` |
| `vaultRes` | `{ok, err, hello}` | app.js | vault create/unlock, Hello |
| `toast` | `(key, values)` | app.js | `App::toast` and others |
| `blk` | blocked count | app.js | `count_blocked` |
| `dlStarted` | `(name, id)` | app.js | new download |
| `extAdded`, `extErr` | name / message | app.js | extensions |
| `impDone` | `{b, h, errors}` | app.js | import |
| `IMPL` | detected profiles | app.js | `imp-detect` |
| `pwImported` | n | app.js | CSV import |
| `MEDIA` | `{state: need/installing/info/error, info, url, msg, tool}` | app.js | media |
| `UPDS` | update state (see [internals-install-default-updates.md](internals-install-default-updates.md)) | app.js | `Ev::Upd` |
| `focusBar(force)`, `openPanel(m, sub)`, `openUnlock(save)`, `pageClicked()`, `openPage(name)`, `openPalette()`, `openTabSearch()` | | app.js, feat_core.js, feat_nav.js, feat_tabs.js | commands |
| `tabOver(x, y)`, `tabDropped(id, x, y)`, `renameGroup(g)` | | app.js | tab drag |
| `devOpen(bool)`, `devReset()`, `DT.res(r, json)`, `DT.ev(name, json)` | | devtools.js | DevTools |
| `RAM` | `{tabs: {id: [bytes, shared]}, procs}` | feat_perf.js | `on_procs` |
| `STATS` | stats | feat_perf.js | |
| `ARCH`, `ALLTABS`, `SESS`, `NOTE` | | feat_tabs.js | |
| `peekOpen(url)`, `peekUrl(url)`, `peekClosed()` | | feat_tabs.js | peek |
| `privRep(rep)`, `pwGen(pw)`, `pwAuditRes(r)`, `pwBreach(list)` (`null`: nothing was checked) | | feat_priv.js | |
| `siData(v)` (called as `window.siData&&siData(...)`) | | feat_site.js | site panel |
| `wxRes`, `todoRes`, `ccRes` | | feat_look.js | |
| `focusEnd(next)`, `dqColor(v, copied)`, `expDone({ok, path, cut})`, `rlRes(list)` | | feat_tools.js | |
| `siteSearchFound(found, url)` | | feat_search.js | |
| `mode && setMode(null)` | | app.js | `remote_open` closes an open panel |

Toast keys sent from Rust include `cleared`, `def.done`, `ext-off`, `ext-bad`, `ext-dl`, `pw-saved`, `pw-breached`, `hello-*`, `sess-saved`, `sess-exported`, `sess-imported`, `ntp-big`, `cc-*`, `exp-busy`, `rl-*`, `si-cleared`, `si-err`. The interface shows `TXT.en['toast.'+k]` translated, else the raw text.

## Start sequence of the interface

`src/ui/boot.js` (last file of the document): sets the reload icon, `applyLang()`, wraps `U` to end the splash 850 ms after the first state (`endSplash`; without a state the splash stays: ended too early, somebody known would get the onboarding), sends `ov {v: true}` (the restored page stays hidden behind the splash), `sendOvr()`, then `ready`.
