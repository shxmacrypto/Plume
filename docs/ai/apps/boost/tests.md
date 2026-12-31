# apps/boost: tests

Read this when you run or write tests for Boost, or need to drive the window from a script without touching the PC.

## Rule

Nothing in a test touches the real PC: `Real` refuses every write when `cfg!(test)` or feature `test-hook` (`may_write` → "test build: changes to this PC are switched off"), and a test-hook build always uses `Fake`. Reading the real PC (live numbers, Intel probe) is allowed.

## Unit tests

`cargo test -p plume-boost` (PATH note in AGENTS.md). By file:

| File | Covers |
|---|---|
| `src/engine.rs` | DirectX string pairs; each tweak alone off → apply → on → undo → identical fake PC; admin refusal logs nothing; Ultimate copy made then deleted; plan exclusion and power going to the new plan; profiles apply and undo; per-tweak undo hands values over; two plan copies both deleted; a copy made again after the first was deleted or renamed; hidden built-in plan copy counts as on; cpu choices logged once; log survives restart; unreadable log kept aside, and told later by a window that did not move it; nothing changes when the log can't be saved; what something else undid is seen; restore point needs admin, and one a day is counted once; an Arc card goes back in a new run; unavailable not applied; GPU clamp/log/try/undo; attributes, power mode and sign-in value undone; untrusted entries refused; exact type and bytes restored; raw values follow the allow-list; 1.8.0 logs; undo_all leaves no stale entry; fallback to Balanced; DirectX value exact; created keys removed |
| `src/tweaks.rs` | catalogue consistency; profiles tick one plan |
| `src/ui/switches.rs` | what a switch shows; one plan at a time; what can be put back |
| `src/snapshot.rs` | contents and restore; deleted plan imported back; tampered snapshot changes only managed settings; a value of an unknown registry type is refused; pruning to 60 (also after the clock was set back; never the one being restored); the plan copies made since go; the keys made since go too (restored whole or in part); the power mode, and a snapshot of before it was known |
| `src/slower.rs` | firmware memory tables, what counts as slower; reads this PC |
| `src/checkup.rs`, `src/ui/slow_view.rs` | each brake found alone, what is normal is not said, unread is not fine, the plan for every kind of core, the power mode only where Windows uses it, what starts with Windows; every brake has its words |
| `src/checkup_read.rs` | `this_pc_is_read`: reads this PC (about 3 s); `-- --nocapture` prints everything; `windows_tells_the_value_of_a_power_setting` (read only) |
| `src/regfile.rs` | .reg round trip |
| `src/gpu/mod.rs`, `src/gpu/stress.rs`, `src/gpu/intel.rs` | guard verdicts (a crash hours later, a clock that jumps, an unanswered try), stress verdicts (what each end of the test means), CPU side of the check, Intel telemetry parsing; `probe_this_pc_read_only` (ignored; reads the real Intel library) |
| `src/ui/flows.rs` | a planted `gpu_guard.json` stays inside card limits; a setting refused half way is put back; a crash inside the change is undone at the next start; the guard keeps the oldest settings of every card; a restore is under the guard too; one refused in part can still be undone, one that changed nothing or can't be read leaves the undo list; an Arc card is put back by a new program; a failed snapshot is said; a driver reset during a try that was undone is not blamed on the settings before it; a damaged guard applies nothing at sign-in; graphics profiles are never written over; the sign-in choice and its Run value go together; the title after a test that was stopped or could not start |
| `src/i18n.rs` | what is said while working is in the French table |
| `src/live.rs` | real readings are sane (read only); the curves of a card are its own; nothing is read while nobody looks (takes about 6 s) |
| `src/settings.rs`, `src/ui/settings_view.rs` | old/partial settings load; what undo needs is flushed before it takes its name; every language offered |
| `src/backend/real.rs` | event-log time format; the power mode is read, and never written by a test; what counts as a new restore point, and the WMI reader on the list of processes; `account_sids_are_strict` (`valid_sid`, `own_sid` reads this process's token, `profile_data_dir`) |
| `src/main.rs` | `the_elevated_copy_is_told_its_account` (`elevated_args`, `user_arg`); the codes of `--undo-all`: prompt refused, damaged, locked or tampered list, a card that wants rights |

## The imaginary PC (`src/backend/fake.rs`)

Starts as a fresh Windows 11 laptop: Balanced (active) and High performance; Ultimate and Power saver as hidden templates; processor values as shipped per plan; BOOST_MODE/EPP/PARK_MIN hidden; SysMain and WSearch automatic; a few registry values (HwSchMode 1, HibernateEnabled 1, HiberbootEnabled 1, EnableTransparency 1, GameDVR values 1, a default UserPreferencesMask, VisualFXSetting 0, DirectX string `AutoHDREnable=1;`). Refuses HKLM, services, restore points and attributes without admin. Records every write in `writes`; `fail` makes chosen writes fail. Fake cards: `nvidia` (RTX 4070), `amd` (RX 7800 XT), `arc` (Arc A770), `iris` (readings only), each "unstable" beyond a limit so the stress test ends in a counted driver reset. `gpu_refuses` (a knob the driver refuses), `gpu_stuck` (then everything), `gpu_stops` (the PC stops in the middle), `slow_point` and `slow_log` (ms a restore point and a search of Windows' log take). `Fake.readings` counts the telemetry calls. A second restore point within 24 hours of `point_at` answers yes and makes none, like Windows; each new `Fake` has forgotten Intel's waiver, like the driver in a new program. Power mode Balanced on both supplies. `test_event`: `reset`, `crash`, `restart`, `update`, `slow`, `brakes`, `blind`, `no_modes`.

## Driving the window

Build: `cargo build --profile fast -p plume-boost --features test-hook`. Run with `PLUME_BOOST_TEST_PORT=<port>`, `PLUME_BOOST_FAKE=<temp dir>`, `PLUME_BOOST_NOACTIVATE=1`, optionally `PLUME_BOOST_FAKE_ADMIN=1`, `PLUME_BOOST_FAKE_GPU=nvidia,amd`, `PLUME_BOOST_STRESS_SECS=3`. Commands in [interfaces.md](interfaces.md). Read results from `state` and from `<fake dir>/fake_system.json`, `undo.json`, `Snapshots\`.

`python apps/boost/tests/e2e.py <exe> [pictures folder] [changes|looks|slow|undo|gpu|power]` does it (the six parts have their own port and can run at the same time; none given: all): a change and the update that undoes it, Apply again, Undo everything, a program killed during a try, a driver that refuses half, no rights, one restore point a day; a restore refused in part, a snapshot that goes, a damaged undo list, the codes of `--undo-all`; the graphics page during a slow Apply, resets, stopped tests, minimized with and without the monitor, a slow log, a damaged guard, the waiver, two cards; "What slows this PC" (good, everything wrong, nothing readable); Windows 11's power mode (chosen, undone after a restart, restored from a snapshot, on a plan or a Windows without it); several languages, light and dark.

## Not covered

Writing the power mode on a real PC (tests only read it) and its effect with a Balanced plan; the reads of "What slows this PC" on a PC with a dedicated card (screens through the integrated graphics, Resizable BAR), with a hard disk, a weak charger or a throttled processor: only judged from made-up facts; Running as administrator for another account (`adopt_user` with a second real account: needs two accounts and a real UAC prompt); real drivers of NVIDIA and AMD (module comments: never run on real cards); the real UAC path; real `powercfg` export/import; real System Restore; `nvidia-smi` fallback; the Plume Backup child on a real install.
