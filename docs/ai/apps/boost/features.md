# apps/boost: features (what the user sees and does)

Read this when you need to know whether Boost already does something, where it is done, and its limits and defaults.

Every change: logged first (undoable), and (except single Undo) preceded by a snapshot and a Plume Backup copy. Details per subject in the `internals-*` files.

## Overview (`src/ui/overview.rs`)

- "The last minute": three tiles (`App::tile`) with the value over a graph of the last 60 readings: processor clock (load and base under it), memory in use, graphics load (clock and temperature under it; "—" when the driver reports none).
- "Start from a profile": the three profiles, each with how many of its tweaks are on now (`App::profile_on`); a click ticks them and opens Tweaks.
- "How fast Windows answers": active plan (Change opens Tweaks), timer resolution (finest, coarsest), wake-up delay on demand ("Measure", 400 rounds; median and 1-in-100, in ms).
- "Before and after the last Apply" table (plan, clock, timer, memory, typical wake-up delay), only after an Apply in this session.
- "Slower than it should be" (`slower.rs`, `App::slower_card`): a screen whose rate is under the best at its size (with a button to Windows' display settings), memory under the speed its modules announce. Read only: Boost changes neither.
- "Windows undid this" (`drift_card`): the tweaks that an update or another program changed back, with "Apply again". Also on Changes.
- No score (module comment: only things Windows can measure).

## What slows this PC (`src/ui/slow_view.rs`, sidebar "Slowdowns")

- Looked at when the page is first opened (or is the page Boost starts on), then with "Check again". Read only.
- "Found on this PC": a card per brake (`brake_card`): what happens, what it costs with its source (a link), what to do, and a button when there is a place to go (Processor page, Task Manager, Windows settings).
- "Worth knowing" (maker's performance mode, many programs that start with Windows, with a button to Windows' own list, one antivirus, encryption, memory integrity), "Looked at, and fine", "Could not be read on this PC", "What Plume Boost cannot see" (XMP/EXPO, heat during a game).
- The sidebar shows the number found. Details: [internals-checkup.md](internals-checkup.md).

## Tweaks (`src/ui/tweaks_view.rs`, `src/ui/switches.rs`)

- Profile cards (Gaming, Balanced, Laptop on battery), with their progress.
- Each tweak by category: title, summary, what it needs (Admin, Restart / Sign out / Restart the game), a switch, a chevron. The switch shows the PC as it will be after Apply, so as it is now until it is pressed; a row that waits is tinted and says "Turns on at Apply" or "Turns off at Apply"; "Partly" and "Not on this PC" (no switch) are said in a badge. Clicking the row opens: What it does, What you gain, What it costs, Evidence, How to check it, What Plume Boost writes (`ops_text`, the exact registry path and value).
- Switching off a tweak Plume Boost turned on asks for its undo at the next Apply (`App.offs`); one that was on before Plume Boost cannot be switched off here (toast: nothing to put back). Choosing a plan drops the other plans.
- "No measurable effect: not offered" list (`NO_EFFECT`), each reason folded under its title.
- Bottom bar: count of changes to apply, how many need admin, how many need a restart or sign-out; Apply {n}, Discard (drops what waits), Undo everything (when something was changed).
- Apply dialog (`Modal::Confirm`) with the System Restore point switch (default from settings). What is switched off is undone first, then the rest is applied. Result dialog `Modal::Done`: applied, put back, failed with reason, and the largest restart need.
- Catalogue: [tweaks.md](tweaks.md), [tweaks-profiles.md](tweaks-profiles.md).

## Processor (`src/ui/cpu_view.rs`)

- Clocks: now (all cores), base, highest seen since opening, load, with the last minute of the clock and of the load as graphs.
- The active plan's processor settings, "Plugged in" and (on a PC with battery only) "On battery": choices applied at once (after a snapshot, logged as `cpu`):

| Row | Setting | Choices |
|---|---|---|
| Minimum processor state | PROC_MIN | 5, 50, 100 % (`MIN_CHOICES`) |
| Maximum processor state | PROC_MAX | 100, 99 ("99 % (no turbo)"), 80 % (`MAX_CHOICES`) |
| Processor boost mode | BOOST_MODE | 0 Off, 2 On (`BOOST_CHOICES`; any other value than 0 shows as On) |
| Energy performance preference | EPP | 0 ("0 speed"), 25, 50, 80, 100 ("100 saving") (`EPP_CHOICES`) |
| Core parking: minimum cores | PARK_MIN | 10, 50, 100 ("100 % (none parked)") (`PARK_CHOICES`) |

- First row of each: Windows 11's power mode (`MODE_ROWS`): Best power efficiency, Balanced, Best performance, applied at once without administrator rights, logged as `cpu`. The words are those of Windows' Settings. On a plan that is not Balanced or made from it (`plan_has_modes`) the row says so and has no choices; on Windows 10 there is no row.
- A row of the plan shows no choices when Windows does not report the value ("unknown"). A value not in the list shows no selected segment. A choice is written for every kind of core (`guids::for_classes`); when they differ the row says "10 % / 0 % (efficient cores / fast cores)" and nothing is selected.
- "Show them" / "Hide them again": makes boost mode, EPP and core parking visible (0) or hidden (1) in Windows' advanced power options; admin; the three together.
- Text (folded paragraphs) on why Boost does not undervolt or change multipliers (would need a kernel driver).

## Graphics card (`src/ui/gpu_view.rs`)

- Card tabs when several; readings (clocks, temperature, hotspot, power and limit, fan, load), each with its last minute as a graph; the reason when it cannot be tuned.
- Tuning within the driver's ranges: knobs with − / slider / +, fan Auto / Fixed / Curve (per vendor). Nothing is applied until Try; then "Keep these settings?" for 15 s; Discard; Stock settings; Stability test (60 s).
- Profiles: Save as a profile, Load, Delete, At sign-in (✓ when chosen); "Paused at sign-in: <reason>" after a crash-guard revert, or when Windows refused the profile for want of rights.
- Monitor button: the always-on-top monitor window (graphs of the last 2 minutes: GPU load, clock, temperature, power, fan; CPU load and clock). No FPS counter (text on the page explains why).
- See [internals-gpu.md](internals-gpu.md).

## Changes (`src/ui/changes_view.rs`)

- Every changed tweak (or Processor limits / Graphics card / Graphics profile at sign-in), newest first, with when, the lines it will put back (`Before::describe`), "needs administrator rights to undo", and Undo.
- "{} settings changed in all. Removing Plume Boost puts them back too."; Undo everything (top right).
- Snapshots: list (date, why, counts), Restore this snapshot (dialog listing what would change), Open (Explorer); where Plume Backup keeps copies, or Install Plume Backup.
- Restore points made by Plume Boost (System Restore).
- Empty state: "Nothing changed yet" with "Choose tweaks".

## Settings (`src/ui/settings_view.rs`)

Language (list of all Plume languages, "Same as Windows" first), Theme (Same as Windows / Dark / Light), Safety: "Offer a System Restore point before applying", "Keep a copy of each snapshot with Plume Backup"; About lines (nothing online, removing Boost undoes everything, or "Test mode" on the fake PC).

## Sidebar (`src/ui/paint.rs` `paint_sidebar`)

Pages Overview, Slowdowns (with the number found), Tweaks, Processor, Graphics card, Changes (with the number of changed items), Settings at the bottom; always-visible plan, processor clock and timer; "Administrator"/"Standard rights" (its tooltip says what that changes) and "Test mode: imaginary PC".

## Messages

Toast at the bottom for 4.5 s (click hides it). Undo results: "{} is back as it was.", "Everything Plume Boost changed is back as it was.", "{} changes could not be put back: {}", plus plan fallback notices.
