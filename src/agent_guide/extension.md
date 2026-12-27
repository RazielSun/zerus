Extension authoring (hgs guide extension)

Work in an empty directory. No account or network is needed. Packages select built-in
views and cannot read messages or run code. Use fresh output paths. Try a starter first.

  hgs extension create ember.watch inspector > starter.json
  hgs extension dev starter.json
  hgs extension validate starter.json

Default starter is overview. Use background for a session list. Dev shows synthetic
results once. Validate returns review JSON with permissions, slot APIs and digest.

  hgs extension describe
  hgs extension schema --draft

Expect apiVersion 1. Read sdk, queries, activity, limits, examples.first and examples.update.
If a query is missing, describe the gap with a synthetic example in the proposal.
Never invent queries or broaden access. To customize a package, use a draft like this.
Save it as first.draft.json in UTF-8. Choose your own namespace before sharing.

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
