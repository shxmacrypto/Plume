# music: equalizer and limiter

Read this when you change the ten-band equalizer, its presets, the "Prevent clipping" headroom, the limiter, or the curve drawn in Settings.

Files: `src/eq.rs` (DSP), `src/ui/eq_view.rs` (`App::paint_eq`), settings `eq_on`, `eq`, `preamp`, `preset`, `eq_auto` (see [data.md](data.md)). Called from the `audio` thread (see [internals-audio.md](internals-audio.md)).

## Bands

- `FREQS` = 31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000 Hz. Peaking filters (RBJ cookbook, `peak`), `Q` = √2 (one octave wide). Frequency clamped to 0.49 × rate.
- Sliders range ±`RANGE` = 12 dB. Fitted band gains may go to ±1.75 × `RANGE` = ±21 dB.
- Filter: transposed direct form II, `f64` state per band and channel (`Eq.z`). Bands at exactly 0 dB are skipped (cost nothing).

## Fitting: "what is shown is what is heard"

Neighbouring bands overlap, so setting each band to its slider would overshoot. `fit(target, rate)` iterates up to 24 times: compute the summed response at each centre (`response`, exact biquad magnitude via `band_db`), add 0.9 × error to each band gain, stop when the worst error < 0.02 dB. All-zero target returns at once. Test `curve_goes_through_the_sliders` requires < 0.35 dB at 44.1/48/96 kHz even for ±12 alternating.

## Headroom ("Prevent clipping", `eq_auto`, default on)

- `top(gains, rate)`: highest point of the fitted curve over 161 log-spaced points from 20 Hz to min(20 kHz, 0.48 × rate).
- `applied_preamp`: off → 0 dB; `auto` false → the user's `preamp`; `auto` true → `preamp - max(0, preamp + top)`. A pure cut needs no headroom.
- The preamp gain glides with a one-pole of 15 ms (`gain_step`).

## Gliding

- `Eq::set(Params)` computes new fitted targets; `Eq::block(n)` (called once per output block) moves each band toward its target by `n / (0.03 × rate)` (about 30 ms), snapping when < 0.02 dB, recomputing its coefficients. A band leaving 0 dB starts from cleared state.
- `Eq::active()` is false when everything is settled at 0 dB and gain 1: the sound passes untouched bit for bit (test `flat_is_identity`).
- `Eq::set_rate` rebuilds everything for a new device rate, already settled (no glide).

## Limiter

`Limiter` runs after the volume on every frame (even with the equalizer off). `CEILING` = 0.98. Instant attack (gain = ceiling/peak), release one-pole 80 ms. Non-finite input gives silence. Quiet input passes unchanged. Catches ReplayGain boosts and loud masters.

## Presets (`PRESETS`, 13)

`Flat`, `Bass boost`, `Bass reducer`, `Treble boost`, `Vocal`, `Loudness`, `Electronic`, `Rock`, `Hip-hop`, `Acoustic`, `Classical`, `Small speakers`, `Late night`. The id is the English name (stored in setting `preset`, translated with `tr` when shown). No preset uses a preamp (headroom is automatic). Test `never_clips` runs every preset with full-scale tones at each centre: peak ≤ 1.03.

## Settings panel (`ui/eq_view.rs`)

- Rows: "Equalizer" toggle (`eq_on`), "Prevent clipping" toggle (`eq_auto`), preset chips (`Hit::Preset(i)`) then a "Reset" chip (`Hit::Action("eq_reset")`).
- Panel: dB grid at +12/+6/0/-6/-12, the real fitted curve drawn at a fixed `RATE` = 48000 (140 points, filled to 0 dB), one vertical slider per band (`BH` = 168 px tall, dragged with `Drag::EqBand(i)`), the preamp slider on the right. Frequency axis is even per octave (`fx`).
- `App::set_band(i, v)`: value snapped to 0.5 dB steps; index 10 is the preamp. `preset` becomes the matching preset name (when bands equal it and preamp is 0) or `Custom`; `eq_on` is forced true; sends `Cmd::Eq(Settings::eq_cmd())`. Saved on drag end.
- A preset chip sets its bands, preamp 0, `eq_on` true. "Reset" sets all 0, preamp 0, preset `Flat` (does not switch the equalizer off).
