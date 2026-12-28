// @vitest-environment happy-dom
import { createRoot } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import { INSPECTOR_TABS } from "../store/inspector";
import { tasks } from "../store/tasks";
import { teams } from "../store/teams";
import { setExtensionsPaused } from "./diagnostics";
import { inspectorRoutes, TASKS_ID } from "./registry";
import { taskWorkspace } from "./taskWorkspace";
import { workspaceDialogs, workspaces } from "./workspace";
import { workspaceRoutes } from "./workspaceRoutes";
import { receiveWorkspaceStreams } from "./workspaceStreams";
import { mountSessionWorkspaces, workspaceInspectorTabs, workspaceTabs } from "./workspaceTabs";

afterEach(() => {
  setExtensionsPaused(false);
  vi.restoreAllMocks();
});

it("keeps the Tasks panes, dialog host and subscription together through diagnostics", () => {
  setExtensionsPaused(true);
  expect(workspaces.filter(item => item.id === TASKS_ID)).toEqual([taskWorkspace]);
  expect(workspaceDialogs).toContain(taskWorkspace.dialog);
  expect(workspaceTabs.map(item => item.id)).toEqual(Object.keys(workspaceRoutes));
  expect(workspaceTabs[0]).toBe(taskWorkspace.tabs[0]);
  expect(workspaceInspectorTabs.map(tab => tab.id)).toEqual(inspectorRoutes);
  expect(workspaceInspectorTabs).toContain(taskWorkspace.inspector);
  expect(INSPECTOR_TABS).toEqual(["plan", "details", "worktrees", "tasks"]);
  const follow = vi.spyOn(tasks, "follow").mockImplementation(() => {});
  const dispose = createRoot(stop => { mountSessionWorkspaces(); return stop; });
  expect(follow).toHaveBeenCalledOnce();
  dispose();
  expect(follow).toHaveBeenCalledTimes(2);
  expect(follow).toHaveBeenLastCalledWith(undefined);
});

it("refreshes the dependent queue only after both projections have consumed their own changes", () => {
  const task = { computer: "", key: "project", kind: "ended", payload: {} };
  const team = { ...task, key: "team" };
  const projected = vi.spyOn(tasks, "apply").mockImplementation(() => {});
  const updated = vi.spyOn(teams, "apply").mockImplementation(() => {});
  const refresh = vi.spyOn(teams, "tasksChanged").mockResolvedValue();
  receiveWorkspaceStreams({ tasks: [], teams: [] });
  expect(refresh).not.toHaveBeenCalled();
  receiveWorkspaceStreams({ tasks: [task], teams: [team] });
  expect(projected).toHaveBeenCalledExactlyOnceWith([task]);
  expect(updated).toHaveBeenCalledExactlyOnceWith([team]);
  expect(refresh).toHaveBeenCalledOnce();
  expect(projected).toHaveBeenCalledBefore(refresh);
  expect(updated).toHaveBeenCalledBefore(refresh);
});
