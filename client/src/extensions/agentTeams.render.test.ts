// @vitest-environment happy-dom
import { createRoot, createSignal } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import { teams } from "../store/teams";
import { tasks } from "../store/tasks";
import { handlerFor } from "../store/shortcuts";
import * as actions from "../store/actions";
import * as board from "../store/taskBoard";
import { teamView } from "../ui/teams/fixtures";
import { taskItem } from "../ui/screens/tasks-ui";
import fixture from "../ui/screens/fixtures/teams-screen.json";
import { agentTeams } from "./agentTeams";
import { agentTeamMembership } from "./agentTeamAccess";
import { agentTeamTasks } from "./agentTeamTasks";
import { workspacePages, workspaceRail, workspaceSettings, workspaceTabs, workspaceWidths, workspaces } from "./workspace";

afterEach(() => vi.restoreAllMocks());

it("skips the session list when Teams is off or has no roster", () => {
  const rows = vi.fn(() => []);
  const active = vi.spyOn(teams, "available").mockReturnValue(false);
  const listed = vi.spyOn(teams, "listed").mockReturnValue([]);
  expect(agentTeamMembership(rows, () => undefined).size).toBe(0);
  expect(listed).not.toHaveBeenCalled();
  active.mockReturnValue(true);
  expect(agentTeamMembership(rows, () => undefined).size).toBe(0);
  expect(rows).not.toHaveBeenCalled();
});

it("admits a single Teams workspace, keeps its settings discoverable and follows the service's gate", () => {
  const [available, setAvailable] = createSignal(false);
  vi.spyOn(teams, "available").mockImplementation(available);
  const probe = vi.spyOn(teams, "probe").mockResolvedValue();
  const visibility = vi.spyOn(teams, "hidden").mockResolvedValue();
  const open = vi.spyOn(teams, "openNewTeam").mockResolvedValue();
  expect(workspaces.filter(item => item.id === "workspace.agent-teams")).toEqual([agentTeams]);
  expect(workspacePages.map(item => item.id)).toEqual(expect.arrayContaining(["team", "teams", "team-catalog", "waiting"]));
  expect(workspaceTabs.some(item => item.id === "team")).toBe(true);
  expect(workspaceSettings.find(item => item.id === "teams")?.label).toBe("Agent Teams");
  const rail = () => workspaceRail.filter(item => item.visible()).map(item => item.id);
  const width = workspaceWidths.find(item => item.page === "teams")!;
  expect(rail()).not.toContain("teams");
  expect(width.visible()).toBe(false);
  expect(probe).not.toHaveBeenCalled();
  const dispose = createRoot(stop => { agentTeams.mount(); return stop; });
  try {
    expect(probe).toHaveBeenCalledOnce();
    handlerFor("team.new", null)?.();
    expect(open).not.toHaveBeenCalled();
    setAvailable(true);
    expect(rail()).toEqual(expect.arrayContaining(["teams", "waiting"]));
    expect(width.visible()).toBe(true);
    handlerFor("team.new", null)?.();
    expect(open).toHaveBeenCalledOnce();
    setAvailable(false);
    expect(rail()).not.toContain("waiting");
    handlerFor("team.new", null)?.();
    expect(open).toHaveBeenCalledOnce();
  } finally { dispose(); }
  expect(handlerFor("team.new", null)).toBeUndefined();
  visibility.mockClear();
  document.dispatchEvent(new Event("visibilitychange"));
  expect(visibility).not.toHaveBeenCalled();
});

it("rechecks a captured task destination before handing the card to the native writer", () => {
  const { project, id } = fixture.running.teams[0];
  const task = taskItem({ uuid: "demo", stage: "todo", writable: true });
  const active = vi.spyOn(teams, "available").mockReturnValue(true);
  const list = vi.spyOn(teams, "list").mockReturnValue(fixture.running);
  vi.spyOn(tasks, "project").mockReturnValue(project);
  const send = vi.spyOn(board, "sendToTeam").mockResolvedValue({ sent: true });
  const notice = vi.spyOn(actions, "notify").mockReturnValue(0);
  const entry = agentTeamTasks.menu(project, task)[0];
  expect(entry.disabled).toBe(false);
  active.mockReturnValue(false);
  expect(agentTeamTasks.menu(project, task)).toEqual([]);
  entry.action();
  active.mockReturnValue(true);
  list.mockReturnValue({ ...fixture.running, teams: [] });
  entry.action();
  expect(send).not.toHaveBeenCalled();
  expect(notice).toHaveBeenCalledTimes(2);
  list.mockReturnValue(fixture.running);
  entry.action();
  expect(send).toHaveBeenCalledWith(project, task, id, expect.any(String));
});

it("checks a captured drop against the current team and project before sending", () => {
  const { project, id } = teamView.bar;
  const task = taskItem({ uuid: "demo", stage: "todo", writable: true });
  const canvas = document.createElement("div");
  canvas.dataset.teamTaskDrop = id;
  const active = vi.spyOn(teams, "available").mockReturnValue(true);
  const team = vi.spyOn(teams, "team").mockReturnValue(teamView);
  const current = vi.spyOn(tasks, "project").mockReturnValue(project);
  const send = vi.spyOn(board, "sendToTeam").mockResolvedValue({ sent: true });
  const drop = agentTeamTasks.dropAt(canvas, project)!;
  active.mockReturnValue(false);
  drop(task);
  active.mockReturnValue(true);
  current.mockReturnValue("another-project");
  drop(task);
  current.mockReturnValue(project);
  team.mockReturnValue({ ...teamView, bar: { ...teamView.bar, status: "stopped" } });
  drop(task);
  team.mockReturnValue(teamView);
  canvas.dataset.teamTaskDrop = "another-team";
  drop(task);
  expect(send).not.toHaveBeenCalled();
  canvas.dataset.teamTaskDrop = id;
  drop(task);
  expect(send).toHaveBeenCalledExactlyOnceWith(project, task, id, teamView.bar.name);
});
