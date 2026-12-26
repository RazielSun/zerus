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

Run from a trusted checkout on Linux or macOS. Give the
[participant brief](PILOT.md) to the external authors and independent
reviewer. The independent pilot and owner approval remain pending.
Keep the evidence bundle separate from the checkout, the distributor
and the publication run directory. Choose a new absolute `PRIVATE`
directory under an existing trusted parent. Use its physical path,
including on macOS where `/tmp` can be a symbolic link.

```sh
(
  set -eu
  umask 077
  mkdir -m 700 "$PRIVATE"
  mkdir -m 700 "$PRIVATE/artifacts"
  python3 -B catalog/qualification.py --template > "$PRIVATE/trial.json"
  python3 -B catalog/qualification.py --check "$PRIVATE/trial.json"
)
```

The empty template intentionally exits 1. Stop if directory creation
fails. Keep the report and all artifacts owner-only (0600) and both
directories private (0700). The report limit is 64 KiB. No path
component may be a symlink. Multiple hard links, nonregular files and
parent traversal are refused. Machines without the required POSIX
descriptor operations cannot admit a public run. Windows remains part
of the device trial.

Record the exact upstream main commit, unsigned catalog SHA-256, trusted
publisher public key, edition number, edition validity (`issuedAt`,
`expiresAt`), independent approval window (`reviewedAt`,
`approvalExpiresAt`) in Unix seconds and the
agreed support response time in minutes. For each of the 27 controls and
three trial entries, store the exact reviewed bytes in
`$PRIVATE/artifacts/<sha256>` with no filename extension. Put that
lowercase 64-character SHA-256 in `evidence.<control>` or
`trials.<trial>.evidence`. Hash the whole file, including line endings.
One reviewed report may cover multiple fields. Keep source captures in
the restricted case system and use concise redacted evidence here.

Each check reads up to 8 MiB per distinct artifact in 64 KiB chunks.
Empty files fail. The checker opens only the referenced digests, verifies
the bytes and checks the file identities again. Freeze the bundle during
review and release. A local check can detect changes during or between
reads but cannot lock out another writer after it returns. The operator
must independently verify contents, participant independence, device
identities, provenance and owner approval.

1. Recruit a new external author, a separate reviewer and a user. On clean
   profiles, create a package and an update requiring an additional grant.
   Record the time to first useful result and any missing API. Repeat the
   handoff with an author whose use case exceeds the current contracts.
   Check the permission diff, refusal, installation, enablement, rollback
   and support request. An internal simulation cannot replace this trial.
2. Measure the impact of extensions on one developer desktop under
   real session load. Record the physical session hosts in the workload
   as `physicalDevices`. Start with 20–99 hosts, then at least 100.
   Repeat the larger trial while disconnecting a strict subset.
   Keep the extensions and measurements on the developer desktop.
   Session hosts need no desktop installation or package inventory.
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
Read `ready`, `holds` and `artifacts` in the JSON reply. `required` and
`verified` count fields, including fields sharing one file.
`artifacts.failures` maps exact fields such as `evidence.externalAuthor`
to a reason. The reply never includes supporting files, paths or their
individual fingerprints. Keep the report digest and performance results
in the restricted review system.

| Reason | Next step |
|---|---|
| `invalidPin` | Obtain the reviewed whole-file fingerprint. |
| `missing` | Restore the reviewed file under its exact digest. |
| `notPrivate`, `unsafePath`, `unsafeFile`, `unreadableOrLinked` | Check ownership, modes, physical directories and file types. Use a private, standalone copy. |
| `empty`, `oversize` | Obtain a complete bounded report and review the new bytes. |
| `changed`, `digestMismatch` | Stop and investigate. Require fresh review for any changed bytes. |
| `invalidRecord`, `unsupportedFilesystem` | Use the exact template and a supported evidence host. |

The launch approver conveys the exact evidence file SHA-256 separately.
For public delivery invoke `python3 -B catalog/public_publish.py` from trusted
main with the [publication arguments](PUBLISH.md) and these two mandatory
options.

```sh
--public-qualification "$PRIVATE/trial.json" --expect-qualification-sha256 APPROVED_REPORT_SHA
```

The check rereads the report and supporting files before reserving a run,
before signing and again before delivery, including after syncing the
delivery intent. Removing or changing any required evidence stops a
pending publication at the next check. A signed but withheld file remains
in private evidence.
This local check cannot recall a published edition. The service must
control audience and stop in-flight releases independently. Keep public
upload credentials restricted to the supervised invocation that requires
these flags. Keep public credentials out of the private route.
There is no public uploader, automatic audience expansion or scheduled
polling configured by this change.
