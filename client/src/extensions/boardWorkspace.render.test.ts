// @vitest-environment happy-dom
import { createComponent, createRoot, createSignal, type Component } from "solid-js";
import { render } from "solid-js/web";
import { afterEach, expect, it, vi } from "vitest";
import * as ui from "../store/ui";
import * as bridge from "../bridge";
import * as taskContext from "../store/taskContext";
import * as taskNavigation from "../store/taskNavigation";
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

const protectedPage = {
  revision: 3, protected: true, role: "owner", actor: "owner", epoch: "a".repeat(64), tasks: [task],
} satisfies boards.BoardPage;
const memberToken = "f".repeat(64);

it("creates ordered stages from the linked tab and rejects duplicate labels", async () => {
  const { change } = setup(installed());
  vi.spyOn(ui, "selected").mockReturnValue(row);
  const host = mount(BoardTab);
  await settle();
  button("New task").click();
  const inputs = host.querySelectorAll("input");
  type(inputs[0], "Ship"); type(inputs[1], "Release");
  button("Add stage").click();
  button("Add stage").click();
  const stages = host.querySelectorAll<HTMLInputElement>(".xb-stages input");
  type(stages[0], "Plan"); type(stages[1], "Plan ");
  expect(button("Create task").disabled).toBe(true);
  type(stages[1], "Build");
  button("Create task").click();
  expect(change).toHaveBeenCalledExactlyOnceWith(owner, 3,
    expect.objectContaining({ action: "create", stages: ["Plan", "Build"] }), { machine, conversation });
});

it("selects a native task by UUID even with the same title, pins its project and verifies the local host on open", async () => {
  const { change, read, history } = setup(installed());
  applyMachines({ ...emptyBatch(), machines: [{ computer: "", machine: machineMeta("fixture", {}, { machine_id: machine }) }] });
  vi.spyOn(ui, "selected").mockReturnValue({ ...row, key: "chosen" });
  vi.spyOn(taskContext, "taskProject").mockReturnValue({
    id: "atelier", name: "Atelier", accessible: true, color: null, palette: 0, collapsed: false, is_default: false,
  } as NonNullable<ReturnType<typeof taskContext.taskProject>>);
  const open = vi.spyOn(taskNavigation, "openTasks").mockImplementation(() => {});
  const load = vi.spyOn(bridge, "readTaskPage").mockResolvedValue({
    tasks: [machine, conversation].map(uuid => ({ title: "Identical", ref: uuid.slice(0, 8), stage: "todo", uuid })),
    page: { next: null },
  });
  const host = mount(BoardScreen);
  await settle();
  host.querySelector<HTMLButtonElement>(".xb-card")!.click(); await settle();
  expect(load).not.toHaveBeenCalled();
  button("Link a Zerus task").click(); await settle();
  expect(load).toHaveBeenCalledExactlyOnceWith("atelier", "todo", 20, null, undefined, "");
  expect(change).not.toHaveBeenCalled();
  const link = { machine, project: "atelier", task: conversation };
  read.mockResolvedValue({ revision: 4, tasks: [{ ...task, link }] });
  history.mockResolvedValue({ revision: 4, events: [] });
  host.querySelectorAll<HTMLButtonElement>(".xb-pick")[1].click(); await settle();
  expect(change).toHaveBeenCalledExactlyOnceWith(owner, 3, { action: "link", task: task.task, link }, undefined);
  host.querySelector<HTMLButtonElement>(".xb-card")!.click(); await settle();
  button("Open in Tasks").click();
  expect(open).toHaveBeenCalledExactlyOnceWith("atelier", "chosen", conversation);
  applyMachines({ ...emptyBatch(), machines: [{ computer: "", machine: machineMeta("fixture", {}, { machine_id: conversation }) }] });
  expect(button("Open in Tasks")).toBeUndefined();
  button("Unlink").click();
  expect(change).toHaveBeenLastCalledWith(owner, 4, { action: "unlink", task: task.task }, undefined);
});

it("keeps issued tokens hidden by default and requires confirmation for protection and revocation", async () => {
  const { read } = setup(installed());
  read.mockResolvedValueOnce({ revision: 2, tasks: [], protected: false, actor: "local", role: "local" })
    .mockResolvedValue(protectedPage);
  const grant = vi.spyOn(boards, "changeBoardAccess").mockResolvedValueOnce({ memberId: machine, token: memberToken, role: "lead" });
  vi.spyOn(boards, "boardMembers").mockResolvedValue([{ memberId: machine, role: "lead" }]);
  const host = mount(BoardScreen);
  await settle();
  button("Board access").click();
  expect(button("Protect board").disabled).toBe(true);
  host.querySelector<HTMLInputElement>('input[type="checkbox"]')!.click();
  button("Protect board").click(); await settle();
  expect(grant).toHaveBeenCalledExactlyOnceWith(owner, 2, { action: "protect" });
  expect(host.innerHTML).not.toContain(memberToken);
  button("Reveal token").click();
  expect(host.textContent).toContain(memberToken);
  button("Done").click(); await settle();
  expect(host.innerHTML).not.toContain(memberToken);
  button("Revoke").click();
  expect(grant).toHaveBeenCalledTimes(1);
  button("Confirm revocation").click();
  expect(grant).toHaveBeenLastCalledWith(owner, 3, { action: "revoke", memberId: machine });
});

it("requires a different reviewer and pins attempt and stage at the displayed revision", async () => {
  const { read, change } = setup(installed());
  const review = { ...task, attempt: 2, stages: ["Plan", "Build"], stage: 1, status: "review" as const };
  read.mockResolvedValueOnce({ ...protectedPage, tasks: [
    { ...review, submittedBy: "owner" }, { ...review, task: "other", submittedBy: machine },
  ] });
  const host = mount(BoardScreen);
  await settle();
  const cards = host.querySelectorAll<HTMLButtonElement>(".xb-card");
  cards[0].click(); await settle();
  expect(button("Accept stage")).toBeUndefined();
  expect(button("Return for rework")).toBeUndefined();
  cards[1].click(); await settle();
  button("Accept stage").click();
  expect(change).toHaveBeenCalledExactlyOnceWith(owner, 3,
    { action: "accept", task: "other", stage: 1, attempt: 2 }, undefined);
});

it("routes a retry through the exact member credential, without retaining it on another conversation", async () => {
  const { read, change, history } = setup(installed());
  const [picked, pick] = createSignal(row);
  vi.spyOn(ui, "selected").mockImplementation(picked);
  const retry = { ...task, memberId: machine, attempt: 2, stages: ["Review"], stage: 1 };
  read.mockResolvedValue(protectedPage).mockResolvedValueOnce({ ...protectedPage, tasks: [retry] })
    .mockResolvedValueOnce({ ...protectedPage, actor: machine, role: "member", tasks: [retry] });
  history.mockResolvedValue({ revision: 3, events: [
    { revision: 3, task: task.task, action: "return", attempt: 2, assignee: task.assignee, stage: 1, stageName: "Review", note: "Fix spelling" },
  ] });
  const host = mount(BoardTab);
  await settle();
  host.querySelector<HTMLButtonElement>(".xb-card")!.click(); await settle();
  expect(button("Start next attempt")).toBeUndefined();
  button("Board access").click();
  expect(button("Issue token")).toBeUndefined();
  type(host.querySelector<HTMLInputElement>('input[type="password"]')!, memberToken);
  button("Use token").click(); await settle();
  expect(button("New task")).toBeUndefined();
  host.querySelector<HTMLButtonElement>(".xb-card")!.click(); await settle();
  expect(host.querySelector(".xb-history")?.textContent).toContain("Stage 1");
  expect(button("Reassign")).toBeUndefined();
  button("Start next attempt").click(); await settle();
  expect(change).toHaveBeenCalledExactlyOnceWith(owner, 3,
    { action: "start", task: task.task, stage: 1, attempt: 2 }, { machine, conversation }, memberToken);
  pick({ ...row, conversationId: machine }); await settle();
  expect(read).toHaveBeenLastCalledWith(owner, { machine, conversation: machine }, undefined);
  expect(host.innerHTML).not.toContain(memberToken);
});

it("loads a build only when expanded, pins the draft and task, confirms cancellation and refreshes the latest status", async () => {
  const { read, change } = setup(installed());
  const working = { ...task, stage: 2, stages: ["Plan", "Build"], status: "working" as const, attempt: 3 };
  read.mockResolvedValue({ ...protectedPage, tasks: [working] });
  const sha256 = "d".repeat(64), digest = "f".repeat(64);
  const store: { current: Record<string, unknown> | null } = { current: null };
  const exchange = vi.spyOn(boards, "boardExchange").mockImplementation(async (provider, binding, fields) => {
    const { job } = fields as typeof fields & { job: { op: string; recipe?: string; sha256?: string } };
    if (job.op === "enqueue") store.current = { ...job, task: task.task, id: fields.requestId, requestId: fields.requestId,
      stage: 2, attempt: 3, state: "queued", revision: 1 };
    if (job.op === "cancel") store.current = { ...store.current, requestId: fields.requestId, revision: 3, state: "draining" };
    return { ...provider, binding, action: fields.action, apiVersion: 1, api: "board.tasks/1", kind: "zerus-board",
      events: [], ...protectedPage, job: store.current };
  });
  const host = mount(BoardScreen);
  await settle();
  host.querySelector<HTMLButtonElement>(".xb-card")!.click(); await settle();
  const panel = host.querySelector<HTMLDetailsElement>(".xb-editor details")!;
  expect(panel.open).toBe(false);
  expect(exchange).not.toHaveBeenCalled();
  panel.querySelector("summary")!.click();
  await vi.waitFor(() => expect(button("Queue build")).toBeTruthy());
  expect(exchange).toHaveBeenCalledExactlyOnceWith(owner, undefined, expect.objectContaining({
    action: "jobs", task: task.task, stage: 2, attempt: 3, epoch: protectedPage.epoch, job: { op: "latest" },
  }), undefined);
  const input = panel.querySelector<HTMLInputElement>("input")!;
  type(input, "bad");
  expect(button("Queue build").disabled).toBe(true);
  type(input, sha256);
  button("Queue build").click(); await settle();
  const requestId = exchange.mock.calls[1][2].requestId;
  expect(requestId).toBeTruthy();
  expect(exchange.mock.calls[1][2]).toMatchObject({
    action: "job", stage: 2, attempt: 3, revision: 3, job: { op: "enqueue", recipe: "manifest/1", sha256 },
  });
  expect(panel.textContent).toContain("Waiting for a worker");
  store.current = { ...store.current, revision: 2, state: "running" };
  button("Refresh build").click(); await settle();
  expect(panel.textContent).toContain("Building");
  button("Cancel build").click();
  expect(exchange).toHaveBeenCalledTimes(3);
  button("Confirm").click(); await settle();
  expect(exchange.mock.calls[3][2]).toMatchObject({ action: "job", job: { op: "cancel", id: requestId, revision: 2 } });
  expect(panel.textContent).toContain("Cancelling");
  store.current = { ...store.current, id: machine, requestId: machine, revision: 4, state: "passed", digest };
  button("Refresh build").click(); await settle();
  expect(panel.textContent).toContain("Build succeeded");
  expect(panel.textContent).toContain(digest);
  expect(change).not.toHaveBeenCalled();
  store.current = { ...store.current, task: "unrelated" };
  button("Refresh build").click(); await settle();
  expect(host.querySelector("[role=alert]")?.textContent).toContain("Refresh");
  expect(button("Refresh build").disabled).toBe(true);
});

it("hides delegated access and builds if an update retains only a session tab", async () => {
  const pkg = installed();
  pkg.manifest.contributes = pkg.manifest.contributes.filter(c => c.slot === "session.tab/1");
  pkg.manifest.requires.features = ["session.tab/1", "board.assigned/1"];
  pkg.manifest.permissions = ["board.assigned.render/1"];
  const { read } = setup(pkg);
  vi.spyOn(ui, "selected").mockReturnValue(row);
  read.mockResolvedValue({ ...protectedPage, tasks: [{ ...task, stage: 1, attempt: 1, status: "working" }] });
  const host = mount(BoardTab);
  await settle();
  host.querySelector<HTMLButtonElement>(".xb-card")!.click();
  await settle();
  expect(host.textContent).not.toContain("Board access");
  expect(host.querySelector(".xb-jobs")).toBeNull();
});
