Offline executable metrics (hgs guide extension-wasm)

  hgs extension run --describe
  hgs extension wasm --describe
  hgs extension wasm catalog --describe
  hgs extension wasm catalog
  hgs extension wasm list

Check platform support. For a raw run or pack verify the grant and raw
module SHA-256 against trusted instructions. For file imports compare
hgs extension wasm check FILE with the trusted package digest. An ID or
self-reported fingerprint alone does not establish publisher identity.

For the catalog embedded in this build use only available releases. Review
both pins and the exact input grant. Use the store revision from list.

  hgs extension wasm catalog install ID --digest HEX --revision N
  hgs extension wasm catalog update ID --digest HEX --revision N --current OLD

Both start disabled. Only update to a higher version after fresh review.
A link opens review only. Use the current package digest and store revision
for each change. Never repeat an uncertain change. Check list first.

  hgs extension wasm enable ID --digest HEX --revision N
  hgs extension wasm run ID --digest HEX --grant teams.progress/1 --accepted 3 --remaining 2
  hgs extension wasm disable ID --digest HEX --revision N

Use only the matching grant and flags. Pass two disjoint counts totaling
at most 65535. No live data is read. The guest supplies an unverified
basisPoints value, null for no observations. Never use it to authorize work.

A blocked reason overrides enabled. A withdrawal blocks one package digest.
A revocation blocks the raw module under every ID, including one-time runs.
Disable keeps the installed copy. Remove clears it after exact review.

  hgs extension wasm catalog publish FILE --digest HEX --sha256 HEX --title TITLE
  hgs extension wasm catalog withdraw ID --digest HEX
  hgs extension wasm catalog revoke --sha256 HEX
  hgs extension wasm catalog check FILE

For maintainers only, publish, withdraw and revoke print proposed snapshots
for source review. Use fresh output files. Check against the previous build.
Only a reviewed rebuild changes active policy. No runtime source URL, remote
publication or automatic installation. Catalog manifests never grant code
execution or access to team records.
