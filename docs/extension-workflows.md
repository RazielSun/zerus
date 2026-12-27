# Teams workflows and extension links

An extension can contribute a Teams card, supply a local calculation or
propose a phase for review. These are three separate contracts. A desktop
package or an installation link never starts an executable. Choose the
smallest interface that covers the job.

| Goal | Interface | What crosses the boundary |
|---|---|---|
| Show progress | [Teams phase card](extension-author.md#add-a-teams-phase-card) | Zerus renders three counts from a complete, current snapshot. |
| Compute a metric | [Local Wasm worker](executable-extensions.md) | The caller passes two counts and approves one module digest per invocation. |
| Generate a phase | `teams.plan/1` | A person or agent brings a portable task graph. The CLI returns draft JSON and layers for review. |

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
| Prioritize ready tasks, request rework and explain decisions | Check each proposed action against a fresh revision, store receipts and enforce approval | Native commands only |
| Show a dedicated timeline and board | Supply paged events, gaps and reconnection cursors | Built-in UI only |
| Request a build or a validation stage | Own native tools, isolation, credentials, worktrees and cleanup | Built-in controls only |

Open the action interfaces in that order. A future extension should receive
opaque task references, a bounded event page and a revision. It should
return a typed proposal with a reason. The host can reject stale or
unauthorized proposals and preserve the decision across restarts. A module's
output must never serve as a person's approval, an executable path or an
arbitrary shell command. The existing worker is limited to numeric metrics.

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
