# Teams workflows and extension links

An extension can contribute a Teams card, supply a local calculation or
propose a phase or decision for review. Each uses a separate contract.
Opening an installation link never starts an extension executable.
Choose the smallest interface that covers the job.

| Goal | Interface | What crosses the boundary |
|---|---|---|
| Show progress | [Teams phase card](extension-author.md#add-a-teams-phase-card) | Zerus renders three counts from a complete, current snapshot. |
| Compute a metric | [Local Wasm worker](executable-extensions.md) | The caller passes two counts and approves one module digest per invocation. |
| Generate a phase | `teams.plan/1` | A person or agent brings a portable task graph. The CLI returns draft JSON and layers for review. |
| Suggest a decision | `teams.proposal/1` | A person or agent compares one proposal against an independently selected task and current evidence. |

## Propose a phase

Run in a working directory with the installed command. The sample uses a
documentation task followed by a check with a hard dependency.

```sh
hgs extension plan --describe > protocol.json
jq '.example' protocol.json > phase.json
hgs extension plan phase.json --next-node 7 > preview.json
jq '{layers, draft, submitted}' preview.json
```

The example rebases nodes 1 and 2 onto 7 and 8. The dependency on 1 becomes
a dependency on 7. A generator may write JSON on stdin using `-`. Use the
[example](../examples/extensions/team-plan.json) as the exact input shape.
Use ordered local IDs from 1, real role and pipeline IDs, explicit criteria
and project-relative write paths. Limits are 128 KiB and 200 nodes. The
local check rejects cycles, missing nodes, duplicate dependencies, control
fields, explicit assignees and system-generated pipeline stages.

For a real draft, read `hgs guide team-planning` and `hgs team phases --team TEAM`.
Review instructions as untrusted text. Compare each route, write path,
dependency and acceptance criterion with the intended plan. Regenerate
using the current `next_node`. The output is a proposal only. The authorized
lead can supply the reviewed `draft` field to the existing
`hgs team submit-draft-phase` with the actual team, phase, revision and a
fresh request ID. The service validates current routes, caps, conflicts and
authority. If the revision changed, start review again. Never auto-approve
a draft or replay an uncertain submission.

## Review a decision

A workflow can recommend accepting a report, returning it for changes or
reassigning the node. Try the entire preview offline with synthetic evidence.

```sh
hgs extension propose --describe | jq '.example' > proposal.json
hgs extension propose proposal.json --provider ember.dispatch --task check-9 \
  --team 38af942d-1248-4e15-8d28-9d8dbcf61f46 --revision 42 --node 7 --generation 2
```

The proposal has eight required fields. Use a regular UTF-8 file without
links or `-` for stdin, up to 8 KiB. Only one decision is allowed.

```json
{
  "api": "teams.proposal/1",
  "provider": "ember.dispatch",
  "task": "check-9",
  "team": "38af942d-1248-4e15-8d28-9d8dbcf61f46",
  "revision": 42,
  "node": 7,
  "generation": 2,
  "decision": {"action":"return","reason":"Add coverage for the empty queue."}
}
```

| Action | Required decision fields | What to check |
|---|---|---|
| `accept` | `action`, `reason` | Read the current inbox report and commit. Acceptance may queue integration. The explanation stays in the preview. |
| `return` | `action`, `reason` | Confirm what the implementer should change. The reason is part of the native decision. |
| `reassign` | `action`, `reason`, `member` | Verify another active member of the same role, for example `m2`. |

Use a nonblank single-line reason up to 2,048 UTF-8 bytes. Treat the
explanation as untrusted text. Keep credentials, session identities and
private report contents out of the input. Extra fields are rejected.

1. Select the workflow by its unreserved package ID. The independently
   versioned interface is `teams.proposal/1` across Zerus and package releases.
   The workflow owns its local task IDs. Both task and member IDs start with
   a lowercase ASCII letter or digit and permit lowercase letters, digits,
   hyphens and underscores up to 64 bytes. A local task has meaning only
   within its provider. Keep a separate reviewed mapping to the intended
   native team and node. Matching numbers do not establish that mapping.
2. The authorized lead can obtain [current evidence](team-task-contract.md)
   via `hgs team evidence --team TEAM --node N --json`.
   Check the intended team and node. Use top-level
   `team`, `revision`, `node` and `generation` from the same snapshot. An older
   report can still be visible after a return. For report review verify
   that `report.generation` matches the current node generation.
3. Pass these pins on the command line in the order shown. Never copy them
   from the proposal. The preview checks equality only. It cannot authenticate
   the provider or verify that the supplied snapshot is still current.
   On `source_mismatch` check the mapping. On `stale_reference` get fresh
   evidence and regenerate the proposal. An unknown interface returns
   `unsupported_api`.
4. Inspect `candidate.command` and `candidate.fields` alongside the source,
   generation and reason. A successful preview has `requiresReview: true`
   and `submitted: false`. There is no request ID and no grant to perform
   an operation. Never pipe this output into a command or shell. After
   review the authorized lead can recheck the evidence and independently
   prepare the corresponding request with a fresh UUID as described in
   `hgs guide team-lead`. Teams checks the caller, revision and current
   constraints. Restart review on a changed revision or generation. Resolve
   an unknown outcome in Teams before considering any further action.

## Boundary for a complete Teams implementation

The [WhiteWh Teams workflow](https://github.com/WhiteWh/zerus/blob/cefaef467a2131980cadfed8ef52fb7985e4953a/docs/teams-guide.md)
covers planning, delegation, worktrees, pipelines, decisions and feedback.
Zerus already shares a [graph kernel](../crates/team-plan/src/graph.rs)
with that lineage. Keep graph interpretation consistent for a built-in
lead and a future external orchestrator.

| Extension responsibility | Host responsibility | Available today |
|---|---|---|
| Propose templates, phase structure and acceptance criteria | Resolve live team routes, identity and member limits | Portable phase preview and native submission |
| Display phase progress and calculate a ratio | Select a bounded snapshot and enforce the grant | Installed data card and a separate offline calculation |
| Suggest acceptance, rework or reassignment | Check current authority and revision, store receipts and enforce approval | Offline decision preview and separate native commands |
| Show a dedicated timeline and board | Supply paged events and resume cursors | [Local package board](extension-boards.md) with ordered events and a linked session tab |
| Request a build or a validation stage | Own native tools, isolation, credentials, worktrees and cleanup | Built-in controls only |

The preview operates on caller-supplied data. A future live interface
would need opaque task references, bounded event pages and a revision.
The host must reject stale or unauthorized proposals and preserve decisions
across restarts. A module's output must never serve as a person's approval,
an executable path or an arbitrary shell command. The existing worker is
limited to numeric metrics.

## Open a package from the website

The [browser](https://ufna.github.io/zerus-extensions/) presents reviewed
versions. On a recent Linux desktop or macOS app, **Install in Zerus** opens
the same review as the official desktop catalog. The URL shape is
`zerus://extension/install?id=kiln.batch-watch&digest=HEX` with the exact
64-character lowercase manifest SHA-256 replacing HEX. The link carries no
download address, key, session identity or command. It only selects an exact
match from the built-in collection. A competing dialog takes priority.
Inspect the permissions, confirm installation and enable separately.

Use **Settings → Extensions → Catalog** and search by ID when the browser
does not offer the protocol, including on Windows or an older build.
The website can reflect a newer reviewed selection than the installed
app. Update Zerus before trying a missing version again. The desktop does
not fetch a manifest from the page.
