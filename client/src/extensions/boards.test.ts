// @vitest-environment happy-dom
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { changeBoard, readBoard, watchBoard, type BoardBinding } from "./boards";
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
