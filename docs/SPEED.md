# Speed: the experiment

Measured Dec 14, 2026 on the main PC (LEGIONPC, i5-11400, 16 GB, Windows 11).
Goal: as fast as possible, still stable and easy to use.

## Results

| What | Before | Now |
|---|---|---|
| One copy, cold start | 6 to 11 s | 2.3 to 3.7 s |
| Three copies, one by one | - | 8.9 s |
| Three copies, `fbx up` | - | 2.96 s |
| Three copies, `fbx down` | - | 2.5 to 2.9 s |
| `fbx ls` with 3 running | 3 process scans | 1 scan |
| fbx own work per command | - | 17 to 31 ms |
| fbx binary | 1.65 MB | about 630 KB |

`fbx bench` on the same PC: process table 8 to 14 ms (about 215 processes), tree memory 6 to 16 ms, profile list 0.6 to 1.1 ms, app lookup 0.06 ms.

## What made it faster

1. **Parallel start and stop.** `fbx up` starts every profile in its own thread. `fbx down` stops them in parallel. Three copies: 8.9 s serial, 2.96 s parallel.
2. **No PowerShell on the normal path.** The old start always ran a PowerShell scan to catch a lost pid record. Now it runs only when a Chromium `lockfile` or `SingletonLock` exists. That removed about 1 to 2 s from every start.
3. **One process table scan for `fbx ls`.** Memory for all running profiles comes from one scan, not one scan per profile.
4. **100 ms ready poll** instead of 400 ms. Ready is noticed sooner.
5. **LTO, one codegen unit, stripped binary.** 1.65 MB to about 630 KB.
6. **Linux backend** uses `/proc` and signals, so the same speed rules hold on Omarchy.

## Honest limits

- Windows process creation alone costs about 130 ms on this PC (`cmd.exe /c exit` baseline). fbx adds little; the panel will avoid this cost because it stays open.
- The numbers are one run each, with a warm disk cache. Expect some variance.
- Memory right after start was 0.9 to 1.6 GB per copy, depending on load; warm measurements were about 0.9 to 1.0 GB. Startup is the peak.
- The app itself (Electron) is the slow part. fbx cannot make Electron start faster without pre-warming a copy, which costs RAM all day.

## Panel performance pass (Dec 15, 2026)

Measured on the same main PC (LEGIONPC, i5-11400, 16 GB, Windows 11) against the panel on 127.0.0.1:8788.

| What | Before | After |
|---|---|---|
| `/api/network` (passive view) | 68 to 76 ms each call | Cold 68 to 72 ms; next calls 1.2 to 11 ms |
| `/api/network` after a Scan | local network read every call | 10.6 ms cached; 51.8 ms after 15 s local expiry; then 1.2 ms |
| `/api/state` (warm) | 2 to 19 ms | 2.1 to 2.2 ms (first call 19 to 33 ms) |
| `fbx bench` project scan | not shown | 6.1 to 8.1 ms (37 projects) |
| `fbx bench` recap build (warm) | not shown | 0.53 to 0.75 ms |
| Log tail read | whole log file | last 512 KB, widened only if it has fewer than N lines |

What changed:

1. **Passive network cache.** `NetworkCache` keeps the passive device list for 15 s. Local network data (IP, gateway, interface) has its own 15 s timestamp and refreshes on expiry even after a manual Scan, without rescanning devices. Before, each passive `/api/network` call spawned `arp -a` and `ipconfig`. A manual Scan still refreshes devices and stays cached.
2. **Metrics event cache.** `metrics::load_events` caches parsed events by path, file size and modified time. `/api/state` and `/api/recap` skip a full parse when `metrics.jsonl` has not changed. Appending a new event invalidates the cache: a temp panel showed total session time 60 s, then 90 s after one new line, and recap 90 s.
3. **Bounded log reads.** `launch::tail` reads only the last 512 KB of a log instead of the whole file. It checks the byte before the window so a line that starts exactly at the window edge is kept, and drops only a cut line. If the window has fewer than N lines, it doubles the window until it has N lines or reaches file start. Tested on a 1.3 MB log: `logs big -n 3` returned lines 119998 to 120000. Unit tests cover the window edge with a 512 KB line, small logs, n=0 and empty logs.
4. **One log read per profile per refresh.** `build_state` reads the last 80 lines once and derives both `last_line` and `log_tail` (last 10 lines) from it, not two full reads.
5. **More bench lines.** `fbx bench` now also shows metrics log load, recap build (measured after the metrics load, so warm) and project scan time.

Honest limits:

- First `/api/network` call still pays the ARP and `ipconfig` cost; the cache helps later calls for 15 s. A manual Scan still waits about 0.9 s. After a Scan, local network data refreshes every 15 s (about 52 ms on this PC) without an ARP rescan.
- `/api/recap` time was noisy (1.5 to 24 ms on this run); the metrics cache helps most when the event log is large. The real metrics log was empty during this pass.
- `fbx bench` adds about 7 to 9 ms for the project scan, so the total bench time is longer than before.
- Login logs with very long lines may make `tail` read more than 512 KB to return N lines; that is needed to keep the last-N-lines promise.
- Binary increased slightly: Windows 2,302,976 bytes, Linux static ELF 2,485,344 bytes.

## Next speed steps (in TASKS)

- Panel stays open: no process spawn per click.
- Pre-warm one copy at login if you want an instant first session (costs about 1 GB).
- Windows Defender adds most of the 130 ms spawn cost. An exclusion for the fbx folder is optional; it needs admin rights.
- Run the same tests on Omarchy and record the numbers.
