"""Reproduce the official desktop catalog from explicitly selected, reviewed data."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

import publishers
import release
import review


LOCK = "official-sources.lock"
MAX_BYTES = 1 << 20
MAX_ENTRIES = 256
MAX_WITHDRAWN = 512
MAX_SOURCES = 64


def encoded(data):
    # Keep the native catalog's canonical manifest order. Reordering keys
    # would break byte-level verification by the bundled desktop reader.
    return (json.dumps(data, ensure_ascii=False, separators=(",", ":"),
                       allow_nan=False) + "\n").encode()


def read(path, limit=review.LIMIT):
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"expected regular file {path.name}")
    with path.open("rb") as stream:
        raw = stream.read(limit + 1)
    if len(raw) > limit:
        raise ValueError(f"oversized file {path.name}")
    return raw


def document(path):
    return json.loads(read(path).decode(), object_pairs_hook=review.unique)


def digest(path):
    return hashlib.sha256(read(path)).hexdigest()


def copy_inputs(folder, target):
    """Reproduce and export from the same bounded, private copy of the input bytes."""
    if folder.is_symlink() or not folder.is_dir():
        raise ValueError("expected a local namespace directory")
    remaining = 8 << 20
    files = 512
    directories = 512

    def copy_tree(source, out, depth):
        nonlocal remaining, files, directories
        out.mkdir()
        with os.scandir(source) as children:
            for item in children:
                if item.is_symlink() or not re.fullmatch("[a-z0-9][a-z0-9.-]{0,159}", item.name):
                    raise ValueError("invalid namespace inventory")
                if item.is_dir(follow_symlinks=False):
                    directories -= 1
                    if depth == 2 or directories < 0:
                        raise ValueError("unexpected catalog directory")
                    copy_tree(Path(item.path), out / item.name, depth + 1)
                else:
                    files -= 1
                    if files < 0:
                        raise ValueError("namespace exceeds review file budget")
                    data = read(Path(item.path), min(remaining, review.LIMIT))
                    remaining -= len(data)
                    (out / item.name).write_bytes(data)

    copy_tree(folder, target, 0)


def reproduce(root, name):
    """The native validator binds every manifest and withdrawal to the catalog."""
    if not isinstance(name, str) or not re.fullmatch(review.NAME, name):
        raise ValueError("invalid namespace")
    source = root / name
    with tempfile.TemporaryDirectory(prefix="zerus-official-") as tmp:
        folder = Path(tmp).resolve() / name
        copy_inputs(source, folder)
        latest = review.inspect_namespace(folder)
        previous = {}
        for version in sorted((folder / "releases").iterdir(), key=lambda p: release.version(p.name)):
            report = document(version / "review.json")
            current = {row["id"]: row["digest"] for row in report["packages"]}
            withdrawn = {row["digest"] for row in report["withdrawn"]}
            if any(previous[key] not in withdrawn for key in previous.keys() - current.keys()):
                raise ValueError("removed offers need explicit withdrawals")
            previous = current
        version = folder / "releases" / latest["catalogVersion"]
        catalog = document(version / f"{name}.json")
        pins = {}
        entries = []
        for package in catalog["packages"]:
            key = package["manifest"]["id"]
            if hashlib.sha256(encoded(package["manifest"])[:-1]).hexdigest() != package["digest"]:
                raise ValueError("manifest encoding differs from the native digest")
            card = folder / "listings" / (key.partition(".")[2] + ".json")
            pins[key] = digest(card)
            entries.append({"namespace": name, "manifest": package["manifest"],
                            "digest": package["digest"], "listing": document(card)})
        selected = {"namespace": name, "catalogVersion": latest["catalogVersion"],
                    "reviewSha256": digest(version / "review.json"), "listingSha256": pins}
        return selected, entries, [{"namespace": name, **row} for row in catalog["withdrawn"]]


def registry(root):
    if root.is_symlink() or not root.is_dir():
        raise ValueError("choose a local catalog data directory")
    return publishers.load(document(root / "publishers.json"))


def candidate(root, name):
    if name not in registry(root):
        raise ValueError("unregistered namespace")
    return reproduce(root, name)[0]


def export(root):
    owners = registry(root)
    lock = document(root / LOCK)
    if (not isinstance(lock, dict) or set(lock) != {"schema", "sources"}
            or type(lock["schema"]) is not int or lock["schema"] != 1
            or not isinstance(lock["sources"], list) or not 1 <= len(lock["sources"]) <= MAX_SOURCES):
        raise ValueError("invalid official source selection")
    entries, withdrawn, seen = [], [], set()
    for pin in lock["sources"]:
        name = pin.get("namespace") if isinstance(pin, dict) else None
        if not isinstance(name, str) or name in seen or name not in owners:
            raise ValueError("duplicate or unregistered official namespace")
        seen.add(name)
        verified, packages, notices = reproduce(root, name)
        if verified != pin:
            raise ValueError(f"{name} differs from its reviewed official source selection")
        if owners[name].status == "active":
            entries.extend(packages)
        withdrawn.extend(notices)
        if len(entries) > MAX_ENTRIES or len(withdrawn) > MAX_WITHDRAWN:
            raise ValueError("official catalog item limit exceeded")
    entries.sort(key=lambda entry: entry["manifest"]["id"])
    withdrawn.sort(key=lambda row: (row["id"], release.version(row["version"])))
    raw = encoded({"schema": 1, "entries": entries, "withdrawn": withdrawn})
    if len(raw) > MAX_BYTES:
        raise ValueError("official catalog exceeds one MiB")
    return raw


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--source", type=Path, default=release.ROOT, help="trusted catalog data directory")
    parser.add_argument("--hgs", type=Path, help="absolute trusted CLI path, otherwise use offline Cargo")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--pin", metavar="NAMESPACE", help="print a selection candidate for operator review")
    mode.add_argument("--check", type=Path, help="require an exact byte match to this file")
    args = parser.parse_args(argv)
    previous = release.HGS
    try:
        if args.hgs and (not args.hgs.is_absolute() or not args.hgs.is_file()):
            raise ValueError("choose an absolute trusted hgs executable")
        release.HGS = args.hgs or previous
        if args.pin is not None:
            sys.stdout.buffer.write(encoded(candidate(args.source, args.pin)))
        else:
            raw = export(args.source)
            if args.check is None:
                sys.stdout.buffer.write(raw)
            elif read(args.check, MAX_BYTES) != raw:
                raise ValueError("official catalog differs from the reviewed snapshot")
        return 0
    except (OSError, ValueError, RecursionError, KeyError, TypeError, subprocess.SubprocessError) as error:
        print(f"official catalog: {error}", file=sys.stderr)
        return 1
    finally:
        release.HGS = previous


if __name__ == "__main__":
    raise SystemExit(main())
