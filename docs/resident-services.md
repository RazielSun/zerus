# Resident services v1

A local preview for x86-64 and arm64 Linux. One independent WebAssembly
service can observe one selected local Codex run, save private state, set a
timer, render two views and propose a message. The installed desktop asks
the user to confirm each send. The [author lab](extension-service-lab.md)
uses the same guest ABI with a simulated recipient and completely separate
data. Try that first.

## Local development

Use matching Zerus user installations in `~/.local/bin` and the desktop
service in background mode. The service must actually be running. A
passive installation leaves modules paused. This preview does not change
the computer's service settings. Other operating systems can query
`hgs extension resident --describe` and see `supported: false`.

Choose an expendable local session with an established Codex conversation.
Use trusted source for the module. The local operator grants access on
installation. The digest pins those bytes. Local IDs carry no marketplace
publisher assurance. Anyone able to change the entire user's installation
or profile is outside this trust boundary.

```sh
hgs extension resident --describe
hgs extension service --describe
sh examples/shift-service/build.sh "$PWD/shift.wasm"
# Set SESSION to the exact local session you chose.
target=$(hgs inspect "$SESSION" | jq -ce 'select(.session_id and .run_id and .conversation_id) |
  {name, sessionId:.session_id, runId:.run_id, conversationId:.conversation_id}')
jq -n --argjson target "$target" --arg module "$PWD/shift.wasm" \
  --arg sha256 "$(sha256sum shift.wasm | cut -d' ' -f1)" \
  '{op:"install",id:"shift.desk",$module,$sha256,$target,
    grants:{"session.observe/1":true,"session.send.review/1":true}}' |
  hgs extension resident
printf '%s\n' '{"op":"list"}' | hgs extension resident
```

Open **Settings → Extensions → More → Local services**, then refresh.
The Services button appears in the sidebar with installed services. The
session tab matches the local name, session UUID, run and conversation.
The native app renders the guest's labels as text. It owns message review,
delivery status and revocation. Guest UI actions carry a number from the
current view. A guest cannot name a second destination, collect transcripts,
issue commands or draw its own confirmation.

Shift Desk prepares a brief when idle. **Pause** on its page suspends the
guest workflow. **Resume** on its session tab resumes it. Review the
proposal in Zerus. Closing the native dialog leaves it pending. **Decline**
delivers a refusal to the module. Shift Desk then offers one explicit
retry. Its task graph, stage runs and retry limit are entirely in
[shift.c](../examples/shift-service/shift.c).

## API for tools

Send one JSON object per process on stdin, at most 8,192 bytes. Success
returns `{"entries":[...]}` on stdout, capped at 65,536 bytes including
the newline. Failure exits nonzero. Read the short error code from stderr.
Treat missing or malformed replies as uncertain. Never repeat an effect
on timeout. Retain the exact selected generation when refreshing.

* `install` requires all fields shown above. Observation is mandatory.
  Set `session.send.review/1` to false for an observation-only module.
  Unknown fields and mismatched targets or digests fail closed.
* `list` returns the ID, digest, target, pin, enabled flag, status, page,
  tab, outstanding proposal, admission flag and last receipt. Guest state
  stays private. Each pin contains a generation UUID and a revision.
* `{"op":"act","pin":PIN,"id":1}` invokes a currently offered action.
  Substitute the actual pin object. `reject`, `revoke` and `retire` take
  only `op` and `pin`. A stale pin cannot change a different revision.
  Revoke stops observation, cancels timers and invalidates uncommitted
  guest work. Retire a revoked service to free its ID. Reinstalling the
  same bytes creates a fresh generation.
* An ordinary CLI client cannot approve. The main window asks the native
  bridge to inspect a pinned proposal. It rereads the destination, exact
  text, token, ID and digest for the native dialog. A fresh installed CLI
  verifies its desktop parent and input socket, current worker, grant and
  target. The store reserves the token and complete review before the
  dedicated extension input path checks the live run again. Terminal
  commands, pending settings, queues and uncertain readiness block input.
* Accepted means confirmed submission to the terminal. It says nothing
  about whether the model completed. A proven pre-input refusal is
  returned as refused. A missing result after reservation is reconciled
  from the original journal or exact native receipt. An unknown outcome
  prevents further proposals from this generation. Never resend it.

## Execution and storage

One off-actor thread per background runtime samples up to four installations.
It discovers an absent registry every four seconds, samples about once per
second and coalesces timers to a minimum 250 ms interval. Guest work is
serialized. Each call has a separate confined process with the
[lab limits](extension-service-lab.md). Long calls can delay other modules.
No workspace window is required for observation. An unavailable supervisor
leaves the last view marked paused. Revocation remains available.

Only idle, busy or offline is projected. A sampled transition advances the
cursor. A new supervisor and settlement after a pending proposal force a
fresh snapshot with a cursor gap. Intermediate changes between samples can
be missed. The API cannot reconstruct session history. No application
version comparison controls compatibility. The guest export is
`zerus_step_v1`, with the two independent versioned grants above.

The private `resident-services-v1` directory in the local state root holds
the SQLite database and locks. Module, private state, timer and proposal
commit under one generation and revision check. The generation lease
serializes evaluation with admission and settlement. Revocation can
invalidate a running evaluation. An admitted original retains its lease
through the physical send. No other worker retries the effect. The preview
keeps at most 64 total installation records and 4,096 admitted requests.
It refuses new entries at capacity. Retired history survives. No automatic
cleanup, updates, public distribution, migration from the lab, remote
execution, macOS execution or persistent service process for guest code.

## Reproduce the checks

Use a frozen CLI, Python 3.11+, tmux, Clang with wasm32 and wasm-ld. The
fixtures create a private home, scripted Codex and isolated tmux socket.

```sh
cargo build --locked --bin hgs
export HGS_TEST_BIN="${CARGO_TARGET_DIR:-$PWD/target}/debug/hgs"
python3 -B tests/test_resident_service.py -v
ZERUS_RESIDENT_LOAD=1 python3 -B tests/test_resident_load.py -v
# Set ZERUS_RESIDENT_TEST_BIN to the test executable printed by this command.
cargo test --locked --bin hgs --no-run
python3 -B tests/test_resident_input.py -v
```

The terminal fixture requires that test executable. It checks the writer
separately from the native dialog, including duplicate submission, target
changes and waiting input. The opt-in load trial uses 20,000 saved sessions
and one active fixture. Report CLI and catalog latency separately. This
trial does not measure 20,000 simultaneous live agents.
