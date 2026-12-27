# Counting Watch replacements during continuous writes, 2026-12-28

The earlier [hook contention measurements](2026-12-27-hook-contention.md)
led to a long Arch run reporting 190 extra full walks in 505 seconds.
`full_walks` is incremented at dispatch. A publication timeout can end
an attempt before the first page. A newer write can also invalidate
a partially assembled catalog. Multiplying attempts by catalog size
overstates the amount read.

## Why the request rate changed after five minutes

For a delivered indexed roster with complete or checked coverage, the
safety interval is 300 seconds. A failed replacement leaves the time
of the last successful observation unchanged. Each subsequent pulse
therefore requested the same overdue safety check. Unlike a repeated
revision gap, the safety request cancelled the quiet period of the
already mandatory publication retry.

Watch still schedules the first overdue check. Once a walk **started**
at or after that deadline and lost publication, its outstanding retry
serves that check. The last observation does not advance until the
usual checks pass. Competing invalidations still take precedence, and
the five-second terminal probe and retry ceiling stay in place. The
shorter safety interval for other rosters is unchanged.

Repeated attempts to open a certified snapshot also cost work before
page one. The first retry still waits 20 ms. Subsequent waits now grow
to 40, 80 and at most 100 ms within the original 400 ms budget, as
during initial loading. Each attempt still needs a fresh proof. Only
the initial load can discount admission sleep from cost pacing.

## Reproduction

```sh
python3 -B scripts/bench/live-status.py --watch-only --hgs "$binary" \
  --live 32 --events 1000 --saved 10000 --canonical-saved 5 \
  --history-events 50000 --journal --stages --tool-events --tool-exits \
  --hook-locks --count-clones --trace-publishers --jitter \
  --background-ms 100 --idle-before 2 --idle-after 12 --verbose
```

On Arch add `--fixture-parent "$short_ext4_path"` to avoid tmpfs.
The Mac used APFS. The foreground session alternates Working and
Ready, waiting for each transition. The other 31 sessions share one
round-robin schedule. The driver checks the hook journal and final
binding stamps. This measures service delivery, excluding GUI frames.

The optional `walk_work` report counts profile records between the
start and end barriers. An admission retry is an additional open
within an attempt. A page is counted after assembly. Row counts include
live rows and may count a source again on another attempt. The last
page of a scan can still fail validation, and validation alone does not
prove that Watch accepted the result. Attempts can straddle a barrier.

The separate `replacements` counters start immediately after the first
validated listing and include the quiet interval through the final
barrier. `starts_by_window` counts admissions attempted before 295 s,
from 295 s until 305 s and thereafter, relative to the first validation.
These are offsets in the private Watch profile. This leaves a probe
interval on either side of the safety deadline. A start record is
emitted when admission returns. A dispatched request may still be
waiting for admission when the sample ends.

## Sustained writes

The control was Dev 6536, source `fba2dd813`. Each machine ran the
control followed by a private release build with the two changes above.
An independent reader counted the same profile markers during these
runs. Initial loading is excluded. The short delay before the timed
sample and the 12 s quiet interval are included in the replacement
counts. The timed interval includes the scheduled background work.
One cycle sends a tool start and stop to one peer. A slot is skipped
if the driver falls behind or that peer is still busy.

| Host | Build | Before 295 s | 295–305 s | From 305 s | Attempts | Retry opens | Timeouts | Rows | Last pages | Validated |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Arch | Control | 54 | 4 | 184 | 242 | 1056 | 82 | 165072 | 1 | 1 |
| Arch | Candidate | 61 | 3 | 47 | 111 | 230 | 26 | 96939 | 2 | 1 |
| Mac | Control | 67 | 5 | 195 | 267 | 2600 | 263 | 19338 | 1 | 1 |
| Mac | Candidate | 73 | 5 | 133 | 211 | 997 | 209 | 10062 | 1 | 1 |

All four runs observed the 1,000 foreground transitions, verified the
final index and showed an accepted replacement at the final barrier.
On Arch the candidate also completed a last page without validating
the result. Missing that distinction would double the success count.

The next table uses only the active sample. Dispatches count extra
walks. Timer requests count coalesced `safety_interval` requests. CPU
is a percentage of one core per process, excluding the hooks, tmux
and the driver. Copied rows and settlement censuses are index worker
operations, independent of pages read by Watch.

| Host | Build | Seconds | Cycles | Skipped | Dispatches | Timer requests | Watch CPU % | Worker CPU % | Copied rows | Settlement censuses |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Arch | Control | 611.1 | 6075 | 36 | 241 | 809 | 23.6 | 11.6 | 421344 | 0 |
| Arch | Candidate | 521.2 | 5211 | 0 | 110 | 8 | 22.1 | 8.2 | 170544 | 0 |
| Mac | Control | 652.7 | 6523 | 0 | 267 | 767 | 10.1 | 32.1 | 1484736 | 23 |
| Mac | Candidate | 777.2 | 7756 | 13 | 210 | 43 | 6 | 43.5 | 1825824 | 59 |

The Arch control went from about 11 starts/min before 295 s
to 34 from 305 s. The candidate stayed near 12 in both windows. On Mac
the rates were about 14 and 32 for the control, 15 and 16 for the
candidate. These estimates include the short settling period, use
rounded durations and exclude the ten seconds around the threshold.
Rates and counters are more useful here than comparing raw totals
across samples of different lengths.

## Delivery and resource contention

Times are in milliseconds from the foreground action to Watch delivery.
The last two columns measure waits for the state lock during matched
row reads and foreground Stop hooks. The underlying operations can
overlap. Do not add their percentiles.

| Host | Build | p50 | p95 | p99 | Max | Over 1 s | Read lock p95 | Stop lock p95 |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Arch | Control | 299.9 | 762.5 | 1558.1 | 4173.9 | 32 | 91.3 | 61.2 |
| Arch | Candidate | 242.2 | 521.1 | 836.3 | 1580.1 | 6 | 12.8 | 13.2 |
| Mac | Control | 340.8 | 789.6 | 1188.8 | 1930.4 | 18 | 182 | 157.6 |
| Mac | Candidate | 408 | 1288.9 | 1954.5 | 2568.9 | 84 | 420.5 | 392.2 |

These were developer machines with concurrent builds. Lock waits
changed substantially in opposite directions. Of the 84 slow Mac
candidate transitions over one second, 72 included a measured wait
over 250 ms in a matching read, PostToolUse or Stop hook. In the
75 transitions starting at zero-based index 400, read lock p95 was
748 ms and Watch p95 was 2,427 ms. No replacement page had been read
yet. The slower Mac delivery is a real observation. This pair cannot
establish a causal latency improvement or regression.

Mac Watch CPU fell while the worker used more CPU. The worker copied
228 rows per background cycle in the control and 235 in the candidate.
These ratios describe volume, including work due to foreground events.
In particular, `feed_behind` copies rose from 4 to 58. Watch averaged
2.2 and 1.9 row refresh batches per second respectively. Measure the
writer queue and the worker's event lag together before changing the
state lock or relaxing any publication checks.

## Short Mac repeats

Repeat the command with `--events 64 --idle-after 6`. Use the signed
bundled CLI from Dev 6536 and the same candidate as above in the order
shown. The initial system load varied again. These runs are shorter
than the safety interval and exercise the admission change alone.
Only active counters are shown. No background slots were skipped.

| Build | Cycles | Dispatches | Retry opens | Watch p50 ms | p95 ms | Read lock p95 ms | Stop lock p95 ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Control | 498 | 12 | 140 | 488.3 | 1075.4 | 352.2 | 324.4 |
| Candidate | 412 | 9 | 42 | 366.8 | 736.1 | 143.7 | 146.6 |
| Candidate | 398 | 8 | 38 | 357.7 | 552.9 | 143.6 | 165.7 |
| Control | 423 | 10 | 103 | 367.7 | 738.3 | 191.4 | 399.3 |

Both short pairs had fewer repeat opens and lower Watch p95 with the
candidate. Lock waits also fell in each pair. The long Mac tail did
not repeat here. These short series cannot rule out a regression in
a sustained workload or predict latency in a working desktop window.
