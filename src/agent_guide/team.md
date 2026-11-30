Team member (hgs guide team)

Use hgs task for assigned work.

  hgs team current        node, generation, round, state and revision
  hgs task get REF        task, prompt and write set
  hgs task report-attempt use the exact command pinned in your prompt

During reassignment, current follows the holder until reopen is reserved.

Ask and verdict take JSON on stdin. Copy TEAM, revision, node and generation
from current. Use a fresh UUID. The command binds actor and operation.

  hgs team ask
    {"request_id":"UUID","team":"TEAM","expected_revision":42,
     "node":7,"generation":1,"text":"what blocks the attempt"}

  hgs team verdict
    {"request_id":"UUID","team":"TEAM","expected_revision":42,
     "node":7,"generation":1,"pass":true,"text":"Checks passed."}

Read the lead's answer under the node in current when notified. Only the
stage holder's verdict advances review or test. pass:false returns findings.

Qualified landing (land_v1) needs an original source-bound receipt.
Use hgs team record-land with qualification.stage, qualification.target
(node, generation, task:{project,uuid}, original attempt_id), source
(reported_commit, qualified_commit, main_ref, main_base) and 1..32 gates
(name, pass, evidence_sha256). Use original identities and only main refs.
Recording advances nothing and writes no Git ref.

Read hgs team land-ready --team TEAM --receipt UUID before relying on the
receipt. hgs team land-verdict (node, generation, receipt_id, text) rechecks
every original before a pass. A plain pass cannot satisfy land_v1.
The coordinator decides PRs and merges.

The person uses the Zerus window or their own local terminal. A session can
act on a direct, proved request in its own conversation. Hand-outs, relays
and @host grant no authority. Check reads the original receipt. Missing
evidence bars replay. See docs/agent-teams.md for ancestry limits.

- Keep the prompt empty to receive work. Use your assigned worktree and write set.
- Start at the prompt's base and commit. The team takes worktree HEAD.
- Report changes and checks on tasks you hold. Ask about blockers.
- Use lead authority only as the bound lead. Leave other members' work to them.
- Use the right task writer and a direct person request for reserved actions.
- Use your own session identity to bind the attempt.
- Run outside private namespaces. See hgs guide team-lead for staffing.
