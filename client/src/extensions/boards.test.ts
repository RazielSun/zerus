// @vitest-environment happy-dom
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import workflowBoard from "../../../crates/extension-contract/examples/workflow.json";
import { boardHistory, boardMembers, boardRights, changeBoard, changeBoardAccess, readBoard, validStages, watchBoard, type BoardBinding } from "./boards";
import { packages, type InstalledPackage } from "./packages";

const native = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", async original => ({
  ...await original<typeof import("@tauri-apps/api/core")>(),
  invoke: native,
}));

const pin = { id: "ember.board", digest: "a".repeat(64), packageRevision: 7 };
const binding: BoardBinding = {
  machine: "10000000-1111-4444-aaaa-000000000001",
  conversation: "20000000-1111-4444-aaaa-000000000001",
};
const item: InstalledPackage = {
  enabled: true, source: "local", previous: null, digest: pin.digest,
  manifest: {
    id: pin.id, schema: 1, version: "1.0.0",
    requires: { extensions: 1, features: ["workspace.page/1", "session.tab/1", "board.tasks/1", "board.assigned/1"] },
    permissions: ["board.tasks.render/1", "board.assigned.render/1"],
    contributes: [
      { id: "page", query: "board.tasks/1", slot: "workspace.page/1", scope: "selection" },
      { id: "tab", query: "board.assigned/1", slot: "session.tab/1", scope: "selection" },
    ],
  },
};
const envelope = (text: string) => ({ ...JSON.parse(text), kind: "zerus-board", apiVersion: 1, revision: 3 });

beforeEach(() => {
  vi.spyOn(packages, "snapshot").mockReturnValue({ revision: 7, packages: [item] });
  native.mockReset();
});
afterEach(() => { vi.restoreAllMocks(); });

it("pins the package and selection before and after a desktop read", async () => {
  await expect(readBoard({ ...pin, digest: "b".repeat(64) })).rejects.toBe("stale");
  expect(native).not.toHaveBeenCalled();
  native.mockImplementationOnce(async (name, { text }) => {
    expect(name).toBe("extension_board");
    expect(JSON.parse(text)).toEqual({ ...pin, binding, action: "list", api: "board.assigned/1" });
    vi.mocked(packages.snapshot).mockReturnValue({ revision: 8, packages: [] });
    return { ...envelope(text), tasks: [] };
  });
  await expect(readBoard(pin, binding)).rejects.toBe("stale");
});

it("refuses a different conversation or a false watch acknowledgement", async () => {
  native.mockImplementation(async (_, { text }) => ({
    ...envelope(text), changed: false,
    tasks: [{ task: "a", title: "Test", assignee: "A", attempt: 0, status: "todo",
      binding: { ...binding, conversation: binding.machine } }],
  }));
  await expect(readBoard(pin, binding)).rejects.toBe("storage");
  await expect(watchBoard(pin, binding, 2)).rejects.toBe("storage");
});

it("requires a matching committed receipt and never resends", async () => {
  const change = { action: "submit", task: "ticket", note: "First report" } as const;
  native.mockImplementation(async (_, { text }) => {
    const reply = envelope(text);
    return { ...reply, receipt: { ...reply, attempt: 1, assignee: "A" } };
  });
  await expect(changeBoard(pin, 2, change, binding)).resolves.toBe(3);
  native.mockImplementationOnce(async (_, { text }) => {
    const reply = envelope(text);
    return { ...reply, receipt: { ...reply, attempt: 1, assignee: "A", task: "other" } };
  });
  await expect(changeBoard(pin, 2, change, binding)).rejects.toBe("storage");
  expect(native).toHaveBeenCalledTimes(2);
  const ids = native.mock.calls.map(([, arg]) => JSON.parse(arg.text).requestId);
  expect(ids[0]).toBeTruthy();
  expect(ids[1]).not.toEqual(ids[0]);
});

const member = binding.machine;
const token = "b".repeat(64);
const access = { protected: true, epoch: "e".repeat(64), actor: member, role: "member" as const };
const task = { task: "one", stage: 1, stages: ["Plan", "Build"], title: "Test", assignee: "A", memberId: member, status: "todo" as const, attempt: 0 };

it("checks role, actor, epoch, stage and link identity before rendering a board", async () => {
  const page = { ...access, revision: 3, tasks: [task] };
  const link = { task: binding.conversation, machine: member, project: "project" };
  native.mockImplementation(async (_, { text }) => {
    const { token: secret, ...reply } = envelope(text);
    expect(secret).toBe(token);
    return { ...reply, ...page, tasks: [{ ...task, link }] };
  });
  const result = await readBoard(pin, undefined, undefined, token);
  expect(result.tasks[0].link).toEqual(link);
  expect(JSON.stringify(result)).not.toContain(token);
  for (const edit of [
    { role: "owner" }, { actor: "owner" }, { epoch: "other" }, { protected: false },
    ...[{ stage: 3 }, { memberId: "other" }, { stages: ["Plan", "Plan"] }, { link: { ...link, machine: "" } }]
      .map(change => ({ tasks: [{ ...task, ...change }] })),
  ]) {
    native.mockImplementationOnce(async (_, { text }) => ({ ...envelope(text), ...page, ...edit }));
    await expect(readBoard(pin, undefined, undefined, token)).rejects.toBe("storage");
  }
  expect(validStages(["one"])).toBe(true);
  expect(validStages(["Plan", "plan"])).toBe(false);
  expect(validStages(["one", "two "])).toBe(false);
  expect(validStages(Array.from({ length: 13 }, (_, i) => String(i)))).toBe(false);
  expect(validStages(["🚀".repeat(61)])).toBe(false);
});

it("pins new task rules to the installed package in both views while allowing older task snapshots", async () => {
  const workflow = workflowBoard.contributes[0].workflow!;
  const old = { ...workflow, maxRounds: 3 };
  const work = { ...task, stages: ["implement", "verify"], binding, workflow: old, round: 3, escalated: false };
  const manifest = { ...workflowBoard, id: pin.id } as InstalledPackage["manifest"];
  vi.mocked(packages.snapshot).mockReturnValue({ revision: 7, packages: [{ ...item, manifest }] });
  const reply = (patch: object) => native.mockImplementationOnce(async (_, { text }) =>
    ({ ...envelope(text), ...access, workflow, tasks: [work, { ...task, binding, task: "legacy" }], ...patch }));
  for (const target of [undefined, binding]) {
    reply({});
    const page = await readBoard(pin, target, undefined, token);
    expect(page.workflow).toEqual(workflow);
    expect(page.tasks[0].workflow).toEqual(old);
    expect(page.tasks[1].workflow).toBeUndefined();
    for (const patch of [
      { workflow: undefined }, { workflow: old }, { workflow: { ...workflow, stages: workflow.stages.slice(0, 1) } },
      ...[{ stages: ["verify", "implement"] }, { round: 0 }, { round: 4 }, { workflow: undefined },
        { round: undefined }, { escalated: undefined }, { escalated: true }, { escalated: true, round: 2, status: "review" },
        { status: "accepted", stage: 1 }]
        .map(fields => ({ tasks: [{ ...work, ...fields }] })),
    ]) {
      reply(patch);
      await expect(readBoard(pin, target, undefined, token)).rejects.toBe("storage");
    }
  }
});

it("rejects incomplete or out-of-range routing details in history", async () => {
  const event = { ...task, action: "return", revision: 3, stageName: "Plan", round: 1, nextRound: 2, nextStage: 1, escalated: false };
  for (const patch of [{ round: 0 }, { nextRound: 9 }, { nextStage: 13 }, { escalated: undefined }]) {
    native.mockImplementationOnce(async (_, { text }) => ({ ...envelope(text), events: [{ ...event, ...patch }] }));
    await expect(boardHistory(pin, task.task)).rejects.toBe("storage");
  }
});

it("reserves working actions for the exact member, separates lead authority and excludes self-review", () => {
  const page = { ...access, revision: 3, tasks: [task] };
  const lead = { ...page, role: "lead" as const };
  expect(boardRights(page, task)).toEqual({ lead: false, work: true, review: false });
  expect(boardRights(page, { ...task, memberId: binding.conversation }).work).toBe(false);
  expect(boardRights(page, { ...task, memberId: undefined }).work).toBe(false);
  expect(boardRights(lead, task).work).toBe(false);
  expect(boardRights(lead, { ...task, memberId: undefined, submittedBy: member }))
    .toEqual({ lead: true, work: true, review: false });
  expect(boardRights(lead, { ...task, submittedBy: binding.conversation }).review).toBe(true);
});

it("accepts only the requested management receipt and never replays token issuance", async () => {
  const credential = { memberId: member, role: "lead", token };
  const replyTo = (text: string) => {
    const reply = envelope(text);
    const receipt = { revision: reply.revision, requestId: reply.requestId, action: reply.action, actor: "local", memberId: member, role: "lead" };
    return { ...reply, credential, receipt, actor: receipt.actor };
  };
  native.mockImplementationOnce(async (_, { text }) => replyTo(text));
  expect(await changeBoardAccess(pin, 2, { action: "protect" })).toEqual(credential);
  native.mockImplementationOnce(async (_, { text }) => ({ ...replyTo(text), credential: { ...credential, memberId: binding.conversation } }));
  await expect(changeBoardAccess(pin, 2, { action: "grant", role: "lead" })).rejects.toBe("storage");
  expect(native).toHaveBeenCalledTimes(2);
  native.mockImplementationOnce(async (_, { text }) => ({ ...envelope(text), members: [credential] }));
  expect(await boardMembers(pin, 3)).toEqual([{ memberId: member, role: "lead" }]);
  native.mockImplementationOnce(async (_, { text }) => ({ ...envelope(text), members: [credential, credential] }));
  await expect(boardMembers(pin, 3)).rejects.toBe("storage");
  native.mockImplementationOnce(async (_, { text }) => ({ ...envelope(text), events: [{ ...task, revision: 3, action: "link", stageName: "Plan", actor: member }] }));
  expect((await boardHistory(pin, task.task)).events[0]).toMatchObject({ stageName: "Plan", actor: member });
});
