import { createSignal, createEffect, createRoot, onCleanup } from "solid-js";
import { orderedRows } from "./catalog";
import { groupOf } from "./organization";
import { detailTab, page, selected, selectedKey, setPage, setSelectedKey, setDetailTab, setSubagentOpen, subagentOpen } from "./ui";
import { tasks } from "./tasks";
import { inspectorOpen, inspectorTab, openInspector } from "./inspector";
import { notify } from "./actions";
import { resolveTaskReference } from "../bridge";
import { openLinkedReference, SHORT_REFERENCE } from "./taskLinks";

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

export const [taskDescriptionRequest, setTaskDescriptionRequest] = createSignal<{ project: string; uuid: string }>();
export function requestTaskDescription(project: string, uuid: string) { openTask(project, uuid); setTaskDescriptionRequest({ project, uuid }); }
export const [taskRenameRequest, setTaskRenameRequest] = createSignal<{ project: string; uuid: string }>();
export function requestTaskRename(project: string, uuid: string) { openTask(project, uuid); setTaskRenameRequest({ project, uuid }); }
export const [selectedTask, setSelectedTask] = createSignal<{ project: string; uuid: string }>();
/** Task entry points share the session workspace; there is no separate Tasks page. */
export function openTasks(project?: string, sessionKey?: string, task?: string) {
  const current = selected();
  const target = sessionKey ? orderedRows().find((s) => s.key === sessionKey && (!project || groupOf(s.key) === project))
    : project && (!current || groupOf(current.key) !== project) ? orderedRows().find((s) => s.state !== "archived" && groupOf(s.key) === project) : current;
  if (target) { setSelectedKey(target.key); setSubagentOpen(undefined); }
  else if (project) setSelectedKey(undefined);
  setPage("sessions"); openInspector("tasks");
  if (task && project) { setSelectedTask({ project, uuid: task }); setDetailTab("taskview"); }
}
export function openTask(project: string, uuid: string) { setSelectedTask({ project, uuid }); setDetailTab("taskview"); openInspector("tasks"); }

/**
 * The selected session and tabs can be pinned before the initial project
 * subscription arrives. Activity clicks also pin that subscription.
 */
function linkNavigation() {
  const view = () => [selectedTask(), selectedKey(), page(), inspectorOpen(), inspectorTab(), detailTab(), subagentOpen()];
  const before = view();
  return () => view().every((value, at) => value === before[at]);
}

export function linkBoard(): () => boolean {
  const sameView = linkNavigation(), project = tasks.project();
  return () => sameView() && tasks.project() === project;
}

export function followTaskLink() {
  const params = new URLSearchParams(location.search);
  const ref = params.get("task") ?? "";
  const requested = params.get("project");
  if (!params.has("task") && params.get("page") !== "tasks") return;
  const stop = createRoot(dispose => {
    const startPage = page(), startTab = detailTab(), startSession = selectedKey();
    let target: { project: string; sameView: () => boolean; subscription?: string };
    let active = true, resolving = false;
    onCleanup(() => { active = false; });
    createEffect(() => {
      if (!target) {
        if (page() !== startPage || detailTab() !== startTab || (requested && selectedKey() !== startSession)) return dispose();
        const project = requested ?? (selected() ? groupOf(selected()!.key) : undefined);
        const row = project ? orderedRows().find(s => s.state !== "archived" && groupOf(s.key) === project) : selected();
        if (!row) return;
        openTasks(project, row.key);
        if (!project || !ref || !(UUID.test(ref) || SHORT_REFERENCE.test(ref))) return dispose();
        target = { project, sameView: linkNavigation(), subscription: tasks.project() };
      }

      // Follow the initial transition to this project only. Retire the link on
      // any navigation, even if the person later returns to the same board.
      const { project, sameView } = target;
      const owner = selected();
      if (!sameView() || !owner || owner.state === "archived" || groupOf(owner.key) !== project) return dispose();
      if (tasks.project() !== project) {
        if (tasks.project() !== target.subscription) dispose();
        return;
      }
      target.subscription = project;
      if (tasks.error()) return dispose();
      if (!tasks.loaded() || resolving) return;

      if (UUID.test(ref)) {
        const uuid = ref.toLowerCase();
        if (tasks.windowed() || tasks.tasks().some(task => task.uuid === uuid)) openTask(project, uuid);
        return dispose();
      }
      // A loaded row cannot prove that a short ID is unique across pages.
      resolving = true;
      void openLinkedReference(project, ref, {
        resolve: resolveTaskReference, open: openTask, notify, unchanged: () => active && sameView(),
      }).finally(dispose);
    });
    return dispose;
  });
  onCleanup(stop);
}
