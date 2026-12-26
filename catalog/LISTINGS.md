# Write a package listing

Start with [Fleet Pulse](kiln/listings/fleet-pulse.json) for a first
release or [Batch Watch](kiln/listings/batch-watch.json) for an update.
Put one UTF-8 JSON file in `catalog/NAMESPACE/listings/` for each active
package in the latest catalog. Remove only the first label from its ID
for the filename. For example, `trestle.team.desk` uses
`catalog/trestle/listings/team.desk.json`.

Keep the listing separate from the manifest, signed catalog and generated
review record. The listing helps a person choose a package. Only the
verified package determines its requirements and permissions.

| Field | What to provide |
| --- | --- |
| `schema`, `id`, `version` | Integer 1, the full package ID and its exact active package version. |
| `defaultLocale`, `locales` | A default key and 1 to 8 translations. Use a lowercase two- or three-letter language, an optional title-case script and optional uppercase two-letter region. Examples include `en`, `pt-BR` and `zh-Hans`. |
| Each translation | `name` up to 64 characters, `description` up to 320 and `dataUse` up to 240. Say where the result appears and which data Zerus displays. |
| `license` | A single license identifier such as `MIT`, `0BSD` or `Apache-2.0`, up to 64 characters. Reviewers check the actual license. The tool checks its spelling pattern only. License expressions are unsupported. |
| `support`, optional `homepage` | HTTPS links to a public support channel and project page. Keep private contact details out of the listing. |
| `history` | 1 to 16 entries, newest first. Each has a package `version` and a `summary` up to 240 characters. |
| Optional `screenshots` | Up to three distinct links. Each entry has a `url` ending in `.png`, `.jpg`, `.jpeg` or `.webp` and an `alt` description up to 160 characters. Use synthetic data. |

Use one printable plain-text line per text field. Omit surrounding
whitespace, markup and embedded links. Put links only in designated URL
fields. Use up to 256 ASCII characters, lowercase `https://`, a lowercase
dotted domain and simple path segments made of letters, digits or
`._~-`. Omit credentials, ports, IP addresses, encoded domains, dot
segments, percent escapes, queries and fragments. Omit unused optional
fields. Extra keys and nulls fail validation.

Reviewers should compare all translations with the reproduced grants and
confirm the destination and content of each link independently. Validation
never fetches a link. Display descriptions as text, disable automatic
linking and never load remote images automatically.

When updating a package, change `version` and prepend its release note.
Keep versions strictly descending. Drop the oldest note when adding a
seventeenth. When withdrawing an older version, retain the current card
for any newer active offer. Remove the card if the package leaves the
active catalog. Preserve the release history and withdrawal records.

Run the [offline review](README.md#review-a-submission) from the root of
your trusted checkout to check the listings alongside the catalog.

```sh
python3 -B catalog/review.py --audit --hgs "$(command -v hgs)"
```
