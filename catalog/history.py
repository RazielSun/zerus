"""Preserve withdrawal decisions across independently numbered publisher catalogs.

The caller verifies the root, signed catalogs, page digests and listing metadata.
Only an authenticated, previously accepted snapshot can serve as the prior state.
"""

import re

if __package__:
    from .release import version
else:
    from release import version


MAX_ITEMS = 8192
MAX_PUBLISHERS = 64
_LABEL = re.compile(r"[a-z][a-z0-9-]{0,39}(?<!-)")
_PUBLISHER = {"namespace", "key", "sequence", "sha256", "expiresAt", "status"}
_NOTICE = {"id", "version", "digest"}


def _pin(value):
    return isinstance(value, str) and re.fullmatch("[0-9a-f]{64}", value)


def _positive(value, ceiling=2**32 - 1):
    return type(value) is int and 1 <= value <= ceiling


def _publishers(rows):
    if not isinstance(rows, list) or not 1 <= len(rows) <= MAX_PUBLISHERS:
        raise ValueError("invalid publisher count")
    result = {}
    for row in rows:
        if not isinstance(row, dict) or row.keys() != _PUBLISHER:
            raise ValueError("invalid publisher fields")
        name = row["namespace"]
        if (not isinstance(name, str) or not _LABEL.fullmatch(name)
                or name in {"review", "studio", "zerus"} or name in result
                or not _pin(row["key"]) or not _pin(row["sha256"])
                or not _positive(row["sequence"]) or not _positive(row["expiresAt"], 253402300799)
                or row["status"] not in ("active", "frozen", "retired")):
            raise ValueError("invalid or duplicate publisher")
        result[name] = row
    return result


def _items(rows, kind, publishers, pins):
    if not isinstance(rows, list) or len(rows) > MAX_ITEMS:
        raise ValueError(f"invalid {kind} count")
    fields = _NOTICE | {"sequence"} if kind == "history" else _NOTICE
    by_version, by_digest = pins
    seen = {}
    last = {}
    for row in rows:
        if (not isinstance(row, dict) or not fields <= row.keys()
                or (kind != "offers" and row.keys() != fields)):
            raise ValueError(f"invalid {kind} fields")
        name, number, digest = row["id"], row["version"], row["digest"]
        if (not isinstance(name, str) or len(name) > 96 or "." not in name
                or not all(_LABEL.fullmatch(part) for part in name.split("."))
                or not isinstance(number, str) or len(number) > 32 or not _pin(digest)):
            raise ValueError(f"invalid {kind} identity")
        namespace = name.partition(".")[0]
        if namespace not in publishers:
            raise ValueError("missing publisher for package")
        key = name, version(number)
        if key in seen:
            raise ValueError(f"duplicate {kind} row")
        # A publisher cannot reassign its own withdrawn digest. A notice in
        # another namespace has no authority over this publisher's packages.
        if (by_version.setdefault(key, digest) != digest
                or by_digest.setdefault((namespace, digest), key) != key):
            raise ValueError("package identity and digest disagree")
        if kind == "history":
            sequence = row["sequence"]
            if not _positive(sequence, publishers[namespace]["sequence"]):
                raise ValueError("unknown withdrawal edition")
            event = sequence, key
            if namespace in last and event <= last[namespace]:
                raise ValueError("withdrawal history out of order")
            last[namespace] = event
        seen[key] = row
    return seen


def _offers(rows, publishers, pins):
    active = {}
    for name, number in _items(rows, "offers", publishers, pins):
        if name in active:
            raise ValueError("multiple versions offered for one package")
        active[name] = number
    return active


def _check_bans(active, bans):
    for name, number in bans:
        if name in active and active[name] <= number:
            raise ValueError("cannot offer a withdrawn version or an older one")


def _read(snapshot, pins):
    if not isinstance(snapshot, dict):
        raise ValueError("invalid prior snapshot")
    publishers = _publishers(snapshot.get("publishers"))
    active = _offers(snapshot.get("offers"), publishers, pins)
    bans = _items(snapshot.get("withdrawals"), "withdrawals", publishers, pins)
    events = _items(snapshot.get("history"), "history", publishers, pins)
    if list(bans) != sorted(bans) or bans.keys() != events.keys():
        raise ValueError("withdrawals and history must agree and bans must be sorted")
    _check_bans(active, bans)
    return publishers, active, bans


def validate(snapshot):
    """Check internal consistency of one snapshot without checking its ancestry."""
    _read(snapshot, ({}, {}))


def advance(prior, publishers, offers, notices):
    """Return sorted cumulative bans and append-only history for the next root."""
    pins = {}, {}
    previous, offered, bans = ({}, {}, {}) if prior is None else _read(prior, pins)
    current = _publishers(publishers)
    active = _offers(offers, current, pins)
    withdrawn = _items(notices, "notices", current, pins)
    unchanged = set()
    for name in current.keys() - previous.keys():
        if current[name]["status"] != "active":
            raise ValueError("inactive publisher has no prior edition to preserve")
    for name, old in previous.items():
        new = current.get(name)
        if not new or new["key"] != old["key"]:
            raise ValueError("cannot remove a publisher or replace its key")
        if old["status"] == "retired" and new["status"] != "retired":
            raise ValueError("retired publisher cannot resume")
        if new["sequence"] < old["sequence"]:
            raise ValueError("publisher sequence rollback")
        if new["status"] != "active" and new["sequence"] != old["sequence"]:
            raise ValueError("inactive publisher cannot advance its edition")
        if new["sequence"] == old["sequence"]:
            if new["sha256"] != old["sha256"] or new["expiresAt"] != old["expiresAt"]:
                raise ValueError("publisher edition changed at the same sequence")
            unchanged.add(name)
        elif new["sha256"] == old["sha256"]:
            raise ValueError("same signed file under a different sequence")

    for name in offered.keys() | active.keys():
        if name.partition(".")[0] in unchanged and offered.get(name) != active.get(name):
            raise ValueError("offers changed without a new publisher edition")
        if name in offered:
            if name in active and active[name] < offered[name]:
                raise ValueError("package version rollback")
            if name not in active and (name, offered[name]) not in withdrawn:
                raise ValueError("withdraw the exact removed offer")

    added = withdrawn.keys() - bans.keys()
    if len(bans) + len(added) > MAX_ITEMS:
        raise ValueError("withdrawal history limit reached")
    history = [event.copy() for event in prior["history"]] if prior is not None else []
    for key in sorted(added):
        namespace = key[0].partition(".")[0]
        if namespace in unchanged:
            raise ValueError("new withdrawal without a new publisher edition")
        bans[key] = withdrawn[key]
        history.append({**withdrawn[key], "sequence": current[namespace]["sequence"]})
    _check_bans(active, bans)
    return [bans[key].copy() for key in sorted(bans)], history
