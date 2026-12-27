# Hook contention on disk, 2026-12-27

Both hosts queue simultaneous completions behind the state lock. On Arch
the default benchmark home was on tmpfs. With the same release CLI the
queue was longer on an ext4 SSD. The SSD for this fixture was separate
from the one containing the real user state. The Mac used its local
APFS volume. All runs used private homes, tmux servers and synthetic
journals. No installed account or active session was used as load.

## Method

```sh
python3 -B scripts/bench/live-status.py --hgs "$binary" \
  --watch-only --live 32 --events 20 --saved 10000 --canonical-saved 5 \
  --idle-before 2 --idle-after 3 --stages --journal --history-events 50000 \
  --tool-events --tool-exits --hook-locks --count-clones --jitter \
  --fixture-parent "$short_disk_path"
```

The optional parent is an existing directory on the desired volume.
Keep the path short for Unix sockets. The driver creates and removes
a private home below it. The default stays in the system temporary
area. Check the filesystem before interpreting storage costs.

Each group changes every live session. Each Ready group runs PostToolUse
and Stop in sequence for each session, so 32 completions have 64 lock
acquisitions. Stop wait and held are per invocation. Final exit and Ready
are measured from group start to the last Stop exit and to delivery of
all rows respectively. Times are medians in milliseconds unless marked.
The independent medians do not add. Delivery here excludes the GUI.

## Baseline

Dev 6464, 20 groups per run except 24 with one live session. Runs in
order on each host. Other builds and isolated tests overlapped some runs.

| Host | Live | Stop wait | Held | Final exit | Ready |
| --- | ---: | ---: | ---: | ---: | ---: |
| Arch ext4 | 32 | 212.6 | 6.5 | 461.0 | 630.6 |
| Arch ext4 | 8 | 43.7 | 6.7 | 127.1 | 235.5 |
| Arch ext4 | 1 | 0.0 | 9.9 | 32.3 | 163.2 |
| Arch ext4 | 32 | 213.6 | 6.5 | 460.2 | 725.6 |
| Arch tmpfs | 32 | 140.7 | 4.2 | 311.3 | 487.2 |
| Mac | 32 | 515.5 | 15.3 | 1200.3 | 1366.7 |
| Mac | 8 | 92.2 | 14.1 | 314.2 | 547.9 |
| Mac | 1 | 0.0 | 25.1 | 104.8 | 321.9 |
| Mac | 32 | 510.6 | 15.2 | 1188.7 | 1270.1 |

## Where the lock time goes

The tool hook profile now splits out four intervals within publication.
Preparation includes record packing and the process index up to the
listing writer. Reservation covers the listing writer up to its source
callback. File sync times the staged binding sync before rename.
Directory sync covers the parent sync after rename. Other work includes
encoding, the actual writes, rename, proofs and index settlement.
Times are optional for older CLIs. Numeric samples go to the fixture
pipe after releasing the guard. Normal hooks leave profiling off.

Two 16-group runs per host with 32 live sessions and only the extra
timings enabled on top of the control code.

| Host | Held | Publication | Prepare | Reserve | File sync | Directory sync |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Arch ext4 | 6.9 | 4.0 | 1.3 | 1.3 | 0.2 | 0.1 |
| Arch ext4 | 5.9 | 3.5 | 1.1 | 1.1 | 0.2 | 0.1 |
| Mac | 15.0 | 12.6 | 1.3 | 1.0 | 4.7 | 4.7 |
| Mac | 15.0 | 12.6 | 1.3 | 1.0 | 4.6 | 4.7 |

Keep both canonical durability barriers, the writer lock and the exact
publication witness. Releasing the lock around a sync would allow another
writer to change the record while the original hook has already emitted
its event. Any future design that prepares work concurrently must fence
the original input and side effects through commit and recovery.

## Linux worker and advisory directory

On ext4 an initial B A A B probe kept an idle read-only SQLite connection
to the shared listing index only in B. Stop publication medians were
3.5, 3.9, 4.2 and 3.1 ms. The production change applies the
[Mac worker handoff](2026-12-21-live-load.md) to Linux. End the read
transaction and retain at most one idle connection between fresh verified
reads. No snapshot or query uses that idle handle. Drop it on failure.
A truncating checkpoint must still succeed. This avoids repeated WAL
teardown between short-lived writers.

Linux also reuses the [advisory process index directory](2026-12-20-hook-writers.md)
like Mac. Verify the pinned directory on every open and sync its parent
when creating it. Existing private directory checks, canonical file and
directory syncs, intent reservation and SQLite durability stay in place.

A is the control with the new timers. B includes both Linux changes.
Same release profile and ext4 fixture. The Watch column covers both
Working and Ready. No run below required another full walk.

| Build | Live | Groups | Stop wait | Held | Publication | Final exit | Ready | Watch p95 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| A | 32 | 20 | 221.3 | 6.6 | 3.9 | 470.6 | 713.1 | 782.8 |
| B | 32 | 20 | 203.1 | 6.1 | 3.2 | 446.3 | 689.3 | 814.7 |
| B | 32 | 20 | 206.5 | 6.0 | 3.2 | 439.1 | 735.2 | 802.7 |
| A | 32 | 20 | 235.8 | 7.0 | 4.1 | 535.1 | 712.0 | 790.9 |
| B | 8 | 18 | 36.7 | 5.8 | 3.2 | 106.9 | 233.3 | 360.3 |
| A | 8 | 18 | 47.9 | 7.2 | 4.2 | 140.1 | 283.8 | 729.2 |
| A | 1 | 24 | 0.0 | 12.1 | 4.6 | 43.5 | 216.0 | 296.8 |
| B | 1 | 24 | 0.0 | 8.6 | 3.2 | 31.7 | 177.8 | 273.1 |

Publication, lock wait and completion exit improved at 32. Both B runs
had slightly higher Watch p95 and the Ready medians went in opposite
directions. The short pairs at 8 and 1 are directional checks only.
Keep the bounded writer savings. Do not infer smoother frames from them.


## One active row under background pressure

Use the same command with `--events 48 --background-ms 100 --verbose
--trace-publishers`. The 31 peers share one independent round-robin
schedule of complete tool cycles. The interval is for the group, not
per peer. Only the last session waits for each of its 48 alternating
states at Watch. The driver validates hook order and final records,
requires the focus row, follows the last observed peer states through
drain and checks the index against final binding stamps. Short peer
transitions can coalesce. A global journal position alone cannot
attribute any of these reads to the foreground session.

On Mac Dev 6464 a Ready update took 2472 ms. The Stop waited 8 ms for
the lock and exited 99 ms into the group. A replacement walk queued
for `revision_unready` waited 2662 ms before starting. Watch delivered
Ready during that walk. There was no matching ordinary refresh for the
row. Those intervals overlap. On Arch Dev 6464 one Working update took
1950 ms, including 588 ms of lock wait inside a matching 779 ms read.
There are multiple causes of slow delivery.

The old scheduler allowed a bounded large live read before exhausting
the revision retry, during the walk and between publication retries.
While waiting for the first cost-paced walk it allowed only small live
reads. Watch now also samples the settled, covered 21–128 row set
on new journal activity during that wait. Keep the existing refresh
spacing, unchanged walk deadline, full validation and normal dispatch
priority. A competing invalidation revokes this path. Sampling neither
certifies a revision interval nor creates another retry window. A
running refresh can still occupy the worker when the walk comes due.

C adds the scheduler change. The Mac control is Dev 6464, without
the additional timers. Arch B and C both include the Linux savings
and timers. Runs are in order on each host. All have 10,000 saved
rows and 32 live sessions, no skipped background slots and 48 observed
foreground transitions. Walks count extra listings during the timed
interval. CPU is Watch process time as a percentage of one core during
load. It excludes the hooks, the index worker and tmux.

| Host | Build | Period ms | Cycles | Watch p50 | p95 | Max | Walks | CPU % |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Mac | 6464 | 200 | 133 | 271.3 | 583 | 819.5 | 4 | 27.0 |
| Mac | 6464 | 100 | 280 | 282.6 | 533.6 | 2471.6 | 7 | 8.7 |
| Mac | 6464 | 200 | 141 | 312.2 | 720.3 | 770.7 | 6 | 21.4 |
| Mac | C | 100 | 271 | 288.3 | 607.8 | 808 | 8 | 12.3 |
| Mac | C | 200 | 129 | 264.1 | 543 | 638.4 | 7 | 21.9 |
| Mac | C | 100 | 272 | 290.7 | 605.6 | 841.6 | 5 | 12.1 |
| Arch | C | 100 | 258 | 247.1 | 786.1 | 1487.7 | 5 | 27.9 |
| Arch | B | 100 | 264 | 223.4 | 803.2 | 2781.2 | 4 | 25.8 |
| Arch | B | 200 | 157 | 308.7 | 683.1 | 4607.6 | 4 | 21.9 |
| Arch | C | 200 | 135 | 291.4 | 685.7 | 845.3 | 0 | 17.3 |

On Arch B at 100 ms one Stop had exited by 45 ms but Watch took 2781 ms.
At 200 ms another group on B took 4608 ms. A journal reopen queued a
mandatory listing in that group. The matching read began 3640 ms after
the journal poll and spent 685 ms waiting on the state lock. The new
path deliberately excludes a reopened journal. A lost reader can miss
events. Measure the error in the journal reader before changing that
recovery policy.

The sample maxima on C were lower, but the queue reasons, walk counts
and concurrent machine load differ. In particular Arch C at 200 ms
never needed a replacement during the timed interval. The results
do not establish a general p95 improvement or bound the worst case.
The scheduler test isolates the specific wait with a known deadline.
Future runs should distinguish journal reader failures, refresh
admission and publication lag before changing the lock protocol.

## Contended Activity journal polls

A separate Arch experiment reproduced a control-loop stall without
changing any records. Use the private Watch setup above on ext4 with
32 live sessions, 10,000 saved rows and 50,000 journal events. After
the initial catalog, use a second connection to the fixture's Activity
database in DELETE mode. Hold `BEGIN EXCLUSIVE` and roll it back from
a timer. Send the next ping 25 ms after each pong, draining catalog
frames. Allow another 3.2 seconds between holds with pings spaced
50 ms apart. Do not run this experiment against a user database.

Maximum ping in ms during each hold in a paired release run. The control
uses the scheduler and writer changes above. The probe uses short journal
polls. The host also had unrelated builds in progress.

| Hold ms | Control | Short polls |
| ---: | ---: | ---: |
| 200 | 2.7 | 0.7 |
| 650 | 357.3 | 6.6 |
| 1300 | 483.9 | 6.0 |
| 1300 | 477.7 | 10.4 |
| 650 | 407.0 | 2.1 |

The pulse can miss a short hold entirely. A longer hold exposed consecutive
250 ms SQLite waits while opening, checking the sequence bounds and
polling again. The new reader gives version and bounds hints 10 ms
each. A busy hint leaves both cursors intact for one retry on the same
connection. A second busy poll discards the reader. A new reader must
observe both hints before triggering recovery. Pending Activity pages
stay requested. Actual page reads retain the original timeout.

This tests responsiveness to controls. Data under an exclusive write
still has to wait for commit. Full recovery is still required on reopen.
The synthetic hold does not identify which SQLite error occurred in the
earlier 4608 ms group. The Activity and Git integration tests commit
events under a sustained lock and check delivery after release.

On Mac the same experiment with the unmodified reader at `cd58a5c42`
also produced slow replies. Maximum ping reached 576.2 and 303.5 ms
during the two 1300 ms holds.
