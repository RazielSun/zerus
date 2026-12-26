# Linux Watch refresh queue, 2026-12-27

## Time spent behind a writer

[Earlier measurements](2026-12-26-mac-marker.md#live-updates-on-arch)
found Watch delays even when the index worker copied zero rows.
Overlapping hook and refresh times could not establish how long Watch
actually waited. Linux always reported zero for the state lock.

A successful refresh now uses the [same accounting as macOS](2026-12-20-mac-frames.md#why-waiting-for-a-writer-changes-the-next-refresh).
Only a contended acquisition of the normal state lock is timed. The
lock still protects the pane snapshot and binding reads. An uncontended
read, a failed refresh or a rejected set of rows gets no discount.

For example, consider 400 ms waiting for a writer followed by 100 ms of
work. The previous ordinary deadline was 2,000 ms from the start. A
small eligible live batch can now start at 800 ms and a regular one at
900 ms. The existing one-off recovery after slow work still applies.
Opening the lock, recovery, terminal reads and row derivation all count
towards the four-times-cost rule. The journal checks, probe frequency
and listing deadlines are unchanged.

## Controlled writer

Run from the repository root with a release binary and a private
`TMUX_TMPDIR`. Each trial starts an isolated worker and a new catalog.

```sh
python3 -B scripts/bench/live-status.py --watch-only --hgs "$bin" \
  --live 2 --events 16 --saved 10000 --canonical-saved 5 --idle-before 2 \
  --stages --journal --history-events 50000 --tool-events --tool-exits \
  --hook-locks --count-clones --trace-publishers --verbose --hold-state-ms 620
```

The driver waits for the tool start events in the fixture journal before
taking the state lock. It releases that lock on a timer, independently
of Watch, before dispatching completion. Every group waits for the
expected activity on every live row. The original tool membership,
journal, exit, late delta and index checks still run. The timer controls
the writer hold. Its overlap with the actual read varies.

These Linux release runs compare Dev 6376 and a candidate built from
the same base, `de6f4d487`. Times are in milliseconds. Ready measures
the **next** group, from completion dispatch through the last Ready
delta. Queued and blocked are sums over all refreshes. The old binary
does not measure blocked time. The `refresh_work` counter includes it.

| Build | Working p50 | Ready p50 | Ready max | Queued | Blocked | Reads | Extra walks | Watch CPU s |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Control | 679.5 | 1487 | 1603.4 | 9365.9 | unknown | 17 | 0 | 0.77 |
| Candidate | 689.4 | 275.1 | 369.5 | 498.3 | 3566.9 | 17 | 0 | 0.55 |
| Candidate | 694.6 | 271.4 | 407.2 | 919.8 | 3204.2 | 17 | 0 | 0.53 |
| Control | 667.4 | 1439.5 | 1556.8 | 9156.6 | unknown | 17 | 0 | 0.42 |

All four runs had 17 row refreshes and zero index copies. Across the two
runs per build, accumulated queue time fell from 18.52 to 1.42 seconds.
The writer itself still delays the first group. These synthetic
contention timings exclude rendering and cannot predict production percentiles.


## Concurrent hooks

The candidate so far changes only Linux lock timing. The runs in this
section also precede the change to tmux reads.

For these runs remove `--hold-state-ms 620` from the command above.
Use `--live 20 --jitter`. Time the full group through the last Watch
update, including real hook processes. Every group waits for the
previous one. Catalog setup and the optional quiet interval are outside
these times. The control and candidate ran on a shared Arch machine.
The series overlapped with builds and other tests. CPU affinity fixes
placement and the number of deliberate competitors. It cannot remove
other users of the same cores. Each block below follows run order.

- **Walk** uses `--events 22 --start-during-walk --idle-after 12`.
  Launch only the Watch command through `taskset -c "$cpu"` with one
  CPU competitor on the same logical CPU. Hooks and the index worker
  run without a pin. The fixture invalidates favorites and waits for
  the resulting full walk to start before dispatching the first group.
- **Shared** uses `--events 24` with the whole driver, hooks, worker
  and Watch pinned to another single logical CPU with one competitor.
  Each competitor is one instance of `yes` with output discarded.
- **Unpinned** uses `--events 40` without affinity or a deliberate
  competitor. Host load still varies.

| Load | Build | Median ms | p95 ms | Queued s | Blocked s | Reads | Extra walks | Copied rows | Watch CPU s |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Walk | Control | 934.8 | 2861.4 | 10.85 | unknown | 26 | 6 | 0 | 4.64 |
| Walk | Candidate | 784.3 | 1438.9 | 4.98 | 2.89 | 25 | 5 | 0 | 3.19 |
| Walk | Candidate | 1057.2 | 1951.4 | 6.08 | 4.76 | 29 | 7 | 0 | 4.97 |
| Walk | Control | 1591.3 | 3344.9 | 15.58 | unknown | 26 | 8 | 0 | 5.63 |
| Shared | Candidate | 2391.2 | 5054.1 | 20.41 | 7.24 | 36 | 5 | 0 | 7.77 |
| Shared | Control | 2541.8 | 7864.5 | 38.11 | unknown | 30 | 5 | 10,020 | 10.47 |
| Shared | Control | 3339.5 | 10919.1 | 38.87 | unknown | 25 | 7 | 30,060 | 11.34 |
| Shared | Candidate | 2506.6 | 5466.8 | 22.50 | 8.05 | 32 | 8 | 20,040 | 7.57 |
| Unpinned | Control | 692.6 | 2433.9 | 15.53 | unknown | 40 | 8 | 0 | 12.35 |
| Unpinned | Candidate | 950.7 | 4064.3 | 13.65 | 7.66 | 54 | 10 | 10,020 | 10.35 |
| Unpinned | Candidate | 686 | 1462.2 | 8.41 | 8.13 | 51 | 11 | 0 | 8.38 |
| Unpinned | Control | 813.7 | 2362.7 | 15.16 | unknown | 47 | 10 | 0 | 11.95 |

All four Walk runs delivered the expected transitions and accepted a
replacement by the end of the quiet interval. Shared cut aggregate queue
time from 77 to 43 seconds across the two trials per build. It also
increased refreshes from 55 to 68. Copy counts varied independently.
Unpinned had mixed results, including the slowest p95 on the candidate.

In a harsher Walk trial with two competitors, a 20-second quiet interval
allowed both builds to accept a replacement. The candidate's p95 was
4,150 ms against 2,628 ms for the control, with 22 versus 17 reads.
Earlier control trials with 3 and 12 seconds of quiet reached all
transitions but failed the replacement check. A shorter queue after a
writer does not guarantee timely full walks on a saturated CPU.

## Expired terminal screens

A separate instrumented Shared trial recorded counts and elapsed times
inside Watch. All 34 batches of 20 screens arrived within 100 ms. Only
353 of 680 screens were still fresh when their row needed them. The
other 327 required individual reads after earlier rows took too long.

Watch can now issue one more grouped request for the remaining eligible
panes. A refresh drops every expired screen before issuing the request.
The second batch gets its own 100 ms from the start of capture. An
initial timeout, invalid response, single remaining pane or second expiry
keeps the existing individual fallback.

We repeated Shared with 16 groups and counted commands in the private
fixture's tmux wrapper. Only the Watch process tree received the counting
flag. Count a leading `capture-pane` as a single call, and a leading
`display-message` containing a subsequent `capture-pane` as a group.
This covers startup and background checks too. No screen data is logged.
Both builds include Linux lock timing. Only **Both** renews expired groups.

| Build | Median ms | p95 ms | Row refreshes | Group calls | Single calls | Watch CPU s |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Lock only | 1273.8 | 3736.6 | 22 | 23 | 167 | 3.54 |
| Both | 950.1 | 2454.2 | 21 | 24 | 21 | 1.71 |
| Both | 1467.1 | 10768.7 | 24 | 40 | 27 | 4.09 |
| Lock only | 1812.2 | 4804.6 | 22 | 23 | 146 | 3.83 |

Across two trials per build, single calls fell from 313 to 48 and group
calls rose from 46 to 64. Total capture calls fell from 359 to 112.
Row refreshes were similar at 44 and 45. No index rows were copied.

This reduces subprocess work. The slowest group still took 10.77 seconds
with both changes. Its last journal event preceded delivery by 8.95
seconds. An additional Shared series of 18 groups each had medians of
2,314 and 2,704 ms with lock timing alone, 1,432 and 1,416 ms with
both changes. Both builds had a run with 30,060 copied index rows and a
group over 15 seconds. At 16 or 18 groups the nearest-rank p95 is the
maximum. Neither series establishes an improvement in the tail.

## Full candidate against Dev 6376

Here the candidate includes both changes. Unpinned used 32 groups.
Walk used 22 and a 24-second quiet interval after one initial candidate
run delivered all transitions but failed the 12-second replacement check.
The trials shared the machine with other benchmarks and builds.

| Load | Build | Median ms | p95 ms | Queued s | Blocked s | Reads | Extra walks | Copied rows | Watch CPU s |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Unpinned | Control | 615.8 | 1467.6 | 5.29 | unknown | 40 | 0 | 0 | 3.22 |
| Unpinned | Candidate | 621 | 1405.9 | 3.09 | 1.96 | 40 | 5 | 0 | 4.95 |
| Unpinned | Candidate | 769.6 | 2039.8 | 5.85 | 3.96 | 41 | 4 | 0 | 5.45 |
| Unpinned | Control | 466.9 | 711.4 | 1.05 | unknown | 40 | 0 | 0 | 2.18 |
| Walk | Candidate | 1134.8 | 4093.1 | 13.12 | 1.36 | 21 | 5 | 0 | 2.89 |
| Walk | Control | 3074.3 | 7100.6 | 19.76 | unknown | 22 | 10 | 0 | 4.68 |
| Walk | Control | 499.1 | 1403.8 | 6.11 | unknown | 21 | 5 | 0 | 2.30 |
| Walk | Candidate | 605.8 | 1899.1 | 4.41 | 2.07 | 25 | 7 | 0 | 3.02 |

All four longer Walk trials ended with an accepted replacement. Neither
the races with a full walk nor unpinned throughput show a consistent win.
Two smaller unpinned checks used 18 groups each. At one live session
p95 was 327 ms on the control and 287 ms on the candidate. At two it
was 280 and 295 ms. Neither check copied rows or triggered another walk.

Keep the bounded changes for measured writer contention and fewer tmux
processes. Before changing the global throttle, trace the time from the
last journal event through publication retries, full walk admission and
delivery for each affected key. Aggregate queue times can overlap.
The tests above measure Watch output and exclude desktop rendering.
