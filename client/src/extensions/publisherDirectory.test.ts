import { createHash } from "node:crypto";
import { expect, it } from "vitest";
import kiln from "../../../catalog/kiln/releases/1.0.0/kiln.json?raw";
import { parsePublisherDirectory, publisherDirectory } from "./publisherDirectory";

const seed = {
  action: "bootstrap", namespace: "kiln", owner: "ufna", ownerId: 271578,
  source: "243afbd61f78711f283f1f4997f46d0693edbe40",
};
const register = {
  action: "register", namespace: "ember", actor: "alex", subject: "alex", subjectId: 10,
  reviewers: ["mira"], reason: "Verified contact", evidence: "issue:42",
};
const grant = { ...register, action: "grant", subject: "jade", subjectId: 11 };
const freeze = { ...register, action: "freeze", actor: "tom", reviewers: ["mira", "nora"] };
const transfer = { ...grant, action: "transfer", reviewers: ["mira", "nora"] };
const retire = { ...register, action: "retire" };
const journal = (...events: unknown[]) => JSON.stringify({ schema: 1, events: [seed, ...events] });
const ember = (...decisions: unknown[]) =>
  parsePublisherDirectory(journal(register, ...decisions), {}).find(p => p.namespace === "ember")!;
const old = { id: "ember.batch", version: "1.2.0", digest: "a".repeat(64) };
const current = {
  ...old, version: "1.10.0", digest: "b".repeat(64),
  requires: { "session.inspector/1": 2 }, permissions: ["activity.groups.render/1"],
};
function file(catalogVersion: string, patch: Record<string, unknown> = {}) {
  const review = {
    schema: 1, namespace: "ember", catalogVersion, sha256: "c".repeat(64),
    packages: [current], withdrawn: [old], ...patch,
  };
  return { [`../../../catalog/ember/releases/${catalogVersion}/review.json`]: JSON.stringify(review) };
}

it("reads the shipped review, including the original package pins and history", () => {
  const rows = publisherDirectory();
  const publisher = rows.find(p => p.namespace === "kiln")!;
  expect(publisher.events.at(-1)).toEqual({ action: "bootstrap", subject: seed.owner, subjectId: seed.ownerId, source: seed.source });
  const first = publisher.releases.find(r => r.catalogVersion === "1.0.0")!;
  expect(first.sha256).toBe(createHash("sha256").update(kiln.replaceAll("\r\n", "\n")).digest("hex"));
  const catalog = JSON.parse(kiln);
  expect(first.withdrawn).toEqual(catalog.withdrawn);
  expect(first.packages).toHaveLength(3);
  expect(first.packages[0]).toEqual({
    id: "kiln.batch-watch", version: "1.1.0", digest: catalog.packages[0].digest,
    requires: { "session.inspector/1": 2 }, permissions: catalog.packages[0].manifest.permissions,
  });
  const snapshot = structuredClone(rows);
  first.packages[0].permissions.length = 0;
  publisher.events.pop();
  expect(publisherDirectory()).toEqual(snapshot);
});

it("retains registered publishers without releases and the complete newest-first decision log", () => {
  const p = ember(grant);
  expect(p).toMatchObject({
    owner: "alex", ownerId: 10, maintainers: [{ login: "jade", id: 11 }], status: "active", releases: [],
  });
  expect(p.events.map(e => e.action)).toEqual(["grant", "register"]);
  expect(p.events[0]).toEqual({
    action: "grant", actor: "alex", subject: "jade", subjectId: 11, evidence: "issue:42",
    reason: "Verified contact", reviewers: ["mira"],
  });
  expect(ember(grant, { ...grant, action: "revoke", actor: "jade" }).maintainers).toEqual([]);
  expect(ember(grant, retire)).toMatchObject({ status: "retired", maintainers: [] });
});

it("keeps a disputed freeze through transfer and requires fresh grants from the successor", () => {
  const frozen = ember(grant, freeze, transfer);
  expect(frozen).toMatchObject({ owner: "jade", ownerId: 11, status: "frozen", maintainers: [] });
  const active = ember(grant, freeze, transfer, { ...grant, actor: "jade", action: "reinstate" });
  expect(active).toMatchObject({ owner: "jade", status: "active", maintainers: [] });
  expect(active.events.map(e => e.action)).toEqual(["reinstate", "transfer", "freeze", "grant", "register"]);
});

it("rejects ambiguous identities, insufficient approvals and invalid lifecycle transitions", () => {
  for (const events of [
    [register], [{ ...grant, actor: "jade" }], [grant, grant], [grant, { ...grant, action: "revoke", subjectId: 9 }],
    [grant, { ...grant, subject: "kim" }], [grant, { ...transfer, reviewers: ["mira"] }],
    [grant, { ...transfer, reviewers: ["jade", "mira"] }], [grant, { ...transfer, reviewers: ["nora", "mira"] }],
    [{ ...grant, reviewers: ["mira", "mira"] }], [{ ...grant, reviewers: ["alex"] }],
    [{ ...freeze, reviewers: ["mira"] }], [freeze, grant], [freeze, retire], [retire, grant], [retire, transfer],
    [{ ...grant, action: "bad" }], [{ ...grant, actor: "Alex" }], [{ ...grant, subject: "a--b" }],
    [{ ...grant, subjectId: 2 ** 53 }], [{ ...grant, subjectId: true }], [{ ...grant, evidence: "pr:01" }],
    [{ ...grant, reason: "editing\u202e" }], [{ ...grant, reason: "<a>" }], [{ ...grant, reason: "a".repeat(513) }],
  ]) expect(() => ember(...events)).toThrow();
});

it("validates the complete journal, decoded field names and number spellings", () => {
  for (const name of ["review", "studio", "zerus", "7up", "ember-", "ember.test", "a".repeat(41)]) {
    expect(() => parsePublisherDirectory(journal({ ...register, namespace: name }), {})).toThrow();
  }
  for (const text of [
    "{", "{}", journal().replace(seed.source, "b".repeat(40)), journal(seed),
    journal(register).replace('"subjectId":10', '"subjectId":10.0'),
    journal().replace('"schema":1', '"sch\\u0065ma":2,"schema":1'),
    journal() + " ".repeat(256 << 10), journal({ ...register, extra: true }),
  ]) expect(() => parsePublisherDirectory(text, {})).toThrow();
});

it("orders catalog and package versions numerically and retains retired listings for inspection", () => {
  const files = {
    ...file("1.10.0"), ...file("1.2.0", { packages: [{ ...current, ...old }], withdrawn: [] }),
  };
  const rows = parsePublisherDirectory(journal(register, retire), files);
  expect(rows.map(p => p.namespace)).toEqual(["ember", "kiln"]);
  expect(rows[0].status).toBe("retired");
  expect(rows[0].releases.map(r => r.catalogVersion)).toEqual(["1.10.0", "1.2.0"]);
  expect(rows[0].releases[0].packages).toEqual([current]);
  expect(rows[0].releases[0].withdrawn).toEqual([old]);
});

it("preserves package details across reissues and requires withdrawals when an offer disappears", () => {
  const removed = { id: current.id, version: current.version, digest: current.digest };
  const first = file("1.0.0");
  const second = file("2.0.0", { packages: [], withdrawn: [old, removed] });
  const read = (files: Record<string, string>) => parsePublisherDirectory(journal(register), { ...first, ...files });
  expect(read(file("2.0.0"))[0].releases).toHaveLength(2);
  expect(read(second)[0].releases[0].packages).toEqual([]);
  expect(() => read({ ...second, ...file("3.0.0") })).toThrow();
  for (const patch of [
    { packages: [] }, { withdrawn: [] }, { withdrawn: [{ ...old, digest: "d".repeat(64) }] },
    { packages: [{ ...current, digest: "d".repeat(64) }] },
    { packages: [{ ...current, digest: "d".repeat(64), version: "1.2.1" }] },
    { packages: [{ ...current, permissions: ["session.progress.render/1"] }] },
  ]) expect(() => read(file("2.0.0", patch))).toThrow();
});

it("rejects unknown owners, mismatched paths, modified pins and invalid package summaries", () => {
  expect(() => parsePublisherDirectory(journal(), file("1.0.0"))).toThrow();
  for (const patch of [
    { namespace: "kiln" }, { schema: 2 }, { catalogVersion: "1.0.0" }, { sha256: "A".repeat(64) },
    { withdrawn: [old, old] }, { packages: [], withdrawn: [] },
    { packages: [current, current] }, { packages: Array(17).fill(current) }, { withdrawn: Array(33).fill(old) },
    ...[
      { digest: old.digest }, { version: "1.2.0" }, { version: "1.02.0" },
      { version: "1.0.4294967296" }, { id: "kiln.batch" }, { id: "ember.bad-" }, { id: "ember..batch" },
      { permissions: ["activity"] }, { permissions: [] }, { permissions: ["a.b/1", "a.b/1"] },
      { requires: { "session.inspector/1": 65536 } }, { requires: { "session.inspector/1": true } }, { requires: {} },
    ].map(fields => ({ packages: [{ ...current, ...fields }] })),
  ]) expect(() => parsePublisherDirectory(journal(register), file("2.0.0", patch))).toThrow();
});
