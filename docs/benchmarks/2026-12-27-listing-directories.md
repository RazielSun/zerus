# Directory checks during listing updates, 2026-12-27

## What occupies a publication attempt

Two private macOS runs instrumented `try_point` on `0a04e1b0a` with elapsed
times around each stage. Each run used 24 alternating groups of 20 live
sessions, 10,000 saved sessions and the live fixture below. The table
includes the 47 attempts with all 20 keys, no retained certificate on
entry and a completed call to `point_delivery`. A group may take several
attempts. Early exits and smaller batches are outside this sample.

| Work inside one attempt | Median ms | p95 ms |
| --- | ---: | ---: |
| Start through reading and classifying the keys | 3.26 | 5.76 |
| Of which, observing the bindings | 0.81 | 1.12 |
| Of which, classifying the changes | 0.70 | 1.04 |
| Start through staging the SQL changes | 6.58 | 10.92 |
| Certificate stage alone | 9.80 | 13.19 |
| Marker and drain alone | 7.58 | 12.97 |
| Start through return | 27.60 | 34.14 |

Of these attempts, 33 published. Five saw another event, six saw a
directory change and three lacked a delivery barrier. Five calls ran
longer than 32 ms. The budget is cooperative and includes work outside
the timed call. The worker must still revalidate a delivery and may
finish after the deadline. The two runs copied 20,040 and 40,080 rows.
Keep this instrumented sample separate from the release comparison.

## Reopening a pinned directory

An isolated native macOS probe reopened the same directory, compared
device and inode using two calls to `fstat` and closed the new descriptor.
The component walk opened the root and used `openat` with `O_NOFOLLOW`
for each component. The kernel walk used `open` with `O_NOFOLLOW_ANY`.
Both required a directory. Each figure is the range of four means of
3,000 warm repetitions, interleaved in opposite orders.

| Components | Component walk µs | Kernel walk µs |
| ---: | ---: | ---: |
| 4 | 33.9–40.0 | 10.7–10.8 |
| 9 | 84.5–88.9 | 11.3–11.9 |

The index now uses the listing reader's kernel walk when opening and
verifying the store, collecting directory stamps, checking certificates
and sending the macOS marker. The fallback still walks each component.
The change keeps file stamps, the second identity check, the durable
certificate write, the post-stage marker and the existing retry limits.
The Unix regression redirects an ancestor of the certified store back
to the original directory through a symlink and requires rejection.

## Directory opens on Arch Linux

The control was Dev 6393. The candidate used the same source with the
directory changes. Run `scripts/bench/point-burst.py` with `--saved 300
--keys 1 --numbers 0 --bursts 10`. Wrap only the private metadata worker
in `strace -qq -f --seccomp-bpf -ttt -e trace=openat,openat2,fsync,fdatasync`.
Count calls with `O_DIRECTORY` from the first complete cut through the
last verified publication. Exclude fixture startup and shutdown.

| Build | openat | openat2 | Total directory opens | fsync |
| --- | ---: | ---: | ---: | ---: |
| Control | 4,790 | 60 | 4,850 | 78 |
| Candidate | 1,432 | 797 | 2,229 | 78 |
| Candidate | 1,460 | 802 | 2,262 | 78 |
| Control | 4,791 | 60 | 4,851 | 78 |

Across both trials per build the worker made 53.7% fewer directory
opens. All four runs published the expected prompts and exact stamps
without copying a generation or restarting discovery. Tracing affects
timing, so only use these runs to count calls.

## Untraced saved sessions

```sh
python3 -B scripts/bench/point-burst.py --hgs "$binary" \
  --saved 50000 --keys 24 --numbers 0 --bursts 20
```

Each burst replaces all selected files, then waits for the worker's cut
and checks the actual prompts and versions in the certified snapshot.
The table gives the two trial medians per build in milliseconds. Use
16 bursts for 10,000 rows on Linux. For 50,000 rows the single-key trials
ran control first and last. The 24-key trials ran candidate first and last.

| System | Saved | Keys | Control medians | Candidate medians | Rows copied across all trials |
| --- | ---: | ---: | --- | --- | ---: |
| Arch | 10,000 | 24 | 86.90, 87.50 | 85.55, 80.80 | 0 |
| Arch | 50,000 | 1 | 79.35, 74.35 | 74.05, 74.00 | 0 |
| Arch | 50,000 | 24 | 82.30, 78.50 | 80.45, 79.95 | 0 |
| macOS | 10,000 | 24 | 224.70, 217.05 | 239.05, 207.50 | 10,000 |

At 50,000 rows both Linux builds completed all 80 bursts per build
without copying a generation or repeating discovery. The 24-key results
overlap. These measurements start after the initial catalog is ready.

The macOS trials used 10 bursts each. The first candidate trial recorded
four feed restarts, one missing key recovery and one copy after an
incomplete drain. Its first three bursts took 826, 1,746 and 2,628 ms.
The other three trials completed without copies or rediscovery, with
maxima of 246, 252 and 263 ms. The earlier instrumented control also saw
four feed restarts and reached 3,573 ms in a separate eight-burst trial.
Both slow trials immediately followed live fixtures. The counts alone
cannot identify the event that caused each restart.

## Live fixture

```sh
python3 -B scripts/bench/live-status.py --watch-only --hgs "$binary" \
  --live 20 --events 20 --saved 10000 --canonical-saved 5 --idle-before 2 \
  --stages --journal --history-events 50000 --tool-events --tool-exits \
  --hook-locks --count-clones --trace-publishers --jitter
```

Each row is a separate release run in execution order. Watch time starts
at the beginning of a group and includes the writers. Ready measures
from the last journal entry of a Ready group. Both end at Watch delivery.
CPU covers the background index worker during the active phase. The Arch
machine also ran builds with varying CPU pressure.

| Run | Build | Watch median ms | Watch p95 ms | Ready p95 ms | Extra walks | Copied rows | Worker CPU s |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Arch 1 | Control | 673.5 | 1249.6 | 502.1 | 3 | 0 | 1.22 |
| Arch 1 | Candidate | 759.1 | 1405.7 | 539.8 | 5 | 0 | 1.37 |
| Arch 1 | Candidate | 922.1 | 2219 | 1006.3 | 4 | 0 | 1.88 |
| Arch 1 | Control | 560.2 | 1262 | 539.2 | 4 | 0 | 1.37 |
| Arch 2 | Candidate | 578.9 | 783.3 | 367.7 | 0 | 0 | 0.79 |
| Arch 2 | Control | 481.5 | 726.8 | 371.2 | 0 | 0 | 0.73 |
| Arch 2 | Control | 865.1 | 1806 | 1128.4 | 5 | 10,020 | 2.18 |
| Arch 2 | Candidate | 587.6 | 920 | 377.5 | 0 | 0 | 0.94 |
| macOS | Control | 698.1 | 1398.3 | 404.2 | 2 | 0 | 3.01 |
| macOS | Candidate | 809.8 | 1421.8 | 390.4 | 2 | 40,080 | 5.01 |
| macOS | Candidate | 683 | 1311.3 | 279.1 | 5 | 10,020 | 4.56 |
| macOS | Control | 712 | 1405.1 | 411.9 | 4 | 30,060 | 5.1 |

The candidate had slower Watch p95 in the first Arch series. Reversing
the order produced mixed results. The slowest candidate spent 6.06 s
waiting for the state lock across refreshes and copied no rows. On macOS
the candidate copied five generations versus three on the control.
All observed status groups reached Watch. These small samples establish
neither a consistent latency improvement nor a reduction in copies.
They exclude desktop rendering.

Keep the cheaper reopen for the measured reduction in directory work.
Before changing the publication budget or retry policy, distinguish
native loss, queue overflow and namespace invalidation in the restart
counts. Compare a fresh fixture with one started immediately after the
previous fixture removes its files.
