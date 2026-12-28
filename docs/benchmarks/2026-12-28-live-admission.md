# Live status while publication lags, 2026-12-28

The [writer queue runs](2026-12-28-mac-writer-queue.md) left two
different waits. On Linux the journal had already named the session,
but a pending revision could postpone a verified live read for 500 ms.
On macOS a repeated attempt to open a catalog could occupy the listing
worker for 400 ms and read zero pages.

The Linux change uses the existing 100 ms publication recheck. If the
interval still needs proof, the controller can request the live set
at that recheck. Existing limits on roster size, spacing and work still
apply. The journal and revision cursors keep their original rules.

On macOS a failed publication already has a mandatory retry. During
recent activity, with a delivered and verified live roster, that retry
checks one fresh snapshot. If it is pending before page one, Watch
leaves the replacement due and requests a fresh live read. The live
read covers hints that dispatch consumed before the first in-walk
sample. The first attempt, quiet retry, competing invalidations and
validation of any opened cut keep the existing policy.

## Mixed workload

Use the [replacement fixture](2026-12-28-watch-replacements.md) on
private local disk with these arguments. On Arch add
`--fixture-parent "$short_ext4_path"`. Each build ran on the same host
as its control. The control was Dev 6560 and the release candidates
were built on the same source, `4033d6e13`. The Linux comparison
isolated the live read timer. The Mac comparison used the admission
change. The machines also ran other builds and tests.

```sh
python3 -B scripts/bench/live-status.py --watch-only --hgs "$binary" \
  --live 32 --events 160 --saved 10000 --canonical-saved 5 \
  --history-events 50000 --journal --stages --tool-events --tool-exits \
  --hook-locks --count-clones --trace-publishers --jitter \
  --background-ms 100 --idle-before 2 --idle-after 15 --verbose
```

Times are milliseconds from a foreground action to the Watch delta.
The benchmark checks the journal, final binding stamps and late rows.
It excludes GUI rendering. The other 31 terminals share one scheduled
tool cycle per 100 ms. The foreground driver waits for each response,
so a slow run has more background work. Skipped slots are separate
from foreground actions. All runs accepted the final replacement or
retained an already accepted walk.

| Arch pair | Build | Median | p95 | p99 | Max | Cycles | Skipped | Watch CPU, % of one core |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | Control | 243.8 | 524.1 | 1798.6 | 2303.9 | 857 | 0 | 22.4 |
| 1 | Candidate | 223.7 | 529.8 | 602.4 | 610.7 | 799 | 0 | 22.3 |
| 2 | Candidate | 260.9 | 1952.0 | 5332.7 | 5372.0 | 1176 | 67 | 15.2 |
| 2 | Control | 243.5 | 2266.8 | 4227.1 | 4620.1 | 1105 | 85 | 15.2 |
| 3 | Candidate | 216.1 | 426.4 | 546.6 | 584.3 | 760 | 0 | 22.9 |
| 3 | Control | 282.1 | 570.7 | 669.0 | 707.5 | 898 | 0 | 24.2 |

During pair 2 both drivers missed slots under high host load. One
5,333 ms candidate transition included 882 and 1,329 ms of hook lock
wait and 1,831 ms waiting for the matching read lock. The timer
change cannot prevent writer stalls. Pair 1 had similar p95 and
different tails. Pair 3 improved p95. No single speedup applies to
all three workloads.

### Isolating the Linux timer

A private variation used two live sessions, 2,000 saved, 12 actions
and no background peers. Before each action, allow 800–1,050 ms
of quiet and check that the previous cut caught up. With the fixture
writer gate held, pause only the foreground index child created by
`counted_worker` and confirm that it stopped. Release the gate before
starting the hooks. Resume the worker on an independent timer after
700 ms and join that timer before continuing. This leaves real hook
writes and Watch running while deliberately delaying certification.
The private harness used a six-second final quiet interval.

| Build | Matched polls | Median poll to read | Median action to Watch | Max action to Watch |
| --- | ---: | ---: | ---: | ---: |
| Control | 12 | 507.4 | 703.9 | 870.1 |
| Candidate | 10 | 106.6 | 236.1 | 358.3 |
| Candidate | 11 | 137.1 | 563.1 | 1266.8 |
| Control | 12 | 506.9 | 661.3 | 789.7 |

The poll interval is attributable only where a unique journal poll
preceded the matching read. A live read can precede its own journal
poll. All 12 actions count toward delivery in each series.

### Mac admission

The second pair used 120 actions and a 12 s final quiet interval.
The first candidate also used 12 s. Admission counts are for the
active interval. A yield is a fresh open returning pending without
the additional sleeps. It still requires a successful replacement.
Retries count extra opens inside those attempts. Copied rows are
separate worker operations.

| Actions | Build | Median | p95 | p99 | Max | Cycles | Timeouts | Yields | Retries | Copied rows |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 160 | Control | 304.5 | 802.6 | 1648.9 | 4774.7 | 1017 | 23 | 0 | 112 | 200640 |
| 160 | Candidate | 285.6 | 507.1 | 747.7 | 901.7 | 902 | 14 | 10 | 73 | 230736 |
| 120 | Control | 306.1 | 578.6 | 960.7 | 1095.7 | 721 | 17 | 0 | 79 | 150480 |
| 120 | Candidate | 271.2 | 487.6 | 590.8 | 1003.0 | 662 | 7 | 9 | 36 | 160512 |

Both pairs ran control first. The candidates had 19 yields and 21
timeouts combined, compared with 40 control timeouts. They reduced
extra opens from 191 to 109. Only one candidate admission succeeded
during the active sample, near its end. No replacement page completed
during either timed pair. All four runs verified the final catalog
and skipped zero background slots. This result measures faster live
delivery while the index is behind.

| Actions | Build | Copied generations | Full settlement scans | Worker CPU s | Wall s |
| ---: | --- | ---: | ---: | ---: | ---: |
| 160 | Control | 20 | 8 | 32.06 | 101.74 |
| 160 | Candidate | 23 | 2 | 20.76 | 90.38 |
| 120 | Control | 15 | 4 | 19.36 | 72.16 |
| 120 | Candidate | 16 | 1 | 12.66 | 66.35 |

Copies per cycle rose in both pairs. A full scan rediscovers sources
after a repeated mismatch between a settled writer and the observed
events. These scans fell from 12 to 3 across the two pairs. The
worker used a smaller fraction of a core in both active intervals.
The mix of work changed, so the measurements do not establish that
the index became faster. The largest single reason for copying in the
candidate was a late delivery barrier (13 of 39 generations).

The first control action again overlapped a previously queued
`row_refresh_unavailable` replacement. Its 4,775 ms latency cannot
be attributed to one admission timeout. The updated benchmark
reports elapsed admission time and fixed failure labels, including
failures before timing in the replacement totals. It records no
session names or message contents in these labels.

### A queued saved-row check

Three additional short Mac starts used the candidate with eight
actions and an eight-second final quiet interval. The first actions
took 663, 586 and 4,568 ms. In the last run, 4,392 ms elapsed before
the matching read, 175 ms in the read and 2 ms in delivery. The
replacement had been queued for a pending saved-row publication
(`point_pending`) before the first action. It started during action
three. No listing or admission ran during the first action.

For more than 20 live terminals this pending cause excluded new
journal activity from the live sampling path while cost pacing held
the walk. The follow-up change treats this wait like a pending
revision for sampling only. A 32-terminal test checks that new
activity requests a read immediately, keeps the required walk and
both cursors in place, and loses that privilege on a competing
invalidation. The paired measurements above predate this change.
None of the pairs queued a `point_pending` walk. Failed row identity
or membership checks still require the ordinary replacement.
