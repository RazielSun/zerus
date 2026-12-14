# Teams preview and Tasks

Use the ordinary Tasks card as the deliverable. The team owns routing,
attempts and decisions about that card on its home computer. The team's
journal and evidence are projections of that work. The preview switch,
person-only operations and guarded task commands still apply.

## Intake and the board

The following is the proposed UI flow for rich intake. It uses existing
writers. This release adds no production form or combined rich-create command.

1. Save a normal Backlog or To do task with its title, request, acceptance
   criteria, images and other supported attachments. Use a stable original
   request ID for creation. Retain the returned project and full task UUID.
   Render the short task number as a label.
2. Select a queue-enabled team on this project and computer. Show its name,
   ID, availability, role, pipeline, independent stages and decision owner.
   Keep the same card when the queue refuses it. An explicit Personal or
   Technical assignment prevents transfer. Show its criterion and keep the
   reviewer. A person can separately change the assignment in Tasks.
3. Use the existing native Send to team operation for that UUID. Bind the
   reviewed task and team revisions, route and current computer in the
   confirmation. Use a separate original request ID for this action. Check
   the original receipt on uncertain delivery. Re-read the same task and
   binding on observation delay. Never create a replacement card on retry.
4. Link the task to its home computer, team and parent node. The same task
   may have successive team bindings. Keep the generation and exact
   attempt UUID with any action. A Return retains the card and starts
   another attempt. Refresh before acting on a changed revision.

Count only parent task nodes as deliverables. In the queue, a stage has
`kind=stage` and `stage.target` points to its parent node. Group generated
review, test and Land tasks there. Keep their task UUIDs, links, histories
and execution records accessible. Use explicit identity for grouping.
When a page lacks the parent or the home computer is unavailable, retain a
visible link and mark the relationship as pending verification. Never drop
an ordinary card based on its title, role or position.

For details read `hgs team evidence --team ID --node N --json` on demand at
the parent. The CLI and Rust client expose these fields.

| Field | Meaning |
| --- | --- |
| `revision` | Team snapshot for this read |
| `report.generation`, `report.attempt` | Generation and exact attempt UUID, nullable for an old report |
| `report.outcome` | `ready`, `blocked`, `review_required` or `unresolved` when recorded |
| `report.member`, `text`, `notes`, `commit` | Historical implementer, bounded report, service notes and commit if available |
| `stages[].node`, `task_uuid`, `kind`, `round`, `state` | Stage and optional ordinary task link, including after the task key clears |
| `stages[].verdict`, `land_receipt` | Latest verdict and any separate Land evidence |
| `more_stages` | The newest 24 stages fit in one read. Older history remains in the paged journal |

A missing report, missing proof or stale response grants no action.
Evidence can show an earlier attempt after a Return. Display the current
queue state, pending decision, owner card, recorded integration and actual
task stage separately. Show a blocker and Return or Reassign before any
completion control. Acceptance can precede integration and Done. Team
integration records a local branch change. Publication is a separate step.

## Report and review invariants

A final report keeps its original task log kind `report` and attempt ID.
New entries include `report_outcome` (`ready` or `blocked`) and
`report_applied`. Progress keeps its own kind. Both team outcomes enter
In review. Only the unique applied result from the confirmed current
executor can establish readiness. A history-only retry cannot replace it.
A blocked report produces a lead inbox item and stops pipeline progression.
Resolve the blocker and Return or Reassign for a fresh attempt. A required
Tasks review remains with its designated reviewer, even after a team
decision. Retarget an old conflicting card under person control and
finish its review in Tasks.

The home writer checks the current task under the project lock before
taking the team writer. It binds the immutable report identity and full
content, requirement, title, executor, attempt, generation and pinned commit.
Ordinary comments and history-only retries preserve the result. Scope edits,
a new requirement, conflicting attempts and an arriving review requirement
prevent authorization. A stage can issue an independent verdict while active.
A blocked stage cannot pass. Git admission checks again immediately before
the ref update. Done checks the document under the same lock order.

Upgrade the home CLI and service together. The Teams store uses timer
extension layout 13, preserving the existing pinned-base bit. Existing
reports have no inferred success, even if the text says ready. Older reports
without proof are unresolved and need a new attempt for automated completion.
Past receipts, recorded integrations and completed cards are retained.
Replaying a successful request only reads its receipt. Deploying a new
writer cannot undo a prior merge or prevent an old, already-running binary
from using its earlier rules.

## Team autonomy

Offer both switches on in a new-team proposal (`Autonomy::NEW_TEAM`). Only
the person's explicit creation or settings submission grants them. Keep
the existing five delegation booleans. The additional field inside
`delegations` is optional and requires both booleans when present.

```json
{
  "autonomy": {
    "lead_self_accept": true,
    "answer_recommended": true
  }
}
```

Omission leaves both off on old teams and for old create clients. A
template alone cannot grant them. Once configured, a settings update must
include both. Load the live values when editing.

The current native create form accepts exactly five delegation booleans.
The Rust settings adapter also refuses a renderer-supplied autonomy object
because this window cannot show and confirm it. A bare settings command
returns `person_gesture_required`. The backend accepts the explicit object
through its confirmed writer contract, tested with synthetic native
admission. To expose this in the product, extend the strict create model,
display both choices in native confirmation, bind them to the original
request and replace the settings adapter refusal with that confirmation.
The existing form must never grant the choices invisibly.

**Lead can accept own work.** Route a sent queue task explicitly to the
lead as assignee with the pipeline's normal implementer role. The running
team must allow lead acceptance, delegate result acceptance and delegate
integration when required. Only a pipeline with no stages and Lead
acceptance qualifies. Planned work, independent checks, skipped stages and
person gates stay outside this path. The lead must submit an ordinary ready
report and explicitly Accept it after the pipeline hands it over. The
journal records `lead_self_accept`. Revocation prevents further use of that
decision for an automatic merge or Done.

**Use a recommended answer after ten minutes.** This also requires
`answer_members`. Only the current non-lead holder of a confirmed, active
task can use `hgs team ask-routine --json`. Supply the normal request
envelope and the exact attempt from the original hand-out. For example,

```json
{
  "request_id": "00000000-0000-4000-8000-000000000001",
  "team": "00000000-0000-4000-8000-000000000002",
  "expected_revision": 23,
  "node": 4,
  "generation": 2,
  "attempt": "00000000-0000-4000-8000-000000000003",
  "recommended": "checks_first"
}
```

The service generates both question and answer. The only choices are
`report_checklist`, `report_summary`, `changes_first` and `checks_first`.
There is no arbitrary prompt, first-option fallback, credential, trust,
permission, owner decision, sensitive operation or irreversible action.
Ordinary `ask`, owner cards and native dialogs remain manual.

The home service samples at most eight due items per pass. It compares
the exact question, task revision, holder, session, generation, attempt
and policy under the same writer as a manual reply. A manual answer wins
if already recorded. Pausing, changing settings or replacing a member
retires the old timer. A stale task stays for manual handling. The
transaction records the reply as the service, closes the question and
marks the existing answer notification. The member reads the answer in
`hgs team current`. The journal links the question and the
`routine_answered` or `routine_deferred` event. A deadline is the earliest
eligible time, with processing delayed while the service is offline.
