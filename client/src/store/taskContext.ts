import { createEffect, createMemo, onCleanup } from "solid-js";
import { machineCards } from "./machines";
import { archiveEvidence } from "./taskArchives";
import { continuity } from "../ui/screens/task-continuity";
import { orderedRows, computerFresh, computerOffline } from "./catalog";
import { groupOf, grouping, INBOX } from "./organization";
import { selected } from "./ui";
import { tasks } from "./tasks";
import { pageHidden } from "./visibility";
import { STAGES, projectTask, taskSessions, type Stage, type Task } from "../ui/screens/tasks-ui";

export const taskProject = () => {
  const s = selected();
  if (!s || s.state === "archived") return undefined;
  const id = groupOf(s.key);
  return grouping().headers.find((p) => p.id !== INBOX && p.id === id);
};
// Changing selection inside the same project keeps its task targets.
// Resolve the selected header once, outside the catalog scan.
const taskProjectId = createMemo(() => taskProject()?.id);
export const projectSessions = createMemo(() => {
  const id = taskProjectId();
  return id === undefined ? [] : orderedRows().filter((s) => s.state !== "archived" && groupOf(s.key) === id);
});
export const findTaskSession = createMemo(() => taskSessions(projectSessions()));
export function withExecutor(task: Task, find = findTaskSession()) {
  const t = projectTask(task, find);
  if (t.stage !== "active") return t;
  const host = t.executor.host;
  const verified = host !== null && computerFresh(host) && machineCards[host]?.machine_id === t.executor.machine;
  const state = continuity(t, find(t.executor), verified, host !== null && computerOffline(host));
  const archive = state === "archive-check" ? archiveEvidence(t) : undefined;
  return { ...t, continuity: archive && archive !== "unknown" ? "archived" as const : state };
}
export const projectTasks = createMemo(() => tasks.project() === taskProject()?.id ? tasks.tasks().map((t) => withExecutor(t)) : []);
/**
 * The session filter or search, as hgs pages it: each stage's rows,
 * projected; undefined when the board filters its loaded rows instead. A To
 * do row keeps its place in the whole list when the window holds it, and has
 * none otherwise.
 */
export const sessionTaskRows = createMemo(() => {
  const view = tasks.session, find = findTaskSession();
  if (!view.active() || tasks.project() !== taskProject()?.id) return undefined;
  const queue = new Map(tasks.tasks().filter((t) => t.stage === "todo").map((t) => [t.uuid, t.queue]));
  return Object.fromEntries(STAGES.map((s) => [s, view.rows(s).map((t) => withExecutor({ ...t, queue: queue.get(t.uuid) ?? 0 }, find))])) as Record<Stage, Task[]>;
});
export function followProjectTasks() {
  createEffect(() => tasks.follow(!pageHidden() && taskProject()?.accessible ? taskProject()!.id : undefined));
  onCleanup(() => tasks.follow(undefined));
}
