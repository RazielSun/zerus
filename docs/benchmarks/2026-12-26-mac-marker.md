# macOS listing marker retries, 2026-12-26

## What ran out of time

The [previous measurements](2026-12-26-point-contention.md) isolated
two sources of generation copies. Retesting Dev 6368 on macOS showed
another one. Six out of 30 small 24-key bursts copied the entire
10,000-row catalog for `stage_barrier`. The worst burst took 1,224 ms.

An instrumented release build at `6b2aa5750` timed three fresh runs
of 12 bursts. All times below are independent medians in milliseconds.
The read column includes cut and namespace checks, observation and
classification. Fence includes the shared journal, active proof and
history reservation. SQL covers row and generation changes. Certificate
includes slot selection and durable publication. Wait budget is the time
left immediately before the condition variable wait after marker creation
and stream flush. No time left still allows the worker to drain an
already delivered marker.

| Pass | Attempts | Published | Read | Fence | SQL | Certificate | Wait budget | No wait budget |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| First | 36 | 20 | 6.77 | 3.36 | 1.03 | 12.21 | 7.21 | 5 |
| Redrain | 16 | 5 | 13.08 | 5.68 | 1.21 | 11.66 | 0.00 | 9 |
| Final | 11 | 1 | 13.07 | 5.55 | 1.21 | 11.63 | 0.00 | 8 |

Ten bursts exhausted all passes and copied a generation. The original
worker prepared its first batch outside the writer gate. Both retries
decoded all sources inside the gate and durably rewrote the spare
certificate even when every byte matched the previous attempt.

A separate native probe repeatedly renamed an empty file into the same
marker path and waited for the matching callback with a newer event ID.
In 50 pairs per run the median second marker took 12–13 ms with requested
stream latencies of 5, 1, 0.5 and 0 ms. Shortening that setting did not
reliably improve delivery on this machine. The stream latency, 32 ms
point budget, writer admission deadline and retry count are unchanged.

## Verification

The worker repeats preparation from the latest files before locking.
After a missing marker it can keep a descriptor for the synced spare
file. Only an exact match to the newly computed certificate can save
the second write. No reader can discover that slot from the rolled-back
transaction. The new attempt must receive its own marker.

The Darwin regression fills the first event page to force a continuation
without depending on callback speed. It tests a quiet retry, a newer
canonical write, replacement of the spare with identical bytes and a
late event. Injected directory sync failure distinguishes a verified
reuse from a write that must succeed before commit.

Run the [private burst fixture](2026-12-26-point-contention.md#reproduction)
from the repository root.

```sh
python3 -B scripts/bench/point-burst.py --hgs "$binary" \
  --saved 10000 --keys 24 --numbers 0 --bursts 12
```

## Bursts on macOS

The control is the installed Dev 6369 release CLI. All candidates use
the same base, `6b2aa5750`. Each small series uses two fresh catalogs
per build and 12 bursts per catalog. Each burst replaces 24 bindings.
The end condition verifies every expected prompt and file stamp in the
published cut. It excludes Watch, IPC and the rendered frame. The p95
column uses the nearest rank. CPU covers only the index worker.

The first candidate prepared continuations and reused the synced spare.
It kept the 70 ms quiet interval on every multi-key continuation.
That helped the worst case, but the median regressed. The first pair
ran candidate, control, control, candidate.

| Series | Build | Bursts | Median ms | Mean ms | p95 ms | Max ms | Copied rows | Copies by reason | Worker CPU s |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | --- | ---: |
| First | Control | 24 | 170.2 | 495.7 | 1218.5 | 1242.8 | 80,000 | 8 stage_barrier | 5.73 |
| First | Candidate | 24 | 324.1 | 297.2 | 339.2 | 475.6 | 0 | none | 2.00 |

FSEvents can deliver multiple callbacks for one marker rename and
include the worker's certificate writes. Checking for a single queued
event is too restrictive. After a post-stage timeout the worker can
stop waiting on a new marker if no binding has arrived in this wait.
A binding anywhere in the queue, including after the marker, keeps the
ordinary quiet interval. The wait never consumes a callback. Only
the subsequent drain checks delivery.

The next two small series ran control, candidate, candidate, control.
Single required exactly one queued event. Final handles duplicate
markers and other non-binding writes. Large used the final candidate
with `--numbers 76000 --bursts 6` in control, candidate order.

| Series | Build | Bursts | Median ms | Mean ms | p95 ms | Max ms | Copied rows | Copies by reason | Worker CPU s |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | --- | ---: |
| Single | Control | 24 | 299.4 | 516.2 | 1215 | 1253 | 80,000 | 8 stage_barrier | 5.93 |
| Single | Candidate | 24 | 298.6 | 263.5 | 453.9 | 456.9 | 0 | none | 1.69 |
| Final | Control | 24 | 175.1 | 493.0 | 1190.4 | 1195.8 | 80,000 | 8 stage_barrier | 5.75 |
| Final | Candidate | 24 | 224.7 | 208.5 | 244.2 | 251.9 | 0 | none | 1.51 |
| Large | Control | 6 | 191.8 | 192.6 | 206 | 206 | 0 | none | 0.34 |
| Large | Candidate | 6 | 192.2 | 189.5 | 197.9 | 197.9 | 0 | none | 0.34 |

In the final paired small series, the median rose from 175.1 to
224.7 ms. The candidate avoided eight generation copies, cut worker
CPU from 5.75 to 1.51 seconds and brought p95 from 1,190.4 to 244.2 ms.
The control's median varied between series, but each control copied
80,000 rows. The large fixture showed little difference. These small
samples establish the avoided work on this workload. They cannot
establish a production percentile or a frame latency guarantee.

For a separate Watch check use the [live fixture](2026-12-26-point-contention.md#watch-and-recovery)
with `--live 10 --events 24 --idle-before 3`. The final pair measured
1,004.8 and 789.1 ms at Watch p95. From the last journal observation
to Ready the values were 505.9 and 276.0 ms. The control also had a
settlement census and three extra Watch walks. Earlier pairs showed
both directions of change at Watch p95 (881.9 to 747.1 ms and 836.0
to 892.7 ms). A single pair cannot establish a Watch improvement.

## Live updates on Arch

An independent experiment reduced Linux `LIVE_PROBE_DELAY` from 500 ms
to 250 ms in a private build. This changes when a retained journal
invalidation can trigger a bounded live read while a publication is
pending. It leaves normal refresh spacing alone. Both binaries used
the same base as the Mac series.

Run the [Watch fixture](2026-12-26-point-contention.md#watch-and-recovery)
with `--events 48`. There are 20 active and 10,000 saved sessions.
Watch measures from the start of the group until Watch has delivered
the expected activity for all live keys. Ready measures from the last
journal observation to the completed group's delivery. An extra walk
is a Watch operation and can happen with zero worker copies.

| Delay ms | Watch p95 ms | Last event to Ready p95 ms | Extra walks | Copied rows | Watch CPU s |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 500 | 840.7 | 336.5 | 0 | 0 | 4.21 |
| 250 | 1521.8 | 1123 | 12 | 0 | 12.17 |
| 250 | 1514.5 | 1242.9 | 8 | 0 | 8.08 |
| 500 | 6036.5 | 4439.5 | 9 | 20,040 | 11.96 |
| 250 | 982.4 | 692.5 | 2 | 0 | 5.17 |
| 500 | 3295 | 2325 | 15 | 0 | 14.99 |
| 500 | 963.9 | 602.8 | 0 | 0 | 4.18 |
| 250 | 1054.4 | 821.6 | 0 | 0 | 3.85 |

The table follows run order. Host load varied substantially, even
between two consecutive control runs. In the 3,295 ms control run the
worker copied no rows. Over all 48 groups Watch accumulated 20.1 s
waiting to refresh rows and 15.1 s performing refreshes. The 3,295 ms
group alone reported 2,144 ms of queued refresh time. These intervals
can overlap other work and are not an attribution of every millisecond
to a single request.

Keep the Linux trigger unchanged. Neither order showed a consistent
latency improvement from the earlier probe. The next measurement
should separate delayed dispatch of ready rows from the refresh work
itself under a fixed CPU load, with and without a concurrent walk.
