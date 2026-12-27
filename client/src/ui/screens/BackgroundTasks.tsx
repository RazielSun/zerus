import { indexOpen as open, setIndexOpen as setOpen, visibleJobs, working } from "../../store/searchIndex";
import { progressLabel, SearchIndexTask } from "./SearchIndexTask";
import { Index, Show, createMemo, onCleanup, onMount } from "solid-js";
import { Portal } from "solid-js/web";
import { backgroundTasks, type BackgroundTask } from "../../store/backgroundTasks";
import { cleanup, openCleanup } from "../../store/terminationCleanup";
import { Icon } from "../lib/icons";
import { tr } from "../../i18n";

/** Completed index details stay accessible while the matching search is open. */
export function BackgroundTasksChip() {
  const tasks = createMemo(() => backgroundTasks(cleanup()));
  return <Show when={tasks().length || visibleJobs().length}><Chip tasks={tasks} /></Show>;
}

function Chip(props: { tasks: () => BackgroundTask[] }) {
  const active = createMemo(() => visibleJobs().filter(working));
  const count = () => props.tasks().length + active().length;
  const summary = () => active()[0] ?? visibleJobs().find((job) => job.status?.progress.state === "paused") ?? visibleJobs()[0];
  onCleanup(() => setOpen(false));
  let button!: HTMLButtonElement;
  const close = (focus: boolean) => { setOpen(false); if (focus) button.focus(); };
  return <>
    <button ref={button} type="button" class="chip-accent bg-tasks-chip" aria-haspopup="dialog" aria-expanded={open()} onClick={() => setOpen(!open())}>
      <Show when={count()} fallback={<Icon name="search" size={12}/>}>
        <Icon name="loader-circle" size={11} class="su-spin" />{tr("Background tasks %1", count())}
      </Show>
      <Show when={summary()}>{(job) => <span class="ell search-index-chip">{tr("Search index")} / {progressLabel(job())}</span>}</Show>
    </button>
    <Show when={open()}><TaskList tasks={props.tasks} anchor={button} close={close} /></Show>
  </>;
}

/** Anchored above the chip, independent of the current Sessions selection. */
function TaskList(props: { tasks: () => BackgroundTask[]; anchor: HTMLElement; close: (focus: boolean) => void }) {
  let el!: HTMLDivElement;
  onMount(() => {
    const anchor = props.anchor.getBoundingClientRect();
    el.style.left = `${Math.max(8, Math.min(anchor.left, innerWidth - el.offsetWidth - 8))}px`;
    el.style.bottom = `${innerHeight - anchor.top + 4}px`;
    (el.querySelector<HTMLElement>("button") ?? el).focus({ preventScroll: true });
    const outside = (e: PointerEvent) => { if (!el.contains(e.target as Node) && !props.anchor.contains(e.target as Node)) props.close(false); };
    const escape = (e: KeyboardEvent) => { if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); props.close(true); } };
    addEventListener("pointerdown", outside);
    addEventListener("keydown", escape, true);
    onCleanup(() => { removeEventListener("pointerdown", outside); removeEventListener("keydown", escape, true); });
  });
  return <Portal><div ref={el} class="menu bg-tasks" tabindex="-1" role="dialog" aria-label={tr("Background tasks")} data-shortcut-context="none">
    {/* Position-based slots keep the buttons and focus across store updates. */}
    <Index each={props.tasks()}>{(task) => <div class="bg-task">
      <span class="ell" title={task().path}>{task().name}</span>
      <span class="muted">{task().state}</span>
      <button type="button" class="btn small ghost" onClick={() => { const { id } = task(); props.close(true); openCleanup(id); }}>{tr("Review…")}</button>
    </div>}</Index>
    <Index each={visibleJobs()}>{(job) => <SearchIndexTask job={job()} />}</Index>
  </div></Portal>;
}
