# Large catalog checks and live updates, 2026-12-26

## Linux membership checks

The [child progress measurements](2026-12-26-child-progress.md) included
a 2.64 s outlier with a membership copy. The counters identify the reason
for copying a generation but cannot identify the original file or writer.

On Linux, an unrelated file in a binding directory can change its
timestamp without providing a binding key. The worker rechecked up to
65,536 directory entries and source versions while holding the publisher
gate. A hook could exhaust its admission retries during that check.
Another change to the directory could invalidate the check, leading to
a copy of the entire generation even with a binding event already queued.

Linux now shares the macOS worker's pinned membership check outside the
publisher gate. On return the worker reopens through normal admission and
drains the native feed again. A new binding goes through ordinary point
validation. An unchanged roster can advance the directory witness only
with the same database, cut, old and new directory observations, gap
stamp and valid coverage. Unverified results cannot authorize a witness
update. The check yields once. Lost events and uncertain coverage still
require reconciliation.

Both workers also recheck directory stamps every 4,096 entries while
enumerating names and every 4,096 rows while comparing versions. A
changed stamp can end the check early. The final validation is still
mandatory. Foreground readers retain the original 250 ms budget and
do not make these intermediate checks.

To exercise the race, create a cache file in the disposable root shortly
before the first real hook. The lead time is outside the latency sample.
Overlap depends on the machine. The unit test separately places a write
at the boundary without using a sleep.

```sh
python3 -B scripts/bench/child-progress.py --hgs "$bin" \
  --saved 50000 --events 6 --cache-lead-ms 210
```

In two Arch Dev 6352 controls, the first update copied all 50,001 rows
for membership. The longest waits for Watch and the certified stamp
were 1,582 and 1,431 ms. Two runs with only the worker change copied
zero rows during progress and took at most 464 and 665 ms respectively.
Worker CPU was 1.63 and 1.51 s in the controls, 0.42 and 0.29 s with
the change. Other builds ran concurrently. Each final child stop still
copied one generation as expected.

### Final Linux comparison

The final release binaries used the same base `9ecaaca63`. The control
was Dev 6352. The candidate included the intermediate stamp checks and
the production Watch timer. The four runs below used `--events 8` with
the same 210 ms lead, in the order shown. Builds on the same host kept
load high. Each run dispatched eight sequential progress events and
checked the resulting child and exact certified stamp. A separate final
stop still reconciled 50,001 rows in every run.

| Build | Watch median / max (ms) | Watch and stamp max (ms) | Worker CPU (s) | Copied rows during progress |
| --- | ---: | ---: | ---: | ---: |
| Candidate | 250 / 345 | 346 | 0.24 | 0 |
| Control | 271 / 811 | 3,290 | 2.70 | 50,001 |
| Candidate | 249 / 644 | 645 | 0.23 | 0 |
| Control | 246 / 737 | 4,397 | 6.52 | 100,002 |

Both controls copied a generation on the first update. The last control
also copied one in interval four for membership. Its cause is unknown.
Across the two runs per build, the controls copied 150,003 rows for
membership and the candidate copied none. These short runs reproduce a
specific race. They do not predict production percentiles. The Watch
delivery clock can stop well before the index catches up.

## Watch experiment

The regular interval stays at 250 ms. A private trial allowed one
additional check 125 ms after starting a successful single live row
refresh that finished within 31.25 ms. A bounded journal seek required
exactly one subsequent event with the same journal name. A gap, a burst
or a different name kept the usual timer. All row and revision checks
remained in place. The experiment included the Linux worker change
above without the intermediate directory checks.

The controls used Dev 6352. Each row gives two separate runs per build.
The synthetic child waits for each update before dispatching the next.
Timing starts at hook dispatch and ends at the Watch delta. None of
these measurements include desktop IPC or painting.

| Host and samples per run | Control p50 / p95 (ms) | Trial p50 / p95 (ms) |
| --- | --- | --- |
| Arch, 32, concurrent builds | 248 / 301, 259 / 340 | 250 / 349, 294 / 354 |
| Arch, 48, concurrent builds | 251 / 271, 250 / 265 | 231 / 255, 127 / 395 |
| Mac, 24 | 267 / 416, 258 / 265 | 259 / 451, 256 / 274 |

These runs used 10,000 saved rows and one live parent. All had one
row refresh per event. The 32-event Arch block ran control first,
then two trials and a control. The other blocks reversed that order.
The driver now supplies a command for the warmup tool and verifies
repeated child deltas at the initial and final counter barriers as well
as during the timed transitions. The Mac block used the earlier driver
with strict barriers. An earlier Arch block stopped at such a barrier
during startup and is excluded.

For ten overlapping sessions the fixture also included five canonical
exceptions and 50,000 historical events. The timing ends when every
live row has the target activity. The CPU columns sum Watch and the
certified worker during each run, excluding tmux and hook processes.

```sh
python3 -B scripts/bench/live-status.py --hgs "$bin" --stages --jitter \
  --journal --tool-events --tool-exits --saved 10000 --live 10 \
  --history-events 50000 --events 32 --verbose --watch-only --hook-locks \
  --count-clones --trace-publishers --idle-before 2 --canonical-saved 5
```

| Host and groups | Control p50 / p95 (ms) | Trial p50 / p95 (ms) | Control CPU (s) | Trial CPU (s) |
| --- | --- | --- | --- | --- |
| Arch, 32 | 307 / 604, 472 / 998 | 384 / 708, 388 / 847 | 2.32, 5.23 | 3.10, 3.21 |
| Mac, 20 | 519 / 808 | 537 / 776 | 2.67 | 3.96 |

Load varied substantially on Arch. A lower median on some serial
runs did not reliably reduce the tail. On Mac the single pair with
ten agents cost more CPU. This is insufficient evidence to change
the production schedule. Keep the existing coalescing interval and
four-times-cost limit. A future trial should isolate time spent waiting
for an already certified revision from time spent in the row read.
