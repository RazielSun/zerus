import { blockedCopy, safetyBlock } from "./incidentDecisions";
import { catalogBlockReason, withdrawalMatches, type CatalogFile, type CatalogFileEntry, type UnavailablePackage } from "./catalogFile";
import { officialCatalog } from "./officialCatalog";
import { extensionCatalog, type CatalogPackage } from "./extensionCatalog";
import type { InstalledPackage, PackageSnapshot } from "./packages";
import { comparePackage } from "./profilePackages";

export const updateChoicesKey = "client/extensionUpdateChoices";
export const postponeMs = 24 * 60 * 60 * 1000;
const maxChoices = 64;
export type UpdateChoice = { key: string; until: number };
type Listing = CatalogPackage | CatalogFileEntry;
export type Update = {
  current: InstalledPackage;
  version: string;
  source?: CatalogFile;
  withdrawn: boolean;
} & (
  | { entry: Listing; unavailable?: never; reason: ReturnType<typeof catalogBlockReason> | "conflict" | "safety";
      key: string; added: string[]; removed: string[] }
  | { entry?: never; unavailable: UnavailablePackage; reason: "api"; key?: never }
);

// Digests bind ID, version, permissions and payload. A changed installer,
// offer, publisher, handover or repository must not inherit a dismissal.
// The preferences contain no manifest text, endpoint or authority.
function keyFor(entry: Listing, current: InstalledPackage) {
  const local = "kind" in entry;
  const proof = local ? undefined : entry.proof;
  return [local ? "app" : "file", current.digest, entry.reference.digest, proof?.publicKey,
    local ? undefined : entry.edition?.nextKey, proof?.repositorySource].join(":");
}

function newer(version: string, previous: string) {
  const a = version.split(".").map(Number), b = previous.split(".").map(Number);
  return (a[0] - b[0] || a[1] - b[1] || a[2] - b[2]) > 0;
}

export function packageUpdates(snapshot: PackageSnapshot | undefined, file?: CatalogFile): Update[] {
  if (!snapshot) return [];
  const result: Update[] = [];
  const byId = new Map(snapshot.packages.map(p => [p.manifest.id, p]));
  const warned = (p: InstalledPackage) => !!blockedCopy(snapshot.incidents, p) || !!p.advisories?.some(n => n.digest === p.digest) ||
    officialCatalog.notices.some(w => withdrawalMatches(w, p)) || !!file?.withdrawn.some(w => withdrawalMatches(w, p));
  function offer(entry: Listing, source?: CatalogFile) {
    const current = byId.get(entry.reference.id);
    if (!current) return;
    const comparison = comparePackage(entry.reference, snapshot);
    const conflict = comparison.status === "permissions" || comparison.status === "different";
    if (comparison.status !== "older" && !conflict) return;
    const reason = safetyBlock(snapshot?.incidents, entry.reference) ? "safety" : catalogBlockReason(entry, current) ?? (conflict ? "conflict" : undefined);
    const before = current.manifest.permissions, after = entry.reference.permissions;
    result.push({
      current, source, entry, reason, key: keyFor(entry, current), version: entry.reference.version,
      withdrawn: warned(current), added: after.filter(p => !before.includes(p)),
      removed: before.filter(p => !after.includes(p)),
    });
  }
  for (const entry of extensionCatalog) if (entry.kind === "package") offer(entry);
  for (const entry of file?.packages ?? []) offer(entry, file);
  for (const unavailable of file?.unavailable ?? []) {
    const current = byId.get(unavailable.id);
    if (!current || !newer(unavailable.version, current.manifest.version)) continue;
    result.push({ unavailable, source: file, current, version: unavailable.version, reason: "api", withdrawn: warned(current) });
  }
  return result;
}

const keyShape = /^(app|file):[0-9a-f]{64}:[0-9a-f]{64}(?::(?:[0-9a-f]{64})?){3}$/;
export function readUpdateChoices(raw: string): UpdateChoice[] | undefined {
  if (raw === "") return [];
  if (raw.length > 32 * 1024) return;
  try {
    const data = JSON.parse(raw);
    if (data?.version !== 1 || Object.keys(data).length !== 2 ||
      !Array.isArray(data.items) || data.items.length > maxChoices) return;
    const seen = new Set<string>();
    for (const item of data.items) {
      if (typeof item?.key !== "string" || !keyShape.test(item.key) || seen.has(item.key) ||
        Object.keys(item).length !== 2 || !Number.isSafeInteger(item.until) || item.until < 0) return;
      seen.add(item.key);
    }
    return data.items;
  } catch { return; }
}

export function updateChoice(update: Update, choices: readonly UpdateChoice[], now: number) {
  if (update.reason || update.withdrawn) return;
  return choices.find(c => c.key === update.key &&
    (c.until === 0 || (c.until > now && c.until - now <= postponeMs)));
}

export function writeUpdateChoice(choices: readonly UpdateChoice[], update: Update,
  action: "later" | "skip" | "restore", now: number) {
  if (update.reason || !update.key || update.withdrawn) return;
  const items = choices.filter(c => c.key !== update.key && (!c.until || c.until > now));
  if (action !== "restore")
    items.unshift({ key: update.key, until: action === "skip" ? 0 : now + postponeMs });
  return items.length ? JSON.stringify({ version: 1, items: items.slice(0, maxChoices) }) : "";
}
