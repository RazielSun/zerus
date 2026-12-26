# Listing publication under contention, 2026-12-26

## What triggers a generation copy

The certified worker and canonical publishers share a writer gate.
Decoding changed bindings inside the gate consumed time from the point
publication budget. A timeout could start an entire generation copy
while canonical writes were waiting. A publisher that cannot acquire the
gate in time records a coverage gap. The canonical operation still runs
once. A gap requires reconciliation even if all the visible keys look
current. The worker's copy counters and publisher retries describe
different events and cannot be matched by count.

Repeated saved prompts also hit a separate limit. Two bursts over the
same 24 keys exceed the 32-revision proof interval. The old publisher
kept observations of the files it had committed only for live updates.
At renewal the prior saved files had already been replaced. Without the
original observations the worker had to copy the generation.

The worker now prepares a bounded first batch outside the gate, checks
the current files and routes under the gate and reuses SQL statements
within that connection. A second change lets the same publisher renew
the proof for saved prompts using the same evidence as for live rows.
The [limits and verification steps](../reference.md) still apply to
each commit. No schema or persisted evidence changed.

## Reproduction

Run from the repository root with a release CLI. Use a fresh private
catalog per run.

```sh
python3 -B scripts/bench/point-burst.py --hgs target/release/hgs \
  --saved 10000 --keys 24 --numbers 76000 --bursts 6
```

Each burst replaces the same files atomically. The extra array of
integers stresses JSON decoding without inflating the projected row.
The timer starts just before the first replacement and stops when the
worker reports a newer cut and a read-only query finds **all** expected
prompts and file stamps at that generation and revision. Polling sleeps
5 ms between attempts. Time excludes fixture generation, serialization,
initial census, Watch, IPC and painting. CPU seconds cover only the
worker during the burst series. These artificial files and sequential
bursts isolate the index cost. They do not model typical user prompts.

## Arch results

The release candidate was built against `d498dc258`. The control was
Dev 6364 (`075fcb5bb`, identical CLI source). Each pair below includes
two runs per build on a shared machine with 10,000 saved sessions.
Small and contended series ran control, candidate, candidate, control.
The large series reversed the order. The three series overlapped with
each other, a build and Watch tests. Treat the times as observations.
The counters show the actual work.

| Keys and load | Build | Bursts | Median ms | Max ms | Copied rows | Copies by reason | Worker CPU s |
| --- | --- | ---: | ---: | ---: | ---: | --- | ---: |
| 24 small | Control | 12 | 241.9 | 763.2 | 60,000 | 6 proof | 2.59 |
| 24 small | Candidate | 12 | 80.8 | 89.1 | 0 | none | 0.14 |
| 24 large | Control | 12 | 540.0 | 891.5 | 90,000 | 6 deadline, 3 proof | 4.55 |
| 24 large | Candidate | 12 | 144.4 | 174.1 | 0 | none | 0.72 |
| 16 contended | Control | 10 | 1578.3 | 1926.4 | 100,000 | 10 deadline | 4.66 |
| 16 contended | Candidate | 10 | 170.8 | 192.1 | 0 | none | 0.34 |

Small used `--numbers 0` (13,872 bytes per burst). Large used the
command above (10,691,208 bytes). Contended used `--keys 16 --numbers
62000 --bursts 5` (5,783,472 bytes) with the benchmark and two CPU
competitors (`yes` writing to the null device) pinned to the same
logical CPU. This deliberately skews wall time relative to worker CPU.

With 50,000 saved sessions the candidate completed 12 small 24-key
bursts in 78.6–110.9 ms each, with 0 copied rows and 0.16 worker CPU
seconds total. There was no paired control at this size.

On macOS a preliminary release experiment with the same large fixture
isolated the limits of moving decoding alone. The prior CLI copied
120,000 rows over 12 bursts (12 deadlines). With preparation and SQL
reuse alone it still copied 60,000 (5 proof renewals, 1 deadline).
These runs preceded the saved witness change.

## Watch and recovery

```sh
python3 -B scripts/bench/live-status.py --hgs target/release/hgs \
  --stages --jitter --journal --tool-events --tool-exits --saved 10000 \
  --live 20 --history-events 50000 --events 24 --verbose --watch-only \
  --hook-locks --count-clones --trace-publishers --idle-before 2 \
  --canonical-saved 5 --unrelated-write-ms 0
```

With 20 live sessions the four Arch runs reported Watch p95 of 2577.7,
809.4, 753.5 and 825.3 ms in control, candidate, candidate, control
order. None copied a generation. The first run overlapped the most
load. These small samples do not establish a Watch speedup. Instrument
the wait for refresh and publication separately before spending more
time on index copies for this case.

With `--saved 2000 --live 2 --events 8 --hold-publisher-ms 140
--idle-after 7` the candidate logged two exhausted publisher retries.
It made one recovery copy of 2,002 rows for a gap and delivered all
eight groups. Increasing the writer timeout or ignoring the gap would
change the behavior being tested.

The genuine hook test used to query the generation sampled before
`ls` a second time after the body arrived. During reconciliation the
old generation can be unready or retired. Both builds failed 3 of 10
repeats under load. The test now retains the successful body for every
existing check and requires the same source revision and current file
stamp in the ready index after the read.
