# Codex child tool progress, 2026-12-26

The [previous Linux change](2026-12-26-listing-events.md) removed
unnecessary retries on unrelated files. A separate source of
`unsupported_change` copies is a running Codex child. With a working
child, each hook used to invalidate the whole generation even when the
same child was just starting or finishing a tool.

## What can publish in place

Both versions must pass the existing live parent checks, including the
launch pin, and require canonical display reads. The comparison covers
the complete bounded roster and private identity fields. Finished children
must match exactly. Every working child needs an announced, local Codex
tool hook with matching event and update timestamps. The event has exactly
three fields, a hook source, a PreToolUse or PostToolUse kind and the time.
Starting a tool requires a name and ending it requires an empty name.

The worker charges the full input before computing a private digest.
It omits only the working child's current tool, detail, update time and
validated hook evidence from that digest. A changed child must have a
strictly newer hook. The previous reply ID stays covered even for a
working child. Changed identities, completion, attention, grouping,
unrecognized evidence, missing pins and insufficient space take the
ordinary reconciliation path. The finished-only digest is unchanged.
An older seed without the new evidence cannot establish equivalence.

Watch still checks the terminal and reads the canonical parent. Neither
the saved-row shortcut nor a cached child grants authority. The tests
cross the 32-entry proof limit, check fresh seed equality and exercise
both inotify and the Darwin barrier.

## Reproduction

```sh
python3 -B scripts/bench/child-progress.py --hgs target/release/hgs \
  --saved 10000 --events 24
```

The isolated fixture uses a synthetic Codex session with 23 finished
and two working children. The real hook handler warms both working
children. One child then alternates 12 starts and 12 finishes. Each
sample waits for the matching child timestamp, state, detail, tool,
reply identity and active count in Watch, then checks the exact file
stamp in the certified snapshot. A final SubagentStop must deliver
the child's reply and leave one active child. Its counters are separate.

`watch_ms` measures dispatch through the matching Watch delta.
`both_ms` includes the subsequent index check. The checks run in
sequence, so their difference measures only the remaining wait.
The benchmark excludes initialization and GUI painting. It does not
simulate a burst of overlapping tool calls.

The fixture resolves the binding before generating saved rows and verifies
the name and run on each read. Discard timings from earlier experiments
with the generic test helper. That helper searched the whole fixture for
the requested name on each read, including inside the hook caller.

## Arch results

Control and candidate are release builds based on `b2842df25`, with
Dev 6342 as the control. Each row is a separate 24-event run. The two
blocks of four runs reverse their starting order. The larger checks
shared the machine with some smaller runs. All times except worker CPU
are milliseconds. Worker CPU excludes the client, Watch and hook processes.

| Saved | Build | Hook p50 | Watch p50 / p95 | Both p50 / p95 / max | Copied rows | Worker CPU (s) |
| ---: | --- | ---: | --- | --- | ---: | ---: |
| 10,000 | Control | 16.4 | 246.4 / 654.8 | 597.8 / 2703.4 / 3001.3 | 240,024 | 10.62 |
| 10,000 | Candidate | 18.1 | 250.3 / 276.9 | 251.3 / 277.8 / 765.3 | 10,001 | 0.65 |
| 10,000 | Candidate | 16.3 | 250.5 / 275.8 | 251.5 / 276.8 / 745.6 | 10,001 | 0.61 |
| 10,000 | Control | 12.9 | 424.5 / 769.1 | 499.3 / 790.4 / 1734.8 | 240,024 | 9.33 |
| 10,000 | Candidate | 11.9 | 249.3 / 255.9 | 250 / 256.9 / 262.9 | 0 | 0.15 |
| 10,000 | Control | 11.5 | 499.6 / 503 | 500.3 / 503.7 / 650.1 | 240,024 | 8.12 |
| 10,000 | Control | 12.5 | 498.8 / 749.7 | 503.4 / 1746.3 / 1806.2 | 240,024 | 9.24 |
| 10,000 | Candidate | 13.1 | 249 / 253.8 | 249.7 / 254.5 / 265.5 | 0 | 0.16 |
| 50,000 | Candidate | 21.1 | 250.5 / 286.7 | 251.4 / 287.9 / 2635.2 | 50,001 | 2.54 |
| 50,000 | Candidate | 11.4 | 249.1 / 251.2 | 249.8 / 252 / 264.6 | 0 | 0.14 |

Across 96 progress events per build with 10,000 saved rows, the control
copied 960,096 rows in 96 generations for `unsupported_change`. The
candidate copied 20,002 rows in two generations for `membership`.
Worker CPU totaled 37.31 and 1.57 seconds respectively. All final stops
still copied one generation for `unsupported_change`.

The first larger run had one `membership` copy and a 2.64 s maximum
wait for both checks. No such copy occurred on repeat. The benchmark
now lists one-based event intervals with copies in `copied_at`. An
interval does not identify which file caused a membership check.
There was no 50,000-row control or end-to-end rendering measurement.
