# Build and operate a team planner

This planner is a compatibility feature. New independent schedulers should follow the [extension host design](extension-host-design.md). The existing formats remain readable.

Use an installed package to run a protected project plan. The package chooses
the stages, role at each stage, routing after review, assignment order and
workspace views. Zerus owns storage, board credentials, validation and
receipts. Each installation has its own plan. A developer can run another
planner against the public protocol without rebuilding Zerus.

This service makes assignments in a package. It does not launch agents,
take over native Teams, modify project Tasks or grant access to terminals,
credentials, builds or worktrees. A person or a separately authorized agent
takes work through the desktop or CLI. Development and verification require
different member IDs. This is a credential boundary. A lead who issues both
tokens must still give them to different people or processes.

The local desktop owner can [hand an assignment to a native team](#send-work-to-a-native-team).
This host action creates a separate project task after native confirmation.
It adds no write permission or command to the package.

## Try it without changing your installation

From a trusted checkout on Linux, run the comparison with matching installed
binaries. On macOS use the executable inside the app bundle for `--desktop`.

```sh
python3 -B scripts/extensions/team_engine_benchmark.py \
  --hgs "$HOME/.local/bin/hgs" --desktop "$HOME/.local/bin/hgs-tray"
```

The [benchmark](../scripts/extensions/team_engine_benchmark.py) uses a fresh
temporary home, a real store and separate lead and member credentials.
The comparison includes a trusted local [example planner](../examples/extensions/critical_path.py).
Zerus never runs code from a package. The harness explicitly invokes this
example with the public plan projection and checks its single proposal.
The projection includes task text and member IDs. Only give it to a program
you trust with that data. Keep credentials and the decision to submit in the
caller.

| Test policy | First assignment with one free developer |
| --- | --- |
| Oldest ready task | `first` |
| Newest ready task | `last` |
| Package priority `priority:chain,review,rework` | `critical`, the prerequisite of `child` |
| External planner using the public `assign` operation | `critical` |

The harness creates the same IDs in independent installations. It tries
self-review and a cycle, fills a reviewer vacancy, reads an archived receipt
history, runs two parallel branches with a join, disables and updates one
package and checks the other installs. The [desktop tests](../client/src-tauri/src/settings/extension_packages/board/tests/engine.rs)
also run the background scheduler across reopened stores.

## Set up the board

1. [Create a studio package](extension-author.md#declare-a-team-engine).
   Review the list of roles, routes, priorities and screens before installing.
   It consumes `workspace.page/1` minor 2. Check both the desktop and CLI.
2. Install the exact reviewed manifest and enable it separately. Open
   **Boards** and select that package. Keep **Task board** for ordinary
   rows and access controls. The engine's plan has separate records.
3. Protect the board and grant member credentials. Set their plan roles in
   the designer. A member can have one or both roles. Keep the lead credential
   separate. The trusted local owner can always manage board access.
4. Create two independent tasks and a third depending on both. Run one
   assignment pass or enable automatic scheduling. Start and submit with
   the assigned member credential. Review as lead. The join becomes ready
   only after both tasks pass the final stage.
5. The graph shows dependency levels. Use the inbox for pending reports,
   missing staff and exhausted rounds. A member view shows assignments.
   An author may omit, order or retitle views. A hidden view does not
   restrict access. Session tabs retain their exact conversation scope.
   Open the full board for the plan.

## Send work to a native team

1. Enable the [Agent Teams preview](agent-teams.md#switching-the-preview-on)
   and use a running or paused team on this computer.
2. As the local owner, open a protected board and select a developer task
   in **Assigned**. Choose **Send to a team…**, pick the team and its
   project, then **Review and send…**. Reviewer work stays on the board
   to preserve its independent review rules.
3. Check the native confirmation. It names the project and team, the full
   proposed title, the package, task, stage, attempt and board member. Only
   the title goes into the new task. It must fit in 512 UTF-8 bytes.
   Cancel to leave both systems unchanged.
4. On confirmation, Zerus rechecks the installation and the exact assignment.
   Changed work needs a fresh review. The native service checks the team
   revision, project, queue and preview. The new project task starts in
   **To do**. Native Teams chooses its worker and applies its own routing.

The board assignment remains unchanged. Decide who will do the work before
handing it off. A board member ID does not identify a native session.
Native task acceptance does not submit or accept the board task. Disabling
or removing the package never cancels the project task or stops agents.
This operation is distinct from linking an existing task on a board row.

Open **Settings → Extensions → More → Team handoffs** to find a previous
decision, including after removal. History is local, newest first, in pages
of 20. The package and remote board clients cannot read it.

| Result | Next step |
|---|---|
| Queued | Open the project task to follow native execution. |
| Created only | Open the existing task. Inspect its current status before using the normal Send to team action there. |
| Refused | The service confirmed that no task was created for this request. |
| Unconfirmed | Check the original result. A check cannot send work or grant consent. |

After confirmation, one installation, task and attempt can reserve only one
native request. A crash between saving the reservation and offering it to
the service may leave a permanently unknown result. A missing reply or
an unavailable service is never permission to replay. Preserve the
[private history and board files together](extension-boards.md#storage-and-recovery).
The CLI describes availability in `teamEngine.nativeHandoff` under
`hgs extension board --describe`. It cannot approve or perform the handoff.

## Check work and share a status

A queue receipt means that Teams received the task. Use **Check team
progress** for the latest observation of that original task in Teams.
The desktop verifies the local store and receipt, project, team, task UUID
and original node. This requires the Teams preview and a service that
supports the work read. It can also read a retained archived node. A missing
or older service leaves progress unavailable. The intake receipt still works.

The first check that finds a confirmed managed handout pins that handout
to the board attempt in private history. This can be a later generation
if nobody checked the first one. A suggested assignee or an unconfirmed
delivery is insufficient. If the observed member, handout or generation
changes or can no longer be proved, the original cannot publish again.
Open the native task to investigate. The board identity never grants a
native member identity.

On the protected **Assigned** developer card, the local owner may choose
**Share team status…**. Check the recipient, source attempt and native
task in the system dialog. The host checks both sides again after review.
Changes during confirmation require a fresh check. Checking in history
alone never publishes. There is no background sharing or remote approval.

### Read an owner-shared snapshot from an agent

Discover `teamEngine.nativeHandoff.teamResult.api` in
`hgs extension board --describe`. A host supporting `team.result/1` may
include this optional field on a task in `plan.tasks`:

```json
{"teamResult":{"state":"reported","report":true,"checkedAt":1767225600000}}
```

* Read a fresh `plan` with the normal board token. Leads and the assigned
  developer can read the field for that attempt while assigned or working.
  The desktop owner can also see it. Other members and later attempts
  receive no field. Absence says nothing about native progress.
* `state` is one of `waiting`, `pending`, `in_progress`, `reported`,
  `accepted` or `cancelled`. A task can be in review before a report is
  verified. A true `report` means the service matched a report to the
  managed handout. The report can still describe a blocker.
* `checkedAt` is the time of the shared check in Unix milliseconds.
  Treat it as a dated observation. It can outlive a native reassignment.
  Sharing replaces the snapshot without changing the board revision,
  scheduler, journal or assignment. Read the plan even if its revision
  is unchanged. If a response was lost, inspect the plan before acting.
* No worker identity, project reference, report body, commit or credentials
  travel with this field. Do not copy it into a manifest or write request.
  A planner can flag the task for follow-up. Neither a report nor native
  acceptance submits, reviews or accepts the board task.

## Operate from another client

Discover the wire contract with `hgs extension board --describe` under
`teamEngine`. Use the [board envelope](extension-boards.md#operate-from-an-agent)
with `api` set to `board.tasks/1`, installed `id`, `digest` and
`packageRevision`. Include the token only on private stdin. Never put it in
a manifest, example, process argument, screenshot or log. A remote call uses
`hgs extension board --remote ALIAS -` on a configured SSH peer. The pins and
credential belong to that peer. The normal board protect, grant, members and
revoke operations apply.

Read `action: "plan"` for the installed engine, workflow, scheduling switch,
actor, epoch, board revision and bounded current plan. For a decision send
`action: "engine"`, the current board revision, a fresh lowercase request
UUID in `requestId` and one command in `engine`. Pin the epoch from the same
actor's read. These command fragments omit the envelope.

```json
{"op":"create","task":"release","title":"Prepare release","dependsOn":["docs","tests"]}
```

```json
{"op":"submit","task":"release","attempt":1,"note":"All acceptance checks passed"}
```

| Command | Who | Result |
| --- | --- | --- |
| `staff` | Lead | Set `memberId` and `roles` using developer and reviewer. Empty roles releases the member. |
| `create`, `edit` | Lead | Set `task` and `dependsOn`. Include `title` for creation only. Change edges on blocked, ready or vacant tasks. Cycles, missing prerequisites and duplicate IDs fail. |
| `tick` | Lead | Make one deterministic assignment pass. Busy members delay dispatch. No eligible member produces a vacancy for the lead. |
| `assign` | Lead | Propose an exact `task` and `memberId`. The host rechecks all constraints, including prior authors. |
| `schedule` | Lead | Persist `enabled` for automatic assignment. Keep it off for an external planner. |
| `start`, `submit` | Assigned member | Pin `task` and `attempt`. Submission includes a `note` and frees capacity. |
| `accept`, `return` | Lead | Pin `task` and `attempt`. Return includes a `note` and follows the original workflow. |
| `restart` | Lead | Reset an escalated `task` to round one. Attempt numbers and the entire author exclusion set survive. |
| `cancel` | Lead | End a nonterminal `task`. A cancelled prerequisite still blocks dependents until explicitly removed. |
| `archive` | Lead | Clear a settled plan. All tasks must be accepted or cancelled. Keep roles, reserved IDs and the event journal. |

The assignment increments the attempt. Starting it records the developer
identity. Changing roles or revoking a member releases ineligible assignments
and invalidates their pending reports. A display-name change cannot transfer
a grant. Tasks keep their original workflow and stage roles across updates.
Current dispatch order applies to new assignments.

### Resume safely

* Use the returned `receipt`. If a response is lost, look up `action: "receipt"`
  with the same `requestId`. Compare actor, digest and command. Never resend
  a write on an unknown result. Check the latest plan before a new decision.
* Read `action: "journal"` with `after: 0`. Use `next` and the returned
  `epoch` on continuation. Pages contain at most 20 events, in ascending
  order. The cursor may skip revisions for board rows or membership. Refresh
  the plan when the board revision changes, even after an empty page.
  A different actor or installation needs a new snapshot. The ordinary
  board's `sync` replica does not include this separate plan.
* Scheduling runs in the desktop even when the board page is closed.
  It visits at most one enabled engine per polling interval in rotation.
  Every pass rechecks the installation, current sponsor, board membership
  and package policy. It commits assignments, receipts and a checkpoint in
  a single transaction. A second process can only observe the committed
  results or lose admission. No pending action queue is copied on restart.
* Pausing stops new automatic assignments. Existing assignments remain.
  An updated package store, including a change to another package, disarms
  scheduling. Review and re-enable it explicitly. Revoking the sponsoring
  lead also disarms it. Disabling a package blocks board access and keeps
  records. Reinstalling a removed package creates a different board.
  Cancelling a plan task does not stop programs outside the board.

## Bounds and compatibility

One active plan holds up to 32 tasks and 32 enrolled workers. Each task
admits eight direct prerequisites, 12 stages, eight rounds and 32 distinct
historical developers. The host never drops an author to fit a new one.
Archive completed plans before starting another batch. The current projection
has a 220 KiB serialization cap. Indexed receipts and the paged journal
remain outside that projection. They persist with the installation.

The first successful engine write upgrades the board database to schema 4
transactionally. A failed operation must not upgrade it. Older clients
refuse that database. A client unable to decode the new engine field may
refuse the entire package list even if the package is disabled or only the
rollback copy uses it. Follow the [backup instructions](extension-boards.md#storage-and-recovery)
before upgrading. Rolling back a package does not downgrade storage.
