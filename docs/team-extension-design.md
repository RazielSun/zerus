# Extending Agent Teams

An installed [team planner](extension-team-engine.md) can now manage its own
assignments on a protected board. It can select, order and name four host
views, declare routing and scheduling rules or work with an independent
planner through reviewed commands. No package acquires authority over
native agents or project Tasks. The built-in `workspace.agent-teams` owns
the native service selected at compile time. Installing a team workspace
does not transfer that service's authority or change an existing session.

## Installed boundaries

| Consumer | Implementation | Authority |
|---|---|---|
| Workspace | [Agent Teams](../client/src/extensions/agentTeams.tsx) registers four pages, rail entries, settings, width, the session tab, creation and lifecycle | Reads the existing computer preview. Layout changes and window diagnostics leave the service alone. |
| Task surfaces | [Access](../client/src/extensions/agentTeamAccess.ts) and [contributions](../client/src/extensions/agentTeamTasks.ts) resolve membership, routing and actions | Host checks machine, session and task bindings. An old open page does not grant access. |
| CLI and background service | [TeamsServiceV1](../src/desktop/team_extension.rs) selects dispatch, write classification, custody and a worker together | Host enforces caller and transport rules, accepts fleet events, and waits for physical drain before replacement. |
| Author tools | [Plans and decisions](extension-workflows.md) expose independent `teams.plan/1` and `teams.proposal/1` previews | The caller supplies reference evidence. Review and execution are separate native operations. |
| Independent tasks | [Package boards](extension-boards.md) add a host page and a session tab, with attempts, history, receipts and ordered events | Local labels and conversation links confer no member authority. No native Tasks writes. |
| Owner handoff | [Send to a team](extension-team-engine.md#send-work-to-a-native-team) creates a native Task from a protected developer assignment using the existing native review | Window only. One durable original per installation, task and attempt. The native queue chooses the executor. |
| Work status | [Share a snapshot](extension-team-engine.md#check-work-and-share-a-status) projects `team.result/1` to an exact board attempt | Local confirmation. The board sees state, report availability and check time. The native handout stays private. |
| Computation | [Local metric](executable-extensions.md) with an explicit input grant | One calculation on two counts. No task, session, event, tool or network handle reaches the guest. |

The workspace API and the service interface evolve separately. A version
constraint belongs to the interface the contribution consumes. Keep the
existing preview setting, CLI, persisted teams and links stable across
desktop upgrades. Only the built-in provider implements the service today.

## Why a second engine needs its own records

In [Zerus Teams](agent-teams.md) the board links nodes to ordinary project
Tasks and their UUIDs. A validation stage can have its own assignment.
In the reviewed [WhiteWh revision](https://github.com/WhiteWh/zerus/tree/cefaef467a2131980cadfed8ef52fb7985e4953a),
the [task and attempt model](https://github.com/WhiteWh/zerus/blob/cefaef467a2131980cadfed8ef52fb7985e4953a/src/state/teams/model.rs#L2438-L2592)
and [pipeline](https://github.com/WhiteWh/zerus/blob/cefaef467a2131980cadfed8ef52fb7985e4953a/src/state/teams/pipeline.rs#L396-L445)
belong to a separate engine with its own persistence, worker and stage
runs. Sharing graph concepts does not make the records interchangeable.
The [designer](https://github.com/WhiteWh/zerus/blob/cefaef467a2131980cadfed8ef52fb7985e4953a/client/src/ui/teams/TeamDesigner.tsx#L26-L64),
build brokers, participant tabs and per-session workflow also require
entry points outside a team page.

A provider should own its tasks, dependencies, attempt history and
transition rules. A host link can point to an existing project Task when
someone explicitly attaches one. A task may have no such link. For
example, returning a stage to an author may create a new attempt in one
provider and a fresh project assignment in another. Showing the prior
report must never authorize a decision on its replacement.

## Teams as a modularity benchmark

The test for a public capability is whether a second author can change the
behavior on the same host, with a different package and no change to Zerus.
The host retains authority over credentials, native effects and recovery.
Run each scenario on an independent installation and compare observable
results. Keep any host-specific steps visible.

| Gate | Comparison to run | Coverage |
|---|---|---|
| Review routing | Return to implementation, accept on the second round or escalate on exhaustion. Change the return destination with another package. | Shared fixture, native rule tests and public board operations below. |
| Staffing | Separate implementation from review and handle missing staff. | Per-stage member assignments, prior-author exclusion, vacancy inbox and exact attempts on protected engine tasks. |
| Dependency graph | Start independent tasks in parallel, block joins, reject cycles, edit a running plan. | Validated DAG, editable pending tasks and parallel handoffs. |
| Workspace composition | Replace the task editor and lead and member views using published descriptors. | Ordered designer, graph, inbox and member views. The session tab remains scoped to its bound rows. |
| Background execution | Resume after restart, disconnect, cancel and drain, without duplicate actions. | Opt-in assignments with a transactional checkpoint, no remote process launches. |
| Independent replacement | Install, upgrade and disable a separately supplied planner. | A planner can supply work and read an owner-shared status. Teams still chooses the worker, executes the task and owns its lifecycle. |

The [shared draft](../tests/fixtures/extension-team-intake.json) connects
the [desktop adapter test](../client/src-tauri/src/settings/extension_packages/handoff/tests.rs)
to the [native intake test](../src/desktop/teams/person_actions/runtime/tests.rs).
Both sides use the same typed payload. The latter saves a project document,
checks the team queue and recovers the original result after the service
epoch changes. These tests model the confirmed native boundary. They do
not exercise a physical confirmation or launch a live agent.

The [native work tests](../src/desktop/teams/person_actions/runtime/tests/progress.rs)
follow the managed attempt through delivery, observation, report and
reassignment. The [board projection tests](../client/src-tauri/src/settings/extension_packages/board/tests/engine/shared.rs)
use independent board credentials. These checks cover receipt-based
attribution and a separate owner decision. They leave autonomous dispatch,
remote worker selection and full provider replacement open.

The [full comparison](extension-team-engine.md#try-it-without-changing-your-installation)
uses four different installations on the same host. Two use FIFO and LIFO,
one uses a custom priority list, and one delegates a proposal to a standalone
program through an explicit caller. The program does not inherit credentials.
Passing this comparison establishes which parts of team planning can already
be replaced. It cannot certify full parity with the native Teams service.

### Run the routing comparison

The [same fixture](../examples/extensions/teams-benchmark.json) drives
the shipping Teams docs pipeline and an installed package with independent
task IDs. Both use a two-round limit for this test. The native default is
three. Compare the destination and round after verification.

```sh
cargo test --locked --manifest-path crates/team-plan/Cargo.toml --test extension_benchmark
cargo test --locked --manifest-path client/src-tauri/Cargo.toml --lib settings::extension_packages::board::tests::workflow
```

To reproduce the public author and user path on Linux or macOS with a
matching CLI and desktop binary, run the following from the repository root.
Use absolute paths to the actual binaries. On macOS use the executable
inside the application bundle.

```sh
python3 -B scripts/extensions/teams_benchmark.py --hgs "$HOME/.local/bin/hgs" --desktop "$HOME/.local/bin/hgs-tray"
```

The script uses temporary homes, CLI calls and the actual desktop store.
It prints synthetic per-action traces without credentials. A second package
keeps the same task and stage IDs and repeats verification on a return.
The first package sends work back to implementation. Neither package
requires native team membership, agents or a publication account.

This first test uses ordinary board rows, without a team engine.
Native Teams creates a separate verification assignment and can accept a
passing result automatically. The package uses explicit host review of each
stage. Escalation leaves it awaiting reassignment on its own board. No
native inbox item is sent. The gate measures routing only. The pure native
rule can defer mismatched evidence to the lead, while the operations layer
rejects stale decisions before applying that rule.

## Coverage beyond the release workflow

The [board SDK](extension-boards.md) supports staged review, per-board
roles, links to native tasks, remote event pages, offline projections
and a leased queue for building a reviewed manifest. The [metric
catalog](executable-extensions.md) exercises a separate compute grant.
Neither API admits a general-purpose background process. A provider with
its own task engine, designer and build brokers still needs broader
contracts. Evaluate those additions against the following requirements.

1. **Read-only board.** Register independent pages, sidebar actions,
   participant or lead tabs, session workflows and settings through
   versioned descriptors. Render host controls for tables, graphs,
   timelines, notices and forms. Carry provider identity in routes.
   Scope each opaque reference to installation, computer, project,
   provider, board and object. Verify membership before every read.
   Keep external IDs distinct from native UUIDs and from display labels.
2. **Live state.** Expose bounded snapshots and ordered event pages with
   an epoch, revision and resume cursor. Detect a gap, eviction or epoch
   change and request another snapshot. Collapse duplicate notices by
   event identity. Bound subscriptions and bytes per provider. Suspend
   hidden views. Never scan a whole journal on a UI thread.
3. **Decisions.** Resolve a proposal against the authenticated provider,
   native mapping, current team revision and attempt generation. Bind the
   reviewed operation, source, target and actor to one durable request.
   Reject stale evidence. Reconcile an unknown result through a receipt
   lookup before a new action. Preserve native person-only operations,
   preview rules and approval requirements. A proposal grants no consent.
4. **Long-running workers.** Give an admitted provider a private,
   quota-limited store, a leased scheduler and resumable event delivery.
   Require process isolation, backpressure, cancellation and confirmed
   drain before replacement. Keep model access, worktrees, remote sessions,
   build runners, credentials, artifacts and cleanup behind separately
   reviewed host operations. Never accept executable command strings from
   a card or from an event.
5. **Compatibility trial.** Run the same fixtures through the native
   implementation and a second provider with unrelated local IDs. Cover
   a participant opening a team, a standalone workflow, a failed build,
   return and reassignment, a restart during delivery, stale evidence,
   remote disconnection and removal. Verify that native Tasks and agents
   survive disablement. Qualify installation, update and revocation
   independently before listing any executable provider in a public feed.
