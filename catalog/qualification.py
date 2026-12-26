"""Check closed-pilot evidence for one exact public catalog release. Never publish."""

import argparse
import hashlib
import json
import math
from pathlib import Path
import re
import time

import review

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


def pin(value):
    return isinstance(value, str) and bool(re.fullmatch("[0-9a-f]{64}", value)) and value != "0" * 64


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


def evaluate(data, now):
    shape(data, template())
    if type(data["schema"]) is not int or data["schema"] != 1:
        raise ValueError("unsupported qualification schema")
    holds = []
    if not isinstance(data["main"], str) or not re.fullmatch(review.SHA, data["main"]):
        holds.append("main")
    for key in ("catalogSha256", "publisherKey"):
        if not pin(data[key]):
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
        if not pin(value):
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
        if not pin(trial["evidence"]):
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
    return {"schema": 1, "ready": not holds, "holds": holds, "increase": delta}


def load(path):
    if not path.is_file() or path.is_symlink():
        raise ValueError("choose a regular private evidence file")
    with path.open("rb") as file:
        raw = file.read(LIMIT + 1)
    if len(raw) > LIMIT:
        raise ValueError("oversize evidence")
    data = json.loads(raw.decode("utf-8"), object_pairs_hook=review.unique)
    return data, hashlib.sha256(raw).hexdigest()


def require(path, expected, binding):
    data, fingerprint = load(path)
    if (not pin(expected) or fingerprint != expected or not evaluate(data, time.time())["ready"]
            or any(binding[k] != data[k] for k in (
                "main", "catalogSha256", "publisherKey", "sequence", "issuedAt", "expiresAt"))):
        raise ValueError("public release held pending current, matching pilot evidence")
    return fingerprint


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
        data, fingerprint = load(args.check)
        report = evaluate(data, time.time())
    except (OSError, ValueError, RecursionError, TypeError):
        print(json.dumps({"schema": 1, "ready": False, "holds": ["invalidEvidence"]}))
        return 2
    print(json.dumps({**report, "sha256": fingerprint}, sort_keys=True))
    return 0 if report["ready"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
