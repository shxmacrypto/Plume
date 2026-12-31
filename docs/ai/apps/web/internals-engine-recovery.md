# web: internals of the engine's falls, recovery after a bad end, and how the files are written

Read this when you change how Plume Web starts or replaces WebView2, what happens when one of its processes stops, the bars offered after a crash, or the way `plume.json`, the vault and the lists are read and written.

## Waiting for the engine (`vendor/wry/src/webview2/wait.rs`, `src/engine.rs`)

- Every wait for an answer of WebView2 goes through `wry::wait_for_answer(&rx, limit)`: it pumps messages and always ends: the answer, `E_ABORT` as soon as the handler is let go without being called, `ERROR_TIMEOUT` at the limit; a `WM_QUIT` seen meanwhile is posted again. Handlers send their error too (never `code?` before the send). Never use `webview2_com::wait_with_pump`: it has no end.
- `engine::start(owner, make)` makes the first view of an engine (start, and after a fall): a refusal is tried again for 8 s (`engine::nap` between tries), then a Retry/Cancel box gives the reason and the code. "Not found" (0x80070002/3, no WebView2 on the PC) and a timeout ask at once. Cancel closes Plume Web with its files as they were.
- `--restarted=<pid>`: the new process waits for the end of the old one (`engine::wait_for_end`, 15 s at most) before it reads anything.
- An ordinary start waits too (`engine::wait_for_profile`, 35 s at most, before `doh_prefs` and the first view): the engine of the Plume that just closed may run on for 10 to 30 s, and a view asked at that moment never answers. It is known by `EBWebView\lockfile`, which Chromium holds open. Closing the views one by one at the end does not make the engine leave sooner.
- `load_url` does not translate `plume://` (only the first address of a view is): the interface is loaded again with `http://plume.ui/`.

## A process of the engine stops (`engine::watch` → `Ev::Fall(who, Fall, age)` → `App::on_fall`)

| What | Then |
|---|---|
| WebView2 does not make the page of a tab (`build_view`) | `no_view`: asked again after 0.3, 1.5 and 5 s (`AGAIN`; once only after a time-out), the tab shown as loading; then info bar `noview` with Reload. `has_view` forgets the count and the bar |
| Page of a tab on screen | `page_fell`: loaded again once by its address (`revive`) with the toast `page-crash`; a second time within a minute: info bar `crash` with Reload |
| Page of a tab in the background | `Tab.dead`; `activate` loads it again |
| Page that no longer answers | info bar `hung`: Stop it → `stop_page` finds its process in `Ev::Procs`, ends it, then as above |
| Interface of a window | `ui_again`: `plume://ui/` is loaded again, `ready` brings the whole state back; more than 3 times in a minute → `engine_again` |
| Browser process (every view is dead) | `engine_again`: new engine in the same windows; tabs keep their address, asleep except the ones shown; downloads `fail`; bar `engine`; more than 3 times in a minute asks first |
| Frame, GPU, network, audio | Nothing: the engine starts them again |

`AGE` numbers the engines: events of views already replaced are dropped.

## After a bad end (`src/recover.rs`)

`plume.open` exists while Plume Web runs (removed by `closed` at a normal end and at the end of the Windows session). Found at the start = bad end; its number counts the ones in a row (back to 0 after a minute, `settled`). The bar above the page (`App::bars`; the state's `bar` is the first one, `{k, n}`, with a close button; answer: message `bar`):

| `k` | When | Button |
|---|---|---|
| `crash`, `crash2` | `restore` on: the tabs are back; `crash2` when it fell again right after the start (the page shown is then left asleep) | |
| `lost` | `restore` off: the tabs of the last session, kept in `plume.json` › `lost` until answered | Restore tabs |
| `engine` | after `engine_again` | |
| `backup`, `broken`, `held`, `disk` | `plume.json` read from its copy / damaged without a copy / held by another program / cannot be written | Restart (`held`) |

`save_soon` saves 4 s after tabs change, so that little is missing after a power cut.

## Files (`src/store.rs`)

- Read: `store::json`, `bytes`. `Absent`, `Good`, `Damaged` (set aside as `<name>.broken.<ext>`, up to 3), `Held` (asked again for about 0.6 s, then frozen: nothing is written over it this session).
- Write: `store::write`: `.tmp`, `sync_all`, rename; refuses a frozen file. `plume.json` goes through `save_state` (own thread, only the latest state), `flush` waits for it at the end. `store::later(path, data)` gives another file to the same thread (`stats.json`): never flush a file to the disk on the window's thread for something nobody waits for.
- `plume.bak`: copy of `plume.json` from the last good read, renewed every 12 h; used when `plume.json` is damaged or gone. `store::forget_backup` when something is erased on purpose (history, clear all, clear on exit) makes the next write replace the copy too.
- `plume.json` held at the start: a box (Cancel, Try again, Continue without it) before anything else; "Continue" writes nothing over it.
- `App::cont_gc` (folders of deleted containers) only runs when `plume.json` was really read.
- `vault.bak`: previous `vault.bin`, used when `vault.bin` is damaged; the same key opens both.
