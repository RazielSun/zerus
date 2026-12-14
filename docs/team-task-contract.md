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
extension layout 14, preserving the existing pinned-base bit. Existing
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
    "answer_recommended": true,
    "choice_minutes": 10
  }
}
```

Omission leaves both off on old teams and for old create clients. A
template alone cannot grant them. Once configured, a settings update must
include both and retain the explicit delay field. Disable timing by setting
`answer_recommended` to false. Load the live values when editing. An older
two-boolean policy without `choice_minutes` retains formatting-only scope.
Never add that field in a migration, template or unreviewed settings edit.
The new-team proposal uses ten minutes. The supported choices are 5, 10,
15, 30 and 60 minutes. Both timed paths also require `answer_members`.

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

**Member report formatting.** This older path retains its ten-minute delay.
Only the current non-lead holder of a confirmed, active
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
Ordinary `ask`, untyped owner cards and native dialogs remain manual.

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

## Task-bound design choices

Run the synthetic backend examples with
`cargo test --locked --bin hgs autonomy::choices::`. These tests use private
task documents, synthetic session records and an isolated service ledger.
They exercise CLI submission, the Rust client projection, a manual decision,
the home service after restart and ordinary Tasks completion.

A lead can ask the owner about a reversible aspect of the deliverable.
The waiting card leaves the team running. Continue independent work. The
card neither pauses the attempt nor prevents a report. A report supersedes
an unanswered question on that attempt. Never interpret a pending or
superseded choice as a decision.

1. The active lead reads `hgs team evidence --team TEAM --node 4 --json`.
   Use its `revision` and `active_attempt` fields `generation`, `attempt` and
   `member`. The latter identifies the implementer. The service verifies the
   current task, holder and lead again on every write.
2. Submit the following example to `hgs team ask-owner --json` on stdin.
   Replace the synthetic IDs and revision. Reuse the same request ID and
   bytes to recover an uncertain request. The reply's `item` is the card ID.
   Only one choice on a node can be open at a time.

```json
{
  "request_id": "00000000-0000-4000-8000-000000000004",
  "team": "00000000-0000-4000-8000-000000000002",
  "expected_revision": 23,
  "node": 4,
  "generation": 2,
  "attempt": "00000000-0000-4000-8000-000000000003",
  "question": {
    "kind": "placement",
    "mode": "routine",
    "subject": "saved cards",
    "options": [
      {"id": "tab", "value": {"style": "separate_tab"}},
      {"id": "above_form", "value": {"style": "above", "target": "the new card form"}}
    ],
    "recommended": "above_form"
  }
}
```

The generated card asks **Where should saved cards appear?** Its choices
are “In a separate tab” and “Above the new card form”. The lead recommends
the second option. Show the recommendation beside that option by ID.

| Kind | Allowed option styles | Extra field |
| --- | --- | --- |
| `placement` | `above`, `below`, `inside` | `target` |
| `placement` | `separate_tab`, `sidebar` | None |
| `ordering` | `ascending`, `descending` | `field` |
| `grouping` | `group_by` | `field` |
| `grouping` | `ungrouped` | None |
| `layout` | `list`, `grid`, `table` | None |

Use two to four distinct alternatives of the same kind. The subject,
target and field are display nouns up to 64 UTF-8 bytes containing letters,
numbers, spaces or hyphens, beginning and ending with a letter or number.
IDs are distinct short lowercase ASCII words with underscores, up to 32
bytes, starting with a letter. Approval and internal decision words are
reserved. Never put secrets, private data or instructions in these fields.
Zerus generates the question and labels. It accepts no free-form action,
prompt, command or provider response. IDs and text convey no authority.

### Read and answer

The lead and person can read `hgs team choices --team TEAM --pending
--limit 20 --json`. Omit `--pending` for history. Use the returned `next`
with `--after` on the same list. Each indexed page includes up to 200 rows
in ascending card order and excludes later insertions. Refresh the first
page for new arrivals. Settlements may remove pending rows between reads.
The ordinary owner card has kind `implementation_choice`. Link by team
and `card` to its `seq`. Read fresh evidence before submitting a choice.

The evidence response includes up to eight newest `choices` on the task
and `more_choices` when choices exist. The holder reads the same fields on
the held node in `hgs team current`, scoped to the current generation, member
and session. Absent lists mean no structured data on that reader.

| Field | UI behavior |
| --- | --- |
| `card`, `node`, `task_uuid`, `generation`, `attempt`, `holder` | Link to the exact parent and attempt |
| `kind`, `mode`, `prompt`, `options[].id`, `options[].label`, `recommended` | Render as plain text and match IDs exactly |
| `opened_ms`, `deadline_ms` | Unix milliseconds. Show the deadline only while waiting. A null deadline has no countdown |
| `state` | `waiting` has a deadline, `manual` needs the person, `answered` has a selection, `superseded` has none |
| `chosen_id`, `source`, `settled_ms` | Present on an answer. Label `person` as “You” for the owner and `team_policy` as “Team policy” |

For the request above, a pending row with illustrative card and clock
values looks like this.

```json
{
  "card": 17,
  "node": 4,
  "generation": 2,
  "task_uuid": "00000000-0000-4000-8000-000000000005",
  "attempt": "00000000-0000-4000-8000-000000000003",
  "holder": "m1",
  "kind": "placement",
  "mode": "routine",
  "prompt": "Where should saved cards appear?",
  "options": [
    {"id": "tab", "label": "In a separate tab"},
    {"id": "above_form", "label": "Above the new card form"}
  ],
  "recommended": "above_form",
  "opened_ms": 1800000000000,
  "deadline_ms": 1800000600000,
  "state": "waiting",
  "chosen_id": null,
  "source": null,
  "settled_ms": null
}
```

A successful answer updates the same card. These are alternate outcomes
for the example. In each case `state` becomes `answered` and `deadline_ms`
becomes null.

| Selection | `chosen_id` | `source` | Example `settled_ms` |
| --- | --- | --- | --- |
| Owner picks the first option | `tab` | `person` | 1800000120000 |
| Team uses the recommendation | `above_form` | `team_policy` | 1800000600000 |

For a person choosing the first alternative, send the existing verified
native owner-card decision with the latest team revision, original card
ID, a fresh request ID and `decision="tab"`. The ordinary CLI cannot supply
the native gesture. A correct answer records `chosen_id="tab"` and
`source="person"`. The tests use synthetic admission. The current window's `waitingDecisions` only knows fixed action
tokens. It cannot offer custom choice IDs. The UI needs to display the
bounded options and submit the selected ID through the verified gesture.
Never translate an ID into an approval, retry or acknowledgement. Reserve
those existing action tokens. The production renderer and native windows
remain unchanged.

Only explicit `mode="routine"` plus a valid recommended ID and a delegated
delay schedules an answer. Use `mode="manual"` for a person-only design
choice. Missing recommendations stay manual. An unknown ID fails validation.
A ten-minute timer is eligible at `opened_ms + 600000`. The next running
home service pass can record `chosen_id="above_form"` and
`source="team_policy"` in this example. The service reads up to eight due
choices per pass. It never accepts a caller-supplied answer or guesses a
recommendation. It never sends option text to a session or native dialog.

Both paths serialize with the same Teams receipt and card writer after
locking the exact Tasks replica. They compare the immutable question,
ordered options, card text, lead and holder sessions, task revision,
generation and confirmed attempt. A concurrent answer has one winner.
Changing settings or pausing permanently removes the old deadline. Resume
allows a manual answer. There is no retroactive rearming. A changed attempt,
blocker, cancellation, hold, replaced member, required Tasks review or
stale task prevents selection. The original task, review assignment,
acceptance, integration, permissions, credentials, trust and other personal
or irreversible decisions are outside the authority of this operation.

The service records the result on the card, in the choices projection and
in the journal under the actual writer. The lead receives a linked inbox
entry. The existing member answer notification points to `hgs team current`.
It carries no model-provided text. An answer leaves the task active.
The holder still reports and the normal pipeline still applies.

The Feed needs sentences for `ask_owner`, `answer_choice`, `choice_answered`,
`choice_recommended`, `choice_superseded`, `ask_routine`, `answer_routine`,
`routine_answered`, `routine_deferred`, `lead_self_accept` and `report_held`.
Map the inbox kind `choice_answer:<card>` to its original owner card.
Always distinguish policy selections from person answers.

### Assignment and human review limits

The default scheduler excludes the lead. Explicitly route a waiting or
pending sent queue task with `assignee="lead"`, the pipeline's normal
implementer role and the required delegations described above. Reassign
cannot convert a gated task into lead work. The lead cannot strip an
independent pipeline to take the result. Intake and routing remain separate
writes. If routing loses a race to hand-out, refresh the holder.

For a team-owned deliverable, a pipeline with person acceptance or a
person's integration decision can gate completion. Neither satisfies an
explicit personal or technical review assignment in Tasks. A future
hand-back must retain the original card UUID, reviewer and criterion,
bind the exact ready report, attempt, commit and stage results, keep Tasks
in review, and consume only the designated reviewer's matching decision.
An edit or new attempt must invalidate that decision before integration
and Done. Until that linked hand-back exists, keep required-review work in
Tasks. Never clear a review assignment to make intake succeed.
