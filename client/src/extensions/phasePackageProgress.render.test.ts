// @vitest-environment happy-dom
import { createComponent, createSignal } from "solid-js";
import { render } from "solid-js/web";
import { afterEach, expect, it, vi } from "vitest";
import sample from "../../../crates/extension-contract/examples/phase-progress.json";
import observed from "../../core/src/teams/fixtures/observed-phase-view.json";
import { teams, type TeamView } from "../store/teams";
import { PhasePane } from "../ui/teams/PhasePane";
import { setExtensionsPaused } from "./diagnostics";
import { checkPreview, packages, type PackageManifest, type PackageSnapshot } from "./packages";
import { permissionLabel } from "./permissionLabels";
import { phaseProgress } from "./phasePackageProgress";
import { normalizePackages, packageReference } from "./profilePackages";

const preview = { manifest: sample as PackageManifest, digest: "4".repeat(64) };
const phase = () => structuredClone(observed) as unknown as TeamView;
let dispose: (() => void) | undefined;
afterEach(() => {
  dispose?.();
  dispose = undefined;
  document.body.replaceChildren();
  vi.restoreAllMocks();
  setExtensionsPaused(false);
});

it("checks phase grants, features, host labels and portable references", () => {
  expect(checkPreview(preview)).toBe(preview);
  const reference = packageReference(preview);
  expect(normalizePackages([reference])).toEqual([reference]);
  expect(permissionLabel(reference.permissions[0])).toBe("Show progress for the selected team phase");
  for (const edit of [
    { permissions: ["session.progress.render/1"] },
    { requires: { extensions: 1, features: ["teams.progress/1"] } },
    ...[{ query: "teams.tasks/1" }, { slot: "session.inspector/1" }, { scope: "all" }, { rules: {} }]
      .map(e => ({ contributes: [{ ...sample.contributes[0], ...e }] })),
  ]) {
    expect(() => checkPreview({ ...preview, manifest: { ...sample, ...edit } as PackageManifest })).toThrow();
  }
});

it("counts tasks and checks once without counting pipeline stages or accepting partial data", () => {
  const draft = phase().plan!.draft!, snapshot = draft.live!;
  const node = snapshot.nodes[0];
  snapshot.nodes.push(
    { ...node, id: 2, state: "accepted" },
    { ...node, id: 3, state: "cancelled" },
    { ...node, id: 4, kind: "check", state: "reported" },
    { ...node, id: 5, kind: "stage", state: "accepted" },
  );
  expect(phaseProgress(draft)).toEqual({ accepted: 1, remaining: 2, cancelled: 1 });
  expect(phaseProgress({ ...draft, unknown_fields: true })).toBeUndefined();
  for (const invalid of [
    { complete: false }, { revision: snapshot.revision + 1 }, { phase: snapshot.phase + 1 },
    { nodes: [] }, { nodes: Array(4097).fill(node) }, { nodes: [{ ...node, phase: 2 }] },
    { nodes: [{ ...node, state: "future" }] }, { nodes: [{ ...node, state: undefined }] },
  ]) {
    expect(phaseProgress({ ...draft, live: { ...snapshot, ...invalid } })).toBeUndefined();
  }
});

it("mounts one phase card behind Teams preview and drops it on pause, revocation or stale selection", async () => {
  const [available, setAvailable] = createSignal(false);
  vi.spyOn(teams, "available").mockImplementation(available);
  const [unavailable, setUnavailable] = createSignal(false);
  vi.spyOn(teams, "readFailureFor").mockImplementation(key => unavailable() ?
    { key, source: "read", code: "stale", message: "Failed" } : null);
  const item = { ...preview, source: "local" as const, previous: null, enabled: true };
  const [snapshot, setSnapshot] = createSignal<PackageSnapshot>({ revision: 1, packages: [
    item, { ...item, manifest: { ...item.manifest, id: "another.source" } },
  ] });
  vi.spyOn(packages, "snapshot").mockImplementation(snapshot);
  const original = phase();
  const [view, setView] = createSignal(original);
  const follow = vi.fn().mockResolvedValue(view().plan!.epoch);
  const host = document.createElement("div");
  document.body.append(host);
  dispose = render(() => createComponent(PhasePane, { get view() { return view(); }, busy: false, follow }), host);
  const card = () => host.querySelector(".phase-package-progress");
  await vi.waitFor(() => expect(host.querySelector(".phase-header")).toBeTruthy());
  expect(card()).toBeNull();
  setAvailable(true);
  expect(host.querySelectorAll(".phase-package-progress")).toHaveLength(1);
  expect(card()?.textContent).toContain("Remaining 1");
  expect(card()?.textContent).toContain("ember.phase-progress, another.source");
  expect(card()?.textContent).not.toContain(original.plan!.draft!.live!.nodes[0].title);
  expect(card()?.querySelector("button")).toBeNull();
  setExtensionsPaused(true);
  expect(card()).toBeNull();
  setExtensionsPaused(false);
  setUnavailable(true);
  expect(card()).toBeNull();
  setUnavailable(false);
  for (const change of [
    (v: TeamView) => { v.plan!.selected = 2; },
    (v: TeamView) => { v.bar.revision++; },
    (v: TeamView) => { v.plan!.list!.team = "different"; },
    (v: TeamView) => { v.plan!.draft_failure = { code: "stale", message: "Failed" }; },
  ]) {
    const stale = phase();
    change(stale);
    setView(stale);
    expect(card()).toBeNull();
    setView(original);
    expect(card()).not.toBeNull();
  }
  setSnapshot({ revision: 2, packages: [{ ...item, enabled: false }] });
  expect(card()).toBeNull();
  expect(follow).toHaveBeenCalledTimes(2);
});
