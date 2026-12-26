# Legacy offline package reports

Existing scripts can still use `hgs extension fleet` and
`hgs guide extension-fleet`. The author API marks these commands
`compatibilityOnly`. They compare files locally. They cannot enroll
computers or change installed packages. The desktop has no device
administration panel.

For everyday use, open **Settings → Extensions → Profiles** and choose
**Review changes** to check [package requirements on this computer](extensions.md#save-and-share-an-extension-profile).
Use **Updates** for local safety decisions.

## Collect one snapshot per desktop

In **Settings → Extensions → Profiles**, export one schema 2 profile
containing package references. The example
[Studio profile](../client/src/extensions/examples/profiles/studio.json)
uses two packages. A schema 1 profile has no package requirements.

Keep a private roster of expected clients. Each label names one desktop
**and its selected local profile**. An agent's SSH host can be a different
machine. Never deduce installed packages from the places where sessions run.
Use a separate alias for each desktop profile. Device, client and group
labels use 1 to 40 lowercase ASCII letters, digits and internal hyphens,
starting with a letter. Keep personal names, account names, addresses,
credentials and filesystem paths out of labels.

On each authorized desktop, with its normal local account and a fresh
private output file, run the following command and check the exit code.

```sh
hgs extension fleet snapshot desk-a > desk-a.json
```

This asks the local desktop for package and incident status in one read.
The snapshot contains the alias, capture time in Unix seconds, the same
inventory fields as `hgs extension installed`, and the last local incident
check time and exact active blocks if a policy exists. It excludes the
signed journal, incident details, account data and session content. A
failed or unknown response leaves the client unverified. Discard partial
output. Collect no credentials or runtime directories.

The snapshot is an observation supplied by the operator. Its label,
clock and contents have no independent authentication. Verify device
identity and profile selection through your trusted collection channel.
Protect report files as private inventory. Do not upload them to the
catalog, a public issue or source control.

## Build a report

Start with the complete expected roster in `roster.json`. Leave each
unavailable client in the list. Only a client declared as `desktop`
can satisfy package requirements.

```json
{
  "schema": 1,
  "maxAgeSeconds": 3600,
  "devices": [
    {"device":"desk-a","group":"pilot","client":"desktop"},
    {"device":"desk-b","group":"pilot","client":"desktop"},
    {"device":"desk-c","group":"later","client":"desktop"},
    {"device":"host-a","group":"later","client":"agent"},
    {"device":"phone-a","group":"later","client":"mobile"}
  ]
}
```

For each successful collection, attach the complete snapshot object to
its matching row under `snapshot`. For example, the following local
command attaches only the first result and retains missing devices.

```sh
jq --slurpfile a desk-a.json '.devices[0].snapshot = $a[0]' roster.json > fleet.json
hgs extension fleet compare profile.json fleet.json > page-1.json
```

An optional top-level `publishers` array binds additional publisher
requirements to individual package IDs. Each entry has exactly `id`
and `key`. Use the lowercase 64-digit public key verified independently
for that package. Supply at most one pin per desired package. An unsigned
installed copy or a different key fails a declared pin. Unpinned references
compare by ID, version, digest and ordered permissions only. A matching
name cannot establish authorship.

The profile is limited to 16 KiB, the fleet file to 4 MiB and 256 clients,
a snapshot to 64 KiB, and the maximum age to 1 through 86,400 seconds.
Use regular local UTF-8 files. Split larger inventories into disjoint
rosters. Group and device identities must stay stable. Duplicate devices
invalidate the file. The report returns at most 16 devices in roster order.
For every non-null `nextPage`, use the same files and the first report's
`sha256` to read the next page. For example, after a first page of 16
devices with more results, run the following command.

```sh
hgs extension fleet compare profile.json fleet.json --page 2 "$(jq -r .sha256 page-1.json)"
```

The continuation pin binds both exact input files, including whitespace.
Changed input requires a new comparison starting at page 1. Freshness
is checked on every invocation, so an observation may age out between
pages. The pin is a consistency check, never proof of device identity.

## Review a pilot

```sh
hgs extension fleet plan profile.json fleet.json pilot
```

This selects exactly one named group of 1 to 16 clients, regardless of
roster position. An absent or larger group fails. The entire group fits
on one page. There is no wildcard, remote write or automatic retry.
Exit 0 means the comparison ran. Inspect every device before acting.

| Device state | What to do |
| --- | --- |
| `match` | Required references match enabled, compatible copies. Check any `extra` packages separately. |
| `review` | Examine missing, older or disabled copies. Check target compatibility, publisher and permission changes using the actual proposed package. |
| `hold` | Resolve unavailable, stale, future, unsupported or mismatched evidence first. Check capacity, incompatible copies, withdrawals, blocks and conflicting versions or publishers. |

`pageCounts` counts devices, while `pageReview` counts potential changes on
reviewable devices. Neither authorizes a rollout. Check `packages` for exact
desired versions, permissions and digests, including `targetBlocked` even
for an absent copy. Each observed item carries its own incident and
rollback state. `incidentCheckedAt` is the latest local admission time,
not evidence that a remote feed is current. No incident policy is reported
as null. A withdrawal places the device on hold for manual review.
A mandatory block must be resolved through the incident process.
When the publisher has withdrawn the exact rollback copy, current
exporters include `rollbackWithdrawn: true`. The installed copy can
still match. Absence of the field means no such advice was reported.
Older exporters did not check this condition. Recollect with a current
exporter before reviewing a rollback. A strict older reader may put a
snapshot with this field on hold as unsupported.

Personal preferences and extra packages remain untouched. This comparison
cannot certify layout support, source URLs, change permissions, or the
compatibility of missing packages. In a private-mirror deployment, separately
verify the configured source, fresh edition and publisher on each desktop.
Do not infer mirror provenance from a digest or silently fall back to a
public mirror.

Keep collection and application privileges separate. A reader needs only
the exported profile and authorized inventory. A device owner or a
separately authorized local agent reviews and applies each exact change
through existing desktop or [delegated CLI](extension-author.md#delegate-a-release)
controls. Pause on an unexpected result. Recollect after each decision.
If a response is lost, inspect the current package revision before any
further action. Never replay a write from a report. A rollback requires
fresh local review of the precise backup and incident state. Mobile clients
and CLI-only hosts have no desktop package authority through this report.
