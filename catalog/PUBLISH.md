# Publish a reviewed extension catalog

For a supervised public launch, follow [the pilot evidence
checks](QUALIFICATION.md). Use `public_publish.py` and both qualification flags. Independent
and private delivery continue to use the flow below.


An authorized agent or operator can sign and deliver one merged release with
`catalog/publish.py`. The command reads GitHub and Git, writes a private run
record and calls the installed `hgs extension` tools. It leaves branches,
PRs, desktop trust and installed extensions alone.

## Prepare a release

1. Follow the [submission process](../CONTRIBUTING.md#extension-submissions).
   Keep the proposal current with upstream main. Obtain an independent
   maintainer's explained approval of the final head **before** merging.
   Use a two-parent merge commit with the approved head as second parent
   and its exact tree. Squash, rebase and conflict edits lose this evidence.
2. Record the PR number, full approved head ID, namespace, catalog version
   and `sha256` from the reviewed `releases/VERSION/review.json`. That hash
   covers the entire unsigned catalog including the final LF. Keep these
   values with the release request. A review receipt cannot authorize a run.
3. Obtain the public Ed25519 key, next unused publisher sequence, validity
   window and destination from the publisher's trusted configuration. Use
   a positive 32-bit sequence and Unix seconds for a current window of at
   most 30 days. The sequence belongs to the publisher. Package versions
   and the catalog version have their own histories.
4. Use a clean, trusted checkout of current upstream main with the original
   Git objects available. Verify the checkout and tools before running
   them. Use a trusted Python environment, Git and a read-only `gh` login
   that can read PRs, reviews and collaborator permissions on github.com.
   Never run this step in a contributor checkout or a PR job. Only trusted
   configuration may choose the installed `hgs`, signer, uploader, keys,
   paths and release channel. Keep credentials at the configured services.
   See the [helper protocols](../docs/extension-author.md#sign-and-publish).

## Run once

Replace the uppercase placeholders. Supply absolute paths. Choose a new
private evidence directory under an existing trusted parent, separate from
both the checkout and the destination. `DISTRIBUTION_DIR` must already
exist outside the checkout. Use stable directories without links.

```sh
python3 -B catalog/publish.py \
  --pr NUMBER --head HEAD_SHA --namespace ember --version 1.0.0 \
  --expect-sha256 CATALOG_SHA --key PUBLIC_HEX --sequence N \
  --issued-at START --expires-at END --hgs HGS_PATH --signer SIGNER_PATH \
  --evidence NEW_RUN_DIR --directory DISTRIBUTION_DIR
```

To deliver to an authorized service, replace `--directory DISTRIBUTION_DIR`
with `--publisher UPLOADER_PATH`. A delegated run may use either mode.
Never take an executable or destination from a proposal or a review body.

The command checks the merged upstream PR, current holds, final votes and
reviewers' current permissions. Approval must precede the merge by GitHub's
whole-second timestamps. A tie cannot establish order. The command replays
[the review](review.py) against the original base and reproduces the release
with installed validators. A registry edit or a listing edit alone cannot
issue an edition. The release must be new in this PR. Subsequent changes to
this namespace's files or [publisher history](PUBLISHERS.md) require a new
reviewed release, including a freeze followed by reinstatement. Other
namespaces can advance independently.

The command rereads live evidence just before signing and again before
publication. Changes stop delivery. `hgs` checks the unsigned file pin,
verifies the signature and checks the signed file pin before delivery.
The embedded catalog is the exact reviewed JSON value. Its file's final
LF sits outside that value. Keep the signed file byte for byte, including
its own final LF.

The signer and destination must independently enforce their allowed
namespaces, channels and sequence allocation. Serialize releases there.
The local checks cannot lock GitHub across a service call or prevent a
separate caller from using another directory or an older sequence. A
publisher should acknowledge only after confirming durable storage.

## Report the result and recover an interrupted run

Exit zero returns a JSON object with `apiVersion` 1, `status` equal to
`published`, the release binding and the publisher receipt. A directory
receipt names `ember-N.json` and reports `created` as false for identical
existing bytes. `acknowledged` records an external publisher's claim.
Report the PR, namespace, catalog version, edition sequence, both file hashes
and receipt. Keep the evidence directory private.

| File | Meaning |
| --- | --- |
| `catalog.json` | Exact unsigned Git blob |
| `reviewed.json` | Signing intent with base, approved head, merge, current main, actor, reviewers, decision IDs and times, release, unsigned hash, key, sequence and dates |
| `signed.json` | Signer output wrapped by `hgs` as a signed edition. Treat it as unverified until checked. |
| `signed-proof.json` | Verified edition with the complete signed file SHA-256 |
| `publishing.json` | Same binding recorded before calling the destination |
| `published.json` | Completed run with matching receipt |

For a valid invocation, a rejected check returns nonzero and writes JSON
with `status` equal to `blocked` on stderr. A run can be blocked **after**
signing. `unknown` means an operation may already have taken effect. Both
carry `retry` set to false. Treat interrupted output or an incomplete run
record as uncertain too. Never replay a command automatically or replace
the evidence directory. Check the signer audit by namespace, key, sequence
and issuance window. If publication may have started, compare the exact
signed file hash and sequence at the chosen destination. Resolve conflicts
with the publisher before issuing any new request. Local run records are
for reconciliation only. They never substitute for current review evidence.
