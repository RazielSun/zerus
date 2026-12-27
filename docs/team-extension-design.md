# Extending Agent Teams

The built-in `workspace.agent-teams` owns the desktop workspace and a
statically selected native service. A publisher can already contribute a
phase summary, describe a plan, calculate a local metric or prepare a
decision for review. A package cannot register a native service, add
arbitrary screens or run an unattended scheduler. The interfaces below
separate shipped behavior from the contracts still needed to support
independent task engines.

## Installed boundaries

| Consumer | Implementation | Authority |
|---|---|---|
| Workspace | [Agent Teams](../client/src/extensions/agentTeams.tsx) registers four pages, rail entries, settings, width, the session tab, creation and lifecycle | Reads the existing computer preview. Layout changes and window diagnostics leave the service alone. |
| Task surfaces | [Access](../client/src/extensions/agentTeamAccess.ts) and [contributions](../client/src/extensions/agentTeamTasks.ts) resolve membership, routing and actions | Host checks machine, session and task bindings. An old open page does not grant access. |
| CLI and background service | [TeamsServiceV1](../src/desktop/team_extension.rs) selects dispatch, write classification, custody and a worker together | Host enforces caller and transport rules, accepts fleet events, and waits for physical drain before replacement. |
| Author tools | [Plans and decisions](extension-workflows.md) expose independent `teams.plan/1` and `teams.proposal/1` previews | The caller supplies reference evidence. Review and execution are separate native operations. |
| Independent tasks | [Package boards](extension-boards.md) add a host page and a session tab, with attempts, history, receipts and ordered events | Local labels and conversation links confer no member authority. No native Tasks writes. |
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
