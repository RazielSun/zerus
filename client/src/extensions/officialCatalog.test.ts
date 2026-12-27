// @vitest-environment happy-dom
import { afterEach, expect, it, vi } from "vitest";
import * as i18n from "../i18n";
import original from "./official.json";
import { readOfficialCatalog } from "./officialCatalog";

afterEach(() => vi.restoreAllMocks());

it("binds listing, publisher and permissions to a single active version", () => {
  const { entries, withdrawn } = original;
  const item = entries[0];
  const check = (changed: unknown) => () => readOfficialCatalog({ ...original, entries: [changed] });
  expect(check({ ...item, namespace: "another" })).toThrow();
  expect(check({ ...item, listing: entries[1].listing })).toThrow();
  expect(check({ ...item, listing: { ...item.listing, version: "3.0.0" } })).toThrow();
  expect(check({ ...item, listing: { ...item.listing, defaultLocale: "missing" } })).toThrow();
  expect(check({ ...item, manifest: { ...item.manifest, permissions: [] } })).toThrow();
  expect(() => readOfficialCatalog({ ...original, entries: [item, item] })).toThrow();
  expect(() => readOfficialCatalog({ ...original, withdrawn: [{ ...withdrawn[0], namespace: "another" }] })).toThrow();
  expect(() => readOfficialCatalog({ ...original, withdrawn: [{
    namespace: item.namespace, id: item.manifest.id, version: item.manifest.version, digest: item.digest,
  }] })).toThrow();
});

it("uses the reviewed locale when present and retains the exact withdrawal without any reads", () => {
  const first = original.entries[0];
  const ru = { name: "Пакет", description: "Описание", dataUse: "Счётчики" };
  const entry = { ...first, listing: { ...first.listing, locales: { ...first.listing.locales, ru } } };
  const { packages, notices } = readOfficialCatalog({ ...original, entries: [entry] });
  vi.spyOn(i18n, "uiLanguage").mockReturnValue("ru");
  expect(packages[0]).toMatchObject({ title: ru.name, description: ru.description, official: { dataUse: ru.dataUse } });
  expect(notices).toEqual(original.withdrawn.map(({ id, version, digest }) => ({ id, version, digest })));
});
