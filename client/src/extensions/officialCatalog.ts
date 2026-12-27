// Reviewed data bundled with this release. A listing is plain text. Only
// the native preview can admit a manifest at install or update time.
import snapshot from "./official.json";
import { tr, trNoop, uiLanguage } from "../i18n";
import { checkPreview, validPackageId, validPackageLabel, type PackagePreview } from "./packages";
import { packageReference, validVersion } from "./profilePackages";
import type { CatalogPackage } from "./extensionCatalog";
import type { Withdrawal } from "./catalogFile";

// The original first-party Kiln cards predate translated listings. Only
// these exact strings get an app translation when the requested locale is absent.
const kilnCopy = new Set<string>([
  trNoop("Check whether a batch job is advancing. See plan progress beside counts of successful and failed tool calls in the session side panel."),
  trNoop("Zerus displays plan progress and counts recent tool outcomes for the selected session."),
  trNoop("Compare the number of active sessions with the total across selected computers in Overview."),
  trNoop("Zerus displays two aggregate session counts for the current selection."),
  trNoop("Pick up a session from a teammate. Check the plan, subagent status and a breakdown of recent activity in the side panel."),
  trNoop("Zerus displays plan progress, subagent activity and counts by event type for the selected session."),
]);

type Copy = { name: string; description: string; dataUse: string };
type Listing = {
  schema: number; id: string; version: string; license: string; support: string;
  defaultLocale: string; locales: Record<string, Copy>;
};
type Published = PackagePreview & { namespace: string; listing: Listing };
type Official = {
  schema: number; entries: Published[];
  withdrawn: (Pick<Withdrawal, "id" | "version" | "digest"> & { namespace: string })[];
};

function owned(namespace: string, id: string) {
  return validPackageLabel(namespace) && namespace !== "studio" && namespace !== "zerus"
    && validPackageId(id) && id.startsWith(namespace + ".");
}

export function readOfficialCatalog(data: unknown) {
  const { schema, entries, withdrawn } = data as Official;
  if (schema !== 1 || !Array.isArray(entries) || entries.length > 256 ||
      !Array.isArray(withdrawn) || withdrawn.length > 512) throw new Error("Invalid official catalog");
  const notices: Withdrawal[] = withdrawn.map(({ namespace, id, digest, version }) => {
    if (!owned(namespace, id) || !validVersion(version) || !/^[0-9a-f]{64}$/.test(digest))
      throw new Error("Invalid withdrawal");
    return { id, version, digest };
  });
  const seen = new Set<string>();
  const packages = entries.map(({ namespace, manifest, digest, listing }): CatalogPackage => {
    const { id, version } = checkPreview({ manifest, digest }).manifest;
    if (!owned(namespace, id) || seen.has(id) || listing.schema !== 1 || listing.id !== id ||
        listing.version !== version || typeof listing.support !== "string" || typeof listing.license !== "string" ||
        !Object.hasOwn(listing.locales, listing.defaultLocale) ||
        notices.some(w => w.id === id && (w.digest === digest || w.version === version)))
      throw new Error("Invalid official listing");
    seen.add(id);
    for (const copy of Object.values(listing.locales)) {
      if (![copy.name, copy.description, copy.dataUse].every(v => typeof v === "string" && v.length > 0))
        throw new Error("Invalid official translation");
    }
    const copy = (field: keyof Copy) => {
      const localized = listing.locales[uiLanguage()];
      if (localized) return localized[field];
      const text = listing.locales[listing.defaultLocale][field];
      return namespace === "kiln" && kilnCopy.has(text) ? tr(text) : text;
    };
    return {
      kind: "package", id, manifest, reference: packageReference({ manifest, digest }),
      get title() { return copy("name"); },
      get description() { return copy("description"); },
      official: { namespace, license: listing.license, support: listing.support,
        get dataUse() { return copy("dataUse"); } },
    };
  });
  return { packages, notices };
}

export const officialCatalog = readOfficialCatalog(snapshot);
