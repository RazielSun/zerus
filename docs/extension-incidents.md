# Extension incidents

## Report privately

In **Settings → Extensions → My extensions**, expand the installed package
and open **Report a safety issue**. Review the ID, version and SHA-256. A
package name can disclose a private project. Copy the report only if you
can share these fields. Zerus never sends it. Share it through a verified
private publisher channel. For violations affecting Zerus use the
[private report form](https://github.com/ufna/zerus/security/advisories/new)
and follow [the security policy](../SECURITY.md). Do not attach account
details, session text, source addresses, profiles, logs or runtime state.

The responder assigns a case number, independently reproduces the issue
on synthetic data, checks the exact canonical package digest, informs
the publisher privately and records the next response time. Keep personal
details, reproduction material and correspondence in the restricted case.
Escalate a disputed decision to a different reviewer. Record the original
case, the evidence considered and the outcome. Communicate a fixed release
or a correction to affected operators and the reporter. Close only after
a fresh check on affected desktops. Reopen if the symptom persists.

## Choose a response

| Action | Who decides | Result |
| --- | --- | --- |
| Stop new releases or end support | [Registry reviewers](../catalog/PUBLISHERS.md) | Freeze or retire a publisher. Already installed packages stay on disk. |
| Withdraw an offer | Publisher | Remove an offer and warn about the specified copy. An advisory alone still permits a reviewed rollback. |
| Block an exact copy | Operator and independent safety reviewer | On enrolled desktops, prohibit install, update to that copy, enable and rollback. A different digest or version is evaluated separately. |
| Clear a block | Same two authorities after fresh review | Append a correction. The package stays in its current state. |

Administrators distribute journals manually for this closed pilot. A
desktop that has not received a decision cannot enforce it. Applying a
block leaves enabled copies running. Ask the user to disable an affected
copy or replace it with a reviewed fixed version. No remote stop or key
rotation is implied by a publisher decision. If either safety key is lost,
suspend distribution and arrange verified administrative recovery. There
is no reset command that drops the profile's key pins.

## Issue a decision with an agent

Use separate custodians for the operator and reviewer. Supply the two
Ed25519 public keys independently of the bulletin. Use lowercase hex for
keys and signatures. Keep secrets in the external signing helpers.
Start with a bounded JSON draft. Replace every placeholder before signing.
Use Unix seconds and the package digest from the validated manifest.
The decision time must be positive, ordered and no later than issuance.
The admission window is at most 30 days.

```json
{
  "schema": 1,
  "issuedAt": 1800000000,
  "expiresAt": 1800086400,
  "events": [
    {
      "case": 37,
      "at": 1800000000,
      "id": "ember.outcomes",
      "version": "1.0.0",
      "digest": "REPLACE_WITH_EXACT_CANONICAL_PACKAGE_DIGEST",
      "action": "block",
      "reason": "integrity"
    }
  ]
}
```

Every subsequent draft has a strictly later issuance time and retains
the complete ordered prefix. Reasons for `block` are `safety`, `privacy`
and `integrity`. To correct a mistake append `clear` with `false-alarm`
or `resolved` for exactly the same case, ID, version and digest. A safe
replacement usually needs no clearance of the old copy. The pilot allows
128 entries and 48 KiB, reserving one correction per open case within
that entry limit. Plan a reviewed migration before exhausting
the bound. History cannot be discarded to make space.

Each custodian reviews the same draft digest and invokes their own helper
with the same key order. It reads the domain-separated payload on stdin
and returns one 128-character lowercase hex signature. The helper
receives no login environment. Never derive paths or trust inputs from a
download. The seal command verifies both signatures.

```sh
hgs extension digest draft.json
hgs extension incidents sign draft.json --operator OP --reviewer REV --expect-sha256 DRAFT_SHA --signer ABSOLUTE_HELPER
hgs extension incidents seal draft.json --operator OP --reviewer REV --expect-sha256 DRAFT_SHA --operator-signature OP_SIG --reviewer-signature REV_SIG > signed.json
hgs extension digest signed.json
```

Archive every signed file and both independent approvals privately.
Share the current file pin through an authenticated channel separate from
the file. The first successful apply enrolls both keys in the selected
desktop profile. Verify currentness independently before first use.
A local agent can act on the profile owner's delegated authority. Never
authorize first enrollment from a package recommendation.

```sh
hgs extension incidents status
hgs extension incidents review signed.json --operator OP --reviewer REV --expect-sha256 FILE_SHA --revision R
hgs extension incidents apply signed.json --operator OP --reviewer REV --expect-sha256 FILE_SHA --revision R
hgs extension incidents status
```

Use the revision from status. Review projects both installed and rollback
copies at that revision. Apply rechecks the signatures, time window, key
pair, complete journal prefix and package revision in the native client.
A concurrent package change or another decision invalidates a preview.
An unknown result requires a fresh status read. Never retry automatically.
An older desktop that cannot interpret the journal refuses the enrolled
store. Upgrade it before using the profile. Restore the package file,
checkpoint and lock together from a current trusted backup.

**Settings → Extensions → Updates** shows the last accepted journal,
local verification time, decisions and affected copies. These are local
observations. Refresh before expiry and when a client reconnects. Expiry
prevents new admission and never removes an existing block. Removing a
package, changing its publisher key or importing a profile cannot clear
the journal. After reconnecting, check the last verification time in
**Updates**. For an unknown outcome, read `hgs extension incidents status`
on this computer before considering another action.
