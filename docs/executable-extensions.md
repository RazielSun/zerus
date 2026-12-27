# Run a local WebAssembly metric

A person or agent can run a reviewed third-party calculation once with
`hgs extension run`. The caller supplies two counts and approves the exact
module for this invocation. The module chooses a metric over these counts.
For instance, a reviewer can calculate accepted work as a percentage of one
team phase, or tool failures as a percentage of a session's tool outcomes.

This is an offline CLI feature for Linux x86-64, Linux arm64 and macOS.
Catalog packages, desktop installation and website links remain data-only.
There is no background activation or saved approval. Running a metric grants
no access to live teams, messages, credentials, history or actions.

## Try a team progress metric

Run `hgs extension run --describe` for JSON discovery and
`hgs extension run --help` for argument order. The following example recreates
the exact 119-byte binary compiled from [team-progress.wat](../examples/extensions/team-progress.wat)
with the locked test compiler. Review that source before running the example.
The integration test compiles the source and checks the bytes shown here.

```sh
python3 - <<'PYTHON'
import os, subprocess, tempfile
module = bytes.fromhex("""
0061736d0100000001070160027f7f017f030201000710010c73756d6d617269
7a655f763100000a26012401017f200020016a2102200245047f417f05200041
90ce006c20024101766a20026e0b0b0026046e616d65021f0100030008616363
6570746564010972656d61696e696e670205746f74616c
""")
with tempfile.TemporaryDirectory() as directory:
    path = os.path.join(directory, "progress.wasm")
    with open(path, "xb") as file:
        file.write(module)
    subprocess.run([
        "hgs", "extension", "run", path,
        "--sha256", "f7c9640bbf9096246b26fc2613b95e548c4d1dc3159527558316fc24bfd929fe",
        "--grant", "teams.progress/1", "--accepted", "3", "--remaining", "1",
    ], check=True)
PYTHON
```

The example returns `basisPoints: 7500`, or 75%. With both counts zero
the JSON value is `null`. The output identifies the module by its SHA-256,
records the grant and attributes the metric to the module. Validate the
exit status and these fields before consuming the result. A module can
return a plausible yet incorrect number or encode parts of its inputs.
Do not use the metric as approval to launch an agent or advance a phase.

## Provide your own calculation

Compile your source into a regular Wasm file of 8 to 4,096 bytes. Export
only `summarize_v1(i32, i32) -> i32`. Use integer operations without
imports, a start function, linear memory or tables. The required result
is -1 for no observations, or an integer from 0 to 10,000 inclusive when
either count is positive. One basis point equals 0.01 percent.

Choose exactly one grant. Provide the two nonnegative decimal integers in
the order shown. The counts must be disjoint and total at most 65,535.
Never place sensitive data in command arguments, which may be visible to
local tools and recorded by the shell.

| Grant | First input | Second input |
| --- | --- | --- |
| `teams.progress/1` | `--accepted` accepted items in one phase | `--remaining` other items in that phase, excluding cancellations |
| `activity.tool-outcomes/1` | `--finished` successful tool completions | `--failed` failed tool completions in the same session and time window |

For the second calculation, see the [failure share source](../crates/extension-wasm-lab/examples/batch-watch.wat).
An author with WABT can compile it with `wat2wasm`. Rebuilding with a
different compiler can change the bytes. Review the build and keep its
lowercase SHA-256 in trusted instructions outside the module. A digest
calculated from an unverified download alone supplies no publisher identity.

```sh
hgs extension run failure.wasm --sha256 "$REVIEWED_SHA256" \
  --grant activity.tool-outcomes/1 --finished 17 --failed 3
```

This example should report 1,500 basis points. A changed binary, missing
grant, unsupported import, timeout, trap or invalid result produces a nonzero
exit and no metric. Diagnose the JSON error on standard error. Use a clean
launcher with no inherited descriptors beyond standard input, output and
error. A launcher that ignores SIGCHLD prevents safe worker supervision.

## Execution limits

The host checks the digest over the same bytes it passes to a fresh worker
and checks it again there. The native worker uses Wasmi's interpreter with
strict validation, 20,000 fuel units, a 16 KiB stack bound and a call depth
of 32. No WASI or host callback is linked. A cleared launch environment and
private pipes separate each run. The supervisor discards replies after two
seconds, limits output and requires a successful exit. Local file I/O before
launch and operating system delays during spawn or cleanup can add time.

The worker additionally requests a one-second CPU limit and a three-second
alarm. Linux requires procfs and a seccomp filter, and limits the worker's
virtual address space to 256 MiB. macOS lacks these Linux-specific protections.
The interpreter remains native code under the caller's account. Review each
module and run isolated experiments without secrets or privileged access.
No process-wide or machine-wide bound covers multiple independent CLI runs.
