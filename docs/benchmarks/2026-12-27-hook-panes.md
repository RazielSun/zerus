# Concurrent hook terminal checks, 2026-12-27

## What held the writer

On macOS with Dev 6424, the median interval from the first hook acquiring
the writer to the last release was 1,023.7 ms. The two baseline trials
covered 24 completion groups, each with 20 PostToolUse and 20 Stop hooks.
A temporary trace of the fixture's individual lock samples gave these
medians per group.

| Component | ms |
| --- | ---: |
| Sum of lock holds | 1013.2 |
| Terminal checks within those holds | 395.4 |
| State publication within those holds | 533.8 |
| Time between holds | 10.8 |

These are separate medians. Changing [Watch pacing](2026-12-27-watch-queue.md)
can help the following refresh. It cannot remove the serialized work.
The session file and directory still require durable syncs.

## Overlap only client startup

On Linux and macOS, a PreToolUse, PostToolUse or Stop hook first tries
the writer lock. Immediate acquisition keeps the usual direct terminal
read. On contention the hook can launch one private `tmux -N source-file -`
client waiting for input. A waiting client consumes a process and
descriptors for the duration of the wait. There is no persistent pool
and no client per saved session.

The hook sends no command before it holds the lock, recovery has run and
it has read the current binding. The query contains a numeric pane ID, a
fresh nonce and a fixed format. It includes every window of the pane's
session. The client must exit successfully with exactly one complete row
matching the nonce, server PID, socket path, session name and pane ID.
The socket must keep the same device and inode. The usual live pane and
run marker checks still decide admission.

The reply limit is 4 KiB and the client has 100 ms to exit after the
request. Ambiguous or failed reads, including diagnostics, take the
ordinary locked path. Foreign continuations still need the full pane
inventory. See [the isolated tmux cases](../../tests/test_hook_panes.py)
for changes to the run, window set, terminal name and socket while queued.

## Paired release trials

Use a private `TMUX_TMPDIR` and run each build from the repository root.
The control is `f074b0abf`. The candidate uses the same base with client
startup overlapped. Each trial alternates ten working and ten completion
groups on 20 live rows. The fixture runs real tmux on its own socket
through a shell wrapper. It checks the expected rows, tool membership,
journal, exits, late updates and final index.

```sh
python3 -B scripts/bench/live-status.py --watch-only --hgs "$bin" \
  --live 20 --events 20 --saved 10000 --canonical-saved 5 --idle-before 2 \
  --stages --journal --history-events 50000 --tool-events --tool-exits \
  --hook-locks --count-clones --trace-publishers --jitter
```

Times are milliseconds in trial order. Terminal and wait are medians per
Stop. Exit measures dispatch to the last Stop exit. Ready ends when
Watch delivers the last expected idle row. With ten completion groups,
the Ready maximum is also its reported p95.

| Host | Build | Terminal | Wait | Exit p50 | Ready p50 | Ready max | Extra walks | Cloned rows |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| macOS | Candidate | 0.8 | 284.7 | 719.8 | 840.8 | 1314.9 | 4 | 0 |
| macOS | Control | 9.0 | 445.4 | 1047.7 | 1149.0 | 1397.9 | 0 | 20040 |
| macOS | Control | 8.8 | 435.3 | 972.8 | 1151.3 | 1462.2 | 0 | 10020 |
| macOS | Candidate | 0.8 | 281.6 | 708.5 | 772.4 | 1131.6 | 0 | 0 |
| Arch | Control | 3.7 | 142.8 | 319.5 | 489.8 | 554.9 | 0 | 0 |
| Arch | Candidate | 0.7 | 88.8 | 222.1 | 361.2 | 536.3 | 0 | 0 |
| Arch | Candidate | 1.0 | 97.3 | 226.4 | 381.3 | 444.8 | 0 | 0 |
| Arch | Control | 4.5 | 179.6 | 384.8 | 584.7 | 769.3 | 0 | 0 |

Both platforms spent less time checking terminals under the lock and
delivered the median Ready group sooner. The time after the last journal
event still varied. On macOS the candidate maxima for that interval were
265 and 438 ms against 295 and 460 ms. Index work differed between runs.
These small trials cannot establish a tail guarantee, total machine CPU
savings or the time to a painted desktop frame.
