// @vitest-environment happy-dom
import { createComponent, createRoot, createSignal, type Component } from "solid-js";
import { render } from "solid-js/web";
import { afterEach, expect, it, vi } from "vitest";
import * as ui from "../store/ui";
import * as visibility from "../store/visibility";
import { applyMachines } from "../store/machines";
import { machineMeta } from "../store/testing";
import { emptyBatch } from "../types";
import { Rail } from "../ui/components/Rail";
import { BoardScreen, BoardTab } from "../ui/screens/ExtensionBoard";
import type { Session } from "../ui/sessions/types";
import { boardBinding, boardWorkspace } from "./boardWorkspace";
import * as boards from "./boards";
import { setExtensionsPaused } from "./diagnostics";
import { packages, type InstalledPackage, type PackageSnapshot } from "./packages";
import { workspacePages, workspaceTabs } from "./workspace";

const machine = "11111111-1234-4321-8123-abcdefffffff";
const conversation = "22222222-1234-4321-8123-abcdefffffff";
const row = { computer: "local", conversationId: conversation } as Session;
const owner = { id: "fixture.shift", digest: "6".repeat(64), packageRevision: 7 };
const task: boards.BoardTask = { task: "a1", title: "Check labels", status: "todo", attempt: 0, assignee: "Al" };
const installed = (id = owner.id): InstalledPackage => ({
  source: "local", previous: null, enabled: true, digest: owner.digest,
  manifest: {
    schema: 1, id, version: "1.0.0",
    requires: { extensions: 1, features: ["workspace.page/1", "board.tasks/1", "session.tab/1", "board.assigned/1"] },
    contributes: [
      { id: "board", slot: "workspace.page/1", query: "board.tasks/1", scope: "selection" },
      { id: "linked", slot: "session.tab/1", query: "board.assigned/1", scope: "selection" },
    ],
    permissions: ["board.tasks.render/1", "board.assigned.render/1"],
  },
});
const clean: (() => void)[] = [];
function mount(component: Component) {
  const host = document.body.appendChild(document.createElement("div"));
  clean.push(render(() => createComponent(component, {}), host));
  return host;
}
function setup(...entries: InstalledPackage[]) {
  const [snapshot, update] = createSignal<PackageSnapshot>({ revision: 7, packages: entries });
  vi.spyOn(packages, "snapshot").mockImplementation(snapshot);
  const [hidden, hide] = createSignal(false);
  vi.spyOn(visibility, "pageHidden").mockImplementation(hidden);
  const read = vi.spyOn(boards, "readBoard").mockResolvedValue({ revision: 3, tasks: [task] });
  const watch = vi.spyOn(boards, "watchBoard").mockResolvedValue(false);
  const history = vi.spyOn(boards, "boardHistory").mockResolvedValue({ revision: 3, events: [] });
  const change = vi.spyOn(boards, "changeBoard").mockResolvedValue(4);
  applyMachines({ ...emptyBatch(), machines: [{ computer: row.computer, machine: machineMeta("fixture", {}, { machine_id: machine }) }] });
  return { update, hide, read, watch, history, change };
}
const settle = async () => { for (let i = 0; i < 6; i++) await Promise.resolve(); };
const button = (label: string) => [...document.querySelectorAll("button")].find(b => b.textContent === label)!;
const type = (input: HTMLInputElement | HTMLTextAreaElement, value: string) => {
  input.value = value;
  input.dispatchEvent(new Event("input", { bubbles: true }));
};
afterEach(() => {
  for (const dispose of clean.splice(0)) dispose();
  document.body.replaceChildren();
  setExtensionsPaused(false);
  ui.setSubagentOpen(undefined);
  ui.setPage("sessions");
  vi.useRealTimers();
  vi.restoreAllMocks();
});

it("registers one rail entry for active packages, no task reads while closed, and leaves the page on pause", () => {
  const { update, read } = setup();
  clean.push(createRoot(dispose => { boardWorkspace.mount(); return dispose; }));
  const rail = mount(Rail);
  const entry = () => rail.querySelectorAll<HTMLButtonElement>('[aria-label="Boards"]');
  expect(entry()).toHaveLength(0);
  update({ revision: 8, packages: [installed(), installed("another.shift")] });
  expect(entry()).toHaveLength(1);
  expect(workspacePages.find(p => p.id === "boards")?.visible?.()).toBe(true);
  entry()[0].click();
  expect(ui.page()).toBe("boards");
  setExtensionsPaused(true);
  expect(entry()).toHaveLength(0);
  expect(ui.page()).toBe("sessions");
  setExtensionsPaused(false);
  expect(ui.page()).toBe("sessions");
  expect(read).not.toHaveBeenCalled();
});

it("links a created card only to the exact conversation and keeps tab and page scopes separate", async () => {
  const { read, change } = setup(installed());
  const tab = workspaceTabs.find(tab => tab.id === "board")!;
  expect(tab.entry({ ...row, computer: "unknown" }).show).toBe(false);
  expect(tab.entry({ ...row, conversationId: undefined, runId: conversation }).show).toBe(false);
  expect(tab.entry({ ...row, conversationId: "00000000-0000-0000-0000-000000000000" }).show).toBe(false);
  ui.setSubagentOpen("a-child");
  expect(boardBinding(row)).toBeUndefined();
  ui.setSubagentOpen(undefined);
  const [selected, select] = createSignal(row);
  vi.spyOn(ui, "selected").mockImplementation(selected);
  const host = mount(BoardTab);
  await settle();
  expect(read).toHaveBeenLastCalledWith(owner, { machine, conversation }, undefined);
  button("New task").click();
  const inputs = host.querySelectorAll("input");
  type(inputs[0], "  Plan release  "); type(inputs[1], "QA");
  read.mockResolvedValue({ revision: 4, tasks: [] });
  button("Create task").click();
  await settle();
  expect(change).toHaveBeenCalledExactlyOnceWith(owner, 3,
    { action: "create", task: expect.stringMatching(/^[a-z0-9_-]{1,64}$/), title: "Plan release", assignee: "QA" },
    { machine, conversation });
  button("New task").click();
  type(host.querySelector("input")!, "Do not transfer this draft");
  select({ ...row, conversationId: machine });
  await settle();
  expect(host.querySelector("input")).toBeNull();
  expect(read).toHaveBeenLastCalledWith(owner, { machine, conversation: machine }, undefined);
  button("Open full board").click();
  expect(ui.page()).toBe("boards");
});

it("opens task history and sends each transition at its displayed revision", async () => {
  const { read, change, history } = setup(installed());
  const host = mount(BoardScreen);
  await settle();
  let rev = 3;
  const transitions = [
    ["Start task", "start", "working"], ["Submit report", "submit", "review"],
    ["Return for rework", "return", "todo"], ["Reassign", "reassign", "todo"],
    ["Start task", "start", "working"], ["Submit report", "submit", "review"], ["Accept", "accept", "accepted"],
  ] as const;
  for (const [label, action, status] of transitions) {
    history.mockResolvedValue({ revision: rev, events: [{ revision: rev, task: task.task, action: "submit", assignee: task.assignee, attempt: 1, note: "Check passed" }] });
    host.querySelector<HTMLButtonElement>(".xb-card")!.click(); await settle();
    expect(history).toHaveBeenLastCalledWith(owner, task.task, undefined, undefined);
    expect(host.querySelector(".xb-report")?.textContent).toContain("Check passed");
    if (action === "submit" || action === "return") type(host.querySelector("textarea")!, "Review note");
    if (action === "reassign") { button(label).click(); type(host.querySelector("input")!, "Lee"); }
    change.mockResolvedValue(rev + 1);
    read.mockResolvedValue({ revision: rev + 1, tasks: [{ ...task, status }] });
    button(label).click(); await settle();
    const extra = action === "submit" || action === "return" ? { note: "Review note" } : action === "reassign" ? { assignee: "Lee" } : {};
    expect(change).toHaveBeenLastCalledWith(owner, rev, { task: task.task, action, ...extra }, undefined);
    rev++;
  }
  expect(host.querySelector('[data-lane="accepted"] .xb-card')?.textContent).toContain(task.title);
});

it("rejects late reads across provider changes and remounts on a new package generation", async () => {
  const { read, update } = setup(installed(), installed("another.shift"));
  let finish!: (value: boards.BoardPage) => void;
  read.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
  read.mockResolvedValue({ revision: 1, tasks: [] });
  const host = mount(BoardScreen);
  host.querySelector("button.field")!.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }));
  await settle();
  expect(read).toHaveBeenLastCalledWith({ ...owner, id: "another.shift" }, undefined, undefined);
  finish({ revision: 10, tasks: [task] });
  await settle();
  expect(host.textContent).not.toContain(task.title);
  update({ revision: 9, packages: [installed()] });
  await settle();
  expect(read).toHaveBeenLastCalledWith({ ...owner, packageRevision: 9 }, undefined, undefined);
  update({ revision: 10, packages: [{ ...installed(), enabled: false }] });
  expect(host.querySelector(".xb")).toBeNull();
});

it("checks only visible boards, coalesces watches, keeps a draft and requires a fresh decision after change", async () => {
  vi.useFakeTimers();
  const { read, watch, hide, change } = setup(installed());
  hide(true);
  const host = mount(BoardScreen);
  await vi.advanceTimersByTimeAsync(8000);
  expect(read).not.toHaveBeenCalled();
  hide(false);
  await settle();
  button("New task").click();
  const inputs = host.querySelectorAll("input");
  type(inputs[0], "Plan release"); type(inputs[1], "QA");
  let finish!: (changed: boolean) => void;
  watch.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
  await vi.advanceTimersByTimeAsync(12000);
  expect(watch).toHaveBeenCalledExactlyOnceWith(owner, undefined, 3);
  finish(true);
  await settle();
  expect(button("Create task").disabled).toBe(true);
  expect(inputs[0].value).toBe("Plan release");
  read.mockResolvedValue({ revision: 4, tasks: [] });
  button("Refresh").click(); await settle();
  expect(host.querySelector("input")!.value).toBe("Plan release");
  change.mockRejectedValue("storage");
  button("Create task").click(); await settle();
  expect(host.querySelector('[role="alert"]')?.textContent).toContain("Could not confirm");
  expect(button("Create task").disabled).toBe(true);
  await vi.advanceTimersByTimeAsync(16000);
  expect(change).toHaveBeenCalledOnce();
  expect(watch).toHaveBeenCalledOnce();
});

it("reads bounded pages and blocks actions on a superseded history", async () => {
  const { read, history, change } = setup(installed());
  read.mockResolvedValueOnce({ revision: 3, tasks: [task], next: 2 });
  const host = mount(BoardScreen);
  await settle();
  button("Older").click(); await settle();
  expect(read).toHaveBeenLastCalledWith(owner, undefined, 2);
  history.mockResolvedValueOnce({ revision: 4, events: [] });
  host.querySelector<HTMLButtonElement>(".xb-card")!.click();
  await settle();
  expect(host.querySelector('[role="alert"]')?.textContent).toContain("Refresh");
  expect(host.querySelector(".xb-editor")).toBeNull();
  expect(change).not.toHaveBeenCalled();
});

it("waits for the next poll on a busy read and never repeats a refused edit", async () => {
  vi.useFakeTimers();
  const { watch, change } = setup(installed());
  const host = mount(BoardScreen);
  await settle();
  watch.mockRejectedValueOnce("busy");
  await vi.advanceTimersByTimeAsync(4000);
  expect(host.querySelector('[role="alert"]')).toBeNull();
  await vi.advanceTimersByTimeAsync(4000);
  expect(watch).toHaveBeenCalledTimes(2);
  button("New task").click();
  const fields = host.querySelectorAll("input");
  type(fields[0], "Inspect the change"); type(fields[1], "Reviewer");
  change.mockRejectedValueOnce("busy");
  button("Create task").click();
  await settle();
  expect(host.querySelector('[role="alert"]')?.textContent).toContain("Another operation");
  await vi.advanceTimersByTimeAsync(12000);
  expect(change).toHaveBeenCalledTimes(1);
  button("Refresh").click(); await settle();
  expect(fields[0].value).toBe("Inspect the change");
  expect(change).toHaveBeenCalledTimes(1);
});
