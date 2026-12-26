# Closed pilot and public catalog admission

The public launch decision is **hold**. Use the existing [independent
release process](PUBLISH.md) for private tests. A passing automated check
alone grants no authority to open a service.

## Public catalog terms

The first public group accepts only reviewed data packages for supported
desktop contracts. Executable packages, external provider binaries and
custom readers are outside this group. Authors retain their rights and
supply a distribution license, verified support route, source and a
reproducible manifest. Decline an entry when redistribution is unclear.
Use the [publisher process](PUBLISHERS.md) for changes of ownership,
suspension, appeal or retirement. Retired names stay reserved.

Only public package metadata, release artifacts and review records belong
in the repository. Keep decisions and releases for the lifetime of the
catalog so older clients and operators can verify history. Never include a
reporter's identity or raw device evidence in a public decision. Keep case
files in the restricted support system. The operator records the retention
deadline, access list and deletion receipt there before closing a case.
Use the [private reporting route and emergency journal](../docs/extension-incidents.md).
Announce end of support before retirement and identify the final supported
version, replacement and any outstanding blocks.

## Collect evidence

Run from a trusted checkout. Keep evidence outside the checkout in a
private directory. Generate a template with no pre-approved controls.

```sh
python3 -B catalog/qualification.py --template > "$PRIVATE/trial.json"
python3 -B catalog/qualification.py --check "$PRIVATE/trial.json"
```

Record the exact upstream main commit, unsigned catalog SHA-256, trusted
publisher public key, edition number, edition validity (`issuedAt`,
`expiresAt`), independent approval window (`reviewedAt`,
`approvalExpiresAt`) in Unix seconds and the
agreed support response time in minutes. Enter the SHA-256 of each reviewed
artifact under its corresponding evidence key. A single report can cover
several controls. The checker validates the shape, pin format, limits and
consistency. The operator must independently verify artifact contents,
participant independence, device identities, provenance and owner approval.

1. Recruit a new external author, a separate reviewer and a user. On clean
   profiles, create a package and an update requiring an additional grant.
   Record the time to first useful result and any missing API. Repeat the
   handoff with an author whose use case exceeds the current contracts.
   Check the permission diff, refusal, installation, enablement, rollback
   and support request. An internal simulation cannot replace this trial.
2. Record [fleet observations](../docs/extension-fleet.md) for physical
   desktops. The proposed pilot uses 20–99 devices first, then at least
   100. Repeat the larger trial while disconnecting a strict subset.
   Include existing and current supported versions, Arch, Mac and Windows.
   Exercise keyboard navigation, screen reader, contrast, zoom and long
   translations. Report inaccessible controls and unresolved failures.
3. For each trial replay one workload twice on the same roster for the
   same duration, with optional extensions disabled and enabled. Keep the
   capture method, sampling interval and workload digest with the evidence.
   Record input p95 in milliseconds, missed frame count, bytes read and
   written, peak memory bytes, network bytes and error count. Compare
   absolute increases against the team's pre-agreed budgets. No automatic
   budget or exception applies when data is missing.
4. Stop the mirror, test the local copy, decline an update, interrupt the
   writer, restore all checkpoint files, apply a signed emergency block
   during review and clear a false alarm. Confirm the corrected release
   and verify active sessions and drafts. Reproduce the first independent
   release from the exact reviewed source.
5. Assign named primary and backup responders privately. Verify the support
   channel, response time, mirror state, backup recovery and independent
   signing access. Rehearse a restricted cohort at the distributor before
   expanding access. Record stop, restoration and post-recovery verification.
   The owner reviews the findings and signs off on the exact candidate.

A missing control, overdue review, identity discrepancy, budget overrun,
unresolved emergency or unconfirmed permission change means **hold**.
Keep the distributor closed and investigate. For a live incident pause
new distribution at the service, preserve evidence and notify affected
operators. Publish a new reviewed decision for recovery. Never retry
unknown delivery automatically. Resume the restricted cohort first.

## Enforce an approved decision

The operator selects `decision` equal to `open` only after explicit approval.
A report exits 0 when complete, 1 for a hold or 2 for invalid evidence.
The launch approver conveys the exact evidence file SHA-256 separately.
For public delivery invoke `python3 -B catalog/public_publish.py` from trusted
main with the [publication arguments](PUBLISH.md) and these two mandatory
options.

```sh
--public-qualification "$PRIVATE/trial.json" --expect-qualification-sha256 APPROVED_REPORT_SHA
```

The check runs before reserving a run, before signing and again before
delivery including after syncing the delivery intent. Removing or changing the report stops a pending publication
at the next check. A signed but withheld file remains in private evidence.
This local check cannot recall a published edition. The service must
control audience and stop in-flight releases independently. Keep public
upload credentials restricted to the supervised invocation that requires
these flags. Keep public credentials out of the private route.
There is no public uploader, automatic audience expansion or scheduled
polling configured by this change.
