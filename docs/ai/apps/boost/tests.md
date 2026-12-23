# apps/boost: tests

Read this when you run or write tests for Boost, or need to drive the window from a script without touching the PC.

## Rule

Nothing in a test touches the real PC: `Real` refuses every write when `cfg!(test)` or feature `test-hook` (`may_write` → "test build: changes to this PC are switched off"), and a test-hook build always uses `Fake`. Reading the real PC (live numbers, Intel probe) is allowed.

## Unit tests

`cargo test -p plume-boost` (PATH note in AGENTS.md). By file:

| File | Covers |
|---|---|
| `src/engine.rs` | DirectX string pairs; each tweak alone off → apply → on → undo → identical fake PC; admin refusal logs nothing; Ultimate copy made then deleted; plan exclusion and power going to the new plan; profiles apply and undo; per-tweak undo hands values over; two plan copies both deleted; hidden built-in plan copy counts as on; cpu choices logged once; log survives restart; unreadable log kept aside; nothing changes when the log can't be saved; what something else undid is seen; restore point needs admin; unavailable not applied; GPU clamp/log/try/undo; attributes and sign-in value undone; untrusted entries refused; exact type and bytes restored; raw values follow the allow-list; 1.8.0 logs; undo_all leaves no stale entry; fallback to Balanced; DirectX value exact; created keys removed |
| `src/tweaks.rs` | catalogue consistency; profiles tick one plan |
| `src/ui/switches.rs` | what a switch shows; one plan at a time; what can be put back |
| `src/snapshot.rs` | contents and restore; deleted plan imported back; tampered snapshot changes only managed settings; a value of an unknown registry type is refused; pruning to 60 (also after the clock was set back); the plan copies made since go |
| `src/slower.rs` | firmware memory tables, what counts as slower; reads this PC |
| `src/checkup.rs`, `src/ui/slow_view.rs` | each brake found alone, what is normal is not said, unread is not fine, the plan for every kind of core; every brake has its words |
| `src/checkup_read.rs` | `this_pc_is_read`: reads this PC (about 3 s); `-- --nocapture` prints everything |
| `src/regfile.rs` | .reg round trip |
| `src/gpu/mod.rs`, `src/gpu/stress.rs`, `src/gpu/intel.rs` | guard verdicts (a crash hours later, a clock that jumps, an unanswered try), stress verdicts, CPU side of the check, Intel telemetry parsing; `probe_this_pc_read_only` (ignored; reads the real Intel library) |
| `src/ui/flows.rs` | a planted `gpu_guard.json` stays inside card limits; a setting refused half way is put back; a crash inside the change is undone at the next start; the guard keeps the oldest settings of every card; a restore is under the guard too; a failed snapshot is said |
| `src/live.rs` | real readings are sane (read only) |
| `src/settings.rs`, `src/ui/settings_view.rs` | old/partial settings load; every language offered |
| `src/backend/real.rs` | event-log time format; `account_sids_are_strict` (`valid_sid`, `own_sid` reads this process's token, `profile_data_dir`) |
| `src/main.rs` | `the_elevated_copy_is_told_its_account` (`elevated_args`, `user_arg`) |

## The imaginary PC (`src/backend/fake.rs`)

Starts as a fresh Windows 11 laptop: Balanced (active) and High performance; Ultimate and Power saver as hidden templates; processor values as shipped per plan; BOOST_MODE/EPP/PARK_MIN hidden; SysMain and WSearch automatic; a few registry values (HwSchMode 1, HibernateEnabled 1, HiberbootEnabled 1, EnableTransparency 1, GameDVR values 1, a default UserPreferencesMask, VisualFXSetting 0, DirectX string `AutoHDREnable=1;`). Refuses HKLM, services, restore points and attributes without admin. Records every write in `writes`; `fail` makes chosen writes fail. Fake cards: `nvidia` (RTX 4070), `amd` (RX 7800 XT), `arc` (Arc A770), `iris` (readings only), each "unstable" beyond a limit so the stress test ends in a counted driver reset. `gpu_refuses` (a knob the driver refuses), `gpu_stuck` (then everything), `gpu_stops` (the PC stops in the middle). `test_event`: `reset`, `crash`, `restart`, `update`, `slow`.

## Driving the window

Build: `cargo build --profile fast -p plume-boost --features test-hook`. Run with `PLUME_BOOST_TEST_PORT=<port>`, `PLUME_BOOST_FAKE=<temp dir>`, `PLUME_BOOST_NOACTIVATE=1`, optionally `PLUME_BOOST_FAKE_ADMIN=1`, `PLUME_BOOST_FAKE_GPU=nvidia,amd`, `PLUME_BOOST_STRESS_SECS=3`. Commands in [interfaces.md](interfaces.md). Read results from `state` and from `<fake dir>/fake_system.json`, `undo.json`, `Snapshots\`.

`python apps/boost/tests/e2e.py <exe> [pictures folder] [changes|looks|slow]` does it (the three parts have their own port and can run at the same time; none given: all): a change and the update that undoes it, Apply again, Undo everything, a program killed during a try, a driver that refuses half, no rights; "What slows this PC" (good, everything wrong, nothing readable); several languages, light and dark.

## Not covered

The reads of "What slows this PC" on a PC with a dedicated card (screens through the integrated graphics, Resizable BAR), with a hard disk, a weak charger or a throttled processor: only judged from made-up facts; Running as administrator for another account (`adopt_user` with a second real account: needs two accounts and a real UAC prompt); real drivers of NVIDIA and AMD (module comments: never run on real cards); the real UAC path; real `powercfg` export/import; real System Restore; `nvidia-smi` fallback; the Plume Backup child on a real install.
