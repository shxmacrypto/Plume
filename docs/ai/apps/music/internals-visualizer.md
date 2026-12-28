# music: visualizer (spectrum analysis and moving backgrounds)

Read this when you change the backgrounds of "Now playing" that follow the music, the spectrum/beat analysis, or what drives the stage's bass shake.

Files: `src/viz.rs` (tap, analyzer, `spectrum` thread), `src/ui/viz.rs` (the nine styles, `Motion`, `veil`), setting `background`, `viz_sensitivity`, `viz_smoothing` (see [data.md](data.md)).

## Data path

1. `audio` thread: per output frame, after the equalizer and before the volume, `(l + r) * 0.5` is pushed into `Tap` through `Tap::writer(rate)` (returns `None` when nobody watches: no cost). The ring is `RING` = 16384 `AtomicU32` (f32 bits), lock-free, one writer one reader. Comment: the audio thread can never wait for it. A low volume moves the visualizer as much as a high one.
2. Thread `spectrum` (`Viz::start`): sleeps on a `Condvar` while `fps == 0`. Woken by `Viz::set(fps)`; going from off to on zeroes the ring (old sound forgotten). Each tick: copy the newest `SIZE` samples, `Analyzer::step`, store the `Frame`, call `ready` (the window redraws). Steady cadence (`due += 1/fps`). A gap > 0.5 s resets the frame.
3. The window reads `Viz::frame()` (a copy) when painting. `App::kick` (`ui/mod.rs`) sets 60 fps when "Now playing" is open and either a music-following background is living or the stage is playing (stage shake), else 0.

## `Analyzer::step` (per picture)

- `SIZE` = 4096 samples, Hann window (85 ms at 48 kHz). Own radix-2 FFT: real signal packed into a half-size complex FFT, then unpacked (`transform`); magnitude scaled so a sine of amplitude 1 gives 1 in its bin.
- Silence: RMS of the last 2048 samples < 1.5e-4 (-76 dB) → everything zero.
- `BANDS` = 64 bands log-spaced from `LOW` = 40 Hz to `HIGH` = 16 kHz. Band value = max bin in it (or interpolated when narrower than a bin; 0 above half the output's rate), +3 dB per octave above 1 kHz (clamped -10..+12) because music fades toward highs. Mapped `((db + boost + 60)/50)^1.25`, 0..1.
- `boost` = `(sensitivity - 0.5) × 28` dB + `auto`. `auto` is a slow automatic gain (-8..+14 dB, 1.2 s down / 5 s up) that keeps the loudest band near -14 dB: a quiet record still moves.
- Smoothing: `follow` (exponential, frame-rate independent). Attack `0.012 + 0.04·smoothing` s, release `0.07 + 0.45·smoothing` s.
- Samples that are no sound (no number, or far too large) make the picture a silent one; nothing of them stays in the smoothed values.
- `peak_hz`: loudest bin with parabolic interpolation. `level`: RMS in dB mapped over 46 dB. `bass`: energy 40–150 Hz. `beat` = 1 when low energy > 0.012, > 1.3 × its 0.6 s average, and > 0.2 s since the last beat; decays with τ 0.2 s.
- `wave`: `WAVE` = 256 points, the last 21 ms averaged by 4.
- `Frame::still()`: level, beat and every band near zero (used to stop redrawing in silence).

## Styles (`ui/viz.rs`, `App::paint_viz`)

`VISUALIZERS` (settings.rs) = `bars`, `circle`, `waves`, `particles`, `aurora`, `fluid`, `silk`, `spectrum`, `tide`. An unknown name paints `aurora`. `App::viz_style` returns `None` when reduce motion is on (app setting or Windows'): the background then does not follow the music.

| Style | Drawing |
|---|---|
| `bars` | Spectrum mirrored left/right (bass in the middle), reflection below, glow breathing with the bass; cached gradient brush. |
| `circle` | Rays around the cover, mirrored (bass at bottom, highs at top), halo on beat. |
| `waves` | 4 layers × 48 points, each layer hears its octaves, plus the raw waveform as a thin line. |
| `particles` | `DOT`-sized soft spots (128 px alpha mask) flying out of the cover, faster on beats; each hears one band. |
| `aurora` | 26 curtains of light. |
| `fluid` | Large soft clouds of the cover colours drifting; kick breathes in them. |
| `silk` | 42 threads × 72 steps in 4 brightness groups, drawn on a 1280 × 720 picture then stretched. |
| `spectrum` | `SOFT` = 48 smoothed bands as three soft hills with reflection. |
| `tide` | Layers of light waves (64 points) rising from the bottom. |

- `Motion::advance` (per paint): colours glide to the cover colours (τ 0.35 s); `energy` (τ 0.7 s) gates all movement so nothing moves in silence; `phase`, `flight`, `drift`, `kick`, `mid`, `soft` derived from the frame.
- Colours: `App::cover_colors` gives five lively colours of the cover palette (blends when the cover has fewer; a one-colour cover gives its own lighter/darker shades; fallback rose/violet/blue). During a song crossfade the colours mix from the going song to the coming one by `xf.kx`. `App::backdrop_colors` darkens them toward #050507 when the cover is mostly black (`art::dimming`).
- Resources (`Res`) are made per Direct2D render target and rebuilt when the target changes.
- `veil`: darkens the whole window and a soft band on the right side where lyrics are read.

Other values of `background` (not visualizers): `cover` (moving radial glows of the cover colours), `blur`, `gif`, `plain`, `video` (music video, see [internals-art-and-clips.md](internals-art-and-clips.md)). The doc comment of `Settings::background` does not list `video`; the code accepts it (`App::now_living`).
