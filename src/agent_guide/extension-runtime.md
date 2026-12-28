Boards, jobs and team workflows (hgs guide extension-runtime)

Use hgs extension create ember.board board for a workspace page and a
session tab. Use just board.tasks/1 for the page alone. Add board.assigned/1
for an exact machine + conversation binding. No grants to native Tasks or agents.

  hgs extension board --describe
  hgs extension board --check FILE
  hgs extension installed
  hgs extension board -

Check validates syntax offline. Read the enabled digest and packageRevision
from installed. Use list for board revision. Send one JSON object on stdin.
Use a fresh requestId per decision. On an uncertain result read receipt and
history. Resume events from next or the drained revision. Never replay a write.

Use hgs extension create ember.workflow workflow for a policy with two
rounds. When list has workflow, create requires stages in the exact order
of workflow.stages[].id. Never send workflow, round or escalated as inputs.
Each task keeps its original rules after an update. Read the row before
review. Return follows onReturn and starts a new round. At maxRounds
it escalates instead. A lead must reassign to restart from the first stage.
Receipts show the reviewed stage and round, then nextStage and nextRound.

On a protected board pass a token only in private stdin. Protect and grant
return it once. Keep tokens out of logs. Pin stage and attempt for protected
or staged decisions. A submitter cannot accept or return their own report.

  hgs extension board --remote ALIAS -
  hgs extension board --replica NAME -
  hgs extension board --offline NAME

Choose a configured SSH peer and a protected board for remote work. Start a
replica with sync after 0. Check resume.epoch and resume.after. Read the local
copy offline. Revoking a grant does not erase existing copies.

  hgs extension runner --describe
  hgs extension runner --draft FILE --sha256 HEX

Pass one job claim on stdin. Pin the exact local draft bytes including
newlines during enqueue and claim. Use a fresh requestId and current job
revision. The runner composes and validates offline. No scripts or publishing.
After an unknown outcome read jobs with the job ID. Never retry on expiry.

For a portable phase draft inspect hgs extension plan --describe and run
hgs extension plan FILE --next-node N. This only previews. Read hgs guide
team-planning before proposing a reviewed draft to a live team.
For one team decision use hgs extension propose --describe. Pin the selected
provider and task independently. Compare the team, revision, node and generation
with fresh team evidence. Inspect the reason and candidate. Only an authorized
lead can issue the real command after review. Never copy a request ID from an
extension. Stale evidence requires fresh review.
