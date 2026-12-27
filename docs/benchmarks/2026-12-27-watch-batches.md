# Watch bursts above twenty live rows, 2026-12-27

## What changed

Dev 6432 used the same limit for a tmux command, an immediate refresh
and an independent read during index publication. Crossing 20 rows
could launch one tmux client per row, add 150 ms of debounce and turn a
short publication race into a walk of every saved row.

1. Read plain screens in groups of up to 20 rows, starting each group
   on demand. A group can renew its own remaining screens once. The
   100 ms lifetime, 4 MiB output limit, pane checks and individual
   fallback still apply. The snapshot and process sample span all groups.
2. On a delivered, indexed stream, up to 128 named changes can use
   the current pulse if every name resolves uniquely into the live set.
   These batches keep the cost floor of four times the previous work.
   They cannot use the one-off early recovery after an expensive read.
3. When index publication lags known journal activity, a settled roster
   of 21–128 live rows can be read independently while Watch retries the
   original interval for at most five seconds. This also covers indexed
   catalogs with separately checked saved rows. A new membership change
   may take longer to appear during that window. The independent probes
   continue. No provisional read certifies a revision or resolves a journal
   name. Neither stamp mismatches nor unresolved journal lookups get
   extra time. Retention gaps still require a walk.
4. A separate display read can now cover the same verified live set
   during a replacement or after a revision gap. The existing worker
   limit is one. The complete sample must verify. Any exposed runs
   that disagree with the replacement need a fresh confirmation.

Output pressure, pending deliveries and resync exclude the larger fast
path. Catalogs with untracked terminals and one-off early recovery still
use the smaller limit of 20. The tables below separate the first three
changes (Publication) from the final change (Overlap).

## Method

Use release binaries with a private existing `TMUX_TMPDIR` and the
candidate's fixture. The command runs real tmux on its own socket,
synthetic hook processes and a separate index worker. It alternates
simultaneous Working and Ready groups with jitter. Each group waits for
all expected rows. The fixture checks identities, hook exits, journal
events, activity, late deltas and final index state.

```sh
python3 -B scripts/bench/live-status.py --watch-only --hgs "$bin" \
  --live "$live" --events 16 --saved 10000 --canonical-saved 5 \
  --idle-before 2 --stages --journal --history-events 50000 \
  --tool-events --tool-exits --hook-locks --count-clones \
  --trace-publishers --jitter --count-tmux
```

Working and Ready are medians from dispatch to delivery by Watch in ms.
Group p95 covers both kinds of transition. After exit measures the median
from the last Stop exit to Ready. CPU is process time in seconds during
the active window, with hook and tmux processes excluded. Walks counts
additional full listings since the initial snapshot. The optional shim
counts grouped and individual screen commands issued by Watch after
startup, including retries, probes and replacements. It records one byte
per invocation and no arguments or terminal contents.

## Isolating the work

On Arch with 10,000 saved rows, 16 groups of 21 changes launched 336
individual screen commands on Dev 6432 (`1a0c4b01b`). Grouping alone
reduced this to 16 grouped and 16 individual commands. Median read to
apply fell from 96.6 to 35.0 ms. Median poll to read stayed at 150 ms.
With 32 changes the counts went from 512 individual commands to 32
grouped commands. The stage timings use matched refreshes only.

An intermediate Arch trial with grouping and faster scheduling hit a
24.4 s group p95 at 21 rows. CPU pressure reached 62% over ten seconds
and cumulative walk queue time reached 51 s. That run does not isolate a
code change. The small samples below measure Watch on shared machines.
They cannot establish frame latency or a production tail guarantee.

## macOS, 10,000 saved rows

Control uses Dev 6432. Screens adds grouping. Pulse also removes the
redundant debounce. Publication adds the bounded wait and independent read
during publication. Each row represents 16 groups in trial order.

| Build | Live | Working | Ready | Group p95 | After exit | Watch CPU | Worker CPU | Walks | Grouped / single |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Control | 20 | 498.6 | 873.1 | 1142.4 | 151.2 | 1.81 | 0.79 | 0 | 28 / 0 |
| Control | 21 | 1085.1 | 1406.7 | 9178.8 | 670.2 | 8.51 | 3.25 | 3 | 0 / 336 |
| Control | 32 | 1457.5 | 3961.6 | 8423.2 | 2750.7 | 17.53 | 2.76 | 7 | 0 / 512 |
| Screens | 32 | 1162.1 | 4822 | 8469 | 3671.5 | 17.6 | 3.84 | 7 | 18 / 224 |
| Screens | 21 | 933.1 | 1283.6 | 5561.1 | 513.5 | 6.45 | 1.37 | 2 | 14 / 56 |
| Screens | 20 | 469 | 746.4 | 907.1 | 45.6 | 1.89 | 0.61 | 0 | 25 / 0 |
| Pulse | 20 | 536.6 | 745.8 | 1136.5 | 45.5 | 1.43 | 0.64 | 0 | 27 / 0 |
| Pulse | 21 | 785.3 | 1162 | 7554.1 | 429.9 | 10.97 | 3 | 5 | 12 / 96 |
| Pulse | 32 | 1064.6 | 4582.8 | 8245.3 | 3401.6 | 14.92 | 2.49 | 6 | 20 / 192 |
| Publication | 32 | 661.7 | 1211.8 | 5400.5 | 65.9 | 3.77 | 4.54 | 2 | 52 / 32 |
| Publication | 21 | 528.9 | 813.2 | 1112.5 | 54.5 | 1.33 | 0.76 | 0 | 26 / 26 |
| Publication | 20 | 450.6 | 766.9 | 1245.2 | 46.3 | 1.67 | 0.67 | 0 | 26 / 0 |
| Publication | 21 | 524.5 | 872.1 | 984.8 | 146.4 | 1.3 | 0.77 | 0 | 26 / 26 |
| Publication | 32 | 679.1 | 1370.3 | 1746.6 | 63.9 | 1.83 | 3.69 | 1 | 54 / 0 |

At 21 changes the two Publication trials took 813 and 872 ms to Ready,
close to the 767 ms at 20. Both avoided the extra walks. With 32 changes
the median fell from 3,962 to 1,212 and 1,370 ms. The median time after
the last Stop exit fell from 2,751 to 66 and 64 ms. The concurrent
[hook writers](2026-12-27-hook-panes.md) still took about 1.15 s to
finish. Both 32-row Publication trials scheduled a walk for a revision
gap. The first saw two index censuses and a group lasting 5.4 s. The
second copied 50,160 rows across five generations. Watch CPU fell but
worker CPU rose. These tails warrant separate work on index publication.

## Arch, 50,000 saved rows

Change the command to `--events 20 --saved 50000 --idle-after 3`.
The control is Dev 6434 (`16d090cba`) with the same Watch as Dev 6432.
The candidates are based on Dev 6432. The intervening change is in content
search. The fixture runs no content search. Trials ran in the order shown.

| Build | Live | Working | Ready | Group p95 | After exit | Watch CPU | Worker CPU | Walks | Grouped / single |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Publication | 21 | 275.6 | 303.5 | 1332.1 | 118.1 | 18.88 | 0.93 | 1 | 24 / 40 |
| Control | 21 | 429.9 | 536.9 | 613.2 | 341.6 | 2.8 | 0.44 | 0 | 0 / 420 |
| Control | 32 | 531.4 | 752.7 | 962.4 | 414.9 | 3.46 | 0.77 | 0 | 0 / 640 |
| Publication | 32 | 298.9 | 383.6 | 457.2 | 127.7 | 2.14 | 0.55 | 0 | 44 / 0 |
| Control | 20 | 164.3 | 306.7 | 434.5 | 149 | 1.68 | 0.34 | 0 | 24 / 0 |
| Publication | 20 | 216.5 | 280.9 | 386.4 | 121 | 1.38 | 0.34 | 0 | 24 / 0 |
| Publication | 32 | 306 | 426.9 | 533.8 | 160 | 2.08 | 0.57 | 0 | 43 / 0 |
| Control | 32 | 505.2 | 606.5 | 655.7 | 338.7 | 2.44 | 0.57 | 0 | 0 / 640 |
| Control | 21 | 415.5 | 495.3 | 624.4 | 333.3 | 1.73 | 0.39 | 0 | 0 / 420 |
| Publication | 21 | 215.8 | 277.3 | 372.1 | 114 | 1.38 | 0.33 | 0 | 24 / 21 |
| Overlap | 21 | 241.6 | 303 | 430.1 | 131.7 | 1.45 | 0.39 | 0 | 22 / 20 |
| Overlap | 32 | 325 | 447.8 | 588.9 | 168.7 | 2.34 | 0.62 | 0 | 43 / 1 |
| Overlap | 21 | 212.6 | 288.3 | 376.4 | 112.6 | 1.33 | 0.36 | 0 | 22 / 20 |

At 32 rows, each control issued 640 individual tmux screen commands.
Grouping reduced this to 44 and 43 grouped commands in the first two
paired runs. Ready medians fell from 753 and 607 ms to 384 and 427 ms.
After the final Stop exit, the two runs took 128 and 160 ms, down from
415 and 339 ms.

The first 21-row Publication run remains a warning. A refresh failed
closed with `row_refresh_unavailable` and the walk spent 13.94 s working.
The slowest Working group took 15.44 s. A p95 over 20 groups misses that
maximum. The counter combines several possible refusals, so attributing
this sample to a specific identity check, timeout or CPU pressure is
not justified. None of the ten initial runs started another walk in the
quiet interval.

The final three Overlap trials needed no additional walks either during
the burst or in the quiet interval. At 21 rows, Ready medians were 303
and 288 ms. At 32 rows the median was 448 ms and the slowest group took
911 ms. These ordinary bursts did not exercise the earlier refusal again.

## A delayed publisher on Arch

Use the 10,000-row command with `--events 8 --hold-publisher-ms 1000
--verbose`. This holds the publisher during the third group. Compare the
Publication build with an intermediate build that could already read the live
rows, but gave checked saved catalogs on Linux just 750 ms to publish.
Both builds are based on `1a0c4b01b`.

| Build | Live | Selected row in delayed group (ms) | Slowest group (ms) | Extra walks |
| --- | ---: | ---: | ---: | ---: |
| Publication | 21 | 1057 | 1057 | 0 |
| Intermediate | 21 | 1080 | 2169 | 1 |
| Intermediate | 32 | 1196 | 1196 | 0 |
| Publication | 32 | 1202 | 1202 | 0 |
| Publication | 21 | 1062 | 1062 | 0 |
| Intermediate | 21 | 1059 | 3862 | 1 |

The first visible change alone missed the cost. In both 21-row pairs
the intermediate build scheduled a replacement for `revision_unready`
and a later group stalled. The 32-row pair saw no extra walks with
either build. All six trials copied a generation. Waiting for publication
does not remove that work.

## Recovery with a forced revision gap

Run the 10,000-row command on Arch with `--saved 30000 --events 6
--start-during-walk --revision-gap --idle-after 12 --verbose`. The
fixture changes a global input, waits for a dispatch and sends the first
group during the walk. It raises the retention floor when the first
group publishes. Waiting for the first delivered delta to start this
operation missed the gap at 21 rows. An independent thread now waits
for that publication. The check requires a gap observation, correct
late rows and an accepted replacement after settling.

Before Overlap, the first 21-row group waited 19,455 ms. The two
walks accounted for 7,745 ms of work and 11,639 ms in the queue. With
two live rows the first group took 94 ms. The replacement remained
mandatory in both cases.

| Build | Live | First group (ms) | Slowest group (ms) | Groups delivered during a walk | Walks during / after |
| --- | ---: | ---: | ---: | ---: | ---: |
| Publication | 21 | 19455.2 | 19455.2 | 0 | 2 / 0 |
| Publication | 2 | 93.9 | 374.5 | 2 | 2 / 1 |
| Overlap | 21 | 116.3 | 436.7 | 2 | 2 / 1 |
| Overlap | 32 | 182.9 | 464 | 3 | 2 / 0 |
| Overlap | 2 | 117.7 | 374 | 3 | 2 / 1 |
| Overlap | 21 | 105 | 426.1 | 2 | 2 / 1 |

Both final 21-row runs delivered the first group in under 120 ms.
All six trials observed the gap and accepted a replacement without
a stale delta. Some walks moved into the quiet interval. The benefit
is earlier display of verified live rows while recovery continues.
The largest measured burst is 32 rows. Unit tests cover admission and
rejection at the 128-row boundary.
