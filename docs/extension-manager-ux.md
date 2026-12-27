# Extension manager design review

The first visit, a search for a known package, an update and a link from
the catalog website each start with a different question. The manager
keeps **My extensions** and **Catalog** as its two primary destinations.
These findings come from an interface walkthrough with synthetic data.
They have not been measured in a user study.

| Question | Finding and change | Design principle |
|---|---|---|
| Which packages come from publishers? | Five examples preceded the reviewed releases. Published packages now appear above examples. A package card shows the publisher namespace or a bundled example label beside its version. A file cannot borrow either label. | [Hick’s Law](https://lawsofux.com/hicks-law/) |
| Where will this appear? | Users had to infer placement from a description. Cards group each destination with the package description and list a destination once even when several contributions share it. | [Law of Proximity](https://lawsofux.com/law-of-proximity/) |
| Where are my updates? | The Updates action wrapped onto another line among inventory filters. It now sits next to More in My extensions. Its badge counts updates ready for review. Back restores the previous inventory filter. | [Law of Common Region](https://lawsofux.com/law-of-common-region/) |
| What if my search returns nothing? | A category could hide a matching catalog result. An empty category now offers a direct route to the matching listings while retaining the search. | [Cognitive Load](https://lawsofux.com/cognitive-load/) |
| Which action should I take? | Review and Manage had the same emphasis. The review button has an accent outline and an explicit action label. Narrow cards give buttons a taller target and the review dialog uses a larger minimum target on coarse pointers. | [Fitts’s Law](https://lawsofux.com/fittss-law/) |
| What will change? | The disabled state after installation was below several disclosures. It now appears directly under the permission summary. Added and removed permissions have separate headings. | [Von Restorff Effect](https://lawsofux.com/von-restorff-effect/) |

## From a website link

The desktop resolves the complete package ID and digest against the reviewed
catalog shipped in that build. The result is independent of search filters
and of a file the user has opened. A missing match gives update guidance.
It never selects a different version or searches the network. A matching
new package or update can open the same native-validated review as the
catalog button. Confirmation remains explicit. A package already installed
and disabled needs a separate enable action.

An open dialog takes priority over an incoming link. Cancelling leaves the
linked card visible. **Back to Catalog** restores normal browsing, including
an open file. Ordinary browsing does not preview package bytes.

## Verification

Use the [manager walkthrough](extensions.md) and run the render tests
from `client`.

```sh
npm test -- ExtensionCatalog.render CatalogStorefront.render ExtensionPackages.render reviewLinks
```

Check English and Russian at desktop and narrow panel widths. Use a clean
store and a store with both enabled and older installed packages. Check
keyboard focus on Cancel and test a link while a Settings search is active.
Exercise an unknown ID, an old digest, a local example, a file with the same
ID and a native preview whose returned bytes do not match. Confirm that
none of those alternatives can replace the selected official offer.
