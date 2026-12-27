# Watch between publication attempts, 2026-12-27

The [burst work](2026-12-27-watch-batches.md) let Watch deliver larger
verified live sets during a replacement. Two stalls remained.

* Between failed attempts the retry policy still excluded more than 20
  live rows. In one 32-row Dev 6438 run on macOS, the slowest group took
  3,693 ms. The counters recorded 3,088 ms of walk queue time and
  77 ms of row refresh work in that interval. Counters can overlap.
  Another run at the same size had no extra walks.
* A newer write could resolve an older stamp mismatch only within one
  page. After many writes to the same binding, a reader pinned to the
  complete interval could retry page one indefinitely until Watch gave
  up and requested a walk. The matching stamp was on page two.

## Retrying a failed publication

The retry build keeps the 750 ms quiet period available for a delivered
indexed live set of 21–128 terminals. Only a failed publication with no
other listing queued can defer its retry. The five-second ceiling is
fixed at the failed attempt's start. Cost pacing can already require
a later dispatch. New activity can request a verified read between
attempts, even when a stamp mismatch prevents resolving a journal name.
The original walk remains mandatory. This does not extend the initial
window for stamp or journal mismatches.

A new global input, tombstone, unknown journal interval or failed row
check takes precedence. Output pressure, a pending delta, resync, a
partial snapshot or a competing worker prevent the larger fast path.
The independent saved-row probe still runs. See the [scheduling tests](../../src/watch/live_walk/tests.rs).

## Crossing the first revision page

The final build additionally lets Watch carry unmatched source keys
from the first revision page into the next page on the same reader,
when the indexed catalog has a verified live set. At most 128 keys of
up to 256 bytes cross that boundary. Each page retains its original
128-row and 512 KiB limits. Both pages must report a current publication.
A later matching stamp for that exact key is the only way to clear a
mismatch. Remaining mismatches on page two take the existing fallback.

Watch stages display names, rereads the bindings and never uses a stale
payload as a row. The strict history freshness flag stays false for
a page containing a superseded stamp. The ordinary cursor has no extra
fields. A damaged entry, missing interval or failed journal lookup still
prevents a commit. Watch profiling counts first-page lookaheads and
the subset that completed the whole revision interval.

## Controlled backlog

Use a private existing `TMUX_TMPDIR`, a release CLI and the final
fixture. The benchmark suspends only its own isolated Watch subprocess.
Five alternating groups run through real tmux and synthetic hooks with
a separate index worker. Each group reaches the published state before
the next starts. Timing starts at resume and ends with all expected
live rows busy. The driver checks the hook journal and rejects stale
deltas. The suspension and publication time are outside this metric.

```sh
python3 -B scripts/bench/live-status.py --watch-only --hgs "$bin" \
  --live 32 --events 5 --saved 10000 --canonical-saved 5 --idle-before 2 \
  --stages --journal --history-events 50000 --tool-events --tool-exits \
  --hook-locks --count-clones --jitter --paused-burst
```

Control is Dev 6438 (`0629716a5`). Retry and Final use that same base.
All timings below are in milliseconds unless marked otherwise.
Walks count dispatches including failed attempts after startup.

| Host | Build | Live | Revisions | Delivery | Walks | Lookahead commits |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Arch | Control | 32 | 224 | 2543.5 | 1 | — |
| Arch | Final | 32 | 223 | 54.8 | 0 | 1 |
| Arch | Final | 21 | 146 | 70.8 | 0 | 1 |
| Arch | Control | 21 | 147 | 2810.3 | 1 | — |
| Mac | Final | 32 | 160 | 155.6 | 0 | 1 |
| Mac | Control | 32 | 160 | 1123.3 | 1 | — |
| Mac | Control | 32 | 161 | 1106.5 | 1 | — |
| Mac | Final | 32 | 172 | 149.6 | 0 | 1 |

On Mac with 32 live sessions and 10,000 saved, Dev 6438 delivered the controlled
backlog in 1,123 and 1,107 ms after four retries and a walk each.
The two-page check delivered it in 156 and 150 ms with no walk. These
times start at Watch resume after publication and exclude GUI rendering.

The retry policy alone could not clear this backlog. In a separate
32-session prototype run on Arch, Retry took 1,807 and 2,047 ms with
one walk and four revision retries each. Final took 58 and 66 ms
with one successful lookahead each.

With three groups on Arch, 128 revisions fit on one page and took
60 ms. With five groups, 224 revisions took 196 ms. With nine groups,
the two 415-revision trials exhausted the bounded lookahead. Both
retried four times, committed zero lookaheads and needed a full walk
(3,556 and 2,852 ms). This limit deliberately keeps the work on a
mismatched page bounded. It does not cap the number of fresh pages
the reader can normally consume.

A repeat after tightening the benchmark to reject unrelated upserts
took 58 ms at 32 live sessions and 37 ms at 20, both with one lookahead.
With just two live sessions, 53 groups produced 106 revisions and took
67 ms without crossing a boundary. At 77 groups, 154 revisions took
62 ms with one lookahead. All four repeats finished without a walk.

## Ordinary traffic

Use the same fixture without `--paused-burst`, with `--events 16`,
`--trace-publishers --count-tmux --idle-after 3 --verbose`. Use 50,000
saved rows on Arch and 10,000 on Mac. The driver now waits for each
whole group before starting the next. Times start at dispatch to tmux
and include hook and publication delays. Working and Ready are medians.
Max is the slowest group. Walks show additional dispatches during the
groups and during the subsequent idle observation. CPU columns are
process seconds during the groups. The worker publishes the index.

These are short repeated trials. Even runs of the same version vary
with lock contention and overlap with a publication. The 20-session
comparison exercises the existing small-roster path.

| Host | Build | Live | Working | Ready | Max | Walks | Watch CPU | Worker CPU |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Arch | Retry | 32 | 322.3 | 486.2 | 636.5 | 0 + 0 | 2.95 | 0.53 |
| Arch | Control | 32 | 367.8 | 573.9 | 982.2 | 0 + 0 | 4.02 | 0.67 |
| Arch | Control | 21 | 344.4 | 620.1 | 786 | 0 + 0 | 3.69 | 0.54 |
| Arch | Retry | 21 | 324.3 | 374.9 | 839.6 | 0 + 0 | 2.42 | 0.43 |
| Arch | Final | 32 | 342 | 502.2 | 635.9 | 0 + 0 | 2.84 | 0.54 |
| Arch | Final | 21 | 225.2 | 302.7 | 566.2 | 0 + 0 | 1.13 | 0.31 |
| Arch | Final | 32 | 288.2 | 456.5 | 749.3 | 0 + 0 | 1.98 | 0.48 |
| Mac | Control | 32 | 803.9 | 2138 | 3692.9 | 10 + 0 | 5.43 | 2.64 |
| Mac | Control | 21 | 531.2 | 1086.5 | 1326.4 | 0 + 0 | 1.51 | 0.80 |
| Mac | Control | 32 | 653.1 | 1293 | 1539.8 | 0 + 0 | 1.49 | 1.02 |
| Mac | Retry | 32 | 659.2 | 1256.8 | 2211.3 | 0 + 1 | 1.58 | 3.57 |
| Mac | Retry | 21 | 516 | 844.4 | 1241.3 | 1 + 0 | 1.47 | 0.75 |
| Mac | Retry | 32 | 648 | 1269.7 | 1440.5 | 0 + 0 | 1.48 | 2.21 |
| Mac | Retry | 20 | 412.9 | 744.4 | 1399.1 | 2 + 1 | 1.49 | 3.00 |
| Mac | Control | 20 | 576.1 | 1062.4 | 1482.6 | 3 + 1 | 2.57 | 6.20 |
| Mac | Control | 32 | 761.2 | 1215.5 | 2270 | 0 + 1 | 1.82 | 4.12 |
| Mac | Retry | 32 | 695.8 | 1383.1 | 1825.8 | 4 + 0 | 2.44 | 2.66 |
| Mac | Final | 32 | 665.2 | 1394.8 | 1968.9 | 5 + 0 | 3.93 | 3.38 |
| Mac | Final | 21 | 470.7 | 807.7 | 1090.6 | 0 + 0 | 1.61 | 0.74 |
| Mac | Final | 32 | 683 | 1261.6 | 3043.6 | 6 + 1 | 2.61 | 3.70 |

## Forced recovery

Set `--saved 10000 --events 8 --idle-after 14` and add
`--start-during-walk --revision-gap`. A global invalidation forces
the first walk. The journal interval cannot be reconstructed by
ordinary point reads. Every run must still accept a replacement.

The second Arch series uses Dev 6440 (`1253e7db7`) as a separate
control. The intervening change is in content search. All Final runs
use the original base.

| Host | Build | Live | Working | Ready | Max | Walks | Watch CPU | Worker CPU |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Arch | Control | 32 | 176 | 327.1 | 481.5 | 3 + 1 | 1.40 | 0.29 |
| Arch | Retry | 32 | 205.6 | 497.4 | 606.9 | 1 + 1 | 0.58 | 0.29 |
| Arch | Retry | 21 | 187.3 | 426.8 | 626.8 | 2 + 0 | 0.73 | 0.24 |
| Arch | Control | 21 | 193.4 | 461.2 | 1033.2 | 3 + 0 | 1.50 | 0.28 |
| Mac | Retry | 32 | 676.9 | 1341.3 | 1395.4 | 4 + 0 | 1.45 | 0.99 |
| Mac | Control | 32 | 733.7 | 1289.2 | 1460.6 | 4 + 1 | 1.50 | 1.00 |
| Mac | Control | 21 | 624.9 | 990.1 | 1786 | 6 + 0 | 1.16 | 1.95 |
| Mac | Retry | 21 | 478.4 | 849.9 | 980.4 | 2 + 1 | 0.53 | 0.82 |
| Arch | Final | 32 | 182.8 | 458.8 | 507.4 | 1 + 1 | 0.44 | 0.27 |
| Arch | 6440 | 32 | 308.3 | 454.1 | 563.1 | 4 + 1 | 1.54 | 0.30 |
| Arch | 6440 | 32 | 210.6 | 541.1 | 605 | 4 + 1 | 1.65 | 0.30 |
| Arch | Final | 32 | 188.1 | 472.4 | 543.4 | 1 + 1 | 0.56 | 0.31 |
| Arch | Final | 32 | 183 | 447.2 | 549.3 | 1 + 1 | 0.66 | 0.29 |
| Arch | 6440 | 32 | 194.9 | 389.3 | 565.9 | 3 + 1 | 1.39 | 0.34 |
| Arch | 6440 | 21 | 168.4 | 327.4 | 591.3 | 2 + 1 | 1.51 | 0.22 |
| Arch | Final | 21 | 144.1 | 295.9 | 430.1 | 1 + 1 | 0.61 | 0.24 |

In the first Arch pair at 32 live rows, Ready rose from 327 to 497 ms
while the number of walks during activity fell from three to one.
In the three repeat trials per build, the median of Ready medians
was 454 ms for Dev 6440 and 459 ms for Final. Watch CPU during the
groups was 1.39–1.65 s against 0.44–0.66 s. Each Final trial still
needed one walk during the quiet period. These measurements support
reducing redundant dispatches. They cannot establish uniformly faster
recovery.

## Where time remains

The following medians use the ordinary Final runs above. Final Stop
exit is the time to the last synthetic Stop subprocess exit in each
Ready group. Exit to Ready is the paired difference per group.
Medians need not add. Stop wait and held are per-hook measurements of
the state lock. Publication covers the part of that lock starting at
the canonical write, including any work until the hook releases the
lock.

| Host | Live | Ready | Final Stop exit | Exit to Ready | Stop wait | Stop held | Stop publication |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Arch | 32 | 502.2 | 312 | 197 | 145.8 | 4.4 | 2.2 |
| Arch | 21 | 302.7 | 175.9 | 125.8 | 76.8 | 3.5 | 1.8 |
| Arch | 32 | 456.5 | 274.6 | 188.9 | 123.9 | 3.5 | 1.8 |
| Mac | 32 | 1394.8 | 1158 | 180.6 | 514.2 | 15.1 | 12.7 |
| Mac | 21 | 807.7 | 745.7 | 56.9 | 294.5 | 14.8 | 12.3 |
| Mac | 32 | 1261.6 | 1165.8 | 75.4 | 515.1 | 15.1 | 12.7 |

The first 32-session Mac run still had five extra walks. It also spent
a median 514 ms waiting to acquire the state lock per Stop. The median
publication stage was 12.7 ms under a 15.1 ms lock. One Ready group
requires both PostToolUse and Stop from each of the 32 sessions. In
that run their last Stop exited at a median 1,158 ms from input.

Keep the bounded retry and stamp checks. The controlled backlog
reliably avoided obsolete retries. The second ordinary
32-session Mac run used the lookahead twice and still needed six
extra walks during activity. Its slowest group took 3,044 ms. The
last Stop exited at 2,521 ms and the group reached Ready 523 ms later.
The selected row spent 1,599 ms waiting on a state writer during its
refresh. This wait overlapped the hooks.

Before tuning another Watch timer, profile canonical publication
under contention on Mac and test whether any preparation can safely
move outside the lock. The [earlier writer study](2026-12-20-hook-writers.md)
found two costly sync operations. The current measurements do not
isolate them. Keep durable file and directory sync and revalidate the
source under the lock in any such experiment.

These are isolated synthetic hook loads with real tmux. They exercise
up to 32 live sessions and include neither remote transport nor the
desktop render pipeline.
