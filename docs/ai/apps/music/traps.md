# music: traps, invariants and reasons

Read this before changing Plume Music: what must stay true, decisions that look odd but are deliberate (with where the reason is written), and Windows quirks handled.

## Data safety

- **Never write over a state file that could not be read.** `library::read_state`: missing → may write; held by another program (4 tries × 150 ms) → `frozen`, never written this session; unparsable → renamed `<name>.broken-<time>.json` first. Used by `Library`, `Settings`, `community::Cache`, `link::store::Store`. `History` has the same rule (append only when frozen). Reason: comments and audit #2 in tests.
- Every state file is written whole to `.tmp` then renamed (`library::write_atomic` for new code). `Library` stays `dirty` until a write landed.
- `link.json`'s switches `on` / `keep` are written only by the window (`Store::save_switches`); the link thread's saves keep the file's values.
- The DeepL key never reaches the file in clear (`deepl_sealed`, DPAPI); `deepl_key` in the file stays empty so older versions still open it.
- Growing folders are trimmed only by `cache::trim_folders`, never touching the library's covers, lyrics and what the person made.
- `Library::load` drops songs that were only seen (search results, radios, mixes are inserted with `added = 0`). Anything you want to persist must set `added`, be liked, played, local, in a playlist, in `recent`, in `swaps` or in the queue.
- The cache only deletes files nobody holds open (`delete_unused` with `FILE_FLAG_DELETE_ON_CLOSE` and share mode 0) and never the downloads folder.

- **A key starting with `in:` is a song without sound yet** (`accounts::take::PASSING`): check `take::waiting` before giving a key to the player, a download, the Jam or the phone. It becomes a real key through `Library::found` and `App::keys_moved`.
- `accounts.json` is written after the library, never before: the other way round, a crash would lose songs for good (they count as already brought).
- A refresh never removes, unlikes or reorders: what the person took out here is in `Account.seen` and must stay out.
- `account\music.bin` is written after `library.json`, never before, and a new field of `Track` or `Playlist` that should follow the person needs `account::tie` both ways (`view` and `apply`): one way only, it is seen as a change at every exchange.
- **A file of the person is never written in place**: `files.rs` (working copy, checked, then `ReplaceFileW`). Tag edits also compare the whole sound first. Downloads get their name only when finished.
- **A song's key changes when its file moves** (`App::keys_moved`): whatever keeps a key must follow there.
- **Files only online (OneDrive) are never opened by a scan** (`library::online`): opening one downloads it.
- The watcher must not hold a USB drive open (`watch::unpluggable`): Windows could not eject it.

## Audio engine

- `header::source` for any file given to Symphonia, and `opus::codecs()` instead of Symphonia's own registry: a panic ends a release build (`panic = "abort"`).
- After an error the engine starts nothing by itself (`follower`): the window decides (wait, try again, next).

- The engine is the clock. UI positions are interpolated from `Status.at`; the music video and the lyrics follow the sound, never their own timer (`ui/cross.rs`, `clip::steer`).
- `Cmd::Load` with the same id as the prepared `next` and `start_at == 0` reuses its decoding: always prepare with the id you will load with.
- `Status.pos` subtracts what Windows still holds (`Output::queued`): do not use frames written as the position.
- The tap must stay lock-free and allocation-free (`viz::Tap`): the audio thread must never wait.
- Speed clamp is 0.98–1.02 in `audio::run`; the `Cmd::Speed` doc says 0.99–1.01 (the code is the truth); the Jam asks at most ±0.8 %.
- A seek during a crossfade cancels it on purpose (`Cmd::Seek` comment).
- Gap and crossfade exclude each other (engine `pausing`), and a Jam always sends gap 0 (`send_gap`: everybody must hear the same thing).
- `open_patiently` retries sharing violations for 2 s (antivirus and sync tools briefly hold files just written).

## YouTube and tools

- yt-dlp args always end with `--` before the URL (an id starting with `-` cannot become an option); ids are validated (`yt_id_ok`, `good_yt`, `valid_yt`) wherever they come from outside (file comments, Jam, community, phone).
- Downloads of tools are kept only when verified: yt-dlp against the release's own `SHA2-256SUMS`, FFmpeg and QuickJS-NG against a pinned SHA-256 (FFmpeg: the same pin in Convert, Cut, Web; a test compares them). Do not add an unverified fallback.
- The folder build of yt-dlp must not be updated with its own `-U` (it would put the one-file exe in place; comment in `update_tools_weekly`).
- `--fixup never` on song downloads: the player reads YouTube's stream format as is and keeps the file open while it plays.
- Media Foundation cannot seek in fragmented MP4: clips are rewritten by `mp4::defragment` before use.
- Interactive searches are never "patient"; only import threads call `yt::be_patient()` (429/503 backoff shared through `CALM_UNTIL`).
- "When in doubt, no clip": wrong clips are worse than the cover (`find_clip` comment). Memos marked `c2`; older memos are discarded.

## YouTube asked directly

- A 403 in the middle of a song is about the **visitor**, not the address's age: waiting does not help, another visitor does (`direct.rs`, measured). Never go on from another file at the same byte: `same_file` first.
- Only `VISION` gives addresses that are served; only `QUEST` says `loudnessDb`. yt-dlp's plain ways ask as the same player as `VISION`: only `Way::Script` (QuickJS) asks as another one. When YouTube changes this, yt-dlp takes over by itself: look at `PLUME_MUSIC_CLIP_LOG`, and run the ignored test `direct_way_on_youtube`.
- A quieter song is never raised on YouTube's word alone: its peaks are unknown and it would distort. It is measured first.

## Lyrics

- Wrong lyrics are worse than none (`names.rs` comment): only `Match::Same` lyrics keep their timing; other recordings are stored untimed.
- A person's pick (`chosen`/`none`) always wins over searches, even one that finishes after the pick (`store`).
- YouTube's automatic captions are used only as word times and never shown or stored (`timing.rs`, `heard.rs` comments).
- Word timing is fetched only when words are on screen (it asks YouTube several times).

## Jam and phone link

- The Jam code is a secret: never logged (`Code`'s `Debug` prints `Code(…)`), sent in a header (`x-jam-code`), never in a URL except the invite link itself.
- `parse_link` accepts only two exact forms; anything from a command line or page is confirmed by the person before joining.
- A song from the Jam is only ever the same recording or a safe match (`bridge::safe`, score ≥ 0.85, length ±3 s); never a path or cover address from others.
- Phone link: the HMACs bind both DTLS fingerprints (a relay that swaps descriptions is caught); wrong proofs are counted per relay-reported address, never per phone (so nobody can lock someone else out); the QR secret is in the URL fragment, works once, 5 minutes. Secrets in `link.json` are DPAPI-protected. **The feature is set aside by its owner.**

## Windows quirks handled

- `TaskbarButtonCreated` comes again after Explorer restarts: buttons are re-added (`Thumb::created`).
- Windows timers tick every 15.6 ms: 16 ms waits two ticks (≈ 32 fps), 15 ms gives ≈ 64 fps for the stage (comment in `App::kick`).
- A window in the tray, fully covered by the foreground window, cloaked or minimised counts as hidden (`check_hidden`, `covered`): no repaints for status, clips paused.
- Minimised, Windows still asks for an image, of the size of a title: `App::paint` then draws only the background (until 2.4.0 the equalizer of the Settings page stopped the program there).
- An animation that asks for the next image must ask again in each image it draws (`waves.rising` is taken back in `after_paint`): a control may leave the screen in the middle, and images without end keep the 250 ms clock (`TICK`) from ever running.
- WASAPI device loss: output reopened after 300 ms; a new default device followed once a second when "Like Windows".
- A Bluetooth "connect" success only means the driver tries: the endpoint is polled for 10 s.
- The Discord pipe is opened at anonymous impersonation level.
- `nocase::find` works on the original text: lower-casing can change byte lengths (`bare_title` test).

## Settings that look wrong but are right

- `discord_presence` is the stored name of `discord` (default on): old files said off under the old key from a time no build could show anything.
- `glass` in the file is the person's own choice; the glass in effect is not written (it may follow Plume Suite).
- `Settings::background` doc lists cover/blur/gif/plain/visualizers; `video` is also valid (music video).
- Caption language codes from yt-dlp go through `yt::lang_code_ok` before any file name or argument.
- `cache_drop_after` = 1 means "right away" (deleted the song after), 0 means keep.
