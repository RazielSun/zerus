// @vitest-environment happy-dom
import { createComponent, createSignal } from "solid-js";
import { render } from "solid-js/web";
import { afterEach, expect, it, vi } from "vitest";
import studio from "../../../crates/extension-contract/examples/studio.json";
import { BoardScreen, BoardTab } from "../ui/screens/ExtensionBoard";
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
