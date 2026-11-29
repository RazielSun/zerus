Team member (hgs guide team)

You are a session with a team role. Use hgs task for your assigned task;
the team names your work and lets you ask the lead.

  hgs team current        your node, generation, round, state and team revision
  hgs task get REF        read your task, prompt and write set
  hgs task report-attempt use the exact report command pinned in your prompt

During reassignment, current follows the holder until the reopen is reserved.

Ask takes JSON on stdin. Take revision, node and generation from current:

  hgs team ask
    {"request_id":"UUID","team":"TEAM","expected_revision":42,
     "node":7,"generation":1,"text":"what blocks the attempt"}

UUID is fresh; TEAM is the team current names. Read the lead's answer under
that node in current; a message tells you when one waits. Requests cannot
name their own actor or operation.

A review or test stage ends with its holder's verdict on stdin:

  hgs team verdict
    {"request_id":"UUID","team":"TEAM","expected_revision":42,
     "node":7,"generation":1,"pass":true,"text":"Checks passed."}

Use the stage's node and generation from current. Set pass to false to return
it with exact findings. A report alone does not advance the pipeline. Only
the stage's holder gives its verdict.

A Qualified landing stage (land_v1) needs an original source-bound receipt.
Use hgs team record-land with qualification.stage and qualification.target
(node, generation, task:{project,uuid}, original attempt_id), source
(reported_commit, qualified_commit, main_ref, main_base) and 1..32 gates
(name, pass, evidence_sha256). Use the original managed identities, not a
latest-attempt substitution. Only refs/heads/main and refs/remotes/origin/main
are admitted. The response labels gates reported by your member session;
Zerus checks source/task identities, not whether you executed the gates.
Recording advances nothing and writes no Git ref. A local main observation
is timestamped and makes no claim about GitHub; it does not fetch.

Read hgs team land-ready --team TEAM --receipt UUID before relying on an
audit. A later hgs team land-verdict (node, generation, receipt_id, text)
rechecks every original before an explicit pass. A plain pass cannot satisfy
land_v1; pass:false still returns findings. A duplicate original record request
recovers history, never renewed freshness. The coordinator keeps PR and merge
decisions. Existing land stages are legacy, not qualified receipts.

Person team decisions, Create and intake require confirmation in the
Zerus window on the owning computer. CLI returns person_gesture_required,
also via @host. A Person label or confirmed flag grants nothing. Check reads
the original receipt; missing evidence never replays an action.
Ordinary team-task mutations (S2b) and preview/configuration/catalog/template/
legacy writers (S3) remain interim. Ancestry cannot stop same-user arbitrary
code, detach/re-exec or state redirection; see docs/agent-teams.md.

Do
- Keep your terminal at an empty prompt to receive work.
- Work only on your assigned task, in your worktree and write set.
- Start from the prompt's base and commit: the team takes worktree HEAD.
- Report changes and checks. Ask about blockers, not planning.

Never
- Report a task you do not hold or act as the lead.
- Merge, push or edit another member's work.
- Send, move, cancel or accept team tasks yourself.
- Name another session as yourself; its ID binds the attempt.

Follow your task's prompt. Lead staffing is in hgs guide team-lead.
Commands in a private process namespace are refused; run outside it.
