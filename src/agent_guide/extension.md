Extension authoring (hgs guide extension)

Work offline in an empty directory. Catalog packages select built-in views and cannot read
messages or run code. Use fresh output paths.

  hgs extension create ember.watch inspector > starter.json
  hgs extension dev starter.json
  hgs extension validate starter.json

Starters include overview (default), background, inspector, teams and board. Dev shows synthetic data.
Validate returns JSON with permissions, slot APIs and digest.

  hgs extension describe
  hgs extension schema --draft

Expect apiVersion 1. Read sdk, queries, activity, limits, examples.first and examples.update.
Read coverage and dataUse for each query. Overview totals cover all computers.
Offline counts sessions on computers without fresh status data. Background respects
Sessions filters. Inspector cards use the selected session.
Teams shows progress for a single selected phase with Agent Teams preview on.
It uses only a complete live snapshot. It cannot change the team or read task text.

Use hgs extension create ember.board board for a workspace page and a session tab.
For the page alone compose a draft with just board.tasks/1. Add board.assigned/1
for an exact machine + conversation UUID binding. No grants to native Tasks or agents.
Read hgs extension board --describe for actions, examples, errors and recovery.
Use hgs extension board --check FILE for offline syntax checks without a profile.
Use hgs extension installed for packageRevision and enabled digest. Use list for
board revision. Run hgs extension board - with one JSON request on stdin.
Use a fresh requestId per decision. On an uncertain result read receipt and history.
Never repeat an uncertain write. Resume events from next or the drained revision.

For a portable phase draft, inspect hgs extension plan --describe and run
hgs extension plan FILE --next-node N. This only previews. Read hgs guide
team-planning before proposing a reviewed draft to a live team.
For one team decision use hgs extension propose --describe. Pin the selected
provider and its task independently. Compare the team, revision, node and
generation with fresh team evidence. Inspect the reason and the candidate.
Only an authorized lead can issue the real command after review. Never copy a
request ID from an extension. Stale evidence requires fresh review.

For a one-time raw Wasm metric inspect hgs extension run --describe.
For a locally installed executable metric inspect hgs extension wasm --describe.
Check supported, the exact grant and the reviewed raw SHA-256 before pack.
Use wasm check FILE to verify the canonical package digest against trusted
instructions. Use wasm list for the current revision. Install and update
start disabled. Enable separately with the pinned digest and new revision.
Run by ID with that digest, grant and matching aggregate inputs. Review
each update again. Never replay an uncertain write. Catalog manifests never
grant execution or access to team records.

Report missing queries with a synthetic example. Never invent queries or broaden access.
Save this UTF-8 draft as first.draft.json. Use your own namespace before sharing.

  {"id":"ember.watch","version":"1.0.0","contributes":[{"id":"now","query":"overview.attention/1"}]}

Use 1 to 4 distinct queries and unique contribution IDs. Supply rules for activity.groups/1
only. Compose derives slots, scope, features and permissions. Use - for one input on stdin.

  hgs extension compose first.draft.json > first.json
  hgs extension validate first.json
  hgs extension draft first.json > next.draft.json

Keep the package ID and any explicit API floors. Set version to 1.1.0 and
append {"id":"jobs","query":"sessions.background/1"} to contributes in next.draft.json.

  hgs extension compose next.draft.json > next.json
  hgs extension review first.json next.json
  hgs extension submit next.json --previous first.json > proposal.json

Check update.permissionsAdded for sessions.view.render/1. Explain each grant using
handoff.grants. Submit prepares a local proposal. Omit --previous on a first release.

Check every exit code. On 1 (invalid input or I/O) or 2 (usage), read JSON stderr.
Use path and hint to fix the input. On 3 inspect stdout and stop. A newer slot
API is required. Never lower minimums to bypass a rejection.

For catalog PRs run hgs guide extension-submit. For delegated signing, publication
and installation run hgs guide extension-delivery. Keep keys out of chat.
