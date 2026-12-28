// @vitest-environment happy-dom
import { batch, createRoot, createSignal } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";

const resolve = vi.fn(), notify = vi.fn();
const [page, setPage] = createSignal("sessions");
const [detailTab, setDetailTab] = createSignal("activity");
const [selectedKey, setSelectedKey] = createSignal<string>();
const [project, setProject] = createSignal("example");
const [rows, setRows] = createSignal([{ key: "session", state: "running" }]);

vi.mock("../bridge", () => ({ resolveTaskReference: resolve, followTasks: vi.fn(), readTaskPage: vi.fn() }));
vi.mock("./catalog", () => ({ orderedRows: rows }));
vi.mock("./organization", () => ({ groupOf: project }));
vi.mock("./actions", () => ({ notify }));
vi.mock("./inspector", () => ({ openInspector: vi.fn(), inspectorOpen: () => true, inspectorTab: () => "tasks" }));
vi.mock("./ui", () => ({
  page, setPage, selectedKey, setSelectedKey, detailTab, setDetailTab,
  selected: () => rows().find(row => row.key === selectedKey()),
  subagentOpen: () => undefined, setSubagentOpen: vi.fn(),
}));

const { followTaskLink, selectedTask, setSelectedTask } = await import("./taskNavigation");
const { tasks } = await import("./tasks");

const uuid = "11111111-1111-4111-8111-111111111111";
const id = "T-ab12cd";
let stop: () => void;
function start(ref = id) {
  vi.stubGlobal("location", new URL("http://localhost/?project=example&task=" + ref));
  stop = createRoot(dispose => { followTaskLink(); return dispose; });
}
function loaded(windowed = true) {
  batch(() => {
    tasks.follow("example");
    tasks.apply([{ computer: "", key: "example", kind: "list", payload: {
      project: { id: "example" }, tasks: [{ uuid, id, stage: "todo", title: "First match" }],
      window: windowed ? { window: { stages: { todo: { total: 10, next: "cursor" } } } } : undefined,
    } }]);
  });
}
afterEach(() => {
  stop();
  tasks.follow(undefined);
  setSelectedTask(undefined);
  setSelectedKey(undefined);
  setDetailTab("activity");
  setProject("example");
  setRows([{ key: "session", state: "running" }]);
  vi.unstubAllGlobals();
  vi.clearAllMocks();
});

it.each([true, false])("asks the index even for visible short IDs, with a window of %s", async windowed => {
  resolve.mockRejectedValueOnce(new Error("ambiguous"));
  start();
  loaded(windowed);
  expect(tasks.tasks()[0].id).toBe(id);
  expect(resolve).toHaveBeenCalledExactlyOnceWith("example", id);
  await Promise.resolve();
  expect(selectedTask()).toBeUndefined();
  expect(notify).toHaveBeenCalledOnce();
});

it("resolves a qualified ID once and keeps UUID links local", async () => {
  resolve.mockResolvedValueOnce(uuid);
  start("Example/" + id);
  loaded();
  loaded();
  await Promise.resolve();
  expect(resolve).toHaveBeenCalledExactlyOnceWith("example", "Example/" + id);
  expect(selectedTask()?.uuid).toBe(uuid);
  stop();
  setSelectedTask(undefined);
  start(uuid);
  expect(selectedTask()?.uuid).toBe(uuid);
  expect(resolve).toHaveBeenCalledOnce();
});

it("retires a UUID link if a tab changed while the subscription was loading", () => {
  start(uuid);
  tasks.follow("example");
  setDetailTab("terminal");
  setDetailTab("activity");
  loaded();
  expect(selectedTask()).toBeUndefined();
});

it("ignores an old project after leaving and returning during load", () => {
  start();
  setProject("other");
  setProject("example");
  loaded();
  expect(resolve).not.toHaveBeenCalled();
});

it("ignores stale successes and failures after a project switch or unmount", async () => {
  resolve.mockResolvedValueOnce(uuid).mockRejectedValueOnce(new Error("missing"));
  start();
  loaded();
  tasks.follow("other");
  loaded();
  await Promise.resolve();
  expect(selectedTask()).toBeUndefined();
  stop();
  start();
  stop();
  await Promise.resolve();
  expect(resolve).toHaveBeenCalledTimes(2);
  expect(notify).not.toHaveBeenCalled();
});

it("retires the link on a failed subscription, even if a later read succeeds", () => {
  start();
  tasks.follow("example");
  tasks.apply([{ computer: "", key: "example", kind: "failed", payload: {} }]);
  loaded();
  expect(resolve).not.toHaveBeenCalled();
});

it("leaves the selected tab alone when the catalog arrives late", () => {
  setRows([]);
  start();
  setDetailTab("terminal");
  setRows([{ key: "session", state: "running" }]);
  loaded();
  expect(selectedKey()).toBeUndefined();
  expect(resolve).not.toHaveBeenCalled();
});

it("keeps a different session selected before the linked project arrives", () => {
  setRows([]);
  start();
  setSelectedKey("another");
  setRows([{ key: "session", state: "running" }]);
  loaded();
  expect(selectedKey()).toBe("another");
  expect(resolve).not.toHaveBeenCalled();
});
