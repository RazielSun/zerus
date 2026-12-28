import { tasks } from "../store/tasks";
import { teams } from "../store/teams";
import type { Batch } from "../types";
import { AGENT_TEAMS_ID, featureSupported, TASKS_ID } from "./registry";

// Native events can arrive before the first workspace mounts. The linked
// adapters consume only their own rows. Recheck a dependent queue after
// both projections are current, even with no visible board.
const followTasks = featureSupported(TASKS_ID);
const followTeams = featureSupported(AGENT_TEAMS_ID);

export function receiveWorkspaceStreams(rows: Pick<Batch, "tasks" | "teams">) {
  const changed = followTasks ? rows.tasks : undefined;
  if (changed?.length) tasks.apply(changed);
  if (!followTeams) return;
  if (rows.teams?.length) teams.apply(rows.teams);
  if (changed?.length) void teams.tasksChanged().catch(() => {});
}
