"""Check closed-pilot evidence for one exact public catalog release. Never publish."""

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import re
import time

import review
import qualification_files as files

LIMIT = 64 * 1024
METRICS = ("inputP95Ms", "missedFrames", "readBytes", "writtenBytes",
           "peakMemoryBytes", "networkBytes", "errors")
TRIALS = ("tens", "hundred", "partition")
CHECKS = (
    "externalAuthor", "independentReviewer", "cleanUserProfile", "missingApi",
    "arch", "mac", "windows", "mixedVersions", "keyboard", "screenReader",
    "contrast", "zoom", "longTranslation", "offlineMirror", "rejectedUpdate",
    "emergencyBlock", "falseAlarm", "safeUpdate", "preservedSessions",
    "restoreBackup", "pauseDistribution", "resumeDistribution", "reproduceRelease",
    "privateSupport", "onCallCoverage", "terms", "ownerDecision",
)


def template():
    metrics = dict.fromkeys(METRICS)
    return {
        "schema": 1, "main": None, "catalogSha256": None, "publisherKey": None,
        "sequence": None, "issuedAt": None, "expiresAt": None, "decision": "hold",
        "reviewedAt": None, "approvalExpiresAt": None,
        "responseMinutes": None, "evidence": dict.fromkeys(CHECKS),
        "maxIncrease": metrics.copy(),
        "trials": {key: {"physicalDevices": None, "disconnected": None, "evidence": None,
                         "baseline": metrics.copy(), "extensions": metrics.copy()}
                   for key in TRIALS},
    }


def number(value):
    return ((type(value) is int and 0 <= value < 2**53) or
            (type(value) is float and math.isfinite(value) and 0 <= value < 2**53))


def shape(data, model):
    if not isinstance(model, dict):
        return
    if not isinstance(data, dict) or set(data) != set(model):
        raise ValueError("use the exact qualification template")
    for key, value in model.items():
        shape(data[key], value)


def validate_shape(data):
    shape(data, template())
    if type(data["schema"]) is not int or data["schema"] != 1:
        raise ValueError("unsupported qualification schema")


def evaluate(data, now, *, failures=None):
    validate_shape(data)
    holds = []
    if not isinstance(data["main"], str) or not re.fullmatch(review.SHA, data["main"]):
        holds.append("main")
    for key in ("catalogSha256", "publisherKey"):
        if not files.valid_pin(data[key]):
            holds.append(key)
    if type(data["sequence"]) is not int or not 0 < data["sequence"] < 2**32:
        holds.append("sequence")
    if data["decision"] != "open":
        holds.append("ownerHold")
    start, end = data["reviewedAt"], data["approvalExpiresAt"]
    if type(start) is not int or type(end) is not int or not 0 < start <= now < end:
        holds.append("reviewWindow")
    issued, expires = data["issuedAt"], data["expiresAt"]
    if (type(issued) is not int or type(expires) is not int or
            not 0 < issued <= now < expires or expires - issued > 30 * 86400):
        holds.append("editionWindow")
    if type(data["responseMinutes"]) is not int or not 0 < data["responseMinutes"] < 2**32:
        holds.append("supportResponse")
    for key, value in data["evidence"].items():
        if not files.valid_pin(value):
            holds.append(key)
    if any(not number(value) for value in data["maxIncrease"].values()):
        holds.append("maxIncrease")
    delta = {}
    for key, trial in data["trials"].items():
        count, offline = trial["physicalDevices"], trial["disconnected"]
        min_devices = 20 if key == "tens" else 100
        if type(count) is not int or not min_devices <= count < 2**32 or (
                key == "tens" and count >= 100):
            holds.append(key + ".physicalDevices")
        if type(offline) is not int or (key == "partition" and (
                type(count) is not int or not 0 < offline < count)) or (key != "partition" and offline != 0):
            holds.append(key + ".disconnected")
        if not files.valid_pin(trial["evidence"]):
            holds.append(key + ".evidence")
        delta[key] = {}
        for metric in METRICS:
            before, after = trial["baseline"][metric], trial["extensions"][metric]
            limit = data["maxIncrease"][metric]
            if not number(before) or not number(after):
                holds.append(key + "." + metric)
                continue
            delta[key][metric] = after - before
            if number(limit) and after - before > limit:
                holds.append(key + "." + metric)
    # Metadata alone cannot establish readiness.
    if failures is None:
        if not holds:
            holds.append("unverifiedArtifacts")
    else:
        for field in failures:
            key = field.split(".", 1)[1]
            if key not in holds:
                holds.append(key)
    return {"schema": 1, "ready": not holds, "holds": holds, "increase": delta}


def _record(root, path):
    raw = bytearray()
    stamp = files.read(root, path.name, LIMIT, raw.extend)
    data = json.loads(raw.decode("utf-8"), object_pairs_hook=review.unique)
    return data, hashlib.sha256(raw).hexdigest(), stamp


def load(path):
    """Read metadata for inspection only. Admission always uses check()."""
    with files.directory(path) as root:
        data, fingerprint, _ = _record(root, path)
    return data, fingerprint


def check(path, expected=None, binding=None):
    with files.directory(path) as root:
        data, fingerprint, record = _record(root, path)
        if binding is not None and (not files.valid_pin(expected) or fingerprint != expected):
            raise files.Refused("approvalMismatch")
        validate_shape(data)
        if binding is not None and any(binding[k] != data[k] for k in (
                "main", "catalogSha256", "publisherKey", "sequence", "issuedAt", "expiresAt")):
            raise files.Refused("releaseMismatch")
        pins = {"evidence." + key: data["evidence"][key] for key in CHECKS}
        pins.update({"trials." + key + ".evidence": data["trials"][key]["evidence"] for key in TRIALS})
        failures = files.verify(root, pins)
        # Re-open the directory chain to catch changes to the report or an
        # ancestor while the supporting files were being streamed.
        with files.directory(path) as current:
            if (not os.path.samestat(os.fstat(root), os.fstat(current)) or
                    files.stamp(os.stat(path.name, dir_fd=current, follow_symlinks=False)) != record):
                raise files.Refused("changed")
    report = evaluate(data, time.time(), failures=failures)
    return {"sha256": fingerprint, **report,
            "artifacts": {"required": len(pins), "verified": len(pins) - len(failures), "failures": failures}}


def require(path, expected, binding):
    if not isinstance(binding, dict):
        raise ValueError("public release held, missing release identity")
    try:
        report = check(path, expected, binding)
    except (OSError, ValueError, RecursionError, TypeError, KeyError):
        raise ValueError("public release held, check the pinned pilot bundle and release identity") from None
    if not report["ready"]:
        raise ValueError("public release held, check pilot evidence for " + report["holds"][0])
    return report["sha256"]


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    options = parser.add_mutually_exclusive_group(required=True)
    options.add_argument("--template", action="store_true")
    options.add_argument("--check", type=Path)
    args = parser.parse_args()
    if args.template:
        print(json.dumps(template(), indent=2))
        return 0
    try:
        report = check(args.check)
    except (OSError, ValueError, RecursionError, TypeError) as exc:
        detail = files.reason(exc) if isinstance(exc, (OSError, files.Refused)) else "invalidRecord"
        print(json.dumps({"schema": 1, "ready": False, "holds": ["invalidEvidence"], "detail": detail}))
        return 2
    print(json.dumps(report, sort_keys=True))
    return 0 if report["ready"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
