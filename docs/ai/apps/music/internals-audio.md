# music: audio engine and output

Read this when you change decoding, the output thread, gapless/crossfade/gap between songs, Jam timing (`PlayAt`, `Speed`), the volume ramp, WASAPI or "Play on" outputs.

Files: `src/audio.rs` (engine), `src/wasapi.rs` (`Output`), `src/devices.rs` (output choice, Bluetooth connect), `src/eq.rs` (see [internals-equalizer.md](internals-equalizer.md)), `src/viz.rs` (`Tap`, see [internals-visualizer.md](internals-visualizer.md)).

## Threads

| Thread name | Made by | Owns |
|---|---|---|
| `audio` | `Engine::start` | `Output`, current `Source` (`cur`), prepared `Source` (`next`), `Eq`, `Limiter`, all mixing state. COM MTA (`CoInitializeEx(COINIT_MULTITHREADED)`). |
| `decode` (one per `Source`) | `Source::start` | Symphonia reader + decoder + Rubato resampler of one song (its first frames, a delay, are dropped and it is emptied at the end: a song is exactly as long as it is). Ends at song end, on `stop`, or on error. |

The window talks to the engine only through `Engine::send(Cmd)` (an `mpsc` channel) and reads `Engine::status()` (an `Arc<Mutex<Status>>` refreshed every 30 ms). The engine reports back through the `notes` closure given to `Engine::start` (the UI wraps it into a window message; see [architecture.md](architecture.md)).

## Commands (`audio::Cmd`)

| Command | Effect |
|---|---|
| `Load(Spec, play)` | Current song replaced. If `next` is the same `id` and `start_at == 0.0`, its decoding is reused (no re-open). Resets `start`, `hold`, gain to 0 (fade-in), crossfade state. Emits `Note::Started(id)` at once. |
| `Next(Option<Spec>)` | The song after this one. Only replaces `next` if the id differs. Decoding of `next` starts when the current song has less than `(xfade + 25)` seconds left (or unknown length). |
| `Play` / `Pause` | `playing` flag; gain ramps (12 ms) so no click. Pause clears a pending `PlayAt`. |
| `Seek(t)` | Clears the buffer, bumps the epoch, decoder seeks. A seek during a crossfade cancels it (`next` dropped, restarted later). Clears `hold` (gap) and `tail`. |
| `PlayAt(pos, Instant)` | Jam: sound at `pos` must be heard at that `Instant`. Seeks only if more than 1 ms off. Silent until the moment; if late, the late frames are skipped (`Source::skip`). |
| `Speed(s)` | Clamped to 0.98..1.02 (doc comment says 0.99..1.01; the clamp is the truth). Linear interpolation between frames. Used by the Jam to close small drifts. |
| `Volume(v)` | 0..1. Applied as `volume * volume` (a perceptual curve). |
| `Eq(Params)` | `Eq::set`; the bands glide. |
| `Crossfade(s)` | 0..12 s. |
| `Gap(s)` | 0..10 s of silence between songs when gapless is off. Ignored when a crossfade is set (songs overlap). |
| `Output(Option<String>)` | "Play on" endpoint id, `None` = follow Windows' default. Forces a reopen. |

## Notes back (`audio::Note`)

`Started(id)`, `Crossing(id)` (the next song starts under the end of this one: the UI moves picture and words now), `Ended(id)`, `Ready(id)` (≥ 0.2 s decoded, or finished), `Failed(id, msg)` (told once; nothing follows by itself, the window decides), `OutputLost(id)` (the chosen output vanished; engine fell back to the default and forgot the choice).

## `Status`

`id`, `pos` (seconds heard = frames taken minus Windows' padding `Output::queued`), `at` (Instant of the sample), `dur`, `playing`, `buffering`, `rate`, `level` (smoothed peak), `device_ok` (an output is open), `underruns` (block wanted a full buffer while sound was on), `resting` (the output is stopped, see below), `fade: Option<Fade>` (`from`, `to`, `t` 0..1 as heard, `secs`, `to_pos`), `output`, `following`. It is written at every turn of the loop, with or without an output: without one, a song that should play is `playing` and `buffering` at its place.

## One song: `Source` and its decode thread

- `Spec { id, path, growth, gain_db, start_at }`. `gain_db` is the loudness correction (`App::gain`, see [internals-playback-queue.md](internals-playback-queue.md)) turned into a linear factor. `Cmd::Gain { id, db, always }` changes it for the current or next song: at once before its first sound, else in a glide (`Source::glide`, per frame, no step).
- Buffer: `Inner.buf: VecDeque<f32>` interleaved stereo at the output rate. The decoder fills up to `AHEAD` = 2.0 s and waits on a `Condvar` (200 ms timeout).
- `epoch`: bumped on every seek; `push` drops data of an older epoch so stale samples never play.
- Decode: Symphonia probe with `enable_gapless: true` (encoder delay/padding removed), default track, codec from the registry. Enabled codecs (Cargo features): mp3, aac, isomp4, flac, vorbis, ogg, wav, aiff, alac, pcm, adpcm; Opus through Windows' own decoder (`opus.rs`, a Media Foundation transform added to Symphonia's registry by `opus::codecs()`; without it the song says so). `opus::lead` is what is cut at the start of an Opus song (`decode`), and a jump starts 80 ms earlier. `header::source` reads the file's numbers first ([internals-files-and-tags.md](internals-files-and-tags.md)).
- Channels: mono doubled, more than two channels: the first two only (no downmix).
- Resampling: Rubato `FftFixedIn` from file rate to output rate, `CHUNK` = 1024 frames per channel; `None` when rates are equal. At EOF the remainder goes through `process_partial` and is cut to the exact expected length.
- Accurate seek: `SeekMode::Accurate`; frames between the packet start and the asked time (`required_ts - actual_ts`) are dropped (`early`). A seek the reader refuses because it is past the last sound (`past_the_end`; the bar dragged to its end, whose time may round up) is the end of the song.
- Samples: `sound` turns what is no number (float files can hold it) into silence and keeps the others as they are, above full scale too (the limiter deals with them).
- Decode errors: `DecodeError` skips the packet; `ResetRequired` resets the decoder; other errors end the song with `Inner.error` (reported as `Note::Failed`).
- `open_patiently`: retries `File::open` for up to 40 × 50 ms on Windows errors 32/33 (sharing/lock violation; antivirus or sync tool holding a just-written file).

### Reading a file that is still downloading (`Growth`, `GrowingFile`)

- `Growth { done, failed }` is shared with the downloader (direct download or yt-dlp, see [internals-ytdlp-ffmpeg.md](internals-ytdlp-ffmpeg.md)).
- `GrowingFile::read` waits 25 ms per loop for new bytes; error after 60 s without bytes ("download stalled"), on `failed` or on `stop`. After `done` it reads once more (last bytes may have landed in between).
- `is_seekable()` and `byte_len()` are false/None until done, so the MP4 reader streams up to the first media data without asking for the total size. `header::check_start` reads the same boxes first.
- `Seek(End)` blocks until done.
- A user seek in a growing file waits for the download to finish, then reopens the file as a normal file.
- An MP3 without length in its header: the duration is read again from the whole file once `done`.

## The output loop (`audio::run`)

Each turn: drain commands; open the output if needed; start `next` decoding if due; once a second check the device; rest or wake the output; `Output::feed(100, fill)` (waits up to 100 ms for WASAPI's event), or, without a running output, wait for the next command (50 ms at most without an output or while a song gets ready, else 1 s); then the notes and the status.

Rest: after `REST` = 5 s without anything heard (paused, or no song; the fade out is over), `Output::stop`: the stream stays open but takes no more silence, so the sound card and Windows can sleep. It starts again in the turn where a command makes something play (a `PlayAt` too: at the command, not at its moment), and a `Load` keeps it ready for another 5 s. A `Start` that fails opens the output again.

In `fill`, for `n` frames:

1. `PlayAt` handling: the block is heard after what Windows still holds (`full - n`). If the target moment is later than this block: silent. If the source is not `ready()`: silent and `buffering`. If late: skip the late frames, start now.
2. Gap (`hold` frames of silence before a song that just took over, only when `pausing` = `gap > 0` and no crossfade). Paused: `hold` does not run down.
3. Crossfade: active when `xfade > 0`, `next.ready()`, and the current song has ≤ `xfade` seconds left. Equal-power curves: `k_out = cos(t·π/2)`, `k_in = sin(t·π/2)`, `t = 1 - remaining/xf`. Emits `Note::Crossing(next.id)` once.
4. Otherwise gapless: if the current song ends inside the block and no gap is wanted, the rest of the block is taken from `next` (if ready) in the same block.
5. Per frame: gain ramp toward `volume²` (or 0 when paused / before `from`), step `1/(0.012·rate)` (12 ms full swing); `Eq::frame` if `Eq::active`; `Limiter::frame` after the gain; the visualizer tap gets `(l + r) * 0.5` **after the equalizer, before the volume**. Test builds with `PLUME_MUSIC_TEST_PORT` write zeros (`muted`).
6. Hand-over: when `cur.over()`, `Ended`/`Failed` is noted, `next` becomes `cur` with `Started`. If a crossfade was mixing, `tail` keeps the rest of the fade so `Status.fade` keeps moving until it is heard.

Underrun counting: a block that asks the full Windows buffer while sound was on (`gain > 0` or playing past 0.5 s) counts one.

## WASAPI (`wasapi::Output`)

- Shared mode, event-driven, float32 stereo (`WAVEFORMATEXTENSIBLE`, `KSDATAFORMAT_SUBTYPE_IEEE_FLOAT`) at the device mix rate (`GetMixFormat().nSamplesPerSec`), with `AUTOCONVERTPCM | SRC_DEFAULT_QUALITY`.
- Buffer duration 500_000 × 100 ns = 50 ms (comment: instant pause and seek, never crackles).
- `feed` writes `size - padding` frames. A COM error from it means the device is gone: `out = None`, retry 300 ms later.
- Opening fails: `device_ok = false`, retry each 1 s. After 3 s of it with a song playing the window says so and pauses (`output_tick`, [internals-playback-queue.md](internals-playback-queue.md)).
- Rate changes (new device at another rate): songs decoding are restarted at their current position for the new rate; `next` dropped; `Eq::set_rate`, new `Limiter`.

## "Play on" (`devices.rs`)

- `Out { id, name, bluetooth, on }`. `list()`: active render endpoints (sorted by name) then paired-but-disconnected Bluetooth stereo endpoints (`bthenum` in the connector's device id; hands-free `bthhfenum` and `bthledevice` count as Bluetooth but only active ones are listed).
- Name from `PKEY_Device_FriendlyName` (const `FRIENDLY`).
- `choose(want, active)` → `Choice::Device(id)` or `Choice::Default { lost }`. `must_reopen`: chosen output inactive, or (following Windows) the default endpoint changed and is not the one open. No default at all: wait.
- `restore(saved, active)`: at launch the saved `output` setting is used only if active, otherwise "Like Windows" silently.
- Windows' default output is never changed by the app.
- Connecting a paired Bluetooth device: `win::Ks::request` gets the endpoint's `IDeviceTopology`, connector 0, `GetDeviceIdConnectedTo` (the KS filter), opens that as an `IMMDevice`, activates `IKsControl`, and sends `KSPROPERTY_ONESHOT_RECONNECT` (set `KSPROPSETID_BtAudio`, `KSPROPERTY_TYPE_GET`). `connect_and_wait` then polls `is_active` until true or the limit (the UI uses 10 s; see [ui.md](ui.md)). Results: `Connected::Yes`, `Refused(msg)`, `TooLong`. No admin right, no pairing.
- Test builds: `PLUME_MUSIC_FAKE_OUTPUTS="id|name|bt|on;…"` pretends outputs (first `on` one is the default); `PLUME_MUSIC_FAKE_BT` = `ok` (connects after 1.5 s), `fail`, `never`. Sound still goes to the real default output, muted. `real_id` returns `None` when pretended. All of them off: `none_left`, nothing can be opened, as on a PC without an output.
