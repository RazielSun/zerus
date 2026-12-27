Extension authoring (hgs guide extension)

Work offline in an empty directory. Packages select built-in views and cannot read
messages or run code. Use fresh output paths.

  hgs extension create ember.watch inspector > starter.json
  hgs extension dev starter.json
  hgs extension validate starter.json

Starters include overview (default) and background. Dev shows synthetic data.
Validate returns JSON with permissions, slot APIs and digest.

  hgs extension describe
  hgs extension schema --draft

Expect apiVersion 1. Read sdk, queries, activity, limits, examples.first and examples.update.
Read coverage and dataUse for each query. Overview totals cover all computers.
Offline counts sessions on computers without fresh status data. Background respects
Sessions filters. Inspector cards use the selected session.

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
