import { tr } from "../i18n";
import { notify } from "../store/actions";
import { sendToTeam, writingTask } from "../store/taskBoard";
import { tasks } from "../store/tasks";
import { teamTaskAt } from "../store/teamTaskIntake";
import type { Task } from "../ui/screens/tasks-ui";
import { agentTeamsAvailable, taskDestinations } from "./agentTeamAccess";

// Loaded by the task panel, separate from workspace discovery. The native
// task writer still owns the fresh task check and any routing decision.
export const agentTeamTasks = {
  menu(project: string, task: Task) {
    if (task.stage !== "todo" && task.stage !== "backlog") return [];
    return taskDestinations(project).map(team => ({
      label: tr("Send to team: %1", team.label), icon: "users", disabled: !task.writable || !!writingTask(),
      action() {
        // A menu may outlive its project, listed teams or preview.
        if (tasks.project() !== project || !taskDestinations(project).some(row => row.id === team.id)) {
          notify("error", tr("The chosen team is no longer offered for this project. Nothing was sent."));
          return;
        }
        void sendToTeam(project, task, team.id, team.label);
      },
    }));
  },
  dropAt(element: Element | null, project: string) {
    if (!agentTeamsAvailable()) return;
    const team = teamTaskAt(element, project);
    if (!team || !["running", "paused"].includes(team.status)) return;
    return (task: Task) => void sendToTeam(project, task, team.id, team.name);
  },
};
