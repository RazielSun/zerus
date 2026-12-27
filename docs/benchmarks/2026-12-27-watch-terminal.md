# Watch terminal reads and the visible status badge, 2026-12-27

A live row check needs the attached clients and the session roster. One tmux
client can run both commands in order. Keep the existing formats and decoders.
A fresh, line-delimited marker separates the outputs and terminates the reply.
A failed command or missing, truncated or ambiguous framing retries the two
original reads. Zero attached clients is valid. There is no cached roster or
new assumption of atomicity. Pane and binding verification stays under the
state lock.

Limit this change to requested live rows. Routine structure and idle probes
keep their existing path so a stopped server does not cost another failed
process on each probe. Keep the existing polling, publication retry and
completion rules.

## What one fewer process buys

Private tmux socket, one attached pseudo-terminal, otherwise idle sessions.
After 500 ms to settle each roster, alternate the order of the two implementations
over 40 pairs per size and host. Compare both byte strings for every pair
using the production formats, without the counting wrapper. All 240 settled
pairs matched. A preliminary Linux comparison during session creation saw
different output and was discarded. This experiment covers a fixed roster.

Median milliseconds per pair of lists. CPU is user plus system time of the
client processes from RUSAGE_CHILDREN. It excludes the tmux server and Watch.

| Host | Sessions | Two clients | One client | Two clients CPU | One client CPU |
| --- | ---: | ---: | ---: | ---: | ---: |
| Mac | 1 | 15.02 | 7.62 | 10.67 | 5.35 |
| Mac | 8 | 15.54 | 8.05 | 10.80 | 5.45 |
| Mac | 32 | 16.22 | 8.84 | 10.76 | 5.48 |
| Arch | 1 | 4.54 | 2.29 | 3.60 | 1.75 |
| Arch | 8 | 4.44 | 2.51 | 3.39 | 1.73 |
| Arch | 32 | 6.27 | 4.10 | 3.77 | 1.95 |

## Watch and desktop service

Use `scripts/bench/live-status.py` with isolated release binaries, a synthetic
catalog, one changing row and these shared flags.

```sh
--canonical-saved 5 --stages --journal --history-events 50000 \
  --tool-events --tool-exits --hook-locks --jitter --verbose
```

A is Dev 6448. B is a prototype on that revision which also grouped the
periodic probes. The shipped scope is narrower. Individual Mac runs in
execution order, with `--watch-only --idle-before 2 --idle-after 3
--count-clones --count-tmux`. The client count includes all Watch tmux
invocations, including unrelated probes. Counting adds wrapper overhead.
Read is the median focused read time. Watch measures from event start to
Watch observation in ms. None of these runs required another full walk.

| Build | Live | Saved | Events | Clients | Read | Watch p50 | Watch p95 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| A | 1 | 7 | 36 | 206 | 70.6 | 315.9 | 451.5 |
| B | 1 | 7 | 36 | 160 | 58.6 | 323.4 | 463.7 |
| B | 1 | 7 | 36 | 156 | 58.9 | 324.3 | 419.9 |
| A | 1 | 7 | 36 | 201 | 66.5 | 313.3 | 443.9 |
| B | 1 | 10000 | 24 | 108 | 43.5 | 320.5 | 403.2 |
| A | 1 | 10000 | 24 | 132 | 65.2 | 352.7 | 428.7 |
| A | 8 | 10000 | 24 | 137 | 68.0 | 523.3 | 647.2 |
| B | 8 | 10000 | 24 | 117 | 53.0 | 513.7 | 634.5 |

Without the counting wrapper, four independent Mac desktop service runs
with one live and seven saved sessions (32 events each, A B B A) reached the
catalog in 308, 320, 299 and 291 ms at p50. The small runs show a consistent
saving inside the read and mixed results for overall latency. Whole-process
CPU also varied. Some trials overlapped other isolated benchmarks or builds.

## Visible badge

Use the same shared flags plus `--gui <private-client> --select --live 1`.
Dev 6450 supplies the GUI and control CLI for these comparisons. The CLI
sources and benchmark did not change between 6448 and 6450. Mac uses the
prototype above in a separate signed test bundle. Arch uses the final
live-row scope under Xvfb. Linux GUI fixtures isolate both the instance
guard and the legacy socket from the installed application.

All times are milliseconds. Watch and visible are measured from the start
of each change. Visible requires the selected badge to match in the viewport
and pass a hit test on two successive animation callbacks. It does not
measure physical display presentation. Apply is the median batch application
time. Stage medians do not add.

| Host | Version | Saved | Events | Watch p50 | Apply | Visible p50 | Visible p95 |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Mac | Prototype | 7 | 24 | 372.5 | 2 | 410.3 | 583.4 |
| Mac | Control | 7 | 24 | 410.8 | 2 | 451.8 | 590.4 |
| Mac | Control | 7 | 24 | 420.9 | 2 | 455.6 | 674.9 |
| Mac | Control | 10000 | 18 | 429.0 | 3 | 467.0 | 1273.2 |
| Mac | Prototype | 10000 | 18 | 386.1 | 2 | 417.5 | 603.2 |
| Arch | Control | 7 | 24 | 182.2 | 4 | 243.1 | 358.1 |
| Arch | Live rows | 7 | 24 | 175.7 | 4 | 237.6 | 332.5 |
| Arch | Live rows | 7 | 24 | 177.3 | 4 | 244.1 | 372.8 |
| Arch | Control | 7 | 24 | 178.7 | 4 | 237.5 | 364.9 |

Two further small Mac prototype runs and an earlier 6448 control attempt
timed out on the first transition to Working. The badge element existed
and the document was visible. The old diagnostic cannot distinguish the
remaining visibility and selection conditions. These incomplete runs have
no latency result. All completed GUI runs observed every requested change.

With 18 events p95 is the maximum. In the 1273.2 ms control sample, the
hook ended at 104.1 ms, the index was observed 223.4 ms later, Watch took
another 905.7 ms and the visible badge followed 40 ms after Watch. The
index observation is sampled. This interval alone cannot identify the cause.
Reproduce long index-to-Watch waits under matched load before changing
pacing. These samples support reducing client launches, without a claim
of a consistent frame or tail improvement.
