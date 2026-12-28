# Shift Desk

`shift.desk` is a synthetic author example for the Linux service lab. It
has no Zerus dependencies. [shift.c](shift.c) defines two tasks, a stage run
per task and an attempt history. The guest encodes 25 private bytes as 50
hex digits. These record a format version, the last session status, the pause
switch and the observation cursor and outcome of each attempt.

## Build and check

From the repository root, use Clang with a wasm32 backend, wasm-ld and Node.
The sample was tested with LLVM 23. The test only needs the locally compiled
sample. Node creates a fresh instance per event and checks the guest
independently of the native worker and transport.

```sh
(
  set -eu
  work=$(mktemp -d)
  trap 'if [ -e "$work/shift.wasm" ]; then rm "$work/shift.wasm"; fi; rmdir "$work"' EXIT
  sh examples/shift-service/build.sh "$work/shift.wasm"
  node examples/shift-service/test.mjs "$work/shift.wasm"
)
```

To keep a build, pass your own output path to `build.sh`. Use the
[service lab](../../docs/extension-service-lab.md) for host checks.

## Try the scheduler

1. Check **Shift desk**. **Prepare brief** is queued. **Send brief** is
   blocked on it. Pause on the page and resume from **Shift handoff** in
   the session tab.
2. Select an idle fixture session. The guest asks to wake in 50 ms.
   Busy, offline or paused before the wake cancels the proposal.
3. On wake, the guest completes local preparation and proposes a single
   message for native review. A wake while waiting for the receipt cannot
   repeat the proposal.
4. An accepted receipt ends the run. A refusal offers one explicit retry
   and preserves the previous attempt. An unknown outcome freezes the run
   without a retry. The acceptance status describes message delivery only.
