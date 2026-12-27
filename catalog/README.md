# Data catalog releases

Submit new packages, listing updates and publisher changes to
[Zerus Extensions](https://github.com/ufna/zerus-extensions). The desktop
ships a [reviewed snapshot](OFFICIAL.md) from that repository. Its
[revision](official-revision.lock) identifies the source for this build.
Use `hgs guide extension-submit` for the author workflow. Independent
distribution with an author's own key needs no entry in this registry.

For separately signed editions follow [reviewed publication](PUBLISH.md)
to sign an exact release. Repository operators can [combine independent releases
into a paged offline index](INDEX.md). Start with `hgs guide extension-index`.

For the separate live update service, use the [external pilot brief](PILOT.md)
and [private evidence checks](QUALIFICATION.md). Online delivery
remains on hold pending independent results and owner approval.

[Kiln 1.0.0](kiln/releases/1.0.0/kiln.json) is a standalone, unsigned
catalog. Download the raw JSON file from a reviewed commit. In **Settings →
Extensions → More → Import…**, choose **Open catalog file…**. Search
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

Review the [exact proposal](https://github.com/ufna/zerus-extensions/blob/main/catalog/README.md#review-a-submission)
in the separate catalog repository. Its tools query the submission PR and
registrations there. The historic tools here target only original Zerus PRs.
For the desktop app use [the promotion workflow](OFFICIAL.md).
