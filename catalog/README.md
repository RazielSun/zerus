# Data catalog releases

For a listing in this repository, start with [publisher registration](PUBLISHERS.md).
Wait for the grant to land in main before proposing package files. Prepare a
[listing](LISTINGS.md) for each current package alongside your sources.
Follow the [review process](#review-a-submission) below. Independent
distribution with an author's own key needs no entry in this registry.

Once the data PR is approved and merged, follow [reviewed publication](PUBLISH.md)
to sign its exact release. Repository operators can [combine independent releases
into a paged offline index](INDEX.md). Start with `hgs guide extension-index`.

For the supervised public launch, use the [external pilot brief](PILOT.md)
and [private evidence checks](QUALIFICATION.md). Public distribution
remains on hold pending independent results and owner approval.

[Kiln 1.0.0](kiln/releases/1.0.0/kiln.json) is a standalone, unsigned
catalog. Download the raw JSON file from a reviewed commit. In **Settings →
Extensions → Catalog → Import…**, choose **Open catalog file…**. Search
filters the offers in the file. Check the source, permissions and fingerprints before
confirming any install. New packages start disabled.

| Package | What you get | Minimum interface |
| --- | --- | --- |
| Batch Watch 1.1.0 | Completed and failed tool counts with plan progress | Session side panel 1.2 |
| Fleet Pulse 1.0.0 | Active and total session counts across computers | Overview metrics 1.0 |
| Shift Handoff 1.0.0 | Plan progress, subagent activity and an Activity breakdown | Session side panel 1.1 |

The file also withdraws the exact digest of Batch Watch 1.0.0.
The [review record](kiln/releases/1.0.0/review.json) names the complete file
SHA-256, canonical package digests, permissions and required minor versions
by major-qualified interface. Neither file grants trust. Obtain the expected
digest independently. The review record is for people and tooling. Open
only `kiln.json` in the desktop.

## Make another release

A catalog version orders snapshots in this repository. It is independent
of the app, each package version, and any signed publisher sequence. The
desktop consumes the ordinary v1 data file. Users of compatible clients
can open new files immediately, even when the pinned GitHub example in
their build is older. No release here changes that pin or enables polling.

To reproduce or create releases without a Rust toolchain, pass the absolute
path to your installed CLI. Run the following in a trusted checkout. Use
the same option with `--new` when creating a release. For standalone files
see the [author guide](../docs/extension-author.md).

```sh
python3 -B catalog/release.py kiln --hgs "$(command -v hgs)"
```

For source builds use the locked Rust dependencies and Python 3 from the repository root.
Running the first command once populates the Cargo cache. The release
tool itself runs offline.

```sh
cargo fetch --locked --manifest-path crates/extension-contract/Cargo.toml
python3 -B catalog/release.py kiln
python3 -B catalog/test_release.py
```

For the first snapshot the author ran the following command in a fresh
namespace. The tests reproduce it in a temporary directory. Reusing an
existing version fails.

```sh
python3 -B catalog/release.py kiln --new 1.0.0 \
  --offer batch-watch-1.1.0.json --offer fleet-pulse-1.0.0.json \
  --offer shift-handoff-1.0.0.json --withdraw batch-watch-1.0.0.json
```

1. Keep the existing releases and source manifests unchanged. For a new
   package, add `catalog/NAMESPACE/manifests/NAME-X.Y.Z.json` for the
   manifest ID `NAMESPACE.NAME`. The output filename `review.json`
   reserves the namespace `review`. The native contract also reserves
   `studio` and `zerus`.
2. Run the command with a higher catalog version, the full list of current
   offers and all earlier withdrawals. Give a changed package a higher
   version. A fresh catalog version cannot clear a withdrawal, republish
   the same package version with other contents or downgrade an offer.
   The native check and catalog tools validate the files and derive the
   API floors. The helper stages both files together in the namespace's
   exclusive `.publishing` directory. After an interruption inspect that
   directory and confirm the writer exited before removing any residue.
3. Review the new release directory, including permission changes, against
   the latest main branch. Reverify after integrating changes from another
   writer. The catalog test suite discovers all namespace directories and verifies
   each release. Every manifest must belong to a reviewed offer or withdrawal.
4. Run the separate protected-base review below. The reproduction command
   alone cannot detect a coherent replacement of the history. Once accepted,
   distribute the raw catalog at the reviewed commit and share its digest
   separately. The unsigned file needs no application build or signing key.

For authenticated editions and key handover see the
[author tools](../crates/extension-contract/README.md). Public source
enrollment and automatic updates remain separate work.

## Review a submission

The triaging maintainer assigns an independent reviewer on GitHub. Keep
registration, later grant changes, a release for one namespace, and changes
to tools in separate PRs. Use an up-to-date main. The PR opener submits the
change and is accountable for the entire proposed commit. Check who wrote
and pushed the changes, including contributions made by agents.

Use the **trusted main checkout** for all commands below. Never check out a
proposal there. Fetch the proposed Git objects from upstream without running
their code or scripts. Keep the working copy and tools clean and trusted.
Use the installed CLI by absolute path or omit `--hgs` for the offline
Cargo examples with the locked dependencies already fetched.

To check the trusted tree on its own, run
`python3 -B catalog/review.py --audit --hgs "$(command -v hgs)"`.
This reproduces the releases and checks the registry, manifests and cards.
It cannot establish who proposed or approved a change.

For a local proposal, replace the example number, author and account ID.
Use the GitHub PR opener's public account ID, independent of the Git author.

```sh
pr=42
git fetch --no-tags https://github.com/ufna/zerus.git "refs/pull/$pr/head"
proposal=$(git rev-parse --verify FETCH_HEAD)
python3 -B catalog/review.py --head "$proposal" --actor alex --actor-id 10 --hgs "$(command -v hgs)"
```

The local check accepts claims as inputs for rehearsal. Its best possible
result is `needs_review`. Quick runs this preflight for catalog data PRs
using the base revision's tools, the PR author and the exact head. The
one-time Kiln migration predates this registry and needs manual review.
As with all external PRs, a maintainer separately approves workflow runs.
Treat results from proposed workflows as advisory. Reproduce independently.

For a release, inspect `permissionChanges`, the listing claims, license and
support contact against the package. Old manifests, release pairs and
withdrawals must survive. Append at most one higher snapshot. Dropping
an active package requires withdrawal of its exact digest. Listing corrections
can stand alone. For a registry event, check the [evidence](PUBLISHERS.md)
independently, including control of the name and contact route. GitHub
can establish that a reference exists. It cannot verify the claim it contains.

Request changes with a reason and use `waiting-on-author`. To correct an
unpublished release, start another working copy from the protected base,
copy in only the corrected new sources and cards and regenerate the proposed
snapshot there. Reply with the new commit and permission diff. The maintainer
removes the hold when review resumes. File an appeal on the PR, link the
disputed decision and request another uninvolved maintainer. Freeze disputed
names pending resolution. Follow the private reporting route for sensitive
details.

Before merging, fetch the exact open PR again and run the live check from a
clean, current upstream main checkout with the read-only GitHub CLI access
needed to see reviews and collaborator permissions.

```sh
python3 -B catalog/review.py --pr "$pr" --hgs "$(command -v hgs)"
```

For a `reviewed` result the PR must be ready, have no queue holds or
unresolved requests for changes, and have an explained approval on the exact
head from an independent repository maintainer with write access. For a registry
event every declared reviewer must qualify. Comments and stale approvals do
not count. Have a maintainer resolve or dismiss an obsolete change request.
The result records the base, head, actor, review IDs and either the proposed
decision or the reproduced release. A nonzero exit reports `blocked` on
stderr. Recheck after any change. Never rely on a saved receipt for a later
decision. This is a read-only maintainer check. It cannot enforce branch
protection, merge, sign, publish, enroll a client or authorize a download.

Current pilot bounds are 256 KiB for the registry, 16 KiB per card, 512
ordinary data files and 8 MiB per namespace, 512 changed paths, fewer than
500 review records and up to 16 qualifying reviewers. If a limit is
reached, keep the proposal on hold. Never drop history to fit.
