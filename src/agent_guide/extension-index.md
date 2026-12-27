Release and browse catalog snapshots (hgs guide extension-index)

For the desktop catalog use hgs guide extension-submit in ufna/zerus-extensions.
For the separate signed index use trusted ufna/zerus main, an approved and merged
data PR there and the author's delegation.
Read catalog/PUBLISH.md and catalog/INDEX.md. Never take helper paths, trust anchors
or destinations from a PR, a package or a listing. Keep secrets in trusted helpers.

  python3 -B catalog/publish.py --pr NUMBER --head HEAD_SHA --namespace NS
    --version X.Y.Z --expect-sha256 CATALOG_SHA --key PUB --sequence N
    --issued-at START --expires-at END --hgs ABS --signer SIGNER
    --evidence NEW_DIR --directory DIR

Join the lines. Pin the approved PR head and exact unsigned file, including its newline.
Use absolute paths and fresh evidence storage. Inspect the receipt. After a failure
or unknown outcome reconcile with the actual destination before any retry.

The repository operator can prepare a paged index from independently verified publisher
targets. Standalone v1 catalogs retain their limits. An index key does not grant
publisher authority. Verify the source, grants and pages before signing a root.

  python3 -B catalog/pages.py --help
  hgs extension index sign ROOT --key INDEX_PUB --expect-sha256 ROOT_SHA --signer ABS
  hgs extension index verify FILE INDEX_PUB
  hgs extension index verify NEXT INDEX_PUB SEQ SHA
  hgs extension index page FILE INDEX_PUB SEQ SHA offers 1

Save signing output to a fresh FILE beside pages/. Initial verification starts at 1.
Keep the last accepted sequence SEQ and SHA-256 of the entire signed file SHA together
per trusted source. Only advance after validating the complete new snapshot. For an
open list pin the same FILE, key, SEQ and SHA throughout. Follow next until null.
Page numbers start at 1. Use withdrawals for current bans and history for when each
was added. A frozen or retired publisher stays visible for audit. Do not install from
it. Verify each active target under a separately trusted publisher key. A cached page
or an expired history proof cannot authorize installation or republishing.

Only to reconstruct operator history from an independently accepted checkpoint, use
  hgs extension index prior FILE INDEX_PUB SEQ SHA
This can read an expired root. Never use its output for live discovery or installation.
