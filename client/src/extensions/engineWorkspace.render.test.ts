// @vitest-environment happy-dom
import { createComponent, createSignal } from "solid-js";
import { render } from "solid-js/web";
import { afterEach, expect, it, vi } from "vitest";
import studio from "../../../crates/extension-contract/examples/studio.json";
import { BoardScreen, BoardTab } from "../ui/screens/ExtensionBoard";
import { TeamHandoffs } from "../ui/screens/TeamHandoff";
import { teams } from "../store/teams";
import * as navigation from "../store/taskNavigation";
import { applyMachines } from "../store/machines";
import { machineMeta } from "../store/testing";
import { emptyBatch } from "../types";
import * as ui from "../store/ui";
import * as visibility from "../store/visibility";
import type { Session } from "../ui/sessions/types";
import { type EngineCommand, type PlanTask, type TeamPlan, exchangePlan } from "./boardEngine";
import { requiredMinor } from "./packageContracts";
import { clearEngineDestination, openTeamWorkspace } from "./boardWorkspace";
import { boardEngine, boardWorkflow, checkPreview, packages, type InstalledPackage, type PackageManifest } from "./packages";

const native = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", async original => ({
  ...await original<typeof import("@tauri-apps/api/core")>(), invoke: native,
}));

const writer = "10000000-1111-4444-aaaa-000000000001";
const reviewer = "20000000-1111-4444-aaaa-000000000002";
const manifest = studio as PackageManifest;
const workflow = boardWorkflow(manifest)!;
const engine = boardEngine(manifest)!;
const installed: InstalledPackage = { source: "local", manifest, previous: null, enabled: true, digest: "6".repeat(64) };
const provider = { id: manifest.id, digest: installed.digest, packageRevision: 7 };
const task: PlanTask = {
  id: "design", title: "Check labels", dependsOn: [], status: "review", stage: 2, role: "reviewer", round: 1, attempt: 2,
  memberId: reviewer, workflow, roles: engine.roles, implementers: [writer], note: "All labels fit",
};
const access = { protected: true, actor: "owner", role: "owner" as const, epoch: "a".repeat(64) };
const page = { ...access, revision: 5, tasks: [], workflow };
const plan: TeamPlan = {
  tasks: [task],
  members: [{ memberId: writer, roles: ["developer"] }, { memberId: reviewer, roles: ["reviewer"] }],
};
const button = (label: string) => [...document.querySelectorAll("button")].find(b => b.textContent === label)!;
const settle = async () => { for (let i = 0; i < 15; i++) await Promise.resolve(); };
const type = (input: HTMLInputElement | HTMLTextAreaElement, value: string) => {
  input.value = value;
  input.dispatchEvent(new Event("input", { bubbles: true }));
};
let unmount: (() => void) | undefined;

function setup(options: { data?: TeamPlan; item?: InstalledPackage; unprotected?: boolean; unknown?: boolean } = {}) {
  const item = options.item ?? installed;
  const descriptor = boardEngine(item.manifest)!;
  const calls: EngineCommand[] = [];
  let receipt: unknown;
  vi.spyOn(packages, "snapshot").mockReturnValue({ revision: 7, packages: [item] });
  vi.spyOn(visibility, "pageHidden").mockReturnValue(false);
  let revision = 5;
  native.mockImplementation(async (name, { text }) => {
    if (name !== "extension_board") throw "invalid";
    const { api, id, action, digest, packageRevision, requestId, binding, engine: cmd, token } = JSON.parse(text);
    const actor = token ? { ...access, actor: reviewer, role: "member", epoch: "4".repeat(64) } : options.unprotected
      ? { ...access, protected: false, actor: "local", role: "local" } : access;
    const base = { apiVersion: 1, kind: "zerus-board", api, id, digest, packageRevision, action, requestId, binding, ...actor, revision };
    const snapshot = { ...base, engine: descriptor, workflow, plan: options.data ?? plan, scheduled: false };
    switch (action) {
      case "list": return { ...base, workflow, tasks: [] };
      case "plan": return snapshot;
      case "members": return { ...base, members: plan.members.map(({ memberId }) => ({ memberId, role: "member" })) };
      case "receipt": return { ...base, receipt };
      case "engine":
        calls.push(cmd);
        revision++;
        receipt = { requestId, revision, actor: actor.actor, action, op: cmd.op, task: cmd.task, digest, background: false, command: cmd };
        if (options.unknown) throw "unknown";
        return { ...snapshot, revision, receipt };
    }
    throw "invalid";
  });
  return calls;
}
async function mount(component = BoardScreen) {
  const host = document.body.appendChild(document.createElement("div"));
  unmount = render(() => createComponent(component, {}), host);
  await settle();
  return host;
}

afterEach(() => {
  unmount?.();
  unmount = undefined;
  document.body.replaceChildren();
  native.mockReset();
  vi.restoreAllMocks();
});

it("validates host-owned engine descriptors and their slot contract before presenting an install", () => {
  expect(checkPreview(installed)).toBe(installed);
  expect(requiredMinor(manifest, { slot: "workspace.page/1", minor: 2, queries: [] })).toBe(2);
  for (const patch of [
    { views: [] }, { views: [engine.views[0], engine.views[0]] }, { roles: ["developer"] },
    ...["priority:", "priority:random", "priority:chain,chain", "priority:rework,unblocks,chain,review"].map(strategy => ({ strategy })),
    ...[{ title: "Invisible\u3164" }, { title: "Я".repeat(21) }, { title: "<form>" }, { src: "run" }, { kind: "page" }]
      .map(extra => ({ views: [{ ...engine.views[0], ...extra }] })),
  ]) {
    const item = structuredClone(installed);
    Object.assign(boardEngine(item.manifest)!, patch);
    expect(() => checkPreview(item)).toThrow();
  }
});

it("honors the package's first view and subset, keeps the task board and pins decisions", async () => {
  const item = structuredClone(installed);
  boardEngine(item.manifest)!.views = [{ id: "handoff", title: "Review queue", kind: "inbox" }];
  const calls = setup({ item });
  const host = await mount();
  expect(button("Plan")).toBeUndefined();
  expect(button("Task board")).toBeTruthy();
  expect(button("Review queue").getAttribute("aria-pressed")).toBe("true");
  host.querySelector<HTMLButtonElement>(".xe-card")!.click();
  expect(host.textContent).toContain("All labels fit");
  button("Accept").click(); await settle();
  expect(calls).toEqual([{ op: "accept", task: "design", attempt: 2 }]);
  button("Task board").click();
  expect(button("New task")).toBeTruthy();
});

it("keeps a bound session and an unprotected board outside workspace-only plan reads", async () => {
  setup();
  vi.spyOn(ui, "selected").mockReturnValue({ computer: "local", conversationId: reviewer } as Session);
  applyMachines({ ...emptyBatch(), machines: [{ computer: "local", machine: machineMeta("fixture", {}, { machine_id: writer }) }] });
  await mount(BoardTab);
  expect(button("Open full board")).toBeTruthy();
  expect(button("Plan")).toBeUndefined();
  expect(native).toHaveBeenCalledTimes(1);
});

it("requires explicit protection before reading the plan", async () => {
  setup({ unprotected: true });
  await mount();
  expect(native).toHaveBeenCalledTimes(1);
  button("Set up access").click();
  expect(button("Protect board").disabled).toBe(true);
});

it("never falls through to another provider when a direct workspace link goes stale", async () => {
  setup();
  const [snapshot, update] = createSignal({ revision: 7, packages: [installed] });
  vi.spyOn(packages, "snapshot").mockImplementation(snapshot);
  const old = ui.page();
  try {
    openTeamWorkspace(provider);
    update({ revision: 8, packages: [{ ...installed, manifest: { ...manifest, id: "other.studio" } }] });
    const host = await mount();
    expect(host.textContent).toContain("This workspace changed");
    expect(native).not.toHaveBeenCalled();
    button("other.studio").click(); await settle();
    expect(host.querySelector(".xe-card")).toBeTruthy();
  } finally {
    clearEngineDestination();
    ui.setPage(old);
  }
});

it("edits a dependency graph without offering a cycle and creates a join", async () => {
  const rows = ["one", "two", "three"].map((id, i) => ({
    ...task, id, title: id, dependsOn: i === 1 ? ["one"] : [], status: "ready" as const, memberId: undefined,
  }));
  const calls = setup({ data: { ...plan, tasks: rows } });
  const host = await mount();
  button("Dependencies").click();
  expect(host.querySelectorAll(".xe-layer")).toHaveLength(2);
  host.querySelector<HTMLButtonElement>(".xe-card")!.click();
  button("Edit dependencies").click();
  expect(host.querySelector(".xe-checks")!.textContent).not.toContain("two");
  button("Plan").click();
  button("Add plan task").click();
  type(host.querySelector("input.field")!, "Join");
  const checks = host.querySelectorAll<HTMLInputElement>(".xe-checks input");
  checks[1].click(); checks[2].click();
  button("Create task").click(); await settle();
  expect(calls).toEqual([{ op: "create", task: expect.any(String), title: "Join", dependsOn: ["two", "three"] }]);
});

it("requires explicit consent for automatic assignments and never resends an unknown write", async () => {
  const calls = setup({ unknown: true });
  const host = await mount();
  button("Automate…").click();
  expect(calls).toEqual([]);
  button("Enable automatic assignment").click(); await settle();
  expect(calls).toEqual([{ op: "schedule", enabled: true }]);
  expect(host.textContent).toContain("receipt");
  expect(button("Enable automatic assignment").disabled).toBe(true);
  button("Check receipt").click(); await settle();
  expect(host.textContent).toContain("The receipt confirms your change.");
  button("Refresh").click(); await settle();
  expect(calls).toHaveLength(1);
});

it("renders ordered dispatch criteria and prevents assigning verification to a prior developer", async () => {
  const item = structuredClone(installed);
  boardEngine(item.manifest)!.strategy = "priority:chain,review,rework";
  checkPreview(item);
  const data = structuredClone(plan);
  data.members[0].roles.push("reviewer");
  data.tasks[0].status = "ready";
  delete data.tasks[0].memberId;
  const calls = setup({ item, data });
  const host = await mount();
  expect(host.textContent).toContain("Longest unfinished chain → Review stages → Higher rounds → Oldest ready tasks first");
  host.querySelector<HTMLButtonElement>(".xe-card")!.click(); await settle();
  button("Choose a member").click(); await settle();
  const options = [...document.querySelectorAll<HTMLElement>("[role=option]")];
  expect(options.map(o => o.textContent)).not.toContain(writer);
  options.find(o => o.textContent === reviewer)!.click();
  button("Assign task").click(); await settle();
  expect(calls).toEqual([{ op: "assign", task: "design", memberId: reviewer }]);
});

it("requires confirmation to archive a finished plan", async () => {
  const calls = setup({ data: { ...plan, tasks: [{ ...task, memberId: undefined, status: "accepted" }] } });
  await mount();
  button("Archive plan").click();
  expect(calls).toEqual([]);
  button("Confirm archive").click(); await settle();
  expect(calls).toEqual([{ op: "archive" }]);
});

it("admits only a member's assigned attempt and never renders its token", async () => {
  const calls = setup({ data: { ...plan, tasks: [{ ...task, status: "assigned" }] } });
  const host = await mount();
  button("Board access").click(); await settle();
  type(host.querySelector("input[type=password]")!, "1".repeat(64));
  button("Use token").click(); await settle();
  expect(host.textContent).not.toContain("1".repeat(64));
  expect(button("Team roles")).toBeUndefined();
  host.querySelector<HTMLButtonElement>(".xe-card")!.click();
  button("Start task").click(); await settle();
  expect(calls).toEqual([{ op: "start", task: task.id, attempt: 2 }]);
});

it("refuses a stale plan, cross-actor reply or inconsistent graph", async () => {
  setup();
  for (const patch of [
    { revision: 3 }, { actor: writer }, { plan: { ...plan, tasks: [{ ...task, dependsOn: [task.id] }] } },
    { engine: { ...engine, strategy: "lifo" } },
  ]) {
    native.mockResolvedValueOnce({ apiVersion: 1, kind: "zerus-board", action: "plan", api: "board.tasks/1", ...provider, ...page,
      scheduled: false, plan, engine, ...patch });
    await expect(exchangePlan(provider, page)).rejects.toBeDefined();
  }
});

const assigned: PlanTask = {
  ...task, memberId: writer, role: "developer", stage: 1, attempt: 1, status: "assigned", implementers: [],
};
const team = { id: "30000000-1111-4444-aaaa-000000000003", project: "example-project", name: "View",
  home: "40000000-1111-4444-aaaa-000000000004", status: "running", lead: "lead", revision: 1 };
const source = { ...provider, task: assigned.id, stage: 1, attempt: 1, round: 1, memberId: writer, epoch: access.epoch, revision: 5 };
const receipt = { title: task.title, requestId: "50000000-1111-4444-aaaa-000000000005",
  source: { ...source, team: team.id, project: team.project }, status: "queued" };

function offer(row = assigned, available = true) {
  setup({ data: { ...plan, tasks: [row] } });
  vi.spyOn(teams, "available").mockReturnValue(available);
  applyMachines({ ...emptyBatch(), machines: [{ computer: "", machine: machineMeta("fixture", {}, { machine_id: team.home }) }] });
  const [list, setList] = createSignal([team, { ...team, id: reviewer, home: writer }, { ...team, id: writer, status: "stopped" }]);
  vi.spyOn(teams, "list").mockImplementation(() => ({ teams: list(), truncated: false, next: null }));
  const board = native.getMockImplementation()!;
  const port = vi.fn().mockResolvedValue(null);
  native.mockImplementation((name, args) => name === "extension_team_handoff" ? port(args.request) : board(name, args));
  return { port, setList };
}

async function chooseTeam(host: HTMLElement) {
  host.querySelector<HTMLButtonElement>(".xe-card")!.click(); await settle();
  host.querySelector<HTMLDetailsElement>(".th-action details")!.open = true;
  button("Choose a team").click();
  const options = [...document.querySelectorAll<HTMLButtonElement>(".dropdown-layer [role=option], [role=listbox] [role=option]")];
  expect(options.map(o => o.dataset.value)).toEqual(["", team.id]);
  options[1].click(); await settle();
}

it("reviews exactly one board attempt, checks an unknown without resending and opens the returned project UUID", async () => {
  const { port } = offer();
  const navigate = vi.spyOn(navigation, "openTasks").mockImplementation(() => {});
  const host = await mount();
  expect(port).not.toHaveBeenCalled();
  await chooseTeam(host);
  expect(port.mock.calls).toEqual([[{ op: "lookup", source }]]);
  port.mockResolvedValueOnce({ ...receipt, status: "unknown" });
  const send = button("Review and send…");
  send.click(); send.click(); await settle();
  expect(port.mock.calls[1]).toEqual([{ op: "send", source: receipt.source }]);
  expect(button("Review and send…")).toBeUndefined();
  expect(button("Open in Tasks")).toBeUndefined();
  port.mockResolvedValueOnce({ ...receipt, requestId: reviewer });
  button("Check result").click(); await settle();
  expect(host.textContent).toContain("Could not check the original request.");
  expect(button("Open in Tasks")).toBeUndefined();
  port.mockResolvedValueOnce(receipt);
  button("Check result").click(); await settle();
  expect(port.mock.calls.slice(2)).toEqual(Array(2).fill([{ op: "check", requestId: receipt.requestId }]));
  button("Open in Tasks").click();
  expect(navigate).toHaveBeenCalledWith(team.project, undefined, receipt.requestId);
  expect(host.textContent).toContain("Project task queued");
  expect(button("Check result")).toBeUndefined();
});

it("withdraws a stale team choice and ignores a detached review button", async () => {
  const { port, setList } = offer();
  const host = await mount();
  await chooseTeam(host);
  const review = button("Review and send…");
  expect(review.disabled).toBe(false);
  setList([{ ...team, project: "other-project" }]);
  expect(review.disabled).toBe(true);
  review.click();
  button("Close").click();
  setList([team]);
  review.click(); await settle();
  expect(port.mock.calls).toEqual([[{ op: "lookup", source }]]);
});

it("recovers a prior attempt across an upgrade and offers no new handoff", async () => {
  const { port } = offer();
  port.mockResolvedValueOnce({ ...receipt, status: "created",
    source: { ...receipt.source, digest: "2".repeat(64), revision: 3, packageRevision: 4 } });
  const host = await mount();
  host.querySelector<HTMLButtonElement>(".xe-card")!.click(); await settle();
  expect(host.textContent).toContain("Task created but not queued.");
  expect(button("Open in Tasks")).toBeTruthy();
  expect(button("Review and send…")).toBeUndefined();
  expect(port).toHaveBeenCalledOnce();
});

it("does not present a different attempt as a successful handoff", async () => {
  const { port } = offer();
  const host = await mount();
  await chooseTeam(host);
  port.mockResolvedValueOnce({ ...receipt, source: { ...receipt.source, attempt: 3 } });
  button("Review and send…").click(); await settle();
  expect(host.textContent).toContain("Check Team handoffs");
  expect(button("Open in Tasks")).toBeUndefined();
  port.mockResolvedValueOnce(receipt);
  button("Check handoff").click(); await settle();
  expect(port.mock.calls.map(([r]) => r.op)).toEqual(["lookup", "send", "lookup"]);
  expect(button("Open in Tasks")).toBeTruthy();
});

it.each([
  { name: "preview off", row: assigned, preview: false },
  { name: "started", row: { ...assigned, status: "working" as const }, preview: true },
  { name: "review", row: { ...task, status: "assigned" as const }, preview: true },
])("does not offer team intake for $name", async ({ row, preview }) => {
  const { port } = offer(row, preview);
  const host = await mount();
  host.querySelector<HTMLButtonElement>(".xe-card")!.click(); await settle();
  expect(host.querySelector(".th-action")).toBeNull();
  expect(port).not.toHaveBeenCalled();
});

it("never loads native team handoffs for delegated credentials", async () => {
  const { port } = offer({ ...assigned, memberId: reviewer });
  const host = await mount();
  button("Board access").click(); await settle();
  type(host.querySelector("input[type=password]")!, "1".repeat(64));
  button("Use token").click(); await settle();
  host.querySelector<HTMLButtonElement>(".xe-card")!.click(); await settle();
  expect(button("Start task")).toBeTruthy();
  expect(host.querySelector(".th-action")).toBeNull();
  expect(port).not.toHaveBeenCalled();
});

it.each([
  ["invalidTitle", "This title is too long for a project task."],
  ["stale", "This board changed."],
])("explains a %s lookup refusal and leaves no send control", async (code, message) => {
  const { port } = offer();
  port.mockRejectedValueOnce(code);
  const host = await mount();
  host.querySelector<HTMLButtonElement>(".xe-card")!.click(); await settle();
  expect(host.textContent).toContain(message);
  expect(button("Review and send…")).toBeUndefined();
  expect(port.mock.calls).toEqual([[{ op: "lookup", source }]]);
});

it("rejects a receipt from an old installation with matching task and worker IDs", async () => {
  const { port } = offer();
  port.mockResolvedValueOnce({ ...receipt, source: { ...receipt.source, epoch: "3".repeat(64) } });
  const host = await mount();
  host.querySelector<HTMLButtonElement>(".xe-card")!.click(); await settle();
  expect(host.textContent).toContain("Could not check previous handoffs");
  expect(button("Open in Tasks")).toBeUndefined();
  expect(button("Review and send…")).toBeUndefined();
});

it("distinguishes duplicate team labels and marks a partial list", async () => {
  offer();
  vi.spyOn(teams, "list").mockReturnValue({ teams: [team, { ...team, id: reviewer }], truncated: true, next: null });
  const host = await mount();
  host.querySelector<HTMLButtonElement>(".xe-card")!.click(); await settle();
  host.querySelector<HTMLDetailsElement>(".th-action details")!.open = true;
  expect(host.textContent).toContain("Only teams on the first page are shown.");
  button("Choose a team").click();
  const labels = [...document.querySelectorAll<HTMLElement>("[role=option]")].map(o => o.textContent);
  expect(labels).toEqual(["Choose a team", "View / example-project (00000003)", "View / example-project (00000002)"]);
});

const work = {
  requestId: receipt.requestId, node: 21, generation: 4, revision: 15, state: "reported" as const, worker: "dev-8",
  report: true, archived: false, fingerprint: "b".repeat(64), changed: false,
};
const teamResult = { state: work.state, report: true, checkedAt: Date.UTC(2026, 11, 28, 6, 35) };
const progress = "Check team progress";
const share = "Share team status…";

async function queuedTask() {
  const { port } = offer();
  port.mockResolvedValueOnce(receipt);
  const host = await mount();
  host.querySelector<HTMLButtonElement>(".xe-card")!.click(); await settle();
  expect(port.mock.calls).toEqual([[{ op: "lookup", source }]]);
  return { port, host };
}

it("checks one native attempt on demand and shares only after an exact native review", async () => {
  const { port, host } = await queuedTask();
  port.mockResolvedValueOnce(work);
  const check = button(progress);
  check.click(); check.click(); await settle();
  expect(port.mock.calls[1]).toEqual([{ op: "work", requestId: receipt.requestId }]);
  expect(host.querySelector(".th-progress")!.textContent).toContain("Team attempt 4");
  expect(host.textContent).toContain("dev-8");
  expect(host.textContent).toContain("A verified report is available.");
  expect(host.querySelector(".th-shared")).toBeNull();
  port.mockResolvedValueOnce({ requestId: receipt.requestId, teamResult });
  const confirm = button(share);
  confirm.click(); confirm.click(); await settle();
  expect(port.mock.calls.slice(2)).toEqual([[{ op: "share", requestId: receipt.requestId, source, fingerprint: work.fingerprint }]]);
  expect(host.textContent).toContain("Status shared. The board assignment stays unchanged.");
  expect(host.querySelector(".th-shared time")?.getAttribute("datetime")).toBe(new Date(teamResult.checkedAt).toISOString());
  expect(host.querySelector(".th-shared")?.textContent).toContain("In review");
  expect(host.textContent).not.toContain("dev-8");
  expect(button(share)).toBeUndefined();
  expect(button("Accept")).toBeUndefined();
  button("Dependencies").click(); await settle();
  host.querySelector<HTMLButtonElement>(".xe-card")!.click(); await settle();
  expect(host.querySelector(".th-shared")).toBeTruthy();
  expect(host.textContent).not.toContain(work.fingerprint);
});

it("drops a stale progress check before publishing and never repeats an uncertain share", async () => {
  const { port, host } = await queuedTask();
  for (const patch of [
    { requestId: writer }, { changed: true }, { worker: undefined }, { fingerprint: "" }, { revision: 0 },
    { worker: "bad\nname" }, { generation: -3 }, { report: 1 }, { state: "bogus" },
  ]) {
    port.mockResolvedValueOnce({ ...work, ...patch });
    button(progress).click(); await settle();
    expect(host.textContent).toContain("Could not verify team progress.");
    expect(host.textContent).not.toContain("dev-8");
    expect(button(share)).toBeUndefined();
  }
  port.mockResolvedValueOnce(work).mockRejectedValueOnce("cancelled");
  button(progress).click(); await settle();
  button(share).click(); await settle();
  expect(host.textContent).toContain("Sharing cancelled.");
  expect(host.querySelector(".th-shared")).toBeNull();
  port.mockRejectedValueOnce("stale");
  button(share).click(); await settle();
  expect(host.textContent).toContain("The team or board changed.");
  expect(button(share)).toBeUndefined();
  for (const response of [
    { requestId: writer, teamResult }, { requestId: receipt.requestId, teamResult: { ...teamResult, state: "accepted" } },
    { requestId: receipt.requestId, teamResult: { ...teamResult, report: false } },
  ]) {
    port.mockResolvedValueOnce(work).mockResolvedValueOnce(response);
    button(progress).click(); await settle();
    button(share).click(); await settle();
    expect(host.textContent).toContain("Could not confirm sharing.");
    expect(button(share)).toBeUndefined();
    expect(host.querySelector(".th-shared")).toBeNull();
  }
  expect(port.mock.calls.filter(([r]) => r.op === "share")).toHaveLength(5);
});

it("keeps an unassigned node and a replacement worker distinct from the original", async () => {
  const { port, host } = await queuedTask();
  port.mockResolvedValueOnce({ ...work, worker: undefined, state: "pending", report: false });
  button(progress).click(); await settle();
  expect(host.textContent).toContain("No confirmed worker yet.");
  expect(button(share)).toBeUndefined();
  port.mockResolvedValueOnce(work);
  button(progress).click(); await settle();
  const old = button(share);
  port.mockResolvedValueOnce({ ...work, worker: undefined, changed: true, report: false, generation: 5 });
  button(progress).click(); await settle();
  expect(host.textContent).toContain("The team changed the worker");
  expect(host.textContent).not.toContain(work.worker);
  expect(button(share)).toBeUndefined();
  old.click(); await settle();
  expect(port.mock.calls.map(([r]) => r.op)).toEqual(["lookup", "work", "work", "work"]);
});

it("never opens a native review from a detached card", async () => {
  const { port } = await queuedTask();
  port.mockResolvedValueOnce(work);
  button(progress).click(); await settle();
  const old = button(share);
  button("Close").click();
  old.click(); await settle();
  expect(port.mock.calls.map(([r]) => r.op)).toEqual(["lookup", "work"]);
});

it("allows only read-only checks from handoff history and only for queued tasks", async () => {
  const { port } = offer();
  port.mockResolvedValueOnce({ items: [receipt, { ...receipt, requestId: writer, status: "created" }] })
    .mockResolvedValueOnce({ ...work, archived: true }).mockRejectedValueOnce("unavailable");
  const host = await mount(TeamHandoffs);
  expect(host.querySelectorAll(".th-progress")).toHaveLength(1);
  button(progress).click(); await settle();
  expect(host.textContent).toContain("Archived");
  expect(host.textContent).toContain(work.worker);
  expect(button(share)).toBeUndefined();
  button(progress).click(); await settle();
  expect(host.textContent).not.toContain(work.worker);
  expect(host.textContent).toContain("Could not verify team progress.");
  expect(port.mock.calls.map(([r]) => r.op)).toEqual(["history", "work", "work"]);
});

it("shows only the shared snapshot to the assigned board member", async () => {
  const { port } = offer({ ...assigned, memberId: reviewer, teamResult });
  const host = await mount();
  button("Board access").click(); await settle();
  type(host.querySelector("input[type=password]")!, "1".repeat(64));
  button("Use token").click(); await settle();
  host.querySelector<HTMLButtonElement>(".xe-card")!.click(); await settle();
  expect(host.querySelector(".th-shared")?.textContent).toContain("A verified report is available.");
  expect(button("Start task")).toBeTruthy();
  expect(button(progress)).toBeUndefined();
  expect(button(share)).toBeUndefined();
  expect(port).not.toHaveBeenCalled();
});

it("rejects a shared snapshot outside its audience or with private or unrecognised data", async () => {
  setup();
  const memberPage = { ...page, role: "member" as const, actor: writer };
  for (const row of [
    { ...assigned, memberId: reviewer, teamResult }, { ...assigned, status: "cancelled", teamResult },
    { ...assigned, teamResult: { ...teamResult, checkedAt: 0 } },
    { ...assigned, teamResult: { ...teamResult, worker: work.worker } },
    { ...assigned, teamResult: { ...teamResult, state: "moved" } },
  ]) {
    native.mockResolvedValueOnce({ apiVersion: 1, kind: "zerus-board", action: "plan", api: "board.tasks/1", ...provider, ...memberPage,
      scheduled: false, plan: { ...plan, tasks: [row] }, engine });
    await expect(exchangePlan(provider, memberPage, "1".repeat(64))).rejects.toBe("storage");
  }
});
