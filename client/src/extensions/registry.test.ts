import { afterEach, expect, expectTypeOf, it, vi } from "vitest";
import {
  acceptsRegistration, extensionIds, extensions, featureContract, featureSupported, type ExtensionFor,
} from "./registry";

const preferences = vi.hoisted(() => ({
  flag: vi.fn(() => true), setSetting: vi.fn(async () => true),
  settingsAvailable: vi.fn(() => true), settingsLoaded: vi.fn(() => true),
}));
vi.mock("../store/settings", () => preferences);

afterEach(() => {
  vi.restoreAllMocks();
  vi.clearAllMocks();
});

it("admits every shipped registration without reading preferences or importing its implementation", () => {
  expectTypeOf<ExtensionFor<"activity.reply">>().toEqualTypeOf<"activity.reply-media">();
  expectTypeOf<ExtensionFor<"session.inspector">>().toEqualTypeOf<
    "session.goal" | "session.plan" | "session.claude-loops" | "session.usage-breakdown"
  >();
  expectTypeOf<ExtensionFor<"messaging.adapter">>().toEqualTypeOf<"messaging.telegram">();
  expect(extensionIds).toHaveLength(21);
  const slots = new Set<string>();
  for (const id of extensionIds) {
    const contract = featureContract(id);
    expect(contract.slot).toBe("builtin." + extensions[id].slot);
    expect(contract.required).toEqual(extensions[id].required);
    expect(featureSupported(id), id).toBe(true);
    slots.add(contract.slot);
  }
  expect(slots.size).toBe(12);
  // Public session.inspector/1 has a separate version history.
  expect(featureContract("session.goal")).toEqual({
    slot: "builtin.session.inspector", required: { major: 1, minor: 0 }, available: { major: 1, minor: 0 },
  });
  for (const method of Object.values(preferences)) expect(method).not.toHaveBeenCalled();
});

it("rejects unknown slots, public package identifiers and incompatible version requests", () => {
  const spec = extensions["session.goal"];
  expect(acceptsRegistration(spec)).toBe(true);
  for (const slot of ["unknown", "toString", "__proto__", "session.inspector/1", "builtin.session.inspector"]) {
    expect(acceptsRegistration({ ...spec, slot }), slot).toBe(false);
  }
  for (const required of [
    { major: 2, minor: 0 }, { major: 1, minor: 1 }, { major: 1, minor: -1 }, { major: 1, minor: 0.1 },
  ]) expect(acceptsRegistration({ ...spec, required })).toBe(false);
});

it("isolates an incompatible registration from both reads and writes and never rechecks on hot paths", async () => {
  vi.resetModules();
  const versions = await import("./apiVersions");
  const check = vi.spyOn(versions, "supportsVersion").mockReturnValueOnce(false);
  const registry = await import("./registry");
  const [rejected, accepted] = registry.extensionIds;
  expect(check).toHaveBeenCalledTimes(registry.extensionIds.length);
  expect(registry.featureSupported(rejected)).toBe(false);
  expect(registry.extensionEnabled(rejected)).toBe(false);
  expect(await registry.setExtensionEnabled(rejected, true)).toBe(false);
  expect(await registry.setExtensionEnabled(rejected, false)).toBe(false);
  expect(preferences.settingsAvailable).not.toHaveBeenCalled();
  expect(preferences.flag).not.toHaveBeenCalled();
  expect(preferences.setSetting).not.toHaveBeenCalled();

  for (let i = 0; i < 100; i++) expect(registry.extensionEnabled(accepted)).toBe(true);
  expect(preferences.flag).toHaveBeenCalledWith("extensions/" + accepted);
  expect(await registry.setExtensionEnabled(accepted, false)).toBe(true);
  expect(preferences.setSetting).toHaveBeenCalledWith("extensions/" + accepted, false);
  expect(check).toHaveBeenCalledTimes(registry.extensionIds.length);
});

it("keeps required Tasks active before preferences load and during diagnostics", async () => {
  const api = await import("./registry");
  const { setExtensionsPaused } = await import("./diagnostics");
  preferences.settingsAvailable.mockReturnValue(false);
  try {
    expect(api.extensionConfigured(api.TASKS_ID)).toBe(true);
    expect(api.extensionEnabled(api.TASKS_ID)).toBe(true);
    setExtensionsPaused(true);
    expect(api.extensionEnabled(api.TASKS_ID)).toBe(true);
    expect(preferences.settingsAvailable).not.toHaveBeenCalled();
    expect(preferences.flag).not.toHaveBeenCalled();
  } finally {
    setExtensionsPaused(false);
    preferences.settingsAvailable.mockReturnValue(true);
  }
});

it("never maps a native or required service to a preference or a profile switch", async () => {
  const api = await import("./registry");
  expect(api.profileExtensionIds).not.toContain(api.TASKS_ID);
  expect(api.preferenceIds).not.toContain(api.TASKS_ID);
  expect(await api.setExtensionEnabled(api.TASKS_ID, false)).toBe(false);
  expect(api.profileExtensionIds).not.toContain(api.AGENT_TEAMS_ID);
  expect(api.preferenceIds).not.toContain(api.AGENT_TEAMS_ID);
  expect(await api.setExtensionEnabled(api.AGENT_TEAMS_ID, true)).toBe(false);
  expect(api.extensionConfigured(api.AGENT_TEAMS_ID)).toBe(false);
  expect(preferences.setSetting).not.toHaveBeenCalled();
  expect(preferences.flag).not.toHaveBeenCalled();
});
