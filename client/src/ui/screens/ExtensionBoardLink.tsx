import { For, Show, batch, createMemo, createResource, createSignal } from "solid-js";
import { readTaskPage } from "../../bridge";
import { boardUuid, type BoardLink } from "../../extensions/boards";
import { tr } from "../../i18n";
import { machineCards } from "../../store/machines";
import { taskProject } from "../../store/taskContext";
import { openTasks } from "../../store/taskNavigation";
import { selected } from "../../store/ui";
import { Dropdown } from "../lib/Dropdown";
import { TextInput } from "../lib/TextField";
import { decodeTaskRows, object, stageLabel, STAGES, text, type Stage } from "./tasks-ui";

const LIMIT = 20;
function target() {
  const project = taskProject(), machine = machineCards[""]?.machine_id;
  // Native project Tasks is served by this desktop's hgs, even when the
  // selected session is on another computer.
  if (!project?.accessible || !project.id || !boardUuid(machine)) return;
  return { machine, project: project.id, name: project.name };
}
export function localTaskTarget(link: BoardLink) {
  const current = target();
  return current?.project === link.project && current.machine === link.machine ? current : undefined;
}

function Picker(props: { locked: boolean; choose(link: BoardLink, title: string): void }) {
  const [stage, setStage] = createSignal<Stage>("todo");
  const [search, setSearch] = createSignal("");
  const [page, setPage] = createSignal<{ query: string; cursor: string | null }>({ query: "", cursor: null });
  const request = createMemo(() => {
    const current = target();
    if (current) return { ...current, stage: stage(), ...page() };
  });
  const [result] = createResource(request, async pinned => {
    try {
      const data = object(await readTaskPage(pinned.project, pinned.stage, LIMIT, pinned.cursor, undefined, pinned.query));
      if (!Array.isArray(data.tasks) || data.tasks.length > LIMIT) return;
      const rows = decodeTaskRows(data.tasks, pinned.stage).filter(task => boardUuid(task.uuid));
      const next = text(object(data.page).next);
      return { pinned, rows, next };
    } catch { return; }
  });
  return <section class="xb-picker">
    <strong>{request()?.name}</strong>
    <Dropdown class="field" aria-label={tr("Task stages")} value={stage()}
      options={STAGES.map(s => ({ value: s, label: stageLabel(s) }))}
      onChange={value => batch(() => {
        setStage(value as Stage);
        setPage({ query: search().trim(), cursor: null });
      })} />
    <div class="xb-search">
      <TextInput class="field" maxLength={100} aria-label={tr("Search tasks")} value={search()}
        onInput={event => setSearch(event.currentTarget.value)}
        onKeyDown={event => {
          if (event.key === "Enter" && !event.isComposing) {
            event.preventDefault();
            setPage({ query: search().trim(), cursor: null });
          }
        }} />
      <button type="button" class="btn" disabled={result.loading}
        onClick={() => setPage({ query: search().trim(), cursor: null })}>{tr("Search")}</button>
    </div>
    <Show when={!result.loading} fallback={<span>{tr("Loading…")}</span>}>
      <Show keyed when={result()} fallback={<span>{tr("Could not load tasks")}</span>}>{items =>
        <>
          <For each={items.rows} fallback={<span>{tr("No tasks")}</span>}>{row =>
            <button type="button" class="xb-pick" disabled={props.locked}
              onClick={() => {
                if (request() !== items.pinned || result.loading || result() !== items || props.locked) return;
                const { machine, project } = items.pinned;
                props.choose({ machine, project, task: row.uuid }, row.title);
              }}>
              <span dir="auto">{row.title}</span><code dir="ltr">{row.ref || row.id || row.uuid}</code>
            </button>
          }</For>
          <Show when={items.next}>
            <button type="button" class="btn ghost" onClick={() => setPage({ query: items.pinned.query, cursor: items.next })}>{tr("Next")}</button>
          </Show>
        </>
      }</Show>
    </Show>
  </section>;
}

export function BoardTaskLink(props: {
  link?: BoardLink; locked: boolean; editable: boolean; choose(link?: BoardLink): void;
}) {
  const [picking, setPicking] = createSignal(false);
  // Keep the draft's display title local. The board records only the reference.
  const [picked, setPicked] = createSignal<{ link: BoardLink; title: string }>();
  return <Show when={props.link} fallback={
    <Show when={props.editable}>
      <button type="button" class="btn ghost" disabled={props.locked} onClick={() => setPicking(!picking())}>
        {picking() ? tr("Cancel") : tr("Link a Zerus task")}
      </button>
      <Show when={picking()}>
        <Show when={target()} fallback={<p>{tr("Open a project session to see tasks")}</p>}>
          <Picker locked={props.locked} choose={(link, title) => {
            setPicked({ link, title }); setPicking(false); props.choose(link);
          }} />
        </Show>
      </Show>
    </Show>
  }>{targetLink =>
    <div class="xb-native">
      <div class="xb-line"><b>{tr("Linked Zerus task")}</b>
        <Show when={props.editable}>
          <button type="button" class="btn ghost" disabled={props.locked} onClick={() => props.choose()}>{tr("Unlink")}</button>
        </Show>
      </div>
      <Show when={picked()?.link === targetLink()}><bdi>{picked()?.title}</bdi></Show>
      <code dir="ltr">{targetLink().project} / {targetLink().task}</code>
      <Show when={localTaskTarget(targetLink())} fallback={<p>{tr("Select a session in the linked project on this computer.")}</p>}>
        <button type="button" class="btn" disabled={props.locked} onClick={() => {
          const link = targetLink(), session = selected();
          if (!props.locked && session && localTaskTarget(link)) openTasks(link.project, session.key, link.task);
        }}>{tr("Open in Tasks")}</button>
      </Show>
    </div>
  }</Show>;
}
