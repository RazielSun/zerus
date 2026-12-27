import { For, Show, batch, createEffect, createMemo, createSignal, on, onCleanup } from "solid-js";
import { boardBinding } from "../../extensions/boardWorkspace";
import {
  boardHistory, boardProviders, changeBoard, readBoard, watchBoard,
  type BoardBinding, type BoardChange, type BoardEvent, type BoardHistory, type BoardPage, type BoardProvider, type BoardTask,
} from "../../extensions/boards";
import { tr, trNoop } from "../../i18n";
import { selected, setPage } from "../../store/ui";
import { pageHidden } from "../../store/visibility";
import { Dropdown } from "../lib/Dropdown";
import { TextArea, TextInput } from "../lib/TextField";
import { Icon } from "../lib/icons";
import "../styles/extension-board.css";

const lanes = ["todo", "working", "review", "accepted"] as const;
const statuses = {
  todo: trNoop("To do"), working: trNoop("In progress"), review: trNoop("In review"), accepted: trNoop("Accepted"),
};
const events = {
  create: trNoop("Created"), start: trNoop("Started"), submit: trNoop("Report submitted"),
  return: trNoop("Returned for rework"), accept: trNoop("Accepted"), reassign: trNoop("Reassigned"),
} satisfies Record<BoardEvent["action"], string>;

type Context = { provider: BoardProvider; binding?: BoardBinding };
const sameProvider = (a: BoardProvider, b?: BoardProvider) => a.id === b?.id && a.digest === b.digest && a.packageRevision === b.packageRevision;
const sameContext = (a?: Context, b?: Context) => a === b || !!a && !!b && sameProvider(a.provider, b.provider)
  && a.binding?.machine === b.binding?.machine && a.binding?.conversation === b.binding?.conversation;
// The page and tab share a preference, never a cached board or a draft.
const [preferred, prefer] = createSignal<BoardProvider>();

export const BoardScreen = () => <BoardHost scope="page" />;
export const BoardTab = () => <BoardHost scope="tab" />;

function BoardHost(props: { scope: "page" | "tab" }) {
  const sources = createMemo(() => boardProviders(props.scope));
  const context = createMemo<Context | undefined>(() => {
    const providers = sources();
    const provider = providers.find(p => sameProvider(p, preferred())) ?? providers[0];
    if (!provider) return;
    if (props.scope === "page") return { provider };
    const binding = boardBinding(selected());
    if (binding) return { provider, binding };
  }, undefined, { equals: sameContext });
  return <Show keyed when={context()}>{target =>
    <section class="xb" aria-label={tr("Task boards")}>
      <header class="xb-head">
        <h2><Icon name="layers" size={18} />{tr("Task boards")}</h2>
        <Show when={sources().length > 1} fallback={<bdi class="ell" dir="ltr">{target.provider.id}</bdi>}>
          <Dropdown class="field" aria-label={tr("Extensions")} value={target.provider.id}
            options={sources().map(p => ({ value: p.id, label: p.id }))}
            onChange={id => prefer(sources().find(p => p.id === id))} />
        </Show>
        <Show when={target.binding && boardProviders("page").some(p => sameProvider(p, target.provider))}>
          <button type="button" class="btn ghost" onClick={() => {
            if (context() !== target || !boardProviders("page").some(p => sameProvider(p, target.provider))) return;
            prefer(target.provider); setPage("boards");
          }}>{tr("Open full board")}<Icon name="arrow-up-right" size={13} /></button>
        </Show>
      </header>
      <BoardView {...target} />
    </section>
  }</Show>;
}

const occupied = trNoop("Another operation is in progress. Refresh the board in a moment.");
const stale = trNoop("This board changed. Refresh before continuing.");
const unreadable = trNoop("Could not load this board.");
const unknown = trNoop("Could not confirm the change. Refresh the board before trying again.");
const invalid = trNoop("Check the title, assignee and notes.");

// A view lives for one package digest and one exact conversation (or none).
// Never update a draft or retry a mutation in response to a background read.
function BoardView(props: Context) {
  const { provider, binding } = props;
  const [page, showPage] = createSignal<BoardPage>();
  const [busy, setBusy] = createSignal(false);
  const [blocked, block] = createSignal<string>();
  const [error, fail] = createSignal<string>();
  const [editor, edit] = createSignal<string>();
  const [history, showHistory] = createSignal<BoardHistory>();
  const [lastEvent, setLastEvent] = createSignal<BoardEvent>();
  const [olderTasks, setOlderTasks] = createSignal(false);
  const [olderHistory, setOlderHistory] = createSignal(false);
  const current = createMemo(() => page()?.tasks.find(t => t.task === editor()));
  let disposed = false, watching = false;
  onCleanup(() => { disposed = true; });

  const problem = (reason: unknown) => block(reason === "busy" ? occupied : reason === "stale" || reason === "conflict" ? stale : unreadable);
  async function load(cursor?: number, minimum?: number) {
    if (disposed || busy()) return;
    setBusy(true);
    try {
      const next = await readBoard(provider, binding, cursor);
      if (disposed) return;
      if (next.revision < (minimum ?? page()?.revision ?? 0) || cursor != null && page()?.revision !== next.revision) {
        block(stale);
        return;
      }
      batch(() => {
        const keepEditor = cursor == null && !olderTasks() && page()?.revision === next.revision;
        showPage(next);
        setOlderTasks(cursor != null);
        block(undefined);
        fail(undefined);
        // Keep the new-task draft. A task action needs a new inspection
        // after changing pages or refreshing a superseded revision.
        if (editor() && !keepEditor) close();
      });
    } catch (reason) { if (!disposed) problem(reason); }
    finally { setBusy(false); }
  }

  createEffect(on(pageHidden, hidden => {
    if (hidden) return;
    if (!page()) void load();
    const timer = setInterval(async () => {
      const viewed = page();
      if (!viewed || watching || busy() || blocked()) return;
      watching = true;
      try {
        const changed = await watchBoard(provider, binding, viewed.revision);
        if (!disposed && !busy() && viewed === page() && changed) block(stale);
      } catch (reason) {
        // Contention during a background read is transient. Leave the
        // current view intact and let the next scheduled read check again.
        if (reason !== "busy" && !disposed && !busy() && viewed === page()) problem(reason);
      } finally { watching = false; }
    }, 4000);
    onCleanup(() => clearInterval(timer));
  }));

  async function inspect(task: string, cursor?: number) {
    if (disposed || busy() || blocked() || !page()?.tasks.some(row => row.task === task)) return;
    setBusy(true);
    try {
      const result = await boardHistory(provider, task, binding, cursor);
      if (disposed) return;
      if (result.revision !== page()?.revision) { block(stale); return; }
      batch(() => {
        fail(undefined);
        showHistory(result);
        if (cursor == null) setLastEvent(result.events[0]);
        setOlderHistory(cursor != null);
        edit(task);
      });
    } catch (reason) { if (!disposed) problem(reason); }
    finally { setBusy(false); }
  }

  async function send(change: BoardChange) {
    const viewed = page();
    if (disposed || !viewed || blocked() || busy() || pageHidden()) return;
    if (change.action === "create" ? editor() !== "" : change.task !== current()?.task) return;
    setBusy(true);
    fail(undefined);
    let revision: number;
    try {
      revision = await changeBoard(provider, viewed.revision, change, binding);
    } catch (reason) {
      if (!disposed) {
        if (reason === "invalid") fail(invalid);
        else block(reason === "busy" ? occupied : reason === "stale" || reason === "conflict" ? stale : unknown);
      }
      return;
    } finally { setBusy(false); }
    if (!disposed) {
      edit(undefined);
      await load(undefined, revision);
    }
  }

  const close = () => { edit(undefined); showHistory(undefined); setLastEvent(undefined); fail(undefined); };
  const visible = () => editor() !== undefined;
  const locked = () => !!blocked() || busy();
  return <>
    <div class="xb-tools">
      <div class="xb-note">{binding ? tr("Tasks created here are linked to this session.")
        : tr("Tasks stay on this computer. Assigning a name does not notify anyone or start an agent.")}</div>
      <button type="button" class="btn ghost" disabled={busy()} onClick={() => void load()}>
        <Icon name="refresh-cw" size={14} />{tr("Refresh")}
      </button>
      <button type="button" class="btn primary" disabled={!page() || locked() || editor() === ""}
        onClick={() => { close(); edit(""); }}><Icon name="plus" size={14} />{tr("New task")}</button>
    </div>
    <Show when={blocked()}>{message => <div class="xb-error" role="alert">{tr(message())}</div>}</Show>
    <Show when={page()} fallback={<Show when={busy()}><p role="status">{tr("Loading…")}</p></Show>}>{snapshot =>
      <div class="xb-body" classList={{ inspecting: visible() }} aria-busy={busy()}>
        <div class="xb-list">
          <Show when={snapshot().tasks.length} fallback={
            <div class="xb-empty"><Icon name="layers" size={26} />{binding ? tr("No tasks linked to this session.") : tr("No tasks yet")}</div>
          }>
            <div class="xb-grid">
              <For each={lanes}>{lane => {
                const tasks = createMemo(() => snapshot().tasks.filter(row => row.status === lane));
                return <section class="xb-lane" data-lane={lane}>
                  <h3>{tr(statuses[lane])}<span>{tasks().length}</span></h3>
                  <For each={tasks()}>{row =>
                    <button class="xb-card" type="button" aria-pressed={editor() === row.task}
                      disabled={locked()} onClick={() => void inspect(row.task)}>
                      <strong dir="auto">{row.title}</strong>
                      <span class="xb-line"><bdi class="ell">{row.assignee}</bdi>
                        <Show when={row.binding}><span title={tr("Linked session")}><Icon name="link" size={13} /></span></Show>
                      </span>
                    </button>
                  }</For>
                </section>;
              }}</For>
            </div>
          </Show>
          <Show when={olderTasks()}>
            <button type="button" class="btn ghost" disabled={locked()} onClick={() => void load()}>{tr("Latest")}</button>
          </Show>
          <Show when={snapshot().next != null}>
            <button type="button" class="btn ghost" disabled={locked()} onClick={() => void load(snapshot().next)}>{tr("Older")}</button>
          </Show>
        </div>
        <Show when={visible()}>
          <aside class="xb-editor">
            <div class="xb-editor-head">
              <h3>{current() ? tr("Task details") : tr("New task")}</h3>
              <button type="button" class="btn ghost" disabled={busy()} onClick={close}>{tr("Close")}</button>
            </div>
            <Show when={error()}>{message => <p role="alert" class="xb-error">{tr(message())}</p>}</Show>
            <Show when={current()} fallback={<NewTask linked={!!binding} locked={locked()} send={send} />}>{item =>
              <>
                <Show keyed when={item().task}>{_task =>
                  <TaskActions row={item()} latest={lastEvent()} locked={locked()} send={send} />
                }</Show>
                <Show when={history()}>{rows =>
                  <section class="xb-history">
                    <h3>{tr("Task history")}</h3>
                    <ol>
                      <For each={rows().events}>{event =>
                        <li>
                          <div class="xb-line"><strong>{tr(events[event.action])}</strong>
                            <Show when={event.attempt > 0}><span>{tr("Attempt %1", event.attempt)}</span></Show>
                          </div>
                          <bdi>{event.assignee}</bdi>
                          <Show when={event.note && event.revision !== lastEvent()?.revision}><p dir="auto">{event.note}</p></Show>
                        </li>
                      }</For>
                    </ol>
                    <Show when={olderHistory()}>
                      <button type="button" class="btn ghost" disabled={locked()}
                        onClick={() => void inspect(item().task)}>{tr("Latest")}</button>
                    </Show>
                    <Show when={rows().next != null}>
                      <button type="button" class="btn ghost" disabled={locked()}
                        onClick={() => void inspect(item().task, rows().next)}>{tr("Older")}</button>
                    </Show>
                  </section>
                }</Show>
              </>
            }</Show>
          </aside>
        </Show>
      </div>
    }</Show>
  </>;
}

type Editor = { locked: boolean; send(change: BoardChange): Promise<void> };
const valid = (value: string, limit: number) => value.trim().length > 0 && [...value.trim()].length <= limit;

function NewTask(props: Editor & { linked: boolean }) {
  const [title, setTitle] = createSignal("");
  const [assignee, setAssignee] = createSignal("");
  const ready = () => !props.locked && valid(title(), 160) && valid(assignee(), 60);
  return <form class="xb-form" onSubmit={event => {
    event.preventDefault();
    if (ready()) void props.send({ action: "create", task: crypto.randomUUID(), title: title().trim(), assignee: assignee().trim() });
  }}>
    <label>{tr("Task title")}<TextInput class="field" required maxLength={320} value={title()} onInput={e => setTitle(e.currentTarget.value)} /></label>
    <label>{tr("Assignee")}<TextInput class="field" required maxLength={120} value={assignee()} onInput={e => setAssignee(e.currentTarget.value)} /></label>
    <Show when={props.linked}><p>{tr("Tasks stay on this computer. Assigning a name does not notify anyone or start an agent.")}</p></Show>
    <button class="btn primary" type="submit" disabled={!ready()}>{tr("Create task")}</button>
  </form>;
}

function TaskActions(props: Editor & { row: BoardTask; latest?: BoardEvent }) {
  const { task, title, status, assignee, binding } = props.row;
  const [note, setNote] = createSignal("");
  const [assigning, choose] = createSignal(false);
  const [name, rename] = createSignal("");
  return <div class="xb-form">
    <strong dir="auto">{title}</strong>
    <div class="xb-line"><span>{tr(statuses[status])}</span><bdi>{assignee}</bdi></div>
    <Show when={props.latest?.note}>
      <div class="xb-report">
        <b>{tr(events[props.latest!.action])}</b>
        <p dir="auto">{props.latest!.note}</p>
      </div>
    </Show>
    <Show when={binding}>{target =>
      <details class="xb-binding">
        <summary><Icon name="link" size={13} />{tr("Linked session")}</summary>
        <dl>
          <dt>{tr("Computer")}</dt><dd><code dir="ltr">{target().machine}</code></dd>
          <dt>{tr("Conversation")}</dt><dd><code dir="ltr">{target().conversation}</code></dd>
        </dl>
      </details>
    }</Show>
    <Show when={status !== "accepted"}>
      <Show when={assigning()} fallback={<>
        <Show when={status === "todo"}>
          <button type="button" class="btn primary" disabled={props.locked} onClick={() => void props.send({ action: "start", task })}>{tr("Start task")}</button>
        </Show>
        <Show when={status === "working" || status === "review"}>
          <label>{status === "working" ? tr("Report") : tr("What needs to change?")}
            <TextArea rows={3} class="field" maxLength={1000} value={note()} onInput={e => setNote(e.currentTarget.value)} />
          </label>
          <button type="button" class="btn" classList={{ primary: status === "working" }} disabled={props.locked || !valid(note(), 500)}
            onClick={() => void props.send({ action: status === "working" ? "submit" : "return", task, note: note().trim() })}>
            {status === "working" ? tr("Submit report") : tr("Return for rework")}
          </button>
        </Show>
        <Show when={status === "review"}>
          <button type="button" class="btn primary" disabled={props.locked || !!note().trim()} onClick={() => void props.send({ action: "accept", task })}>{tr("Accept")}</button>
        </Show>
        <button type="button" class="btn ghost" disabled={props.locked} onClick={() => choose(true)}>{tr("Reassign")}</button>
      </>}>
        <label>{tr("Assignee")}<TextInput class="field" maxLength={120} value={name()} onInput={e => rename(e.currentTarget.value)} /></label>
        <p>{tr("Reassigning moves this task back to To do.")}</p>
        <button type="button" class="btn primary" disabled={props.locked || !valid(name(), 60) || name().trim() === assignee}
          onClick={() => void props.send({ action: "reassign", task, assignee: name().trim() })}>{tr("Reassign")}</button>
        <button type="button" class="btn ghost" onClick={() => choose(false)}>{tr("Cancel")}</button>
      </Show>
    </Show>
  </div>;
}
