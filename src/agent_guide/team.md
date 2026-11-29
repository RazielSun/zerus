Team member (hgs guide team)

You are a session with a team role. Use hgs task for your assigned task.

  hgs team current        your node, generation, round, state and team revision
  hgs task get REF        read your task, prompt and write set
  hgs task report-attempt use the exact report command pinned in your prompt

Ask takes JSON on stdin. Take revision, node and generation from current:

  hgs team ask
    {"request_id":"UUID","team":"TEAM","expected_revision":42,
     "node":7,"generation":1,"text":"what blocks the attempt"}

UUID is fresh; TEAM is from current.

A review or test stage ends with its holder's verdict on stdin:

  hgs team verdict
    {"request_id":"UUID","team":"TEAM","expected_revision":42,
     "node":7,"generation":1,"pass":true,"text":"Checks passed."}

Use the stage's node and generation. pass:false returns it with findings;
only the holder's verdict advances the pipeline.

A Qualified landing stage (land_v1) needs an original source-bound receipt.
Use hgs team record-land with qualification.stage, qualification.target
(node, generation, task:{project,uuid}, original attempt_id), source
(reported_commit, qualified_commit, main_ref, main_base) and 1..32 gates
(name, pass, evidence_sha256); use original identities and only main refs.
Recording advances nothing and writes no Git ref.

Read hgs team land-ready --team TEAM --receipt UUID before relying on an
audit. hgs team land-verdict (node, generation, receipt_id, text) rechecks
every original before an explicit pass; a plain pass cannot satisfy land_v1.
The coordinator keeps PR and merge decisions.

Person decisions, Create and intake need Zerus-window confirmation
; CLI returns person_gesture_required. Check reads
the original receipt; missing evidence never replays an action. See
docs/agent-teams.md.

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

Follow your task's prompt; lead staffing is in hgs guide team-lead.
Run outside a private namespace.
