# apps/boost: "What slows this PC", from the reads to the words

Read this when you change what the page looks for, a threshold, how something is read, or a number it shows.

## Flow

`App::check_now` (`src/ui/slow_view.rs`) → worker thread (COM MTA) → `checkup::look(&be)` = `Backend::facts` + `rates` + battery + the active plan (plugged in, every kind of core), Windows 11's power mode and what starts with Windows → `checkup::judge` → `Report { found, know, fine, unread }` → `App.report`. The words are made at paint (`words`), so a change of language needs no new check. Nothing is written, nothing goes online.

## Reads (`src/checkup_read.rs`), no administrator rights

| Fact | How |
|---|---|
| `sticks`, `maker` | SMBIOS types 17 and 1 (`slower::tables`, `structures`); LPDDR and other forms than DIMM/SODIMM count as soldered |
| `memory` | `GetPerformanceInfo`: physical and commit, % |
| `card`, `through_igpu` | Direct3D 11 `UnifiedMemoryArchitecture` (integrated or not); `QueryDisplayConfig` gives the adapter each screen is wired to |
| `bar` | configuration manager: the largest memory window of the card (`CM_Get_Res_Des_Data`), on when at least half its memory; only cards made for it (`made_for_bar`) of 3 GB or more |
| `hogs`, `recorders` | `NtQuerySystemInformation(SystemProcessInformation)` twice, 3 s apart; by name, without Boost and the program in front |
| `limit` | PDH `% Performance Limit` of `_Total`, the lowest of 6 readings |
| `firmware_limits` | System log, Kernel-Processor-Power event 37, 7 days; Windows writes one per logical processor, so those less than a minute apart count once |
| `plugged`, `drain_mw` | `GetSystemPowerStatus`, `CallNtPowerInformation(SystemBatteryState)` |
| `energy_saver` | `PowerSettingRegisterNotification` on GUID_ENERGY_SAVER_STATUS, which answers at once (`told`: 0 off, 1 standard, 2 high savings), taken off again; else `SystemStatusFlag` of `GetSystemPowerStatus` (on 24H2 and later that flag says nothing of the standard kind) |
| `saving_mode` | `look`: `Backend::power_mode(plugged in)` is Best power efficiency, only when `plan_has_modes` |
| `starting` | `look`: Run keys of this account and of the PC (64 and 32 bits) through the backend, plus `startup_files` (Startup folders), without those marked off in `StartupApproved` (odd first byte). Store apps and scheduled tasks are not counted |
| `free_pct`, `ssd` | `GetDiskFreeSpaceExW`; seek penalty (`IOCTL_STORAGE_QUERY_PROPERTY`) |
| `encrypted` | shell property `System.Volume.BitLockerProtection` |
| `antivirus` | `IWSCProductList`, products that are on |
| `integrity` | `NtQuerySystemInformation(103)`, flag 0x400 |
| `cables` | `GetIfTable2`: real, connected Ethernet at 100 Mb/s or less |

## Thresholds (`src/checkup.rs`)

A program: 15 % of the whole processor. Memory: 90 %. Free disk: under 5 %. `% Performance Limit` under 95, or 3 slowdowns by the firmware in a week. Battery that empties while plugged in: 2 W. From 8 programs that start with Windows (`STARTUP_MANY`), "worth knowing". On battery, the plan, the power mode, the energy saver and the limits are not judged (saving is normal). A limit the plan asks for is said once. Microsoft Defender next to another antivirus is not "two".

## Numbers shown

Each comes from a page that was opened and read (list in `words`); without a measurement the card says so. A number measured on one PC says on what.
