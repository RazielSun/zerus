# Live reads at the macOS publication recheck, 2026-12-28

The [admission trials](2026-12-28-live-admission.md) left a difference
between platforms. When Watch knew the journal names but the index
still lagged at its 100 ms recheck, macOS could wait until the next
250 ms pulse to request a live read. Use the existing recheck on both
Linux and macOS. Leave the pulse, retry expiry, live roster verification,
cost pacing, terminal validation and required replacements in place.
A later pulse cannot cross the same threshold twice.

## Test setup

Compare the installed Dev 6576 (A) with a release build on the same
source `e99aed505` changing only the Watch threshold (C). Both include
the [hook sync change](2026-12-28-hook-sync.md). Use a new isolated
local fixture for every run. On Arch add `--fixture-parent` on ext4.

```sh
python3 -B scripts/bench/live-status.py --watch-only --hgs "$binary" \
  --live 32 --events 64 --background-ms 100 --saved 10000 \
  --canonical-saved 5 --idle-before 4 --idle-after 12 --stages \
  --journal --history-events 50000 --tool-events --tool-exits \
  --hook-locks --count-clones --jitter --verbose --trace-publishers
```

For one live terminal omit `--background-ms`. The mixed test rotates
one background tool cycle per 100 ms across 31 other terminals. Both
wait for each foreground transition before sending the next one.
Measure from sending the command through tmux to receiving the new
status from Watch. Pool the individual foreground latencies in ms
using nearest ranks. The poll-to-read column uses only a single poll
covering the foreground event before its verified refresh. Other reads
can beat their own poll and still count toward delivery. These tests
exclude desktop IPC and rendering.

## Normal scheduling on Mac

Run A C C A for one terminal, then C A A C for 32.

| Live | Build | Median | p95 | p99 | Max | Over 500 ms / 128 | Matched polls | Poll-to-read p95 |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | A | 283 | 536 | 1006 | 1074 | 7 | 99 | 367 |
| 1 | C | 279 | 481 | 630 | 964 | 5 | 102 | 181 |
| 32 | A | 265 | 596 | 721 | 755 | 15 | 60 | 218 |
| 32 | C | 286 | 535 | 688 | 851 | 10 | 65 | 192 |

In the first single-terminal pair p95 fell from 601 to 515 ms.
In the reverse pair p95 was 406 ms for C and 401 ms for A. That
pair saw 22 and 20 feed restarts and zero publication wait during
the timed interval. It provides little evidence about the timer.
Both mixed pairs improved at p95 (580 to 541 and 599 to 491 ms).
The mixed median and maximum increased. Neither build sustained
a sub-500 ms mixed p95. All runs accepted the final catalog.

CPU is process time divided by active wall time in percent of one
core. This excludes child processes and the hook writers.

| Live | Build | Watch CPU | Index CPU | Wall s | Extra walks | Copied rows | Background cycles | Skipped |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | A | 19.5 | 18.7 | 69.8 | 9 | 81144 | — | — |
| 1 | C | 23.7 | 19.4 | 68.1 | 8 | 67477 | — | — |
| 32 | A | 8.3 | 40.6 | 70.8 | 17 | 120384 | 707 | 0 |
| 32 | C | 11.6 | 36.9 | 70.9 | 17 | 140448 | 705 | 0 |

Watch used more CPU in these pairs. Combined active CPU was similar
in the mixed case. The number of copied rows varied even with the
same number of walks. The worker and Watch share a busy machine.

## Longer settling interval

Repeat one terminal in A C order with 96 actions, a 25 s lead-in,
20 s after the last action and `--count-tmux`. Both catalogs had
already retried publication before the first action (22 and 25 times).

| Build | Median | p95 | Max | Over 500 ms / 96 | Matched polls | Poll-to-read p95 | Watch CPU | Index CPU |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| A | 349 | 806 | 1536 | 15 | 86 | 448 | 26.9 | 13.0 |
| C | 320 | 447 | 1132 | 1 | 85 | 146 | 11.1 | 11.3 |

Watch used 0.32 and 0.35 CPU seconds during the lead-in, then 1.20
seconds each in the final 20 s. The worker used 1.17 and 1.23 seconds
before and 0.92 and 0.93 seconds after. These windows include
settlement. The active CPU difference in this single pair went in
the opposite direction to the short runs.

## Delayed publication control

Reuse the [private worker control](2026-12-28-live-admission.md) on
Mac. Use 2,000 saved sessions, one terminal, four sets of 16 actions
in A C C A order, 2 s before and 8 s after. For this experiment only,
space commands by an additional 800–1050 ms and check the previous
activity and binding stamp against the index before proceeding. Pause
only the foreground fixture's own index child under the private writer
lock and release the lock before the action. An independent timer
resumes that process after 700 ms. The writer and Watch remain live.

| Build | Median | p95 | Max | Over 500 ms / 32 | Matched polls | Poll-to-read median | Poll-to-read p95 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| A | 501 | 665 | 860 | 17 | 32 | 306 | 314 |
| C | 381 | 509 | 895 | 2 | 30 | 145 | 157 |

All four runs verified the final catalog. Watch and index together
used 17.7% and 19.8% of one core. The 895 ms outlier included an
803 ms poll-to-read wait. The recheck can request work early but
does not bypass the dispatcher. The reduction in the median when
publication deliberately lags, together with fewer late deliveries
in the mixed runs, motivates the change.

## Arch cross-check

On Dev 6576 the same 64-action workload gave p95 of 288 ms with one
terminal and 504 ms with 32. Zero and four deliveries respectively
exceeded 500 ms. The mixed run completed 326 background cycles with
no skipped slots. Neither run required an additional walk. Linux
already uses the 100 ms recheck. Its timing policy stays unchanged.

## Unrelated cache replacements

Changing a cache file beside a session can change the root timestamp.
The worker checks the roster outside the writer lock. Before updating
the recorded timestamp it needs a fresh FSEvents marker. With a late
marker the first empty drain used to discard the pinned check. If
delivery completed during the retry, the worker could repeat the
roster check and need another marker. A second incomplete drain or a
persistent coverage mismatch starts a full census (`missing_keys`).

On macOS keep the verified result through that one retry. If the
marker is pending, release the writer gate and wait for an event
until 160 ms from the original marker. The retry retains its 40 ms
drain budget. An event wakes the wait without consuming the event.
Only the drain can establish delivery. A key, loss, control, different
cut or changed stamps cannot use the previous proof to skip work.

Run the production worker alone in a fresh private
`tests/test_listing_index.py` fixture with eight `saved` records.
Use `counted_worker` from `scripts/bench/watch-scale.py` with
`ZERUS_WATCH_PROFILE=1`. After three seconds, atomically replace
`state/unrelated-cache` with a non-binding file in the same directory
12 times at 1.7 s intervals. Leave two more intervals quiet. Read the
worker counters at publication and exclude startup. No session changes
and no Watch clients are involved.

Use A C A C order. The first control ran Dev 6576, the second ran
Dev 6578. The relevant worker and Watch sources are identical in the
two controls. For this section C adds the marker handling to the
earlier timer candidate.

| Run | Cache replacements | Full `missing_keys` censuses | Generations before / after |
| --- | ---: | ---: | ---: |
| A | 12 | 4 | 2 / 6 |
| C | 12 | 2 | 1 / 3 |
| A | 12 | 4 | 1 / 5 |
| C | 12 | 0 | 2 / 2 |

The control produced eight extra generations in 24 replacements,
the candidate two. Startup feed restarts account for the difference
in initial generations. Neither control nor candidate copied rows
by cloning. A zero clone count alone would have missed the problem.

For a larger test use 10,000 individual saved files and wait for a
ready generation with the current root modification timestamp before
each replacement. Sample every 75 ms. Allow a further 800 ms between
recovering the timestamp and the next replacement. Verify all 10,000
snapshots in the final generation. On Arch Dev 6578 eight replacements
kept generation 1 and revision 10,000 throughout. Detecting the
updated directory stamp took 241–662 ms.

On Mac the first eight-replacement pair overlapped startup. The
worker advanced generations even during the 2.2 s warmup. The control
copied another 20,000 rows during measurement, the candidate zero,
and neither had a `missing_keys` census. Exclude this pair from the
settled comparison.

Repeat in C A order with 16 replacements, a further 1.2 s after each
observed timestamp and a six-second interval with the same generation
and revision before the first replacement. Sample worker CPU from
before creating the temporary file to 300 ms after seeing the updated
timestamp. Exclude the remaining 900 ms of each pause.

| Build | Median ms | Max ms | Worker CPU s | Extra censuses | Revision increase |
| --- | ---: | ---: | ---: | ---: | ---: |
| Dev 6578 | 342 | 1768 | 6.03 | 1 | 10000 |
| Candidate | 339 | 509 | 4.09 | 0 | 0 |

All final counts matched. The one full census in the control cost
1.47 CPU seconds in its measurement window. This is a small sample
of a rare event. Ordinary directory checks still visit the roster.
The time to see the new directory stamp includes polling and worker
scheduling and does not measure a user-visible pause.

One periodic trigger is the desktop service heartbeat. Its atomic
replacement of `desktop-presence.json` changes the same root stamp.
The [presence writer and listing reader](../../src/presence.rs) use this
location. An unrelated filename by itself cannot establish that the
roster is unchanged. The worker must still check for concurrent
binding changes.
