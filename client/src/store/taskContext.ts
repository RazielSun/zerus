import { $TRACK, createEffect, createMemo, onCleanup } from "solid-js";
import { unwrap } from "solid-js/store";
import type { Session } from "../ui/sessions/types";
import { machineCards } from "./machines";
import { archiveEvidence } from "./taskArchives";
import { continuity } from "../ui/screens/task-continuity";
import { catalog, taskTargets, orderedRows, computerFresh, computerOffline } from "./catalog";
import { fallbackGroup, groupOf, grouping, groups, INBOX } from "./organization";
import { selected } from "./ui";
import { tasks } from "./tasks";
import { pageHidden } from "./visibility";
import { STAGES, projectTask, type TaskRef, type Stage, type Task } from "../ui/screens/tasks-ui";

export const taskProject = () => {
  const s = selected();
  if (!s || s.state === "archived") return undefined;
  const id = groupOf(s.key);
  return grouping().headers.find((p) => p.id !== INBOX && p.id === id);
};
// The task chooser follows catalog arrival order, independent of list
// ranks. One membership pass covers all projects. Assignments are always
// replaced or deleted as a whole. Preserve the archive/default fallback
// for unassigned keys and keep the live proxies for task consumers.
const targetsByProject = createMemo(() => {
  taskTargets.archiveRevision();
  Reflect.get(groups, $TRACK);
  const assigned = unwrap(groups), targets = new Map<string, Session[]>();
  for (const row of orderedRows()) {
    const { key, state } = unwrap(row);
    if (state === "archived") continue;
    const id = assigned[key]?.group ?? fallbackGroup(key);
    const list = targets.get(id);
    if (list) list.push(row);
    else targets.set(id, [row]);
  }
  return targets;
});

const taskProjectId = createMemo(() => taskProject()?.id);
export const projectSessions = createMemo(() => {
  const id = taskProjectId();
  return id === undefined ? [] : targetsByProject().get(id) ?? [];
});
export const findTaskSession = createMemo(() => {
  const id = taskProjectId();
  return (ref: TaskRef) => id === undefined ? undefined
    : taskTargets.find(ref, key => groupOf(key) === id ? catalog.rows[key] : undefined);
});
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
  const view = tasks.session;
  if (!view.active() || tasks.project() !== taskProject()?.id) return undefined;
  const find = findTaskSession();
  const queue = new Map(tasks.tasks().filter((t) => t.stage === "todo").map((t) => [t.uuid, t.queue]));
  return Object.fromEntries(STAGES.map((s) => [s, view.rows(s).map((t) => withExecutor({ ...t, queue: queue.get(t.uuid) ?? 0 }, find))])) as Record<Stage, Task[]>;
});
export function followProjectTasks() {
  createEffect(() => tasks.follow(!pageHidden() && taskProject()?.accessible ? taskProject()!.id : undefined));
  onCleanup(() => tasks.follow(undefined));
}
