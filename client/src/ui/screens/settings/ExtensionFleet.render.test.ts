// @vitest-environment happy-dom
import { createComponent, createSignal } from "solid-js";
import { render } from "solid-js/web";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { Device, FleetReport } from "../../../extensions/fleet";
import { packages } from "../../../extensions/packages";
import * as manager from "../../../extensions/profileManager";
import { captureProfile } from "../../../extensions/profiles";
import { settingsReady } from "../../../store/settings";
import { ExtensionFleet } from "./ExtensionFleet";

const ipc = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", async original => ({ ...await original<object>(), invoke: ipc.invoke }));
const host = document.createElement("div");
let dispose: () => void;
const pin = "f".repeat(64);
const ref = { id: "ember.focus", version: "1.0.0", digest: "a".repeat(64), permissions: ["session.progress.render/1"] };
const installed = { ...ref, enabled: true, blocked: false, rollbackBlocked: false, withdrawn: false, compatible: true };
const desired = { id: ref.id, desiredVersion: ref.version, desiredDigest: ref.digest, desiredPermissions: ref.permissions };
const local: Device = {
  device: "local", group: "local", client: "desktop", revision: 3, capturedAt: 100, state: "match", reason: null,
  packages: [{ ...desired, status: "match", installed }], extra: [],
};
const offline = (device: string, group = "lab"): Device =>
  ({ device, group, client: "desktop", state: "hold", reason: "unavailable" });
const rosterOf = (rows: Device[]) => JSON.stringify({ schema: 1, maxAgeSeconds: 60,
  devices: rows.map(({ device, group, client }) => ({ device, group, client })) }) + "\n";
function report(devices: Device[], changes: Partial<FleetReport> = {}): FleetReport {
  const pageCounts = { match: 0, review: 0, hold: 0 };
  for (const d of devices) pageCounts[d.state]++;
  return {
    apiVersion: 1, readOnly: true, scope: "packageReferences", sha256: pin, evaluatedAt: 101,
    selected: devices.length, page: 1, nextPage: null, pilot: null, groups: { [devices[0].group]: devices.length },
    devices, pageCounts, publisherPins: {}, ...changes,
  };
}
function mount(empty = false) {
  const profile = captureProfile("Trial", [ref])!;
  const [revision, setRevision] = createSignal(3);
  const [saved, setSaved] = createSignal(empty ? [] : [profile]);
  vi.spyOn(packages, "snapshot").mockImplementation(() => ({ revision: revision(), packages: [] }));
  vi.spyOn(manager, "savedProfiles").mockImplementation(saved);
  document.body.append(host);
  dispose = render(() => createComponent(ExtensionFleet, { profiles: vi.fn() }), host);
  return { profile: JSON.stringify(profile), setRevision, setSaved };
}
const button = (label: string) => {
  const control = [...host.querySelectorAll("button")].find(el => (el.getAttribute("aria-label") || el.textContent) === label);
  if (!control) throw new Error("Missing action " + label);
  return control;
};
const rows = () => [...host.querySelectorAll<HTMLElement>(".ef-device")];
const alert = () => host.querySelector("[role=alert]")?.textContent;
const idle = () => vi.waitFor(() => expect(host.querySelector(".ef-form")?.getAttribute("aria-busy")).toBe("false"));
async function pick(file: File, profile = false) {
  const input = host.querySelector<HTMLInputElement>(profile ? "[type=file]:not([multiple])" : "[type=file][multiple]")!;
  Object.defineProperty(input, "files", { configurable: true, value: [file] });
  input.dispatchEvent(new Event("change", { bubbles: true }));
  await idle();
}
function expand(element: HTMLElement) {
  const details = element.querySelector("details")!;
  details.open = true;
  details.dispatchEvent(new Event("toggle"));
}
beforeEach(async () => { await settingsReady; });
afterEach(() => {
  dispose?.();
  host.remove();
  vi.restoreAllMocks();
  ipc.invoke.mockReset();
});

it("selects the first newly saved package profile without reopening the panel", () => {
  const { setSaved } = mount(true);
  expect(button("Compare packages").disabled).toBe(true);
  setSaved([captureProfile("Trial", [ref])!]);
  expect(button("Package profile").textContent).toBe("Trial");
  expect(button("Compare packages").disabled).toBe(false);
  expect(ipc.invoke).not.toHaveBeenCalled();
});

it("rejects oversized or invalid UTF-8 files before invoking native code and preserves imported profile bytes", async () => {
  const { profile } = mount(true);
  await pick(new File(["x".repeat(16 * 1024 + 1)], "large.json"), true);
  expect(alert()).toContain("16 KiB");
  await pick(new File([new Uint8Array([0xff])], "bad.json"), true);
  expect(alert()).toContain("UTF-8");
  expect(button("Compare packages").disabled).toBe(true);
  expect(ipc.invoke).not.toHaveBeenCalled();
  const text = profile + "\n";
  await pick(new File([text], "profile.json"), true);
  expect(alert()).toBeUndefined();
  ipc.invoke.mockResolvedValueOnce(report([local]));
  button("Compare packages").click();
  await idle();
  expect(ipc.invoke).toHaveBeenCalledExactlyOnceWith("extension_fleet_report", {
    request: { profile: text, files: null, page: 1, group: null, pin: null },
  });
  button("Clear files").click();
  expect(rows()).toHaveLength(0);
  expect(button("Compare packages").disabled).toBe(true);
});

it.each(["profile", "roster"])("blocks comparison after an unreadable %s replacement until reselected or cleared", async kind => {
  const { profile } = mount();
  const isProfile = kind === "profile";
  const contents = (name: string) => isProfile ? JSON.stringify(captureProfile(name, [ref])) : rosterOf([offline(name)]);
  const select = (name: string) => pick(new File([contents(name)], name + ".json"), isProfile);
  const unreadable = async () => {
    const file = new File(["{}"], "unreadable.json");
    vi.spyOn(file, "arrayBuffer").mockRejectedValue(new Error("private-path"));
    await pick(file, isProfile);
    expect(rows()).toHaveLength(0);
    expect(host.textContent).toContain("unreadable.json");
    expect(host.textContent).not.toContain("private-path");
    expect(alert()).toBeTruthy();
    expect(button("Compare packages").disabled).toBe(true);
    button("Compare packages").click();
  };
  ipc.invoke.mockResolvedValueOnce(report([isProfile ? local : offline("first")]))
    .mockResolvedValueOnce(report([isProfile ? local : offline("second")]))
    .mockResolvedValueOnce(report([local]));
  await select("first");
  button("Compare packages").click();
  await idle();
  expect(rows()).toHaveLength(1);
  await unreadable();
  expect(ipc.invoke).toHaveBeenCalledTimes(1);
  await select("second");
  expect(alert()).toBeUndefined();
  button("Compare packages").click();
  await idle();
  expect(ipc.invoke).toHaveBeenLastCalledWith("extension_fleet_report", {
    request: { profile: isProfile ? contents("second") : profile, files: isProfile ? null : [contents("second")],
      page: 1, group: null, pin: null },
  });
  await unreadable();
  expect(ipc.invoke).toHaveBeenCalledTimes(2);
  button("Clear files").click();
  expect(host.textContent).not.toContain("unreadable.json");
  expect(alert()).toBeUndefined();
  button("Compare packages").click();
  await idle();
  expect(ipc.invoke).toHaveBeenLastCalledWith("extension_fleet_report", {
    request: { profile, files: null, page: 1, group: null, pin: null },
  });
});

it("compares locally without an export and retires results on a revision or profile change", async () => {
  const { profile, setRevision, setSaved } = mount();
  ipc.invoke.mockResolvedValueOnce(report([local]));
  button("Compare packages").click();
  await idle();
  expect(ipc.invoke).toHaveBeenCalledExactlyOnceWith("extension_fleet_report", {
    request: { profile, files: null, page: 1, group: null, pin: null },
  });
  expect(rows()[0].textContent).toContain("This computer");
  expect(rows()[0].textContent).toContain("All requested packages match.");
  expect(host.querySelector(".ef-results [role=combobox]")).toBeNull();
  setRevision(4);
  expect(rows()).toHaveLength(0);
  expect(host.textContent).toContain("Packages or profile changed. Compare again.");
  let finish!: (value: FleetReport) => void;
  ipc.invoke.mockReturnValueOnce(new Promise(resolve => { finish = resolve; }));
  button("Compare again").click();
  expect(button("Checking…").disabled).toBe(true);
  setSaved([captureProfile("Trial", [{ ...ref, version: "2.0.0" }])!]);
  finish(report([{ ...local, revision: 4 }]));
  await idle();
  expect(rows()).toHaveLength(0);
  expect(host.textContent).toContain("Packages or profile changed. Compare again.");
});

it("pins later pages to the original files and starts a separate one-page pilot", async () => {
  const { profile } = mount();
  const groups = { lab: 17, trial: 1 };
  const first = Array.from({ length: 16 }, (_, i) => offline("desk-" + i));
  const last = [offline("desk-16"), offline("canary", "trial")];
  const roster = rosterOf([...first, ...last]);
  await pick(new File([roster], "fleet.json"));
  ipc.invoke.mockResolvedValueOnce(report(first, { groups, selected: 18, nextPage: 2 }))
    .mockResolvedValueOnce(report(last, { groups, selected: 18, page: 2 }))
    .mockResolvedValueOnce(report([last[1]], { groups, pilot: "trial" }));
  button("Compare packages").click();
  await idle();
  expect(rows()).toHaveLength(16);
  expect(button("Previous page").disabled).toBe(true);
  button("Next page").click();
  await idle();
  expect(rows().map(d => d.dataset.identity)).toEqual(["desk-16", "canary"]);
  expect(button("Next page").disabled).toBe(true);
  button("Pilot group").click();
  const option = (group: string) => host.querySelector<HTMLButtonElement>('[role=option][data-value="' + group + '"]')!;
  expect(option("lab").getAttribute("aria-disabled")).toBe("true");
  option("lab").click();
  expect(ipc.invoke).toHaveBeenCalledTimes(2);
  option("trial").click();
  await idle();
  expect(host.textContent).toContain("Pilot group preview");
  expect(rows().map(d => d.dataset.identity)).toEqual(["canary"]);
  expect(host.querySelector(".ef-results footer")).toBeNull();
  const base = { profile, files: [roster], group: null, pin: null, page: 1 };
  expect(ipc.invoke.mock.calls).toEqual([
    ["extension_fleet_report", { request: base }],
    ["extension_fleet_report", { request: { ...base, page: 2, pin } }],
    ["extension_fleet_report", { request: { ...base, group: "trial" } }],
  ]);
});

it("refuses a second page with an unrelated fingerprint and clears the old page", async () => {
  mount();
  const first = Array.from({ length: 16 }, (_, i) => offline("desk-" + i));
  const groups = { lab: 17 };
  await pick(new File([rosterOf([...first, offline("desk-16")])], "fleet.json"));
  ipc.invoke.mockResolvedValueOnce(report(first, { groups, selected: 17, nextPage: 2 }))
    .mockResolvedValueOnce(report([offline("desk-16")], { groups, selected: 17, page: 2, sha256: "d".repeat(64) }));
  button("Compare packages").click();
  await idle();
  button("Next page").click();
  await idle();
  expect(rows()).toHaveLength(0);
  expect(alert()).toBeTruthy();
});

it("never labels an imported device as this computer in an unconfirmed local response", async () => {
  mount();
  ipc.invoke.mockResolvedValueOnce(report([{ ...local, device: "elsewhere" }]));
  button("Compare packages").click();
  await idle();
  expect(rows()).toHaveLength(0);
  expect(alert()).toBeTruthy();
});

it("distinguishes missing and stale snapshots from safety holds and reveals evidence on demand", async () => {
  mount();
  const copy = { ...installed, blocked: true, rollbackBlocked: true,
    rollbackVersion: "0.1.0", rollbackDigest: "b".repeat(64) };
  const blocked: Device = { ...local, device: "desk", group: "lab", state: "hold", reason: "incident",
    incidentCheckedAt: 98, packages: [{ ...desired, status: "targetBlocked", installed: copy }] };
  const key = "c".repeat(64);
  const list = JSON.stringify({ schema: 1, maxAgeSeconds: 60, publishers: [{ id: ref.id, key }], devices: [
    { device: "away", group: "lab", client: "desktop" },
    { device: "old", group: "lab", client: "desktop", snapshot: { apiVersion: 1, device: "old", capturedAt: 1,
      incidents: null, inventory: { apiVersion: 1, revision: 3, packages: [installed] } } },
    { device: "desk", group: "lab", client: "desktop", snapshot: { apiVersion: 1, device: "desk", capturedAt: 100,
      incidents: { checkedAt: 98, blocks: [{ id: ref.id, version: ref.version, digest: ref.digest },
        { id: ref.id, version: copy.rollbackVersion, digest: copy.rollbackDigest }] },
      inventory: { apiVersion: 1, revision: 3, packages: [copy] } } },
  ] });
  await pick(new File([list], "fleet.json"));
  ipc.invoke.mockResolvedValueOnce(report([offline("away"), { ...offline("old"), capturedAt: 1, reason: "stale" }, blocked],
    { publisherPins: { [ref.id]: key } }));
  button("Compare packages").click();
  await idle();
  const [away, old, desk] = rows();
  expect(away.textContent).toContain("No snapshot received.");
  expect(old.textContent).toContain("Snapshot too old.");
  expect(away.querySelector("details")).toBeNull();
  expect(desk.textContent).toContain("On hold");
  expect(desk.textContent).not.toContain(ref.id);
  expand(desk);
  for (const text of [ref.id, "Requested copy blocked", "Installed copy blocked", "Rollback to 0.1.0 is blocked.",
    "Show plan progress", ref.digest, key]) expect(desk.textContent).toContain(text);
  expect(ipc.invoke).toHaveBeenCalledTimes(1);
});

it("keeps a matching installed version on hold when the publisher withdrew only the rollback copy", async () => {
  mount();
  const copy = { ...installed, rollbackWithdrawn: true, rollbackVersion: "0.9.0",
    rollbackDigest: "b".repeat(64), publisherKey: "c".repeat(64) };
  ipc.invoke.mockResolvedValueOnce(report([{
    ...local, state: "hold", reason: "incident", packages: [{ ...desired, status: "match", installed: copy }],
  }]));
  button("Compare packages").click();
  await idle();
  const [desk] = rows();
  expect(desk.textContent).toContain("On hold");
  expect(desk.textContent).not.toContain("All requested packages match.");
  const warning = "The publisher withdrew rollback version 0.9.0.";
  expect(desk.textContent).not.toContain(warning);
  expand(desk);
  expect(desk.textContent).toContain("Installed version: 1.0.0");
  expect(desk.textContent).toContain(warning);
  expect(desk.textContent).not.toContain("Installed copy blocked");
  expect(desk.textContent).not.toContain("Rollback to 0.9.0 is blocked.");
});

it("clears unconfirmed results and keeps native error details out of the panel", async () => {
  mount();
  ipc.invoke.mockResolvedValueOnce(report([local]))
    .mockResolvedValueOnce(report([local], { pageCounts: { match: 0, review: 0, hold: 1 } }))
    .mockRejectedValueOnce("private-path");
  button("Compare packages").click();
  await idle();
  expect(rows()).toHaveLength(1);
  button("Compare again").click();
  await idle();
  expect(rows()).toHaveLength(0);
  expect(alert()).toContain("Could not compare packages.");
  button("Compare packages").click();
  await idle();
  expect(alert()).toContain("Could not compare packages.");
  expect(host.textContent).not.toContain("private-path");
});

it("exports only on explicit request with the alias and currently displayed package revision", async () => {
  const { setRevision } = mount();
  expand(host.querySelector(".ef-panel")!);
  const alias = host.querySelector<HTMLInputElement>("#ef-alias")!;
  const save = button("Save snapshot…");
  const type = (text: string) => {
    alias.value = text;
    alias.dispatchEvent(new Event("input", { bubbles: true }));
  };
  type("../desk");
  expect(save.disabled).toBe(true);
  type("desk-1");
  expect(save.disabled).toBe(false);
  expect(ipc.invoke).not.toHaveBeenCalled();
  ipc.invoke.mockResolvedValueOnce(false).mockRejectedValueOnce("stale").mockResolvedValueOnce(true);
  save.click();
  expect(save.disabled).toBe(true);
  await vi.waitFor(() => expect(save.disabled).toBe(false));
  expect(host.textContent).not.toContain("Device snapshot saved.");
  setRevision(4);
  save.click();
  await vi.waitFor(() => expect(save.disabled).toBe(false));
  expect(host.querySelector(".ef-export [role=status]")?.textContent).toContain("Could not save");
  expect(ipc.invoke).toHaveBeenCalledTimes(2);
  setRevision(5);
  save.click();
  await vi.waitFor(() => expect(host.textContent).toContain("Device snapshot saved."));
  expect(ipc.invoke.mock.calls).toEqual([
    ["save_extension_fleet_snapshot", { device: "desk-1", revision: 3 }],
    ["save_extension_fleet_snapshot", { device: "desk-1", revision: 4 }],
    ["save_extension_fleet_snapshot", { device: "desk-1", revision: 5 }],
  ]);
});
