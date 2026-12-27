// @vitest-environment happy-dom
import { createComponent } from "solid-js";
import { render } from "solid-js/web";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import * as bridge from "../../../bridge";
import { MAX_INSTALLED_PACKAGES, packages, type InstalledPackage, type PackagePreview } from "../../../extensions/packages";
import { extensionCatalog, type CatalogPackage } from "../../../extensions/extensionCatalog";
import studio from "../../../extensions/examples/profiles/studio.json";
import kiln from "../../../extensions/examples/catalogs/kiln.json";
import { packageReference } from "../../../extensions/profilePackages";
import { restoreSettings, setSetting, settingsReady } from "../../../store/settings";
import { CatalogPackageAction, LocalPackages, PackageImport, ProfilePackageAction } from "./ExtensionPackages";
import { ListingDetails } from "./PackageImpact";

const host = document.createElement("section");
const batch = kiln.packages[0] as PackagePreview;
const entry = { text: JSON.stringify(batch.manifest), item: batch, reference: packageReference(batch) };
const listing = extensionCatalog.find((p): p is CatalogPackage => p.id === batch.manifest.id && p.kind === "package")!;
let dispose: () => void;
const dialog = () => document.querySelector<HTMLDialogElement>("dialog[open]")!;

function click(root: Element, label: string) {
  const btn = [...root.querySelectorAll("button")].find(b => b.textContent === label);
  if (!btn || btn.disabled) throw Error("Missing " + label);
  btn.click();
}

function installed(id: string): InstalledPackage {
  const entry = extensionCatalog.find((p): p is CatalogPackage => p.id === id && p.kind === "package")!;
  return { manifest: entry.manifest, digest: entry.reference.digest, source: "local", enabled: true, previous: null };
}

function mock(items: InstalledPackage[]) {
  vi.spyOn(packages, "supported").mockReturnValue(true);
  vi.spyOn(packages, "snapshot").mockReturnValue({ revision: 1, packages: items });
  return vi.spyOn(packages, "change").mockResolvedValue(2);
}

function fullStore() {
  const base = installed("studio.inspector");
  return Array.from({ length: MAX_INSTALLED_PACKAGES }, (_, i) =>
    ({ ...base, enabled: false, manifest: { ...base.manifest, id: "local.item" + i } }));
}

beforeEach(async () => {
  await settingsReady;
  document.body.append(host);
});
afterEach(() => {
  dispose?.();
  vi.restoreAllMocks();
  restoreSettings();
  host.remove();
});

it("reviews a downgrade in profile availability and preserves the exact saved requirement on cancel", async () => {
  const item = installed("studio.inspector");
  await setSetting("client/extensionProfilesWithPackages", JSON.stringify({ schema: 2, profiles: [studio] }), { persist: false });
  const write = mock([item]);
  dispose = render(() => createComponent(LocalPackages, {}), host);
  click(host, "Review and disable…");
  expect(dialog().querySelector(".pkg-impact")?.textContent).toContain(studio.name);
  expect(dialog().querySelector(".pkg-impact")?.textContent).toContain("Enabled → Disabled");
  click(dialog(), "Cancel");
  click(host, "Remove…");
  expect(dialog().querySelector(".pkg-impact")?.textContent).toContain("Enabled → Missing");
  expect(dialog().textContent).toContain("Activity snapshots stay on this computer");
  click(dialog(), "Cancel");
  expect(write).not.toHaveBeenCalled();
  expect(item.enabled).toBe(true);
});

it("identifies an overlapping counter before enabling and leaves both packages intact on cancel", () => {
  const fleet = installed("studio.fleet-review");
  const background = { ...installed("studio.background"), enabled: false };
  const write = mock([fleet, background]);
  dispose = render(() => createComponent(LocalPackages, {}), host);
  click(host, "Review and enable…");
  const overlap = dialog().querySelector(".pkg-impact")!;
  expect(overlap.textContent).toContain("Needs attention");
  expect(overlap.textContent).toContain(fleet.manifest.id);
  expect(overlap.textContent).toContain("appear once");
  click(dialog(), "Cancel");
  expect(write).not.toHaveBeenCalled();
});

it("keeps a withdrawn rollback warning and the one-use consequence in the same decision", () => {
  const previous = installed("studio.inspector");
  const current = { ...previous, manifest: { ...previous.manifest, version: "0.2.0" },
    digest: "b".repeat(64), publisherKey: "c".repeat(64), publisherSequence: 11,
    previous, advisories: [{ digest: previous.digest, sequence: 10 }] };
  const write = mock([current]);
  dispose = render(() => createComponent(LocalPackages, {}), host);
  click(host, "Roll back…");
  expect(dialog().textContent).toContain("The publisher withdrew version 0.1.0 in edition 10.");
  expect(dialog().textContent).toContain("This uses the only rollback copy.");
  expect(dialog().textContent).toContain("Rolling back keeps the current update key");
  click(dialog(), "Cancel");
  expect(write).not.toHaveBeenCalled();
});

it("displays publisher text without rendering links or markup", () => {
  const metadata = { ...listing.official!, support: '<a href="https://example.org">help</a>', dataUse: "<img src=x>" };
  dispose = render(() => createComponent(ListingDetails, { metadata }), host);
  expect(host.textContent).toContain(metadata.support);
  expect(host.textContent).toContain(metadata.dataUse);
  expect(host.querySelector("a, img")).toBeNull();
});

it("reviews the target listing on update without attributing it to the old local version", async () => {
  const current = installed(listing.id);
  const write = mock([{ ...current, digest: "b".repeat(64), manifest: { ...current.manifest, version: "0.9.9" } }]);
  vi.spyOn(packages, "preview").mockResolvedValue(batch);
  dispose = render(() => createComponent(CatalogPackageAction, { entry: listing }), host);
  click(host, "Review update…");
  await vi.waitFor(() => expect(dialog()?.textContent).toContain("Replacing installed version 0.9.9"));
  const source = dialog().querySelector(".pkg-origin")!;
  expect(source.textContent).toContain(listing.official!.dataUse);
  expect(source.textContent).toContain(listing.official!.support);
  expect(source.textContent).not.toContain("Zerus contributors");
  expect(source.querySelector("a")).toBeNull();
  click(dialog(), "Cancel");
  expect(write).not.toHaveBeenCalled();
});

it.each([true, false])("distinguishes a matching local rollback copy from a publisher-bound one (signed %s)", signed => {
  const previous = installed(listing.id);
  const current = { ...previous, previous, digest: "b".repeat(64), manifest: { ...previous.manifest, version: "2.0.0" },
    ...(signed && { publisherKey: "c".repeat(64), publisherSequence: 11 }) };
  const write = mock([current]);
  dispose = render(() => createComponent(LocalPackages, {}), host);
  expect(host.textContent).not.toContain(listing.official!.dataUse);
  click(host, "Roll back…");
  const source = dialog().querySelector(".pkg-origin")!;
  expect(source.textContent).toContain("Local rollback copy");
  expect(source.textContent).toContain(signed ? "Unverified" : "Matches the version in the Zerus catalog.");
  expect(source.textContent!.includes(listing.official!.dataUse)).toBe(!signed);
  expect(dialog().querySelector(".pkg-identity h3")!.textContent).toBe(signed ? listing.id : listing.title);
  expect(source.querySelector("a")).toBeNull();
  click(dialog(), "Cancel");
  expect(write).not.toHaveBeenCalled();
});

it("offers the fixed project support link only when reviewing the exact example through the example channel", async () => {
  const write = mock([]);
  vi.spyOn(packages, "preview").mockResolvedValue(batch);
  const external = vi.spyOn(bridge, "sessionFileExternal").mockResolvedValue();
  const file = { namespace: kiln.namespace, packages: [entry], withdrawn: [] };
  for (const example of [true, false]) {
    dispose = render(() => createComponent(CatalogPackageAction, {
      entry, catalog: example ? { ...file, example: true } : file,
    }), host);
    click(host, "Review installation…");
    await vi.waitFor(() => expect(dialog()).toBeTruthy());
    const source = dialog().querySelector(".pkg-origin")!;
    if (example) {
      expect(source.textContent).toContain("Zerus contributors");
      expect(source.textContent).toContain("MIT");
      expect(external).not.toHaveBeenCalled();
      const link = source.querySelector("a")!;
      expect(link.textContent).toBe("Example support on GitHub");
      expect(link.href).toBe("https://github.com/ufna/zerus/issues");
      expect(link.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true }))).toBe(false);
      expect(external).toHaveBeenCalledExactlyOnceWith("https://github.com/ufna/zerus/issues");
    } else {
      expect(source.textContent).toContain("Unsigned catalog");
      expect(source.textContent).toContain("Unverified");
      expect(source.textContent).not.toContain(listing.official!.dataUse);
      expect(dialog().querySelector(".pkg-identity h3")!.textContent).toBe(listing.id);
      expect(source.querySelector("button, a")).toBeNull();
    }
    click(dialog(), "Cancel");
    dispose();
  }
  expect(write).not.toHaveBeenCalled();
});

it("refuses an expired signed offer at submit even before the expiry timer runs", async () => {
  const write = mock([]);
  vi.spyOn(packages, "preview").mockResolvedValue(batch);
  const now = Math.floor(Date.now() / 1000);
  const edition = { sequence: 2, issuedAt: now - 60, expiresAt: now + 60 };
  const signed = { ...entry, proof: { text: "catalog", publicKey: "a".repeat(64) }, edition };
  dispose = render(() => createComponent(CatalogPackageAction, { entry: signed }), host);
  click(host, "Review installation…");
  await vi.waitFor(() => expect(dialog()).toBeTruthy());
  expect(dialog().querySelector(".pkg-origin")!.textContent).toContain("Unverified");
  expect(dialog().querySelector(".pkg-identity h3")!.textContent).toBe(listing.id);
  vi.spyOn(Date, "now").mockReturnValue(edition.expiresAt * 1000);
  click(dialog(), "Install");
  expect(dialog().textContent).toContain("This catalog has expired");
  expect(write).not.toHaveBeenCalled();
});

it("blocks new installs from catalogs, kits and profiles at capacity while allowing updates", async () => {
  const items = fullStore();
  const write = mock(items);
  const read = vi.spyOn(packages, "preview").mockResolvedValue(batch);
  const { reference } = entry;
  const mount = () => render(() => [
    createComponent(CatalogPackageAction, { entry }),
    createComponent(ProfilePackageAction, { reference }),
    createComponent(ProfilePackageAction, { reference, bundled: entry }),
  ], host);
  dispose = mount();
  expect(host.querySelector("button")).toBeNull();
  expect(host.textContent).toContain("All 16 package slots are in use");
  expect(read).not.toHaveBeenCalled();
  dispose();
  items[0] = { ...items[0], manifest: { ...batch.manifest, version: "1.0.0" } };
  dispose = mount();
  expect([...host.querySelectorAll("button")].map(b => b.textContent))
    .toEqual(["Review update…", "Check package file…", "Review update…"]);
  click(host, "Review update…");
  await vi.waitFor(() => expect(dialog()).toBeTruthy());
  expect(dialog().querySelector<HTMLButtonElement>(".primary")?.disabled).toBe(false);
  click(dialog(), "Cancel");
  expect(write).not.toHaveBeenCalled();
});

it("keeps local JSON available for updates and explains the limit before a new install", async () => {
  const items = fullStore();
  const write = mock(items);
  const next = { ...batch, manifest: { ...batch.manifest, id: items[0].manifest.id } };
  vi.spyOn(packages, "preview").mockResolvedValueOnce(batch).mockResolvedValueOnce(next);
  dispose = render(() => createComponent(PackageImport, { label: "Import", before: vi.fn() }), host);
  click(host, "Import");
  const primary = () => dialog().querySelector<HTMLButtonElement>(".primary")!;
  async function review(item: PackagePreview, action: string) {
    const text = dialog().querySelector("textarea")!;
    text.value = JSON.stringify(item.manifest);
    text.dispatchEvent(new Event("input", { bubbles: true }));
    click(dialog(), "Review package");
    await vi.waitFor(() => expect(primary().textContent).toBe(action));
  }
  await review(batch, "Install");
  expect(dialog().textContent).toContain("All 16 package slots are in use");
  expect(primary().disabled).toBe(true);
  primary().click();
  expect(write).not.toHaveBeenCalled();
  click(dialog(), "Back");
  await review(next, "Update");
  expect(primary().disabled).toBe(false);
  expect(dialog().textContent).not.toContain("All 16 package slots are in use");
  click(dialog(), "Cancel");
  expect(write).not.toHaveBeenCalled();
});
