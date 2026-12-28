# macOS writer contention, 2026-12-28

The [Watch replacement tests](2026-12-28-watch-replacements.md) showed
long waits for the state lock even before Watch had assembled a single
replacement page. The two locks in this experiment have different jobs.

* A hook owns the state lock while it validates the session, records the
  event and publishes the canonical binding. Concurrent completions
  therefore queue behind each other.
* The listing worker takes the index writer lock in bounded steps. A hook
  needs that same lock to reserve and settle its publication. A worker
  step can delay a hook that already owns the state lock, extending the
  queue for all remaining writers and Watch readers.

When a warm certified worker loses the writer lock on macOS, it now
gives the state writers up to 160 ms before trying again. The worker
probes the existing state lock with the bounded nonblocking helper and
drops it immediately on success. A missing or invalid lock gives no
delay. The worker neither creates the file nor reads canonical state
under this probe. It owns no index writer lock while waiting.

The delay applies only to actual writer lock contention after the
worker has published a cut. Cold startup, compatibility repair and
SQLite errors are excluded. This scheduling hint cannot authorize
a publication. The existing feed, pending batch and all validation
steps remain in force. A fresh collision can lead to another wait.
There is no bound of 160 ms on overall index lag. The hook still has
its original 50 ms retry budget and both durability barriers.

## Method

Use release binaries built from `2ca83e9f5` (Dev 6552) with and
without the scheduling change. Run the command on an isolated local
APFS fixture. On Arch set `--fixture-parent` to a short path on ext4.

```sh
python3 -B scripts/bench/live-status.py --watch-only --hgs "$binary" \
  --live 32 --events 32 --saved 10000 --canonical-saved 5 \
  --history-events 50000 --journal --stages --tool-events --tool-exits \
  --hook-locks --count-clones --trace-publishers --jitter \
  --idle-before 2 --idle-after 12 --verbose
```

By default each group changes all live sessions. Working uses one
hook, Ready uses PostToolUse and Stop in each session. The driver
waits for the entire group and checks the journal and final binding
stamps. Delivery here ends at Watch. There is no GUI in these trials.

The private publisher trace counts observed successful retries due to
a busy writer lock and exhausted waits that required gap recovery.
Each observation is one publication, regardless of the number of
attempts. Trace datagrams are best effort. The updated benchmark also
sums the reported wait durations and the measured work inside the
exclusive state lock for each completion group. Reservation includes
opening the store and preparing an intent. Never sum concurrent lock
waits or add percentiles of the individual phases.

## Initial check

With 40 synchronized groups per host the Mac control had 443 successful
retries and 9 exhausted waits. Stop lock wait p95 was 1,056 ms and
reservation p95 was 30.8 ms. Arch had 75 retries, no exhausted waits
and corresponding p95 values of 267.8 and 2.6 ms. An extra 24-group
Arch control found 407 ms median total state lock time per completion
group, including 84.1 ms for reservation. There was no generation
copy in either Arch run. Linux scheduling is unchanged.

## Synchronized Mac completions

Two release pairs in opposite order on one Mac, with other builds
during testing. The first six timing columns are p95 in milliseconds.
Watch covers all transitions. Ready and last Stop exit are per group.
Wait and reserve are per Stop hook. Held sums all 64 profiled hooks
inside one Ready group. Walks count extra dispatches during the active
sample. Retry and gap counts are the two kinds of publisher contention
described above.

| Build | Live | Groups | Watch | Ready | Last exit | Wait | Reserve | Held | Retries | Gaps | Copied rows | Walks |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Candidate | 32 | 32 | 1498.3 | 1542.9 | 1217.3 | 524.6 | 1.8 | 1119.8 | 14 | 0 | 0 | 0 |
| Control | 32 | 32 | 1822.5 | 2328 | 2263.7 | 1014.1 | 26.9 | 2193.3 | 252 | 3 | 60192 | 9 |
| Control | 32 | 32 | 2339.1 | 2345.3 | 2275.2 | 1157.3 | 27.5 | 2220.2 | 348 | 14 | 30096 | 9 |
| Candidate | 32 | 32 | 1782.8 | 1906.5 | 1300.7 | 553.7 | 4.6 | 1219.5 | 22 | 0 | 0 | 0 |

Over 3,072 hook writes per build, observed successful retries dropped
from 600 to 36. Exhausted retries dropped from 17 to zero. The worker
copied 90,288 rows in the controls and none in the candidates. These
are observed reductions in extra work. The sample sizes and changing
machine load limit any prediction of tail latency.

Median Stop file and directory syncs stayed around 4.5–4.7 ms each.
The candidate still serialized a median 1,054 and 1,136 ms of work
per 64-hook group. A faster index alone cannot make simultaneous
completion of all 32 sessions instantaneous.

## Mixed Mac writes

Keep 32 live sessions and add `--background-ms 100 --events 64` in
place of the 32-group setting. Each foreground action changes one
session. The remaining 31 peers share a round-robin stream of complete
tool cycles. Both trials accepted the final replacement and skipped
zero background slots.

| Build | Cycles | Watch p50 ms | p95 ms | Max ms | Retries | Gaps | Copied rows | Settlement censuses | Worker CPU s | Wall s |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Candidate | 387 | 257.6 | 469.6 | 5322.2 | 234 | 3 | 110352 | 0 | 7.85 | 38.76 |
| Control | 416 | 369.9 | 746.6 | 1667.9 | 649 | 11 | 80256 | 5 | 17.27 | 41.70 |

This pair saw more copied rows with the candidate. Six generation
copies followed a late delivery barrier in that run. Worker CPU and
the number of full settlement censuses were lower. Overlapping builds
and the small sample prevent a general claim about copy cost.

The candidate maximum was its first Working transition. It did not
match an ordinary row refresh. Its counter interval contained 13.9 ms
of refresh lock wait and a replacement dispatch with 7,991 ms of
accumulated queue time. The adjacent walk trace identifies
`row_refresh_unavailable` at journal sequence 50,032. This request
predates the timed action. Watch needs to verify the whole catalog
after a failed row check. The source of that earlier failure is
unresolved. The measurements do not assign the whole delay to a
particular lock or establish a bound on the first action.

## Check on the updated benchmark

Repeat the synchronized series with `--events 24` and the indicated
live count. Run order is shown. Reservation and both sync columns
are medians of the sums inside one completion group. The trace wait
column sums observed publisher waits over the entire run, including
Working. Values are in milliseconds. These intervals overlap other
columns and have different denominators.

| Build | Live | Watch p95 | Held | Reserve | File sync | Directory sync | Trace wait | Retries | Gaps | Copied rows |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Control | 32 | 2099.9 | 1150 | 134.9 | 288.7 | 286.9 | 3367.9 | 172 | 2 | 10032 |
| Candidate | 32 | 1603.6 | 1065.4 | 83.3 | 285.7 | 293.3 | 1153.0 | 62 | 3 | 10032 |
| Candidate | 2 | 410.5 | 90.1 | 4.9 | 18.6 | 17.8 | 3.6 | 1 | 0 | 0 |
| Control | 2 | 466.5 | 79.9 | 4.3 | 20 | 17.1 | 0.0 | 0 | 0 | 0 |

The 32-session pair again spent less time waiting for publication.
It still had three exhausted retries versus two in the control. Both
copied a generation and recovered. The two-session runs had little
contention and no copies. Do not extrapolate their p95 difference.
All runs reported the expected final journal and binding state.

The next useful measurement is the cause of the initial failed row
refresh and the time it spends behind a previous listing. Preserve the
required replacement and row identity checks. Larger changes to the
serialized completion path would need separate crash recovery and
concurrent writer tests.
