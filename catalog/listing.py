"""Check publisher-supplied listing data offline. Never fetch a link or render markup."""

import re


def _require(condition, detail):
    if not condition:
        raise ValueError(f"listing: {detail}")


def _fields(value, path, required, optional=()):
    _require(isinstance(value, dict), f"{path} must be an object")
    for key in sorted(required):
        _require(key in value, f"missing {path}.{key}")
    _require(not (value.keys() - required - set(optional)), f"unknown field in {path}")


def _text(value, path, limit):
    _require(isinstance(value, str) and 1 <= len(value) <= limit
             and value == value.strip() and value.isprintable()
             and not re.search(r"[<>\[\]`*\\]|__|~~|://|^#|&[#a-zA-Z0-9]+;", value),
             f"{path} needs one plain-text line of 1 to {limit} characters")


def _link(value, path):
    # Keep one unambiguous ASCII representation. Even valid links are
    # untrusted descriptive metadata, never download or enrollment inputs.
    error = f"{path} needs an HTTPS domain and simple path"
    _require(isinstance(value, str) and len(value) <= 256 and value.startswith("https://"), error)
    host, _, tail = value[8:].partition("/")
    labels = host.split(".")
    _require(1 < len(labels) and len(host) <= 253 and re.fullmatch("[a-z]{2,63}", labels[-1])
             and labels[-1] not in {"localhost", "local", "internal"}
             and all(re.fullmatch("[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?", label)
                     and not label.startswith("xn--") for label in labels)
             and all(part not in {".", ".."} and re.fullmatch("[a-zA-Z0-9._~-]+", part)
                     for part in tail.split("/") if part)
             and "//" not in tail and not tail.startswith("/"), error)


def _version(value):
    error = "history needs three decimal u32 version components without leading zeros"
    _require(isinstance(value, str) and len(value) <= 32, error)
    parts = value.split(".")
    _require(len(parts) == 3 and all(re.fullmatch("0|[1-9][0-9]{0,9}", p) and int(p) < 2**32
                                    for p in parts), error)
    return tuple(map(int, parts))


def validate(document, package_id, version):
    """Bind the public card to an active package in a reproduced review."""
    _fields(document, "$", {"schema", "id", "version", "defaultLocale", "locales",
                             "license", "support", "history"}, {"homepage", "screenshots"})
    _require(type(document["schema"]) is int and document["schema"] == 1, "expected schema 1")
    _require(document["id"] == package_id and document["version"] == version,
             "id or version differs from the active package")
    locales = document["locales"]
    _require(isinstance(locales, dict) and 1 <= len(locales) <= 8, "expected 1 to 8 locales")
    default = document["defaultLocale"]
    _require(isinstance(default, str) and default in locales, "defaultLocale must identify a locale")
    for tag, data in locales.items():
        _require(isinstance(tag, str) and re.fullmatch("[a-z]{2,3}(?:-[A-Z][a-z]{3})?(?:-[A-Z]{2})?", tag),
                 "use a language tag such as en or pt-BR")
        _fields(data, tag, {"name", "description", "dataUse"})
        _text(data["name"], f"{tag}.name", 64)
        _text(data["description"], f"{tag}.description", 320)
        _text(data["dataUse"], f"{tag}.dataUse", 240)

    license_id = document["license"]
    _require(isinstance(license_id, str) and re.fullmatch("[A-Za-z0-9][A-Za-z0-9.-]{0,63}", license_id),
             "expected a single license identifier such as MIT")
    _link(document["support"], "support")
    if "homepage" in document:
        _link(document["homepage"], "homepage")
    shots = document.get("screenshots", [])
    _require(isinstance(shots, list) and len(shots) <= 3, "expected at most 3 screenshots")
    seen = set()
    for i, shot in enumerate(shots):
        path = f"screenshots[{i}]"
        _fields(shot, path, {"url", "alt"})
        _link(shot["url"], f"{path}.url")
        _require(re.search(r"/[^/]+\.(?:png|jpe?g|webp)$", shot["url"][8:]) and shot["url"] not in seen,
                 f"{path} needs a distinct PNG, JPEG or WebP link")
        seen.add(shot["url"])
        _text(shot["alt"], f"{path}.alt", 160)

    history = document["history"]
    _require(isinstance(history, list) and 1 <= len(history) <= 16, "expected 1 to 16 history entries")
    previous = None
    for i, item in enumerate(history):
        path = f"history[{i}]"
        _fields(item, path, {"version", "summary"})
        number = _version(item["version"])
        _require(number < previous if i else item["version"] == version,
                 "history must start at the active version and descend")
        previous = number
        _text(item["summary"], f"{path}.summary", 240)
