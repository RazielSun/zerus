# Publisher decisions

The [registry](publishers.json) records who may propose releases for each
namespace in this repository. Only an active owner's or maintainer's
account may submit package changes. Review each release separately. A
registry decision never installs a package, signs a file, changes a
desktop trust pin or gives access to a signing service.

The first entry preserves the existing [Kiln catalog](https://github.com/ufna/zerus/commit/243afbd61f78711f283f1f4997f46d0693edbe40)
under the repository owner's GitHub account. This is a one-time migration
without a claim of independent review. There is no second bootstrap.

## Register a name

1. Pick a free namespace following the [catalog rules](README.md).
   Collect a public reference to the project, a support route and evidence
   that the submitting account controls the project. The project owner can,
   for example, publish a reviewer's challenge on an established project
   site and respond through an independently located support channel.
2. Ask the triaging maintainer to assign an independent reviewer. Agree on
   an issue or PR in this repository for the public decision. Keep private
   correspondence, credentials and incident details out of Git and public
   discussion. Record how the reviewer checked ownership and contact.
3. Open a separate PR that appends one event to `events` in
   `catalog/publishers.json`. Use the latest main as the base. Keep every
   earlier event, including its evidence and reason. Wait for approval and
   integration before submitting a release. If another claim lands first,
   recheck the name and resolve the conflict before resubmitting.

Example with synthetic identities and a placeholder issue number

```json
{
  "action": "register",
  "namespace": "ember",
  "actor": "alex",
  "subject": "alex",
  "subjectId": 10,
  "reviewers": ["nora"],
  "evidence": "issue:42",
  "reason": "Verified project control and support contact"
}
```

`actor` is the PR opener. `subject` identifies the affected account.
Use lowercase GitHub handles without the leading at sign. Use the account's
positive numeric GitHub ID for `subjectId` (up to 9,007,199,254,740,991).
Keep the recorded ID when removing an account or changing its status,
even if the login has been reassigned. Specify an existing `issue:N` or
`pr:N` in this repository and a single-line reason of 1–512 printable
characters without angle brackets or surrounding whitespace.

## Check the exact revision

The reviewer checks the referenced evidence independently. A syntactically
valid reference alone proves nothing. Verify the GitHub account ID and
handle against the proposed grant or the protected registry. Recheck
ownership, account identity and the support route before accepting a
release. A renamed or recycled login is reason to pause and investigate.
An account ID stays with the original account across renames.

List the assigned reviewers in sorted order, with up to 16 distinct
handles. Require approval of the final revision from each listed
reviewer. Exclude the actor, recipient, current owner and all current
maintainers, including alternate names for those accounts. Follow the
[review process](../CONTRIBUTING.md#extension-submissions) for changes,
rejections and fresh review. The reviewer records the decision, reason
and exact revision in the PR. To appeal, cite that decision, add new
evidence and request a different independent reviewer.

The Python module replays bounded, duplicate-free JSON supplied by the
caller. `load` validates the journal. `transition` compares a single new
event with the protected base and checks the actor and reviewers.
`reviewers=None` is a proposal preflight only. For admission use verified
approvals from the review service. The caller must match numeric account
IDs separately. `can_publish` checks the role for a handle and
`accounts` supplies the corresponding IDs. Treat an unavailable identity,
unverified reference or missing approval as a hold.

## Change access

Each action requires one independent approval unless the table specifies
two. Every decision is scoped to its namespace.

| Action | Who submits | Subject and effect |
| --- | --- | --- |
| `register` | Prospective owner | Self. Reserve an unused name and activate it. |
| `grant` | Owner | New maintainer. Allow release proposals while active. |
| `revoke` | Owner or departing maintainer | Existing maintainer. Remove access, including during a freeze. |
| `freeze` | Owner or dispute reporter | Current owner. Pause all releases. A third-party request requires two independent approvals. |
| `reinstate` | Owner | Current owner. Resolve the dispute and reactivate remaining grants. |
| `transfer` | Owner | New owner. Require two independent approvals and evidence of the successor's acceptance. Clear all maintainer grants and preserve any freeze. |
| `retire` | Owner | Current owner. End support while active, clear all grants and permanently reserve the name. |

Review current grants again before reinstatement. Recheck open submissions
against the latest protected base after any access change. If an owner
cannot be reached or identity is disputed, freeze publication pending
independent resolution. The registry has no owner recovery override.

Coordinate key custody separately. A [planned key change](../docs/extensions.md#dated-editions-and-planned-key-changes)
uses an edition signed by both keys. For a lost or compromised key, pause
publication, report privately and establish trust again through a verified
recovery path. A transfer or new registry entry cannot recover a lost
publisher key. Retirement leaves installed copies and the catalog history
intact. Issue any needed withdrawals before ending support.
