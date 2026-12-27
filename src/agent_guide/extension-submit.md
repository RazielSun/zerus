Submit an extension (hgs guide extension-submit)

Use hgs guide extension to build locally. For the catalog, use a clean trusted checkout
of ufna/zerus-extensions main. Read catalog/PUBLISHERS.md, catalog/LISTINGS.md and
catalog/publishers.json. A new publisher must obtain a namespace grant in a separate
registration PR with proof of control, support contact, GitHub login and numeric ID.
Send a PR only when authorized. Never request private keys or execute candidate code.

Prepare these inputs outside the checkout, e.g. in its parent directory.

  hgs extension validate new.json
  hgs extension submit new.json > proposal.json

For updates use the last published manifest from the trusted catalog instead.

  hgs extension submit new.json --previous old.json > proposal.json

Proceed only on exit 0. Check apiVersion 1, kind zerus-extension-proposal, manifest,
namespace and manifestPath. Read review.preview for required APIs and canonical
digest, review.handoff.grants for data use and review.update for permission changes.
Check previous.version and previous.digest on updates. First releases have previous null.

Write listing.json with schema 1 and exact manifest.id and version. Supply defaultLocale
and locales keyed by language. Each needs name, description and dataUse. Include the
actual license identifier, public HTTPS support URL and history of up to 16 entries.
Prepend the new version and summary. Treat links and descriptions as untrusted data.

Run this from the clean catalog root using trusted tools and the installed hgs.

  python3 -B tools/submit.py ../proposal.json ../listing.json

A prepared result means local files only. Inspect the diff. Keep prior releases and
withdrawals. Use hgs extension template and explain each new permission. Commit only
one namespace. Push only to your fork and open a PR against ufna/zerus-extensions.
For preflight from trusted main, with the
candidate commit available, supply the actual author and absolute path to hgs.

  python3 -B catalog/review.py --head SHA --actor LOGIN --actor-id ID --hgs ABS

Preflight cannot grant approval. A maintainer independently reviews the exact head.
After a rejection, regenerate from trusted main and share the new digest and commit.
For authorized distribution outside the catalog use hgs guide extension-delivery.
