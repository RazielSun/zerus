# Prepare a signed offline index

An index lets an operator distribute independently numbered catalogs together.
A reader opens the signed root and one small page at a time. Package manifests
remain in the original signed publisher files. Desktop import takes one such
file. This offline flow does not enroll sources or poll a network service.

## Collect trusted inputs

Use a clean immutable checkout of trusted upstream main with the reviewed
publisher grants, manifests, releases and listings. Run the operator commands
from the repository root with Python 3.9 or later and an installed `hgs`.
Keep the checkout, pins, cache and staging directories private and unchanged
during each run. Use regular files and stable local directories without links.
Use a single writer per index and a filesystem supporting hard links and sync.
Choose programs, keys, paths and destinations through trusted configuration.
An authorized agent may operate the entire flow. See `hgs guide extension-index`
and `hgs extension describe` under `index`.

1. Obtain a dedicated Ed25519 index key and signer, separate from every
   publisher. The public key is 64 lowercase hexadecimal characters. Keep
   signing credentials inside the helper.
2. Collect [published releases](PUBLISH.md) and their evidence through a
   trusted channel. Stage each selected active publisher's exact signed file
   as `SOURCES/NAMESPACE.json`. For example, copy `ember-7.json` to
   `SOURCES/ember.json` without reformatting. The `signedSha256` in the
   publication receipt covers the complete signed file, including its newline.
3. Independently confirm each publisher's namespace, public key and file hash.
   Write those exact pins to a trusted file outside the bundle. Replace the
   placeholders below. Include all previously enrolled publishers. For a
   suspended or retired namespace keep its last accepted pins and bundle.
   Its publisher file comes from that bundle, even after expiry.

```json
{"schema":1,"publishers":[{"namespace":"ember","key":"PUBLISHER_PUBLIC_HEX","sha256":"SIGNED_FILE_SHA"}]}
```

The operator chooses the first set of publishers. An index can contain 1 to 64.
Do not reset a known source after losing a checkpoint. Restore its latest
independently verified copy. Publisher key changes require a separate trust
procedure outside this format.

## Build and release

For the first snapshot omit `--previous`. For **every** later one append
`--previous LAST_FILE LAST_SEQUENCE LAST_SHA` to **both** Python commands.
Use the last accepted signed root with its sibling directories and the
checkpoint stored separately. Choose current Unix seconds for START and
a later END up to 30 days after START, within every active target's validity.

```sh
python3 -B catalog/pages.py prepare --hgs HGS_PATH --pins PINS --key INDEX_PUB \
  --sources SOURCES --cache CACHE --issued-at START --expires-at END
```

This command reproduces each active release, verifies its numbered signature
and compares its offers and withdrawals to the latest reviewed records. It
writes content-addressed pages and publisher files. Inspect the returned
`file`, `sha256`, `sequence`, `counts` and `reusedPages`. Confirm the
selected publishers, status, changes, cache and predecessor before signing.

Use a fresh output file beside `CACHE/pages`. The external helper takes no
arguments, reads the exact domain-separated payload from stdin and returns
128 lowercase hexadecimal signature digits with an optional line ending.
The CLI checks the result before emitting the signed root.

```sh
(set -C && HGS_PATH extension index sign DRAFT --key INDEX_PUB \
  --expect-sha256 DRAFT_SHA --signer SIGNER_PATH > CACHE/index-N.json)
HGS_PATH extension digest CACHE/index-N.json
python3 -B catalog/pages.py export --hgs HGS_PATH --pins PINS --key INDEX_PUB \
  --root CACHE/index-N.json --sequence N --expect-sha256 SIGNED_ROOT_SHA --to NEW_DIR
```

Use absolute executable paths. Check the exit status after each command.
After a signer error or interrupted write, reconcile the signer log, files
and destination before retrying. Export checks the signed root and independently
reconstructs the expected snapshot. It writes only referenced pages and
publisher files to a fresh directory, then publishes `index.json` last.
Only after successful export save the new source, key, sequence and full
signed **file** hash together in independent durable storage. Preserve accepted
bundles for ongoing readers. A cache alone cannot establish the latest version.

## Read without mixing editions

Obtain the index public key and trusted checkpoint independently. Verify
sequence 1 without a prior pin. Later, supply the saved sequence and hash
to accept that exact file or the immediate successor linking to its bytes.

```sh
hgs extension index verify BUNDLE/index.json INDEX_PUB
hgs extension index verify NEXT/index.json INDEX_PUB LAST_SEQUENCE LAST_SHA
hgs extension index page BUNDLE/index.json INDEX_PUB N SHA offers 1
```

Use the **same** file, key, sequence and hash for every page of a view.
Follow `next` until null. A reader must check complete export evidence before
advancing its trusted checkpoint. A verified root alone says nothing about
the availability or agreement of all underlying files. Only an operator
recovering previously accepted history may use
`hgs extension index prior FILE INDEX_PUB N SHA`. It allows expiry and
returns `historyOnly: true`.

| View | Meaning |
| --- | --- |
| `offers` | Package identity, exact digest, default-language name and description. Only active publishers are eligible for separate installation checks. |
| `withdrawals` | Cumulative bans sorted by package ID and numeric version. Omitting a prior notice does not lift it. |
| `history` | Append-only record of the publisher edition where each ban first appeared in the index. |

Each page includes its publishers and separate `notices`. A `publisherFrozen`
notice suspends distribution. A `supportEnded` notice permanently retires the
namespace. Both preserve prior listings for audit. Neither status creates
a package withdrawal. Check bans and version history before installing.
Compare `catalogs/SHA.json` against the pinned file hash and verify it with
`hgs extension catalog verify-target FILE NAMESPACE PUBLISHER_PUBLIC_KEY`
and the previously accepted publisher sequence and hash if available. Check the
exact offer and permissions. Never trust a key solely because it is in the index.

## Bounds

Each v1 payload keeps its existing limits of 16 offers, 32 withdrawals and
256 KiB. The root fits in 256 KiB. Each collection holds up to 8,192 records in
pages of 16, up to 64 KiB per page. The current publisher and payload limits
can constrain active supply further. The offline producer checks the complete
bounded snapshot. Readers can load a single page by file hash. On overflow,
missing evidence, a conflicting cache file or a changed trust decision, keep
the last accepted bundle. Never truncate history to make a release fit.
