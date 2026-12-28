# Independent service lab v1

The Linux author lab tests whether a provider can own an unfamiliar state
machine without adding its types to Zerus. [Shift Desk](../examples/shift-service)
has its own task dependencies, attempts and stage runs. Each decision uses
a new WebAssembly instance. The provider owns the meaning and encoding of
private state. The supervisor owns storage, time, admission, receipts and
the two view slots.

**Scope** — local developer tool for x86-64 and arm64 Linux. The only possible
recipient is a row in a disposable SQLite database. No real session access,
marketplace trust, background daemon registration or installed desktop route.
The reviewer controls the lab directory and local CLI. Keep this directory
private. An operator able to replace the whole directory can replace its
history. Do not treat it as a production authority or an identity system.
Neither disabling Teams preview nor configuring Tasks is a prerequisite.

For a selected local Codex run, use the separate [resident preview](resident-services.md). It accepts the same guest binary. No lab state transfers.

## Run an implementation trial

Build the CLI from the repository root. The trial uses Python 3.11+, Clang
with wasm32 support, wasm-ld and Node. Choose a new export filename.

```sh
cargo build --locked --bin hgs
host="${CARGO_TARGET_DIR:-target}/debug/hgs"
"$host" extension service --describe
python3 -B scripts/extensions/service_trial.py "$host" --export shift-review.json
```

The [trial](../scripts/extensions/service_trial.py) creates a disposable
directory, builds the module, exercises the author tests and drives the real
CLI in separate processes. It kills only its own synthetic commands at four
transaction boundaries. It checks cursor recovery, stale actions, revocation,
module replacement, receipt identity, ambiguous delivery and unchanged host
bytes. One indexed target is selected from 20,000 fixture rows. This count
measures the fixture, not the throughput of a running desktop service.

To inspect the exported views, run `npm run dev` in `client` and open
`/service-lab.html` on that local server. Drop the JSON on the page. Step
through revisions to compare the page and session tab. Buttons preview a
revision and action ID. They cannot approve a send. Only the operator's lab
command can do that. The viewer accepts up to 128 snapshots and 1 MiB.

## Native commands

Run `hgs extension service LAB_DIRECTORY` with a single JSON request on
stdin. Install requires a directory that does not yet exist under a private
parent. Further requests use that same directory. The caller supplies
an unreserved publisher-qualified ID and a SHA-256 pin for the raw module.
This identifies local bytes only. No signing key is needed for the lab.

```json
{
  "op": "install",
  "id": "shift.desk",
  "module": "shift.wasm",
  "sha256": "<64 lowercase hex digits>",
  "session": 20000,
  "grants": {"fixture.observe/1": true, "fixture.send/1": true}
}
```

Read `{"op":"show"}` at any time. Every other command after install must
echo the latest `pin` object (generation UUID and revision) alongside `op`.
Reject stale work. Use `show` after a lost reply. Requests are at most
8,192 bytes. Allow 16,384 bytes for one JSON reply. Rejections exit nonzero
and include a fixed error code on stderr.

| Operation | Additional request fields | Behavior |
| --- | --- | --- |
| fixture | `cursor` strictly increasing u32, `status` 1 idle, 2 busy or 3 offline, optional `replace:true` | Change the synthetic source only. Replacement changes its run and makes the old target unusable. |
| observe | — | Consume the next event with the read grant. A skipped cursor returns `gap`. |
| snapshot | — | Consume the latest status after a gap. The provider sees the new cursor. |
| act | `id` from either active view | Consume an offered action for this exact revision. |
| supervise | — | Wait for one saved deadline and run one step. A separate process can resume a timer. There is one waiting slot and one executing slot. |
| approve | `review` equal to the exact `pending` object | Verify the proposed bytes, destination, observed cursor, package, generation, module pin, request token and grant. Record admission before calling the fixture transport once. |
| reject | — | Refuse an unadmitted proposal. A later proposal always needs its own review. |
| resume | — | Read the admitted token's receipt. Absent evidence becomes unknown. Never call the transport on recovery. |
| revoke | — | Disable permanently. Fence current work, cancel wake and pending proposals, preserve the outcome of an admitted request without running the module. |

A synthetic sequence starts with install, then fixture (cursor 1, status 1),
observe, supervise, approve and resume. To deploy a different build for
comparison, install in another new directory. No in-place upgrade or rollback
is supported here.

## Guest ABI

Export only `memory` (two 64 KiB pages, fixed) and
`zerus_step_v1(input, length, output, capacity) -> length` with five i32
positions including the result. No imports, start function, element segments
or floating point. See [the build command](../examples/shift-service/build.sh).
The host writes at offset 98304 and reads the returned byte count at 114688.
Return 1 through 8192 UTF-8 bytes. Modules are limited to 65536 bytes.
One invocation has 500,000 fuel and a two-second host budget. The worker
uses the existing Linux process limits and syscall filter, an empty
environment and private I/O. Unsupported confinement fails closed.

The input begins with four little-endian u32 values followed by exactly
the previous state's ASCII hex bytes. The header carries byte length of
that string, event, value and observation cursor. No conversation text,
request token, host path or native target is available to the guest.

| Event | Value |
| --- | --- |
| 0 initialize | 0, no state |
| 1 observation or fresh snapshot | 1 idle, 2 busy, 3 offline |
| 2 scheduled wake | 0 |
| 3 delivery outcome | 1 accepted, 2 refused, 3 unknown |
| 4 user action | Offered positive u32 ID |

Return a JSON object in this form. Use an even number of hex characters
(up to 4096). Titles and labels take 80 UTF-8 bytes each, values 160.
Each view allows 12 rows and four actions. IDs must be unique across both
views. Text is plain and excludes control characters and bidi overrides.

```json
{
  "state": "00",
  "wakeMs": 50,
  "page": {"title": "Desk", "rows": [{"label": "Items", "value": "1"}],
           "actions": [{"id": 1, "label": "Pause"}]},
  "tab": {"title": "Status", "rows": [], "actions": []},
  "intent": null
}
```

Use a null wake or 10 through 60000 ms. A proposed message replaces the
wake with null and sets `intent` to `{"text":"Please review."}` (512 bytes
maximum). Only one review may be outstanding. Initialization and receipt
events cannot propose sends. A separate event may propose another send
after refusal if the observed cursor is still current. Unknown freezes
future sends for this installation. The lab bounds the synthetic inbox at
4096 deliveries.

The supervisor releases database locks before running guest code, rechecks
the revision and relevant target before committing, and writes state,
views, wake and proposal together. Revoke can invalidate an in-flight
result. A late reply cannot mutate a new revision. The independent inbox
transaction uses the same generation fence. If admission survives without
the inbox entry, the result stays unknown even if delivery was unlikely.

See [the host design](extension-host-design.md) for the remaining proof
with a resident supervisor, live principal, desktop routes and custody.
