#!/usr/bin/env python3
"""Resolve and qualify one official Qwen Code and Hermes Agent release on Linux."""
import argparse
import base64
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import urllib.request

ROOT = Path(__file__).resolve().parents[2]
HERMES = "https://api.github.com/repos/NousResearch/hermes-agent"
VERSION = re.compile(r"[0-9]+\.[0-9]+\.[0-9]+")


def download(url, path, limit=256 << 20):
    digest = hashlib.sha256()
    with urllib.request.urlopen(url, timeout=90) as response, path.open("xb") as target:
        while chunk := response.read(1 << 20):
            if target.tell() + len(chunk) > limit:
                raise ValueError(f"Oversized package from {url}")
            digest.update(chunk)
            target.write(chunk)
    return digest.hexdigest()


def metadata(url):
    with urllib.request.urlopen(url, timeout=45) as response:
        return json.loads(response.read(4 << 20))


def extract(archive, directory):
    with tarfile.open(archive, "r:gz") as package:
        members = package.getmembers()
        if len(members) > 100_000 or sum(m.size for m in members) > 1 << 30:
            raise ValueError("Oversized agent package")
        package.extractall(directory, members=members, filter="data")


def qwen(root, env):
    package = metadata("https://registry.npmjs.org/@qwen-code%2Fqwen-code/latest")
    version, dist = package["version"], package["dist"]
    if package["name"] != "@qwen-code/qwen-code" or not VERSION.fullmatch(version):
        raise ValueError("Unexpected Qwen Code release")
    url = f"https://registry.npmjs.org/@qwen-code/qwen-code/-/qwen-code-{version}.tgz"
    if url != dist["tarball"]:
        raise ValueError("Unexpected Qwen Code registry")
    archive = root / "qwen.tgz"
    digest = download(url, archive)
    with archive.open("rb") as stream:
        integrity = "sha512-" + base64.b64encode(hashlib.file_digest(stream, "sha512").digest()).decode()
    if integrity != dist["integrity"]:
        raise ValueError("Qwen Code package integrity mismatch")
    extract(archive, root / "qwen")
    target = root / "node_modules/@qwen-code/qwen-code"
    target.parent.mkdir(parents=True)
    (root / "qwen/package").rename(target)
    manifest = json.loads((target / "package.json").read_text())
    if manifest["version"] != version or manifest["name"] != package["name"]:
        raise ValueError("Qwen Code archive identity mismatch")
    program = target / "cli-entry.js"
    actual = subprocess.check_output([program, "--version"], env=env, text=True, cwd=root, timeout=30)
    if actual.strip() != version:
        raise ValueError("Qwen Code executable version mismatch")
    return program, dict(version=version, source=url, integrity=integrity, sha256=digest)


def hermes(root, env):
    release = metadata(f"{HERMES}/releases/latest")
    tag = release["tag_name"]
    if release["draft"] or release["prerelease"] or not tag.startswith("v") or not VERSION.fullmatch(tag[1:]):
        raise ValueError("Unexpected Hermes Agent release")
    commit = metadata(f"{HERMES}/commits/{tag}")["sha"]
    if not re.fullmatch(r"[a-f0-9]{40}", commit):
        raise ValueError("Invalid Hermes Agent commit")
    url = f"https://codeload.github.com/NousResearch/hermes-agent/tar.gz/{commit}"
    archive = root / "hermes.tgz"
    digest = download(url, archive)
    extract(archive, root / "hermes")
    project = root / "hermes" / f"hermes-agent-{commit}"
    lock = project / "uv.lock"
    lock_sha = hashlib.sha256(lock.read_bytes()).hexdigest()
    subprocess.run(["uv", "sync", "--frozen", "--no-dev", "--python", "3.14", "--quiet"],
                   cwd=project, env=env, timeout=420, check=True)
    program = project / ".venv/bin/hermes"
    # Hermes derives its version from Git metadata unavailable in a source
    # archive. The official release tag and commit above identify this tree.
    about = subprocess.check_output([program, "--version"], cwd=project, env=env, timeout=30, text=True)
    if "Hermes Agent" not in about or str(project) not in about:
        raise ValueError("Hermes executable does not identify the selected source")
    return program, dict(version=tag[1:], commit=commit, source=url, sha256=digest, lock_sha256=lock_sha)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--hgs", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    if not sys.platform.startswith("linux") or not args.hgs.is_file():
        raise ValueError("This contract needs Linux and a built hgs")
    for command in ("node", "tmux", "uv"):
        if not shutil.which(command):
            raise ValueError(f"Missing native test prerequisite {command}")
    args.output.parent.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory(prefix="zerus-preview-") as directory:
        root = Path(directory)
        home = root / "home"
        home.mkdir()
        env = dict(PATH=os.environ["PATH"], HOME=str(home), LANG="C.UTF-8",
                   XDG_CACHE_HOME=str(root / "cache"), UV_CACHE_DIR=str(root / "uv"),
                   UV_PYTHON_INSTALL_DIR=str(root / "python"), PYTHONDONTWRITEBYTECODE="1")
        qwen_bin, qwen_receipt = qwen(root, env)
        hermes_bin, hermes_receipt = hermes(root, env)
        receipt = dict(qwen=qwen_receipt, hermes=hermes_receipt, passed=False)
        args.output.write_text(json.dumps(receipt, indent=2) + "\n")
        env.update(HGS_TEST_BIN=str(args.hgs.resolve()), ZERUS_TEST_QWEN_BIN=str(qwen_bin),
                   ZERUS_TEST_HERMES_BIN=str(hermes_bin))
        subprocess.run([sys.executable, "-m", "unittest", "-v", "test_qwen_hermes_native"],
                       cwd=ROOT / "tests", env=env, check=True, timeout=210)
        receipt["passed"] = True
        args.output.write_text(json.dumps(receipt, indent=2) + "\n")


if __name__ == "__main__":
    main()
