import { expect, it } from "vitest";
import { readUpdateChoices, writeUpdateChoice, packageUpdates, updateChoice, postponeMs } from "./packageUpdates";
import { extensionCatalog, type CatalogPackage } from "./extensionCatalog";
import type { CatalogFile, CatalogFileEntry } from "./catalogFile";
import type { InstalledPackage, PackageSnapshot } from "./packages";
import { packageReference } from "./profilePackages";

const [app] = extensionCatalog.filter((e): e is CatalogPackage => e.kind === "package");
const id = "quarry.totals", publisherKey = "f1".repeat(32);
const previous: InstalledPackage = {
  source: "local", enabled: true, previous: null, publisherKey, publisherSequence: 6,
  manifest: { ...app.manifest, id, version: "1.2.3", permissions: ["overview.attention.read/1"] }, digest: "ab".repeat(32),
};
const offer = {
  manifest: { ...app.manifest, id, version: "1.10.2", permissions: ["overview.offline.read/1"] }, digest: "bc".repeat(32),
};
const entry: CatalogFileEntry = {
  item: offer, reference: packageReference(offer), text: "example",
  proof: { text: "review", publicKey: publisherKey }, edition: { issuedAt: 1, expiresAt: 1000, sequence: 7 },
};
const file: CatalogFile = { namespace: "quarry", packages: [entry], publisherKey, withdrawn: [] };
const snapshot: PackageSnapshot = { packages: [previous], revision: 1 };
const [update] = packageUpdates(snapshot, file);
const now = 1_800_000_000_000;

it("compares installed packages numerically and distinguishes missing, incompatible and conflicting offers", () => {
  expect(packageUpdates(undefined, file)).toEqual([]);
  expect(packageUpdates({ ...snapshot, packages: [] }, file)).toEqual([]);
  expect(packageUpdates(snapshot)).toEqual([]);
  expect(update.reason).toBeUndefined();
  expect(update).toMatchObject({ added: offer.manifest.permissions, removed: previous.manifest.permissions });
  const blocked = (e: Partial<CatalogFileEntry>) => packageUpdates(snapshot, { ...file, packages: [{ ...entry, ...e }] })[0];
  expect(blocked({ proof: undefined }).reason).toBe("unsigned-offer");
  expect(blocked({ proof: { text: "other", publicKey: "1a".repeat(32) } }).reason).toBe("key");
  expect(blocked({ edition: { ...entry.edition!, sequence: 6 } }).reason).toBe("sequence");
  expect(blocked({ reference: { ...entry.reference, version: "1.2.3" } }).reason).toBe("conflict");
  expect(blocked({ reference: { ...entry.reference, version: "1.1.9" } })).toBeUndefined();
  const unavailable = { id, slot: "overview.metric/1", version: "2.0.0", required: 2, supported: 1, digest: offer.digest };
  const [api] = packageUpdates(snapshot, { ...file, packages: [], unavailable: [unavailable] });
  expect(api.reason).toBe("api");
  expect(writeUpdateChoice([], api, "skip", now)).toBeUndefined();
});

it("restores reminders on time and never hides a changed offer or a withdrawal", () => {
  const values = readUpdateChoices(writeUpdateChoice([], update, "later", now)!)!;
  expect(updateChoice(update, values, now)?.until).toBe(now + postponeMs);
  expect(updateChoice(update, values, now + postponeMs)).toBeUndefined();
  expect(updateChoice(update, values, now - 1)).toBeUndefined();
  const skipped = readUpdateChoices(writeUpdateChoice(values, update, "skip", now)!)!;
  expect(skipped).toHaveLength(1);
  expect(updateChoice(update, skipped, now + postponeMs)?.until).toBe(0);
  const changed = { ...entry, reference: { ...entry.reference, digest: "dd".repeat(32) } };
  const rotated = { ...entry, edition: { ...entry.edition!, nextKey: "de".repeat(32) } };
  for (const other of [changed, rotated]) {
    expect(updateChoice(packageUpdates(snapshot, { ...file, packages: [other] })[0], skipped, now)).toBeUndefined();
  }
  const withdrawn = [{ id, version: previous.manifest.version, digest: previous.digest, publisherKey, edition: entry.edition }];
  const [warning] = packageUpdates(snapshot, { ...file, withdrawn });
  expect(updateChoice(warning, skipped, now)).toBeUndefined();
  expect(writeUpdateChoice(skipped, warning, "skip", now)).toBeUndefined();
  expect(writeUpdateChoice(skipped, update, "restore", now)).toBe("");
  expect(JSON.stringify(values)).not.toContain(entry.text);
});

it("bounds the preference and rejects malformed, duplicate or unrecognized choices", () => {
  const [choice] = readUpdateChoices(writeUpdateChoice([], update, "skip", now)!)!;
  for (const raw of ["null", "{", "x".repeat(32769), ...[
    { version: 2, items: [] }, { version: 1, items: [choice, choice] },
    { version: 1, items: [{ key: "", until: -1 }] }, { version: 1, items: Array(65).fill(choice) },
  ].map(v => JSON.stringify(v))]) expect(readUpdateChoices(raw)).toBeUndefined();
  let text = "";
  for (let i = 0; i < 80; i++) {
    const other = { ...entry, reference: { ...entry.reference, digest: i.toString(16).padStart(64, "0") } };
    const [item] = packageUpdates(snapshot, { ...file, packages: [other] });
    text = writeUpdateChoice(readUpdateChoices(text)!, item, "skip", now)!;
  }
  expect(readUpdateChoices(text)).toHaveLength(64);
});
