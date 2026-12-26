# Late Linux events during listing updates, 2026-12-26

The [worker counters](2026-12-22-index-reasons.md) showed frequent
`stage_event` copies on a busy Arch installation. This reason counts
generations, not events. It cannot say which file changed. A separate
short inotify sample on the same namespaces saw about 13,000 events
outside bindings and 246 binding events in 70 seconds. This suggested
a controlled test. It does not establish how many production copies
were avoidable.

## What changed

The Linux worker used to reject a staged update on **any** raw event
in the final drain. Repeated failures could copy the entire generation.
Rewriting an existing unrelated file can produce both a modify and a
close event without changing the directory or a binding.

The final drain now tests for binding keys before merging them into the
batch. Even a second event for the same key invalidates the observation.
Every event still consumes the 256-entry allowance. The worker must
reach the end of the feed without a restart, check the directory and
gap stamps, verify writer coverage and recheck each staged source.
The single-binding duplicate check uses the same delivery rule. An
incomplete Linux drain with no late binding uses `feed_behind` if it
ends in a copy. Controls and lost watches still force rediscovery.
No change to the collection window, retry limit or macOS barrier.

The Linux test injects events after staging and before commit. An
unrelated write takes one binding read. A duplicate writable close on
the binding requires two. A full event page and a label edit each
leave the old cut visible without publishing the staged update.

## Reproduction

Use an isolated socket directory and the release CLI. Run with
`--unrelated-write-ms` set to 0, 10 and 1. Zero disables the writer.
The other values are the requested delay after each one-byte in-place
write and close. The fixture creates the file before starting sessions.
The writer runs during the transition loop and reports completed writes
and elapsed seconds in `unrelated_writes`.

```sh
python3 -B scripts/bench/live-status.py --hgs target/release/hgs \
  --watch-only --stages --jitter --journal --tool-events --tool-exits \
  --saved 10000 --live 10 --history-events 50000 --events 24 \
  --verbose --hook-locks --count-clones --trace-publishers \
  --idle-before 2 --canonical-saved 5 --unrelated-write-ms 1
```

Each group waits for all ten Watch rows. Ready measures dispatch through
the last required completion delta. Counts exclude the initial build.
Worker CPU excludes Watch, hooks and the writer. This measures delivery
through Watch, without desktop IPC or painting.

## Arch results

The control was Dev 6326 (`5fb511a28`). The candidate applied the final
delivery change to `cae2b6a96`. The two bases had identical listing and
Watch code. The comparison predates the separate change for Codex parents
with completed children. Each row pools two runs in opposite order,
48 groups with 24 completions. Percentiles use nearest ranks. Writes per
second use the writer's actual counts and durations. CPU is summed over
the two active intervals.

| Delay | Build | Writes/s | Ready p50 / p95 / max (ms) | Copied rows | Extra Watch walks | Worker CPU (s) |
| --- | --- | ---: | --- | ---: | ---: | ---: |
| Off | Control | 0 | 385 / 444 / 569 | 0 | 0 | 1.02 |
| Off | Candidate | 0 | 480 / 752 / 754 | 0 | 0 | 1.44 |
| 10 ms | Control | 97 | 455 / 1,517 / 1,662 | 60,060 | 6 | 5.01 |
| 10 ms | Candidate | 97 | 449 / 683 / 751 | 0 | 0 | 1.92 |
| 1 ms | Control | 805 | 803 / 1,766 / 2,019 | 350,350 | 5 | 19.01 |
| 1 ms | Candidate | 865 | 451 / 723 / 772 | 20,020 | 0 | 2.50 |

All 41 control copies were `stage_event`. Both candidate copies were
`membership`. No additional census occurred. At 10 ms the six control
copies came from just one run. At 1 ms the two controls copied 15 and
20 generations and the candidates copied one each. The 1 ms setting is
a stress case. It does not estimate normal production traffic.

### Checks without the extra writer

The off rows favored the control. A repeat with both release CLIs
restricted to the same 16 logical CPUs also favored it. Pooled Ready
p50 / p95 was 295 / 370 ms for the control and 345 / 510 ms for the
candidate. One candidate run had a `membership` copy. Hook times also
varied between runs.

To isolate the worker, a diagnostic run kept the CLI, hooks and Watch
on Dev 6332 (`bed81a518`) and changed only the executable passed to
`counted_worker` in the private fixture. With the same CPU set and
the writer off, two runs per worker gave 315 / 1,304 ms for Dev 6332
and 304 / 386 ms for the candidate. Neither worker copied a generation.
The first control had two extra Watch walks. The other control and
both candidate runs had none and used 0.35–0.36 worker CPU seconds each.
Concurrent builds shared the machine. These short runs establish no
consistent latency effect from the worker change on a quiet catalog.

## Recovery

Two eight-group candidate runs kept the 1 ms writer. With
`--start-during-walk --revision-gap --idle-after 9` Watch observed the
requested retention gap and accepted a replacement. The worker copied
one generation for `idle_coverage`. With `--live 2 --saved 2000
--hold-publisher-ms 140 --idle-after 7` two publishers exhausted retries
and the worker copied 2,002 rows for `gap`. Both runs completed the
catalog checks.
