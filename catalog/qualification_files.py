"""Read a private, content-addressed pilot bundle. Never open a path from JSON."""

from contextlib import contextmanager
import hashlib
import os
import re
import stat


ARTIFACT_LIMIT = 8 * 1024 * 1024
CHUNK = 64 * 1024


class Refused(ValueError):
    """Only these fixed codes may cross the command boundary."""


def valid_pin(value):
    return isinstance(value, str) and bool(re.fullmatch("[0-9a-f]{64}", value)) and value != "0" * 64


def private(info):
    if info.st_uid != os.geteuid() or info.st_mode & 0o077:
        raise Refused("notPrivate")


@contextmanager
def directory(path):
    # Pin each component. Checking is_symlink() before an ordinary open
    # would still follow an ancestor or a link swapped in during the check.
    if (os.name != "posix" or os.open not in os.supports_dir_fd or
            not hasattr(os, "O_NOFOLLOW") or not hasattr(os, "O_DIRECTORY")):
        raise Refused("unsupportedFilesystem")
    if path.anchor != "/" or ".." in path.parts or not path.name:
        raise Refused("unsafePath")
    flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW
    root = os.open("/", flags)
    try:
        for component in path.parent.parts[1:]:
            child = os.open(component, flags, dir_fd=root)
            os.close(root)
            root = child
        private(os.fstat(root))
        yield root
    finally:
        os.close(root)


def stamp(info):
    return info.st_dev, info.st_ino, info.st_size, info.st_mtime_ns, info.st_ctime_ns


def read(root, name, limit, consume):
    initial = os.stat(name, dir_fd=root, follow_symlinks=False)
    if not stat.S_ISREG(initial.st_mode) or initial.st_nlink != 1:
        raise Refused("unsafeFile")
    private(initial)
    # O_NONBLOCK prevents waiting on a FIFO substituted for an evidence file.
    flags = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_NOCTTY
    fd = os.open(name, flags, dir_fd=root)
    try:
        info = os.fstat(fd)
        if stamp(initial) != stamp(info):
            raise Refused("changed")
        if not info.st_size:
            raise Refused("empty")
        if info.st_size > limit:
            raise Refused("oversize")
        left = info.st_size
        while left:
            chunk = os.read(fd, min(left, CHUNK))
            if not chunk:
                raise Refused("changed")
            consume(chunk)
            left -= len(chunk)
        if os.read(fd, 1) or stamp(os.fstat(fd)) != stamp(info):
            raise Refused("changed")
        return stamp(info)
    finally:
        os.close(fd)


def verify(root, pins):
    """One bounded read per distinct pin. Discard all state between checks."""
    failures = {}
    pending = {}
    for field, pin in pins.items():
        if not valid_pin(pin):
            failures[field] = "invalidPin"
        else:
            pending.setdefault(pin, []).append(field)
    if not pending:
        return failures
    try:
        folder = os.open("artifacts", os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=root)
        try:
            private(os.fstat(folder))
            files = {}
            for pin, fields in pending.items():
                digest = hashlib.sha256()
                try:
                    saved = read(folder, pin, ARTIFACT_LIMIT, digest.update)
                    if digest.hexdigest() != pin:
                        raise Refused("digestMismatch")
                    files[pin] = saved
                except (OSError, Refused) as exc:
                    failures.update(dict.fromkeys(fields, reason(exc)))
            for pin, saved in files.items():
                try:
                    same = stamp(os.stat(pin, dir_fd=folder, follow_symlinks=False)) == saved
                except OSError:
                    same = False
                if not same:
                    failures.update(dict.fromkeys(pending[pin], "changed"))
            private(os.fstat(folder))
            if not os.path.samestat(os.fstat(folder), os.stat("artifacts", dir_fd=root, follow_symlinks=False)):
                raise Refused("changed")
        finally:
            os.close(folder)
    except (OSError, Refused) as exc:
        for fields in pending.values():
            failures.update(dict.fromkeys(fields, reason(exc)))
    return failures


def reason(exc):
    if isinstance(exc, Refused):
        return str(exc)
    return "missing" if isinstance(exc, FileNotFoundError) else "unreadableOrLinked"
