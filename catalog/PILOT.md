# External author pilot

**Recruitment pending.** This is a brief for a closed trial. Keep the
public launch on hold until independent participants complete the work,
operators verify the evidence and the owner approves the exact release.
An internal rehearsal can test these instructions. It cannot supply an
external author's result or an independent review.

## What the organizer provides

Arrange separate participants for a first-time external author, a second
author who needs an unsupported feature, an independent reviewer and a
desktop user. Agree on a private return channel, case code, retention
deadline and support response time. Give participants a disposable test
profile with synthetic sessions, the candidate desktop and CLI, the
[author guide](../docs/extension-author.md) and this brief. Record the
reviewed build and API versions. Keep identity and independence checks
in the restricted case system.

No signing key, live profile, remote login or public upload is needed.
Agents may do the work under the participant's direction. Record where
help was needed. Leave sensitive data, user account names, machine
identifiers, access tokens and conversation text out of returned files.

## Author assignment

Start a timer. A shift lead wants to see sessions that need attention
and sessions that have no recent status. Deliver a local package for
Overview. In a second version add a Sessions filter for background work.
Choose your own package ID in the test namespace the organizer supplied.
Do the work using the installed CLI in an empty directory.

1. Read `hgs guide extension` and `hgs extension describe`. Create two
   drafts with versions 1.0.0 and 1.1.0. Stop at an unsupported author API
   or slot requirement and report the gap. Save both source drafts.
2. Run each command below separately. Inspect the result and exit code
   before continuing. Record the time to the first useful preview.

   ```sh
   hgs extension compose first.draft.json > first.json
   hgs extension review first.json > first.review.json
   hgs extension compose update.draft.json > update.json
   hgs extension review first.json update.json > update.review.json
   hgs extension template > proposal.md
   ```

3. Describe what changed and justify each new permission. Complete the
   proposal with the license, source, expected behavior, supported APIs,
   support route and rollback steps. Give the reviewer the drafts,
   manifests, reviews and proposal privately. Convey the two reviewed
   `preview.digest` values independently. Do not send a local profile.

**Second author assignment.** Try to show the last hour's tool failure
rate across several sessions as one Overview counter. Identify the first
missing API with `hgs extension describe`. If unavailable, supply a
minimal synthetic input, expected result, exclusions, desired permission
and behavior at zero outcomes. Explain what you would need to ship.
Document unsupported requests even when a narrower preview succeeds.

## Independent review and desktop trial

The reviewer reconstructs both manifests from the drafts in a separate
directory, compares the results with the submitted files and independently
runs `hgs extension check --expect-sha256 HEX FILE` for both canonical
digests. Run `hgs extension review first.json update.json` and compare
the requested change with `update.permissionsAdded` and
`handoff.grants`. Record mismatches and questions. Reject extra access.
Return a reasoned decision to the organizer independently of the author.

The user starts with the clean profile. Follow the
[desktop trial](../docs/extension-author.md#test-installation-and-rejection).
Verify disabled installation, explicit enablement and the expected
Overview counts. Decline the update once and verify the first version
still works. Review the additional grant, accept the update, confirm
it starts disabled, enable it and exercise the new filter. Roll back
and check the earlier package and its activation state. Confirm sessions
and drafts survived. Submit a synthetic support case through the private
route and record the time to acknowledgement.

## Return one short report per role

Use the following fields. Record a blocked step as blocked and identify
the last completed step. Include redacted screenshots only when they help
explain a finding.

| Field | Record |
|---|---|
| Trial | Case code, role, date, candidate, OS, API versions and clean-profile status |
| Task | Requested outcome, elapsed time to first useful result and assistance received |
| Evidence | Package ID, versions, canonical digests, new permission and reviewer decision |
| Observations | Steps, expected and actual outcomes, errors, declined actions and rollback result |
| Follow-up | Missing API or defect, minimal synthetic reproduction, support acknowledgement time |

The organizer checks provenance and redaction, then keeps the reviewed
reports under `externalAuthor`, `missingApi`, `independentReviewer` and
`cleanUserProfile` in the [private evidence bundle](QUALIFICATION.md).
An observed refusal, successful update or support exercise may support
other controls only after separate review. Keep `decision` at `hold`
while any participant, required trial or approval is outstanding.
