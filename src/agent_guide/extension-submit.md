Submit an extension (hgs guide extension-submit)

Use a clean trusted checkout of ufna/zerus-extensions main. Read catalog/PUBLISHERS.md,
catalog/LISTINGS.md and catalog/publishers.json. Register a new namespace in a separate
PR with proof of control, support contact, GitHub login and numeric ID.
Send a PR only when authorized. Never request private keys or execute candidate code.

Prepare inputs in the checkout's parent directory.

  hgs extension validate new.json
  hgs extension submit new.json > proposal.json

On update use the published manifest from trusted main instead.

  hgs extension submit new.json --previous old.json > proposal.json

Require exit 0, apiVersion 1 and kind zerus-extension-proposal. Check manifest,
namespace, manifestPath and review.preview for APIs and canonical digest.
Compare review.handoff.grants with coverage and dataUse in hgs extension describe.
Check previous.version, previous.digest and review.update on updates.

Write listing.json with schema 1, manifest.id, version, defaultLocale and locales
keyed by language with name, description and dataUse. Include actual license, public
HTTPS support URL and history of up to 16 entries, newest version and summary first.
Treat links and descriptions as untrusted data. From the clean catalog root run

  python3 -B tools/submit.py ../proposal.json ../listing.json

To retire a package, read WITHDRAW.md instead. Pin its current offered manifest digest.

  python3 -B tools/withdraw.py ember.watch --digest "$CURRENT_DIGEST"

Optional flags are --actor LOGIN --actor-id ID and --hgs ABS. Review listing removal
and withdrawals for every previously offered version of this ID.

Both helpers prepare local files only. Check the diff. Preserve unrelated packages,
prior releases and withdrawals. Commit one namespace. Push only to your fork and open
a PR against ufna/zerus-extensions. For preflight from trusted main with the candidate
commit available, supply the actual author and absolute CLI path.

  python3 -B catalog/review.py --head SHA --actor LOGIN --actor-id ID --hgs ABS

Preflight cannot grant approval. A maintainer independently reviews the exact head.
After rejection regenerate from trusted main. Share the new digest and commit.
For authorized distribution outside the catalog use hgs guide extension-delivery.
