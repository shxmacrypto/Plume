# apps/boost: "What slows this PC", from the reads to the words

Read this when you change what the page looks for, a threshold, how something is read, or a number it shows.

## Flow

`App::check_now` (`src/ui/slow_view.rs`) → worker thread (COM MTA) → `checkup::look(&be)` = `Backend::facts` + `rates` + battery + the active plan (plugged in, every kind of core) → `checkup::judge` → `Report { found, know, fine, unread }` → `App.report`. The words are made at paint (`words`), so a change of language needs no new check. Nothing is written, nothing goes online.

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
| `free_pct`, `ssd` | `GetDiskFreeSpaceExW`; seek penalty (`IOCTL_STORAGE_QUERY_PROPERTY`) |
| `encrypted` | shell property `System.Volume.BitLockerProtection` |
| `antivirus` | `IWSCProductList`, products that are on |
| `integrity` | `NtQuerySystemInformation(103)`, flag 0x400 |
| `cables` | `GetIfTable2`: real, connected Ethernet at 100 Mb/s or less |

## Thresholds (`src/checkup.rs`)

A program: 15 % of the whole processor. Memory: 90 %. Free disk: under 5 %. `% Performance Limit` under 95, or 3 slowdowns by the firmware in a week. Battery that empties while plugged in: 2 W. On battery, the plan and the limits are not judged (saving is normal). A limit the plan asks for is said once. Microsoft Defender next to another antivirus is not "two".

## Numbers shown

Each comes from a page that was opened and read (list in `words`); without a measurement the card says so. A number measured on one PC says on what.
