# Package and run a local WebAssembly metric

A person or agent can run a reviewed third-party calculation once with
`hgs extension run`. The caller supplies two counts and approves the exact
module for this invocation. The module chooses a metric over these counts.
For instance, a reviewer can calculate accepted work as a percentage of one
team phase, or tool failures as a percentage of a session's tool outcomes.

The offline runtime supports Linux x86-64, Linux arm64 and macOS.
The data catalog and website links never run a module. Local metric packages
can be installed and enabled separately. Enabling only makes the package
available for an explicit invocation. Running a metric grants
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
exit and no metric. Diagnose the JSON error on standard error. The desktop
and CLI mark nonstandard file descriptors close-on-exec for isolated calls.
The worker independently refuses unexpected handles before reading the
module. A launcher that ignores SIGCHLD prevents safe worker supervision.

## Use the desktop manager

Open **Settings → Extensions → More → Executable metrics** on a supported
computer. The same view is reachable from **Local packages**. The first
read lists this computer's installed metric packages only. It never starts
a module. **Refresh** reads changes made in a terminal.

1. Choose **Review a module file** and open the
   [example JSON](../examples/extensions/wasm-phase-progress.json).
   Compare the grant and the module and package fingerprints against
   a trusted copy supplied by the author. A local ID does not prove authorship.
2. Choose **Install**, then separately review **Enable**. No guest function
   runs in either step. An update shows the previous version and any
   previous input grant and leaves the new version disabled.
3. Enter 3 accepted and 2 remaining. Choose **Run once**. The example
   returns 60%. This is the module's assertion. Change an input to clear
   the result. The host supplies no team identifier or history.
4. Choose **Disable** to keep a package for later or **Remove** to confirm
   deletion. After an unconfirmed change refresh the list before continuing.

The desktop sends only fixed CLI commands to the local executable.
Checks and installation read bounded package text from stdin. Only the
chosen metric receives the two counts. Calls use a background thread,
a single operation at a time and bounded output. The manager never accepts
a path or execution request from a catalog link. Replay and development
identities cannot operate on this store. The CLI remains independently
available to local authors and their agents.

## Install a reviewed metric

The [sample package](../examples/extensions/wasm-phase-progress.json) contains
the module shown above and one grant. Its canonical package digest is
`025eaf98a225ceeb4d1884eee7ed538b03e3995067dd902ae97bc13be11eb48c`.
Keep that pin in a trusted review record. A package digest covers the
identity, version, grant and bytes. The separate `sha256` field covers the
raw module alone. Neither digest establishes who published it.

Inspect `hgs extension wasm --describe` for platform support, commands, grants
and limits. The following walkthrough uses a disposable, empty package store
and starts at the repository root. Read each result before continuing. In an
existing store, use its actual revision from `list` for every change.

```sh
(
  set -eu
  root=$(mktemp -d)
  trap 'rm -rf -- "$root"' EXIT
  export XDG_DATA_HOME="$root"
  id=ember.phase-progress
  file=examples/extensions/wasm-phase-progress.json
  pin=025eaf98a225ceeb4d1884eee7ed538b03e3995067dd902ae97bc13be11eb48c
  hgs extension wasm check "$file"
  hgs extension wasm list
  hgs extension wasm install "$file" "$id" --digest "$pin" --revision 0
  hgs extension wasm enable "$id" --digest "$pin" --revision 1
  hgs extension wasm run "$id" --digest "$pin" --grant teams.progress/1 --accepted 3 --remaining 2
  hgs extension wasm disable "$id" --digest "$pin" --revision 2
  hgs extension wasm remove "$id" --digest "$pin" --revision 3
)
```

The run returns 6,000 basis points. A successful change returns the complete
new inventory with its next revision. The inventory never contains code.
On an error, missing response or interrupted write, read `list` before
deciding what to do. Never replay a mutation automatically. A stale revision
requires fresh review. Every run also requires the exact package digest,
its one grant and the two matching counts. Installing, checking, updating
or enabling validates the module in a fresh worker without calling its export.
Only a run can expose a trap, fuel exhaustion or an incorrect computation.

### Package format and updates

To package a reviewed binary, use a fresh output file and the raw SHA-256
from your build review. To update a metric, compare both versions and grants,
then supply the old and new **package** digests. The version must increase.
The new version starts disabled even when its grant is unchanged.

```sh
hgs extension wasm pack ember.phase-progress 1.1.0 progress.wasm \
  --sha256 "$REVIEWED_SHA256" --grant teams.progress/1 > progress.json
hgs extension wasm check progress.json
hgs extension wasm list
hgs extension wasm update progress.json ember.phase-progress \
  --digest "$NEW" --revision "$REVISION" --current "$OLD"
```

Package schema 1 is a single UTF-8 JSON object up to 8,192 bytes.
No duplicate, missing or extra fields are allowed. The digest covers
compact ASCII JSON in this order without a final newline.

| Field | Value |
| --- | --- |
| `schema` | Integer 1 |
| `kind` | `zerus-wasm-metric` |
| `id` | Dotted lowercase extension ID up to 96 bytes. The namespaces `studio`, `zerus` and `review` are reserved. |
| `version` | Three decimal u32 components without leading zeros |
| `grant` | One grant from the table above |
| `sha256` | Lowercase hex SHA-256 of the decoded binary |
| `wasm` | Canonical standard base64 with padding |

Use `-` for package JSON from stdin with `check`, `install` or `update`.
No command accepts a URL or downloads code. The local store holds up to
32 metrics in `$XDG_DATA_HOME/hgs/wasm-metrics-v1`, falling back to
`$HOME/.local/share/hgs/wasm-metrics-v1` on both supported systems. It uses
a private directory, a nonblocking lock and a bounded atomic snapshot.
A missing store is empty. Deleting a package also removes its version
history. This local store neither authenticates a publisher nor detects
complete deletion, replacement by the same OS user or restoration of an
old snapshot. Keep approval pins separately.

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
