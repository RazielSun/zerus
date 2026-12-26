"""Publish an approved release from a clean, trusted upstream main checkout."""

import argparse
from datetime import datetime
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time

import github_review as github
import publishers
import qualification
import release
import review


def digest(data):
    return hashlib.sha256(data).hexdigest()


def validate(repo, args):
    release.version(args.version)
    if (not 0 < args.pr < 10**10 or not re.fullmatch(review.SHA, args.head)
            or not re.fullmatch(review.NAME, args.namespace)
            or not all(re.fullmatch("[0-9a-f]{64}", s) for s in (args.key, args.expect_sha256))):
        raise ValueError("pin the PR number, approved head, namespace, key and catalog file SHA-256")
    if (not 0 < args.sequence < 2**32 or not 0 < args.issued_at <= time.time() < args.expires_at
            or args.expires_at - args.issued_at > 30 * 86400):
        raise ValueError("select a valid sequence and current issuance window")
    for path in (args.signer, args.hgs, args.publisher):
        if path and not (path.is_absolute() and path.is_file() and os.access(path, os.X_OK)):
            raise ValueError("choose a trusted absolute executable path")
    if args.directory and (not args.directory.is_absolute() or not args.directory.is_dir()
                           or args.directory.resolve().is_relative_to(repo.resolve())):
        raise ValueError("choose an existing absolute distribution directory outside the checkout")
    if (not args.evidence.is_absolute() or args.evidence.exists()
            or args.evidence.resolve().is_relative_to(repo.resolve())):
        raise ValueError("reserve a fresh private evidence directory outside the checkout")


def snapshot(repo, args):
    """Read live service decisions. Never take authority from an input file."""
    number = args.pr
    pr = github.api(f"{github.API}/pulls/{number}", """{
        state, merged, mergedAt:.merged_at, merge:.merge_commit_sha, base:.base.sha,
        head:.head.sha, target:.base.ref, repo:.base.repo.full_name, author:.user.login,
        id:.user.id, holds:[.labels[].name | select(.=="waiting-on-author" or
        .=="blocked" or .=="deferred" or .=="needs-decision")]}""")
    if (pr["state"] != "closed" or pr["merged"] is not True or pr["holds"] != []
            or pr["repo"] != github.REPO or pr["target"] != "main" or pr["head"] != args.head
            or not all(re.fullmatch(review.SHA, pr[k]) for k in ("base", "merge"))):
        raise ValueError("expected the pinned merged upstream PR without holds")
    merged = datetime.strptime(pr["mergedAt"], "%Y-%m-%dT%H:%M:%SZ")
    submitted = {}
    votes = github.decisions(number, args.head, merged_at=merged, submitted=submitted)
    approvals = github.maintainers(votes)
    main = github.api(f"{github.API}/commits/main", "{sha}")["sha"]
    if (review.git(repo, "rev-parse", "--verify", "HEAD").decode().strip() != main
            or review.git(repo, "status", "--porcelain", "--untracked-files=normal")):
        raise ValueError("use a clean checkout of current upstream main")
    return pr, votes, approvals, submitted, main


def approved(repo, args, evidence):
    pr, votes, approvals, submitted, main = evidence
    merge, base, head = pr["merge"], pr["base"], pr["head"]
    parents = review.git(repo, "rev-list", "--parents", "-n1", merge).decode().split()
    if (parents != [merge, base, head]
            or review.git(repo, "merge-base", main, merge).decode().strip() != merge
            or review.git(repo, "rev-parse", f"{merge}^{{tree}}") !=
            review.git(repo, "rev-parse", f"{head}^{{tree}}")):
        raise ValueError("require the original two-parent merge with the reviewed tree on main")
    decision = review.review(repo, base, head, pr["author"].lower(), pr["id"], approvals)
    name = args.namespace
    artifact = decision.get("release", {})
    if (decision["namespace"] != name or artifact.get("catalogVersion") != args.version
            or artifact.get("sha256") != args.expect_sha256):
        raise ValueError("the proposal does not match the selected release and digest")

    # A grant revoked then restored is a different authorization. Other
    # publishers may still advance independently between review and delivery.
    def history(commit):
        registry = review.registry_at(repo, commit)
        publishers.load(registry)
        return [event for event in registry["events"] if event["namespace"] == name]

    prefix = f"catalog/{name}/"
    path = f"{prefix}releases/{args.version}/{name}.json"
    files = review.entries(repo, head, prefix)
    if path in review.entries(repo, base, prefix) or path not in files:
        raise ValueError("the reviewed proposal must introduce the release")
    if history(main) != history(base) or review.entries(repo, main, prefix) != files:
        raise ValueError("publisher authority or the namespace changed after review")
    catalog = review.blob(repo, files[path])
    if digest(catalog) != args.expect_sha256:
        raise ValueError("reviewed catalog bytes differ from the pin")
    binding = {
        **decision, "pr": args.pr, "merge": merge, "mergedAt": pr["mergedAt"], "main": main,
        "reviews": {login: votes[login][1] for login in decision["approvals"]},
        "reviewedAt": {login: submitted[login] for login in decision["approvals"]},
        "catalogBlob": files[path], "catalogSha256": args.expect_sha256,
        "publisherKey": args.key, "sequence": args.sequence,
        "issuedAt": args.issued_at, "expiresAt": args.expires_at,
        "destination": "directory" if args.directory else "publisher",
    }
    return binding, catalog


def sync_directory(path):
    if os.name == "posix":
        fd = os.open(path, os.O_RDONLY | os.O_DIRECTORY)
        try:
            os.fsync(fd)
        finally:
            os.close(fd)


def store(path, data):
    if not isinstance(data, bytes):
        data = (json.dumps(data, sort_keys=True) + "\n").encode()
    with path.open("xb") as file:
        file.write(data)
        file.flush()
        os.fsync(file.fileno())
    sync_directory(path.parent)


def invoke(hgs, *args):
    result = subprocess.run(
        [hgs, "extension", *args], stdin=subprocess.DEVNULL, capture_output=True, timeout=60,
    )
    if result.returncode or len(result.stdout) > review.LIMIT:
        raise ValueError("the installed CLI did not confirm the requested operation")
    return result.stdout


def verify_signed(args, path, signed, catalog):
    result = json.loads(invoke(args.hgs, "catalog", "verify-target", path, args.namespace, args.key),
                        object_pairs_hook=review.unique)
    # Native verification covers the raw catalog value. The checked-in
    # catalog includes the CLI's final LF, outside that JSON value.
    if (result["namespace"] != args.namespace or result["publisherKey"] != args.key
            or result["sequence"] != args.sequence or result["issuedAt"] != args.issued_at
            or result["expiresAt"] != args.expires_at or not catalog.endswith(b"\n")
            or b'"catalog":' + catalog[:-1] + b',' not in signed):
        raise ValueError("signed edition differs from the reviewed data or issuance request")


def send(args, signed_path, pin):
    target = [args.directory] if args.directory else ["--publisher", args.publisher]
    receipt = json.loads(invoke(args.hgs, "publish", signed_path, *target,
                               "--namespace", args.namespace, "--key", args.key,
                               "--expect-sha256", pin), object_pairs_hook=review.unique)
    expected = {"apiVersion": 1, "namespace": args.namespace,
                "sequence": args.sequence, "sha256": pin}
    if args.directory:
        if type(receipt["created"]) is not bool:
            raise ValueError("invalid publication receipt")
        expected.update(filename=f"{args.namespace}-{args.sequence}.json", created=receipt["created"])
    else:
        expected["acknowledged"] = True
    if (receipt != expected or type(receipt["sequence"]) is not int
            or type(receipt["apiVersion"]) is not int or receipt.get("acknowledged", True) is not True):
        raise ValueError("publication receipt does not match the signed edition")
    return expected


def public_check(repo, args, binding):
    """Existing private and independent publishing stays separate."""
    path = getattr(args, "public_qualification", None)
    expected = getattr(args, "expect_qualification_sha256", None)
    if path is None and expected is None:
        return
    if (path is None or expected is None or not path.is_absolute()
            or path.resolve().is_relative_to(repo.resolve())):
        raise ValueError("use a private qualification record outside the checkout and pin its digest")
    binding["qualificationSha256"] = qualification.require(path, expected, binding)


def run(repo, args):
    validate(repo, args)
    evidence = snapshot(repo, args)
    binding, catalog = approved(repo, args, evidence)
    public_check(repo, args, binding)
    directory = args.evidence
    directory.mkdir(mode=0o700)
    sync_directory(directory.parent)
    raw, output = directory / "catalog.json", directory / "signed.json"
    store(raw, catalog)
    if snapshot(repo, args) != evidence:
        raise ValueError("the PR, reviews or main changed before signing")
    public_check(repo, args, binding)
    store(directory / "reviewed.json", binding)
    try:
        signed = invoke(args.hgs, "sign", raw, "--namespace", args.namespace, "--key", args.key,
                        "--sequence", str(args.sequence), "--issued-at", str(args.issued_at),
                        "--expires-at", str(args.expires_at), "--expect-sha256", args.expect_sha256,
                        "--signer", args.signer)
        store(output, signed)
        verify_signed(args, output, signed, catalog)
    except (OSError, ValueError, subprocess.SubprocessError, KeyError, TypeError, RecursionError) as error:
        raise Unknown("signing outcome uncertain, inspect the signer and evidence before proceeding") from error
    proof = {**binding, "signedSha256": digest(signed)}
    store(directory / "signed-proof.json", {**proof, "status": "signed"})
    if snapshot(repo, args) != evidence:
        raise ValueError("signed but withheld because the PR, reviews or main changed")
    public_check(repo, args, binding)
    store(directory / "publishing.json", {**proof, "status": "publishing"})
    public_check(repo, args, binding)
    try:
        receipt = send(args, output, proof["signedSha256"])
        result = {**proof, "status": "published", "receipt": receipt}
        store(directory / "published.json", result)
    except (OSError, ValueError, subprocess.SubprocessError, KeyError, TypeError, RecursionError) as error:
        raise Unknown("publication outcome uncertain, inspect the destination and evidence") from error
    return result


class Unknown(Exception):
    """An external helper may already have acted."""


def main(argv=None, repo=None, *, public=False):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--pr", required=True, type=int)
    parser.add_argument("--head", required=True, help="approved PR head commit ID")
    parser.add_argument("--namespace", required=True)
    parser.add_argument("--version", required=True, help="catalog version X.Y.Z")
    parser.add_argument("--expect-sha256", required=True, help="whole unsigned Git blob SHA-256")
    parser.add_argument("--key", required=True, help="independently trusted publisher public key")
    parser.add_argument("--sequence", required=True, type=int)
    parser.add_argument("--issued-at", required=True, type=int)
    parser.add_argument("--expires-at", required=True, type=int)
    parser.add_argument("--hgs", required=True, type=Path)
    parser.add_argument("--signer", required=True, type=Path)
    parser.add_argument("--evidence", required=True, type=Path, help="new, private run directory")
    parser.add_argument("--public-qualification", required=public, type=Path, help="reviewed public launch evidence outside the checkout")
    parser.add_argument("--expect-qualification-sha256", required=public, help="independently reviewed evidence digest")
    target = parser.add_mutually_exclusive_group(required=True)
    target.add_argument("--directory", type=Path, help="existing distribution directory")
    target.add_argument("--publisher", type=Path, help="trusted upload executable")
    args = parser.parse_args(argv)
    previous = release.HGS
    try:
        release.HGS = args.hgs
        result = run(repo or release.ROOT.parent, args)
        try:
            print(json.dumps(result, sort_keys=True), flush=True)
        except OSError as error:
            raise Unknown("published, inspect published.json because result delivery failed") from error
        return 0
    except (Unknown, ValueError, OSError, subprocess.SubprocessError, AttributeError,
            TypeError, KeyError, RecursionError) as error:
        reason = str(error)[:512] if isinstance(error, (Unknown, ValueError)) else "cannot verify delivery"
        print(json.dumps({"apiVersion": 1, "status": "unknown" if isinstance(error, Unknown) else "blocked",
                          "reason": reason, "retry": False}), file=sys.stderr)
        return 1
    finally:
        release.HGS = previous


if __name__ == "__main__":
    sys.exit(main())
