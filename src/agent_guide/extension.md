Extension authoring (hgs guide extension)

Use fresh paths in an empty directory. Data packages select built-in
views. They cannot read messages or run code.

  hgs extension create ember.watch inspector > starter.json
  hgs extension dev starter.json
  hgs extension validate starter.json
  hgs extension describe
  hgs extension schema --draft

Starters include overview (default), background, inspector, teams, board,
workflow and studio. See sdk.board.engine.
Dev previews synthetic data. Validate returns permissions, slot APIs and digest.
Expect apiVersion 1. Read sdk, queries, activity, limits, examples.first and
examples.update. Check coverage and dataUse before promising behavior.
Overview covers all computers. Offline includes missing or stale reports.
Background respects Sessions filters. Inspector uses the selected session.
Teams shows progress for one selected phase with Agent Teams preview on.
It needs a complete live snapshot and cannot read task text or edit the team.

Save this UTF-8 draft as first.draft.json. Use your own namespace before sharing.
  {"id":"ember.watch","version":"1.0.0","contributes":[{"id":"now","query":"overview.attention/1"}]}

Use 1 to 4 distinct queries and unique contribution IDs. Supply rules for
activity.groups/1 only. Compose derives slots, scope, features and permissions.
Use - for a single stdin input. Report missing queries with synthetic examples.

  hgs extension compose first.draft.json > first.json
  hgs extension validate first.json
  hgs extension draft first.json > next.draft.json

Keep the ID and API floors. Set version to 1.1.0 and append
{"id":"jobs","query":"sessions.background/1"} to contributes in next.draft.json.

  hgs extension compose next.draft.json > next.json
  hgs extension review first.json next.json
  hgs extension submit next.json --previous first.json > proposal.json

Check update.permissionsAdded and explain handoff.grants. Omit --previous on a
first release. Submit prepares a local proposal. On exit 1 or 2 read stderr
JSON. On 3 read stdout and stop. Never lower minimums to bypass a rejection.

See hgs guide extension-submit for PRs and hgs guide extension-delivery for
delegated signing, publication and installation. Keep keys out of chat.
Run hgs guide extension-runtime for boards, team workflows and jobs.
Read hgs guide extension-wasm for executable metrics.
