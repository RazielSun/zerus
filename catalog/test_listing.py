"""Publisher card checks against a synthetic active offer."""

import unittest

if __package__:
    from . import listing
else:
    import listing


PACKAGE = "ember.shift-watch"
VERSION = "1.10.0"
TEXT = {"name": "Shift Watch", "description": "Review tool activity.", "dataUse": "Event counts."}
SHOT = {"url": "https://images.example.org/first-view.webp", "alt": "Sample counts."}
CARD = {
    "schema": 1, "id": PACKAGE, "version": VERSION,
    "defaultLocale": "en", "locales": {"en": TEXT},
    "license": "0BSD", "support": "https://example.org/help",
    "history": [{"version": VERSION, "summary": "Added tool outcomes."},
                {"version": "1.9.9", "summary": "Added event counts."}],
}


class Listing(unittest.TestCase):
    def rejected(self, **patch):
        with self.subTest(patch=patch), self.assertRaises(ValueError):
            listing.validate({**CARD, **patch}, PACKAGE, VERSION)

    def test_minimal_and_localized_cards(self):
        self.assertIsNone(listing.validate(CARD, PACKAGE, VERSION))
        translated = {
            **CARD, "homepage": "https://example.org/",
            "screenshots": [SHOT], "license": "Apache-2.0",
            "locales": {"en": TEXT, "pt-BR": {**TEXT, "name": "Visão geral"}, "zh-Hans": TEXT},
        }
        self.assertIsNone(listing.validate(translated, PACKAGE, VERSION))

    def test_fields_and_package_binding(self):
        for field in CARD:
            broken = CARD.copy()
            del broken[field]
            with self.subTest(field=field), self.assertRaises(ValueError):
                listing.validate(broken, PACKAGE, VERSION)
            self.rejected(**{field: None})
        for schema in [True, 1.0, 0, "1"]:
            self.rejected(schema=schema)
        self.rejected(id="ember.other")
        self.rejected(version="1.9.9")
        self.rejected(permissions=[])
        self.rejected(license="MIT OR Apache-2.0")
        self.rejected(license="x" * 65)
        self.rejected(defaultLocale=[])
        self.rejected(defaultLocale="es")

    def test_locales_and_text(self):
        self.rejected(locales={"en": {**TEXT, "html": ""}})
        self.rejected(locales={"en": {"name": "Tiny"}})
        self.rejected(locales={"en": TEXT, "en_us": TEXT})
        self.rejected(locales=dict.fromkeys("en es fr de it fa ja ko zh".split(), TEXT))
        self.rejected(locales={"en": {**TEXT, "description": "x" * 321}})
        self.rejected(locales={"en": {**TEXT, "dataUse": "x" * 241}})
        for value in ["", " ", " padded", "x" * 65, 1, "\x00", "\ud800", "A\nB", "A\u202eB",
                      "<b>View</b>", "&#60;img&#62;", "[open](javascript:x)", "**Bold**",
                      "https://example.org"]:
            self.rejected(locales={"en": {**TEXT, "name": value}})

    def test_links_and_screen_descriptions(self):
        for value in [False, "http://example.org", "https://localhost", "https://127.0.0.1",
                      "https://example.org:8080/a", "https://user@example.org", "https://h.local",
                      "https://example.org\n", "https://example.org?token=redacted", "https://a.org/#x",
                      "https://a.org/../x", "https://a.org/%2f", "https://a.org//x", "https://a.org\\x",
                      "https://a.org/" + "x" * 256, "https://a.例子", "https://xn--label.example.org"]:
            self.rejected(support=value)
            self.rejected(homepage=value)
        self.rejected(screenshots=[SHOT] * 2)
        self.rejected(screenshots=[{**SHOT, "url": f"https://example.org/{i}.png"} for i in range(4)])
        self.rejected(screenshots=[{**SHOT, "alt": "<view>"}])
        self.rejected(screenshots=[{"url": SHOT["url"]}])
        for url in ["https://example.png", "https://example.org/view.svg", "file:///test.png"]:
            self.rejected(screenshots=[{**SHOT, "url": url}])

    def test_history_starts_at_current_and_descends_numerically(self):
        first, second = CARD["history"]
        self.rejected(history=[])
        self.rejected(history=[second])
        self.rejected(history=[first, first])
        self.rejected(history=[{**first, "summary": "<h1>Title</h1>"}])
        self.rejected(history=[first, *({**first, "version": f"1.0.{i}"} for i in reversed(range(16)))])
        for version in [None, "1.11.0", "1.0", "01.0.0", "1.9.4294967296", "0.1.0-dev"]:
            self.rejected(history=[first, {**second, "version": version}])


if __name__ == "__main__":
    unittest.main()
