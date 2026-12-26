"""Prepare and export one offline snapshot from a trusted checkout and independent pins."""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

import history
import listing
import publishers
import release
import review
from publish import digest, invoke, sync_directory


COLLECTIONS = ("offers", "withdrawals", "history")
PAGE_SIZE = 16
PAGE_LIMIT = 65536
HEX = r"[a-f0-9]{64}"


def encoded(value):
    return (json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":")) + "\n").encode()


def decode(raw):
    return json.loads(raw.decode(), object_pairs_hook=review.unique)


def read(path, pin=None, limit=review.LIMIT):
    if path.is_symlink() or not path.is_file() or path.parent.is_symlink():
        raise ValueError(f"expected regular file {path.name}")
    with path.open("rb") as f:
        data = f.read(limit + 1)
    if len(data) > limit or (pin is not None and digest(data) != pin):
        raise ValueError(f"oversized or changed file {path.name}")
    return data


def write_once(path, data):
    """Expose complete bytes only. Never repair or overwrite a damaged cache."""
    if path.parent.is_symlink() or path.is_symlink():
        raise ValueError("linked cache path")
    path.parent.mkdir(mode=0o700, exist_ok=True)
    if not path.exists():
        with tempfile.NamedTemporaryFile(dir=path.parent) as f:
            f.write(data)
            f.flush()
            os.fsync(f.fileno())
            try:
                os.link(f.name, path)
                sync_directory(path.parent)
                return True
            except FileExistsError:
                pass
    if read(path) != data:
        raise ValueError("conflicting cached object")
    return False


def verify(data, *args):
    # Verify exactly the bytes to cache, even if a source changes during the run.
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp).resolve() / "signed.json"
        path.write_bytes(data)
        command, action, *rest = args
        return decode(invoke(release.HGS, command, action, path, *rest))


def trusted(path, index_key):
    doc = decode(read(path))
    if (doc.keys() != {"schema", "publishers"} or type(doc["schema"]) is not int
            or doc["schema"] != 1 or not isinstance(doc["publishers"], list)
            or not 1 <= len(doc["publishers"]) <= history.MAX_PUBLISHERS):
        raise ValueError("expected schema 1 and a bounded publisher list")
    pins = {}
    for entry in doc["publishers"]:
        ns = entry["namespace"]
        if (entry.keys() != {"namespace", "key", "sha256"} or not re.fullmatch(review.NAME, ns)
                or ns in pins or not re.fullmatch(HEX, entry["key"]) or entry["key"] == index_key
                or not re.fullmatch(HEX, entry["sha256"])):
            raise ValueError("pin a separate index key and one exact target per publisher")
        pins[ns] = entry
    return pins


def pages(kind, rows, objects):
    hashes = []
    for start in range(0, len(rows), PAGE_SIZE):
        data = encoded({"schema": 1, "kind": kind, "items": rows[start:start + PAGE_SIZE]})
        if len(data) > PAGE_LIMIT:
            raise ValueError("page size limit exceeded")
        sha = digest(data)
        objects[f"pages/{sha}.json"] = data
        hashes.append(sha)
    return {"count": len(rows), "pages": hashes}


def recover(previous, key):
    if not previous:
        return None
    file, sequence, sha = previous
    path = Path(file)
    receipt = verify(read(path, sha), "index", "prior", key, sequence, sha)
    if receipt["historyOnly"] is not True or receipt["sha256"] != sha:
        raise ValueError("missing exact prior checkpoint")
    root = receipt["index"]
    prior = {"publishers": root["publishers"]}
    for kind in COLLECTIONS:
        rows = []
        for pin in root[kind]["pages"]:
            part = decode(read(path.parent / "pages" / f"{pin}.json", pin, PAGE_LIMIT))
            if (part.keys() != {"schema", "kind", "items"} or part["kind"] != kind
                    or type(part["schema"]) is not int or part["schema"] != 1 or not isinstance(part["items"], list)
                    or len(part["items"]) != min(PAGE_SIZE, root[kind]["count"] - len(rows))):
                raise ValueError("prior page differs from the accepted layout")
            rows.extend(part["items"])
        prior[kind] = rows
    for row in prior["offers"]:
        if row.keys() != {"id", "version", "digest", "name", "description"}:
            raise ValueError("invalid prior listing")
        listing._text(row["name"], "name", 64)
        listing._text(row["description"], "description", 320)
    history.validate(prior)
    return prior


def active(pin, data, expires):
    ns = pin["namespace"]
    target = verify(data, "catalog", "verify-target", ns, pin["key"])
    folder = release.ROOT / ns
    reviewed = review.inspect_namespace(folder)
    if (target["namespace"] != ns or target["publisherKey"] != pin["key"]
            or target["expiresAt"] < expires or reviewed["withdrawn"] != target["withdrawn"]
            or target["packages"] != [{k: row[k] for k in ("id", "version", "digest")}
                                      for row in reviewed["packages"]]):
        raise ValueError("target must match the latest reviewed release and cover the index lifetime")
    offers = []
    for row in target["packages"]:
        file = folder / "listings" / (row["id"].partition(".")[2] + ".json")
        card = review.document(file, 16384)
        listing.validate(card, row["id"], row["version"])
        text = card["locales"][card["defaultLocale"]]
        offers.append({**row, "name": text["name"], "description": text["description"]})
    return ({**pin, "status": "active", "sequence": target["sequence"], "expiresAt": target["expiresAt"]},
            offers, target["withdrawn"])


def build(args, pins, registry, issued, expires, sources=None):
    if not 0 < issued <= time.time() < expires <= issued + 30 * 86400:
        raise ValueError("use a current index lifetime up to 30 days")
    prior = recover(args.previous, args.key)
    previous = {p["namespace"]: p for p in prior["publishers"]} if prior else {}
    names, offers, notices, objects = [], [], [], {}
    for ns, pin in sorted(pins.items()):
        status = registry[ns].status
        sha = pin["sha256"]
        file = f"catalogs/{sha}.json"
        if status == "active":
            data = read(sources / f"{ns}.json" if sources else args.root.parent / file, sha)
            publisher, rows, new = active(pin, data, expires)
            notices.extend(new)
        else:
            if ns not in previous or previous[ns]["sha256"] != sha or previous[ns]["key"] != pin["key"]:
                raise ValueError("inactive publisher requires the last accepted target")
            data = read((Path(args.previous[0]) if sources else args.root).parent / file, sha)
            publisher = {**previous[ns], "status": status}
            rows = [r for r in prior["offers"] if r["id"].partition(".")[0] == ns]
        objects[file] = data
        names.append(publisher)
        offers.extend(rows)
    offers.sort(key=lambda row: row["id"])
    bans, ledger = history.advance(prior, names, offers, notices)
    sequence, previous_sha = (int(args.previous[1]) + 1, args.previous[2]) if prior else (1, "0" * 64)
    if sequence >= 2**32:
        raise ValueError("index sequence exhausted")
    root = {"schema": 1, "kind": "zerus-extension-index", "sequence": sequence,
            "issuedAt": issued, "expiresAt": expires, "previous": previous_sha, "publishers": names,
            "offers": pages("offers", offers, objects), "withdrawals": pages("withdrawals", bans, objects),
            "history": pages("history", ledger, objects)}
    return root, objects


def run(args):
    if not args.hgs.is_absolute() or not re.fullmatch(HEX, args.key):
        raise ValueError("select an absolute hgs path and trusted index public key")
    release.HGS = args.hgs
    registry_file = release.ROOT / "publishers.json"
    registry_bytes = read(registry_file)
    registry = publishers.load(decode(registry_bytes))
    pins = trusted(args.pins, args.key)
    prepare = args.action == "prepare"
    if prepare:
        root, objects = build(args, pins, registry, args.issued_at, args.expires_at, args.sources)
        raw = encoded(root)
        dest = args.cache
        path = dest / f"unsigned-{digest(raw)}.json"
    else:
        raw = read(args.root, args.expect_sha256)
        last = args.previous[1:] if args.previous else []
        receipt = verify(raw, "index", "verify", args.key, *last)
        root = receipt["index"]
        expected, objects = build(args, pins, registry, root["issuedAt"], root["expiresAt"])
        if (root != expected or root["sequence"] != args.sequence
                or receipt["sha256"] != args.expect_sha256):
            raise ValueError("signed index differs from independently reproduced snapshot")
        for file, data in objects.items():
            if file.startswith("pages/") and read(args.root.parent / file, limit=PAGE_LIMIT) != data:
                raise ValueError("missing or changed index page")
        dest = args.to
        path = dest / "index.json"
    if dest.is_symlink():
        raise ValueError("linked destination")
    dest.mkdir(mode=0o700, exist_ok=prepare)
    reused = 0
    for name, data in objects.items():
        if not write_once(dest / name, data) and name.startswith("pages/"):
            reused += 1
    if registry_bytes != read(registry_file) or pins != trusted(args.pins, args.key):
        raise ValueError("publisher decisions or trusted targets changed during preparation")
    if not root["issuedAt"] <= time.time() < root["expiresAt"]:
        raise ValueError("snapshot expired during verification")
    write_once(path, raw)
    return {"apiVersion": 1, "status": "prepared" if prepare else "exported", "file": str(path),
            "sha256": digest(raw), "sequence": root["sequence"], "reusedPages": reused,
            "counts": {kind: root[kind]["count"] for kind in COLLECTIONS}}


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    actions = parser.add_subparsers(dest="action", required=True)
    prepare = actions.add_parser("prepare", help="reproduce targets and cache immutable pages", allow_abbrev=False)
    export = actions.add_parser("export", help="recheck and write an independent bundle", allow_abbrev=False)
    for action in (prepare, export):
        action.add_argument("--hgs", type=Path, required=True)
        action.add_argument("--pins", type=Path, required=True, help="trusted publisher keys and file hashes")
        action.add_argument("--key", required=True, help="independently trusted index key")
        action.add_argument("--previous", nargs=3, metavar=("FILE", "SEQ", "SHA"), help="last accepted checkpoint")
    prepare.add_argument("--cache", required=True, type=Path)
    prepare.add_argument("--sources", required=True, type=Path, help="directory with signed NAMESPACE.json files")
    prepare.add_argument("--issued-at", required=True, type=int)
    prepare.add_argument("--expires-at", required=True, type=int)
    export.add_argument("--root", required=True, type=Path, help="signed root beside cached objects")
    export.add_argument("--sequence", required=True, type=int)
    export.add_argument("--expect-sha256", required=True)
    export.add_argument("--to", required=True, type=Path, help="fresh offline destination")
    args = parser.parse_args()
    try:
        print(json.dumps(run(args), sort_keys=True))
    except (OSError, ValueError, TypeError, KeyError, AttributeError, RecursionError, subprocess.SubprocessError) as e:
        print(json.dumps({"apiVersion": 1, "status": "blocked",
                          "reason": str(e)[:512] if isinstance(e, ValueError) else "check files, pins and registry"}),
              file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
