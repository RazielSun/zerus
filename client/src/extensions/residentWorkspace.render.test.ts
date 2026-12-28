// @vitest-environment happy-dom
import * as core from "@tauri-apps/api/core";
import { createComponent, createRoot, createSignal, type Component } from "solid-js";
import { render } from "solid-js/web";
import { afterEach, expect, it, vi } from "vitest";
import * as ui from "../store/ui";
import * as visibility from "../store/visibility";
import { Rail } from "../ui/components/Rail";
import { ResidentScreen, ResidentTab } from "../ui/screens/ResidentServices";
import { ExtensionsSection } from "../ui/screens/settings/Extensions";
import type { Session } from "../ui/sessions/types";
import { setExtensionsPaused } from "./diagnostics";
import { packages } from "./packages";
import { residentEntries, residents, type Resident } from "./resident";
import { residentWorkspace } from "./residentWorkspace";
import { workspacePages, workspaceTabs } from "./workspace";

vi.mock(import("@tauri-apps/api/core"), async original => ({ ...await original(), invoke: vi.fn() }));

const uuid = (n: number) => `1234567${n}-1234-4321-8123-abcdefffffff`;
const target = { name: "codex/example/one", sessionId: uuid(1), runId: uuid(2), conversationId: uuid(3) };
const row = { ...target, computer: "", state: "running" } as Session;
const pin = { generation: uuid(4), revision: 1 };
const proposal = { token: uuid(5), text: "zerus://session?example" };
const item: Resident = {
  id: "fixture.steps", sha256: "6".repeat(64), pin, target, enabled: true, status: "idle",
  page: { title: "Steps", rows: [{ label: "State", value: "<img src=x>" }], actions: [{ id: 8, label: "Advance" }] },
  tab: { title: "Current step", rows: [], actions: [{ id: 9, label: "Hold" }] },
  pending: null, admitted: false, last: null,
};
const reply = (patch: Partial<Resident> = {}) => ({ entries: [{ ...item, ...patch }] });
const cleanup: (() => void)[] = [];
const settle = async () => { for (let i = 0; i < 10; i++) await Promise.resolve(); };
const button = (label: string) => [...document.querySelectorAll("button")].find(b => b.textContent === label);
function setup() {
  vi.spyOn(packages, "supported").mockReturnValue(true);
  return vi.mocked(core.invoke).mockReset().mockResolvedValue(reply());
}
function mount(component: Component) {
  const target = document.body.appendChild(document.createElement("div"));
  cleanup.push(render(() => createComponent(component, {}), target));
  return target;
}
afterEach(async () => {
  for (const dispose of cleanup.splice(0)) dispose();
  await settle();
  residents.reset();
  document.body.replaceChildren();
  setExtensionsPaused(false);
  ui.setSubagentOpen(undefined);
  ui.setPage("sessions");
  vi.useRealTimers();
  vi.restoreAllMocks();
});

it("discovers once, avoids empty rail entries and polls only an open, visible surface with enabled services", async () => {
  vi.useFakeTimers();
  const native = setup().mockResolvedValueOnce({ entries: [] });
  const [hidden, hide] = createSignal(false);
  vi.spyOn(visibility, "pageHidden").mockImplementation(hidden);
  cleanup.push(createRoot(dispose => { residentWorkspace.mount(); return dispose; }));
  const rail = mount(Rail);
  const entry = () => rail.querySelector<HTMLButtonElement>('[aria-label="Services"]');
  await settle();
  await vi.advanceTimersByTimeAsync(12000);
  expect(native).toHaveBeenCalledExactlyOnceWith("extension_resident", { request: { op: "list" } });
  expect(entry()).toBeNull();
  window.dispatchEvent(new Event("focus"));
  await settle();
  window.dispatchEvent(new Event("focus"));
  await vi.advanceTimersByTimeAsync(12000);
  expect(native).toHaveBeenCalledTimes(2);
  entry()!.click();
  expect(ui.page()).toBe("services");
  expect(workspacePages.find(p => p.id === "services")?.visible?.()).toBe(true);
  mount(ResidentScreen);
  await settle();
  const original = button("Advance");
  await vi.advanceTimersByTimeAsync(3100);
  expect(native).toHaveBeenCalledTimes(4);
  expect(button("Advance")).toBe(original);
  hide(true);
  await vi.advanceTimersByTimeAsync(12000);
  expect(native).toHaveBeenCalledTimes(4);
  setExtensionsPaused(true);
  hide(false);
  expect(ui.page()).toBe("sessions");
  expect(entry()).toBeNull();
  await vi.advanceTimersByTimeAsync(12000);
  expect(native).toHaveBeenCalledTimes(4);
});

it("opens local services from the manager before the first installation", async () => {
  const native = setup().mockResolvedValue({ entries: [] });
  ui.setPage("settings");
  const manager = mount(ExtensionsSection);
  manager.querySelector<HTMLButtonElement>(".extension-more")!.click();
  manager.querySelector<HTMLButtonElement>('[role=option][data-value="services"]')!.click();
  expect(ui.page()).toBe("services");
  const screen = mount(ResidentScreen);
  await settle();
  expect(screen.textContent).toContain("No services installed");
  native.mockResolvedValue(reply());
  button("Refresh")!.click();
  await settle();
  expect(screen.querySelector("article")?.textContent).toContain("Steps");
});

it("requires the exact local session and run, including at the point of an action", async () => {
  const native = setup();
  const [selected, select] = createSignal(row);
  vi.spyOn(ui, "selected").mockImplementation(selected);
  await residents.refresh();
  const visible = (s?: Session) => workspaceTabs.find(t => t.id === "resident")!.entry(s).show;
  expect(visible(row)).toBe(true);
  for (const patch of [
    { computer: "remote" }, { sessionId: uuid(6) }, { runId: uuid(6) }, { conversationId: uuid(6) },
    { name: "codex/example/two" }, { runId: undefined }, { archiveId: "old" }, { state: "archived" },
  ]) expect(visible({ ...row, ...patch })).toBe(false);
  ui.setSubagentOpen("child");
  expect(visible(row)).toBe(false);
  ui.setSubagentOpen(undefined);
  const tab = mount(ResidentTab);
  await settle();
  const hold = button("Hold")!;
  expect(button("Advance")).toBeUndefined();
  hold.click();
  await settle();
  expect(native).toHaveBeenLastCalledWith("extension_resident", { request: { op: "act", pin, id: 9 } });
  native.mockClear();
  void residents.refresh();
  hold.click();
  select({ ...row, runId: uuid(6) });
  await settle();
  expect(tab.querySelector("article")).toBeNull();
  expect(native).toHaveBeenCalledExactlyOnceWith("extension_resident", { request: { op: "list" } });
});

it("renders plain data, keeps native review separate and sends only the selected pin and token", async () => {
  const native = setup().mockResolvedValueOnce(reply({ status: "busy" }));
  const screen = mount(ResidentScreen);
  await settle();
  expect(screen.querySelector("dd")?.textContent).toBe("<img src=x>");
  const advance = button("Advance")!;
  native.mockResolvedValue(reply({ pending: proposal, pin: { ...pin, revision: 2 } }));
  advance.click();
  advance.click();
  await settle();
  expect(native).toHaveBeenCalledTimes(2);
  expect(native).toHaveBeenLastCalledWith("extension_resident", { request: { op: "act", pin, id: 8 } });
  expect(advance.isConnected).toBe(false);
  expect(screen.querySelector("aside")?.textContent).toContain(proposal.text);
  expect(screen.querySelector("img, a")).toBeNull();
  expect(screen.textContent).not.toContain(proposal.token);
  native.mockClear().mockRejectedValueOnce("cancelled");
  button("Review and send…")!.click();
  await settle();
  expect(native).toHaveBeenNthCalledWith(1, "extension_resident", {
    request: { op: "approve", pin: { ...pin, revision: 2 }, token: proposal.token },
  });
  expect(native).toHaveBeenNthCalledWith(2, "extension_resident", { request: { op: "list" } });
  expect(button("Review and send…")?.disabled).toBe(false);
  expect(screen.querySelector("[role=alert]")).toBeNull();
});

it("blocks stale, admitted, disabled and uncertain actions while preserving native revocation", async () => {
  const native = setup().mockResolvedValue(reply({ status: "offline", pending: proposal }));
  const screen = mount(ResidentScreen);
  await settle();
  expect(button("Review and send…")?.disabled).toBe(true);
  native.mockRejectedValueOnce("stale");
  button("Reject")!.click();
  await settle();
  expect(native).toHaveBeenLastCalledWith("extension_resident", { request: { op: "reject", pin } });
  expect(screen.querySelector("[role=alert]")).toBeTruthy();
  expect(screen.querySelector(".resident-status")?.textContent).toBe("Status unknown");
  expect(button("Reject")?.disabled).toBe(true);
  native.mockResolvedValue(reply({ pending: proposal, admitted: true }));
  await residents.refresh();
  expect(screen.textContent).toContain("Awaiting receipt");
  expect(button("Review and send…")).toBeUndefined();
  expect(button("Reject")).toBeUndefined();
  native.mockResolvedValue(reply({ last: { token: proposal.token, outcome: "unknown" } }));
  await residents.refresh();
  expect(screen.textContent).toContain("Delivery unknown");
  expect(button("Advance")).toBeUndefined();
  native.mockResolvedValue(reply({ enabled: false, status: "fault" }));
  button("Revoke access…")!.click();
  await settle();
  expect(native).toHaveBeenLastCalledWith("extension_resident", { request: { op: "revoke", pin } });
  expect(screen.textContent).toContain("Last saved view");
  expect(screen.querySelector("article button")).toBeNull();
});

it("distinguishes a paused background service from waiting for the first observation", async () => {
  const native = setup().mockResolvedValue(reply({ status: "paused", pending: proposal }));
  const screen = mount(ResidentScreen);
  await settle();
  const status = () => screen.querySelector(".resident-status")?.textContent;
  expect(status()).toBe("Paused");
  expect(screen.textContent).toContain("Settings > Background service");
  expect(screen.textContent).toContain("Last saved view");
  expect(screen.textContent).toContain(proposal.text);
  expect(button("Review and send…")).toBeUndefined();
  expect(button("Reject")).toBeUndefined();
  expect(button("Revoke access…")?.disabled).toBe(false);
  native.mockResolvedValue(reply({ status: "paused" }));
  button("Refresh")!.click();
  await settle();
  expect(button("Advance")).toBeUndefined();
  const current = residents.entries()[0];
  expect(residents.can(current, current.page, { op: "act", id: 8 })).toBe(false);
  native.mockResolvedValue(reply({ status: "waiting" }));
  button("Refresh")!.click();
  await settle();
  expect(status()).toBe("Waiting for session");
  expect(screen.textContent).not.toContain("Settings > Background service");
  expect(button("Advance")?.disabled).toBe(false);
});

it("invalidates old pins on discovery and fails closed on malformed data", async () => {
  const native = setup();
  await residents.refresh();
  const old = residents.entries()[0];
  native.mockResolvedValue(reply({ pin: { generation: uuid(6), revision: 1 } }));
  await residents.refresh();
  expect(residents.can(old, old.page, { op: "act", id: 8 })).toBe(false);
  const current = residents.entries()[0];
  expect(residents.can(current, current.page, { op: "act", id: 9 })).toBe(false);
  native.mockResolvedValue({ entries: [item, item] });
  await residents.refresh();
  expect(residents.can(current, current.page, { op: "act", id: 8 })).toBe(false);
  for (const value of [
    { entries: Array(5).fill(item) }, reply({ pin: { ...pin, revision: 0 } }), reply({ admitted: true }),
    reply({ target: { ...target, sessionId: "00000000-0000-0000-0000-000000000000" } }),
    reply({ pending: { ...proposal, text: "x".repeat(513) } }), reply({ tab: item.page }),
    reply({ page: { ...item.page, title: "fake\u202eorder" } }),
  ]) expect(() => residentEntries(value)).toThrow();
});
