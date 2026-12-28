import { For, Match, Show, Switch, createMemo, createResource, createSignal, onCleanup, type JSX, type Signal } from "solid-js";
import { boardMembers, boardRights, type BoardPage, type BoardProvider } from "../../extensions/boards";
import { exchangePlan, planLayers, type EngineCommand, type EngineSnapshot, type PlanTask } from "../../extensions/boardEngine";
import type { BoardEngine, EngineView, StageRole } from "../../extensions/packages";
import { tr } from "../../i18n";
import { pageHidden } from "../../store/visibility";
import { Dropdown } from "../lib/Dropdown";
import { Icon } from "../lib/icons";
import { TextArea, TextInput } from "../lib/TextField";
import { agentTeamsAvailable } from "../../extensions/agentTeamAccess";
import type { TeamResult } from "../../extensions/teamHandoff";
import { SharedTeamResult, TeamHandoff } from "./TeamHandoff";
import { assignmentOrder } from "./BoardWorkflowPreview";
import "../styles/engine-workspace.css";

const icons = { designer: "list-todo", graph: "git-branch", inbox: "inbox", member: "users" };
const roleName = (role: StageRole) => role === "developer" ? tr("Developer") : tr("Reviewer");
const short = (id: string) => id.slice(0, 8);
const done = (task: PlanTask) => task.status === "accepted" || task.status === "cancelled";
const attention = (task: PlanTask) => ["review", "escalated", "vacant"].includes(task.status);

function state(status: PlanTask["status"]) {
  switch (status) {
    case "ready": return tr("Ready to assign");
    case "blocked": return tr("Waiting on dependencies");
    case "vacant": return tr("Needs a member");
    case "assigned": return tr("Assigned");
    case "working": return tr("In progress");
    case "review": return tr("In review");
    case "accepted": return tr("Accepted");
    case "cancelled": return tr("Cancelled");
    case "escalated": return tr("Needs a lead");
  }
}

// The package selects and orders these surfaces. It never supplies UI code,
// operation names, credentials or command arguments through its view titles.
export function WorkspaceViews(props: {
  engine: BoardEngine; view?: EngineView; locked: boolean; choose(view: EngineView | "board"): void;
}) {
  return <div class="xe-views" role="group" aria-label={tr("Team workspace")} onKeyDown={e => {
    if (props.locked || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
    const buttons = [...e.currentTarget.querySelectorAll("button")];
    const pos = buttons.findIndex(button => button === e.target);
    if (pos < 0) return;
    const n = buttons.length;
    const next = e.key === "ArrowRight" ? (pos + 1) % n : e.key === "ArrowLeft" ? (pos + n - 1) % n
      : e.key === "Home" ? 0 : e.key === "End" ? n - 1 : -1;
    if (next >= 0) {
      e.preventDefault();
      buttons[next].focus();
      buttons[next].click();
    }
  }}>
    <For each={props.engine.views}>{view =>
      <button type="button" aria-pressed={props.view?.id === view.id} disabled={props.locked}
        onClick={() => props.choose(view)}><Icon name={icons[view.kind]} size={15} /><bdi>{view.title}</bdi></button>
    }</For>
    <button type="button" disabled={props.locked} aria-pressed={!props.view} onClick={() => props.choose("board")}>
      <Icon name="layers" size={15} />{tr("Task board")}
    </button>
  </div>;
}

type WorkspaceProps = {
  provider: BoardProvider; view: EngineView; page: BoardPage; engine: BoardEngine; locked: boolean; token?: string;
  access(): void; problem(error: unknown): void; send(page: BoardPage, input: EngineCommand): Promise<void>;
};

export function EngineWorkspace(props: WorkspaceProps) {
  // Avoid reading unprotected or session-bound state. A revision change
  // discards all pending task selections, even if an ID stays the same.
  let disposed = false;
  onCleanup(() => { disposed = true; });
  const [snapshot] = createResource(() => props.page.protected && props.page, async page => {
    try {
      const current = await exchangePlan(props.provider, page, props.token);
      if (disposed || props.page !== page) return;
      const roster = boardRights(page).lead ? await boardMembers(props.provider, page.revision, props.token) : [];
      // Sharing a status leaves the plan revision intact. Keep this view's
      // confirmed snapshots across tab changes, until the next board read.
      const results = new Map(current.plan.tasks.map(row => [row, createSignal(row.teamResult)]));
      return { ...current, results, active: roster.filter(m => m.role === "member").map(m => m.memberId) };
    } catch (reason) {
      if (!disposed && page === props.page) props.problem(reason);
    }
  });
  return <div class="xb-list xe">
    <Show when={props.page.protected} fallback={
      <section class="xe-welcome">
        <Icon name="users" size={30} />
        <h3>{tr("Set up your team")}</h3>
        <p>{tr("Protect the board, then issue member tokens for development and independent review.")}</p>
        <button type="button" class="btn primary" disabled={props.locked} onClick={props.access}>{tr("Set up access")}</button>
      </section>
    }>
      <Show keyed when={snapshot()?.revision === props.page.revision && snapshot()}
        fallback={<Show when={snapshot.loading}><p role="status">{tr("Loading…")}</p></Show>}>{data =>
          <Show keyed when={props.view}>{view => <WorkspaceBody {...props} data={data} view={view} />}</Show>
      }</Show>
    </Show>
  </div>;
}

type WorkspaceData = EngineSnapshot & { active: string[]; results: Map<PlanTask, Signal<TeamResult | undefined>> };
type Workspace = WorkspaceProps & { data: WorkspaceData };
type Editor = Workspace & { run(cmd: EngineCommand): void };
type Selection = { kind: "new" | "staff" } | { kind: "task"; task: PlanTask };

function WorkspaceBody(props: Workspace) {
  const page = props.page;
  const { plan, scheduled, active } = props.data;
  const { tasks, members } = plan;
  const lead = boardRights(page).lead;
  const kind = props.view.kind;
  const [error, fail] = createSignal<string>();
  const [selection, select] = createSignal<Selection>();
  const [member, filter] = createSignal("");
  const [confirm, ask] = createSignal(false);
  const [archiving, archive] = createSignal(false);
  let disposed = false;
  onCleanup(() => { disposed = true; });
  async function run(cmd: EngineCommand) {
    if (disposed || props.locked || pageHidden()) return;
    fail(undefined);
    try { await props.send(page, cmd); }
    catch (e) {
      if (!disposed) fail(e === "limit" ? tr("This plan has reached its limit.")
        : e === "conflict" ? tr("This action no longer fits the plan. Refresh and check the dependencies and roles.")
        : tr("Check the task details and try again."));
    }
  }
  let trigger: HTMLElement | undefined;
  const open = (item?: Selection) => {
    if (item && !selection()) trigger = document.activeElement as HTMLElement | undefined;
    fail(undefined); ask(false); archive(false); select(item);
    if (!item) queueMicrotask(() => { if (!disposed && trigger?.isConnected) trigger.focus(); });
  };
  const pick = (task: PlanTask) => open({ kind: "task", task });
  const selected = () => {
    const item = selection();
    return item?.kind === "task" ? item.task : undefined;
  };
  const viewTasks = createMemo(() => {
    if (kind === "inbox") return tasks.filter(attention);
    if (kind === "member") return tasks.filter(task => task.memberId && (lead ? !member() || task.memberId === member() : task.memberId === page.actor));
    return tasks;
  });
  const card = (task: PlanTask) =>
    <button type="button" class="xe-card" disabled={props.locked} aria-pressed={selected()?.id === task.id} onClick={() => pick(task)}>
      <span class="xe-state" data-state={task.status}>{state(task.status)}</span>
      <strong dir="auto">{task.title}</strong>
      <span class="xe-taskinfo">
        <bdi>{task.workflow.stages[task.stage - 1].id}</bdi>
        <span>{roleName(task.role)}</span>
        <Show when={task.memberId}>{id => <code title={id()}>{short(id())}</code>}</Show>
      </span>
      <Show when={kind === "graph" && task.dependsOn.length}>
        <span class="xe-deps"><Icon name="git-branch" size={12} />
          <For each={task.dependsOn}>{id => <bdi>{tasks.find(t => t.id === id)?.title}</bdi>}</For>
        </span>
      </Show>
    </button>;
  const add = () => <button type="button" class="btn primary" disabled={props.locked || tasks.length >= 32}
    onClick={() => open({ kind: "new" })}><Icon name="plus" size={13} />{tr("Add plan task")}</button>;
  const staff = () => <button type="button" class="btn" disabled={props.locked}
    onClick={() => open({ kind: "staff" })}><Icon name="users" size={14} />{tr("Team roles")}</button>;
  return <section class="xe-layout" classList={{ "with-editor": !!selection() }}>
    <div class="xe-main">
      <div class="xe-toolbar">
        <div>
          <h3><bdi>{props.view.title}</bdi></h3>
          <p>{tr("%1 of %2 accepted", tasks.filter(t => t.status === "accepted").length, tasks.length)}</p>
        </div>
        <Show when={lead && kind === "designer"}>{staff()}{add()}</Show>
        <Show when={lead && kind === "member"}>
          <Dropdown class="field" aria-label={tr("Member")} value={member()} onChange={next => { filter(next); open(); }}
            options={[{ value: "", label: tr("All members") }, ...members.map(m => ({ value: m.memberId, label: m.memberId }))]} />
        </Show>
      </div>
      <Show when={lead && kind === "designer"}>
        <div class="xe-schedule">
          <div>
            <strong>{scheduled ? tr("Automatic assignment on") : tr("Manual assignment")}</strong>
            <p>{assignmentOrder(props.engine.strategy)}</p>
          </div>
          <button type="button" class="btn" disabled={props.locked} onClick={() => {
            if (scheduled) void run({ op: "schedule", enabled: false });
            else ask(!confirm());
          }}>{scheduled ? tr("Pause assignment") : tr("Automate…")}</button>
          <button type="button" class="btn" disabled={props.locked || !tasks.some(t => t.status === "ready" || t.status === "vacant")}
            onClick={() => void run({ op: "tick" })}>{tr("Assign ready tasks")}</button>
          <Show when={confirm()}>
            <div class="xe-optin">
              <p>{tr("Zerus will assign ready tasks in the background. Package changes pause automatic assignment.")}</p>
              <button type="button" class="btn primary" disabled={props.locked} onClick={() => void run({ op: "schedule", enabled: true })}>
                {tr("Enable automatic assignment")}</button>
              <button type="button" class="btn ghost" onClick={() => ask(false)}>{tr("Cancel")}</button>
            </div>
          </Show>
        </div>
        <Show when={!members.length}>
          <div class="xb-alert">{active.length ? tr("Choose a developer and a separate reviewer in Team roles.")
            : tr("Issue member tokens in Board access, then choose their roles.")}</div>
        </Show>
      </Show>
      <Show when={!selection() && error()}><p role="alert" class="xb-error">{error()}</p></Show>
      <Show when={viewTasks().length} fallback={
        <p class="xe-empty">{kind === "inbox" ? tr("No hand-offs need attention.")
          : kind === "member" ? tr("No assignments here yet.") : tr("No tasks yet")}</p>
      }>
        <Show when={kind === "graph"} fallback={<div class="xe-cards"><For each={viewTasks()}>{card}</For></div>}>
          <For each={planLayers(tasks)}>{(layer, i) =>
            <section class="xe-layer">
              <h3>{tr("Level %1", i() + 1)}</h3>
              <div class="xe-cards"><For each={layer}>{card}</For></div>
            </section>
          }</For>
        </Show>
      </Show>
      <Show when={lead && kind === "designer" && tasks.length > 0 && tasks.every(done)}>
        <div class="xe-toolbar">
          <Show when={archiving()} fallback={<button type="button" class="btn" disabled={props.locked}
            onClick={() => archive(true)}>{tr("Archive plan")}</button>}>
            <p>{tr("Clear finished tasks from this plan? The team and history stay. Task IDs cannot be reused.")}</p>
            <button type="button" class="btn solid-danger" disabled={props.locked}
              onClick={() => void run({ op: "archive" })}>{tr("Confirm archive")}</button>
            <button type="button" class="btn ghost" onClick={() => archive(false)}>{tr("Cancel")}</button>
          </Show>
        </div>
      </Show>
    </div>
    <Show keyed when={selection()}>{panel =>
      <aside class="xe-side xb-form" tabindex="-1" ref={el => queueMicrotask(() => { if (el.isConnected) el.focus(); })}
        onKeyDown={e => {
          if (e.key === "Escape" && !e.defaultPrevented && !props.locked) {
            e.stopPropagation();
            open();
          }
        }}>
        <div class="xb-editor-head">
          <h3>{panel.kind === "new" ? tr("Add plan task") : panel.kind === "staff" ? tr("Team roles") : tr("Task details")}</h3>
          <button type="button" class="btn ghost" disabled={props.locked} onClick={() => open()}>{tr("Close")}</button>
        </div>
        <Show when={error()}><p role="alert" class="xb-error">{error()}</p></Show>
        <Switch>
          <Match when={panel.kind === "new"}><Dependencies {...props} run={run} /></Match>
          <Match when={panel.kind === "staff"}><TeamRoles {...props} run={run} /></Match>
          <Match when={selected()}>{row =>
            <TaskDetail {...props} run={run} row={row()} pick={pick} staff={staff} />
          }</Match>
        </Switch>
      </aside>
    }</Show>
  </section>;
}

function TeamRoles(props: Editor) {
  const { active, plan } = props.data;
  const [chosen, choose] = createSignal(active[0]);
  const [confirmed, confirm] = createSignal(false);
  return <Show keyed when={chosen()} fallback={<>
    <p>{tr("Issue member tokens in Board access, then choose their roles.")}</p>
    <button class="btn" type="button" disabled={props.locked} onClick={props.access}>{tr("Board access")}</button>
  </>}>{id => {
    const member = plan.members.find(m => m.memberId === id);
    const [roles, setRoles] = createSignal<StageRole[]>(member?.roles ?? []);
    const changed = () => roles().length !== (member?.roles.length ?? 0) || roles().some(role => !member?.roles.includes(role));
    const affected = () => plan.tasks.some(t => t.memberId === id && !roles().includes(t.role));
    return <>
      <Dropdown class="field" aria-label={tr("Member ID")} value={id}
        options={active.map(value => ({ value, label: value }))} onChange={next => { confirm(false); choose(next); }} />
      <code class="xe-id">{id}</code>
      <p>{tr("A reviewer cannot have developed the task in any round.")}</p>
      <For each={["developer", "reviewer"] as const}>{role =>
        <label class="xb-confirm">
          <input type="checkbox" checked={roles().includes(role)} onChange={e => {
            confirm(false);
            setRoles(e.currentTarget.checked ? [...roles(), role] : roles().filter(r => r !== role));
          }} />
          {roleName(role)}
        </label>
      }</For>
      <Show when={affected()}>
        <label class="xb-confirm xb-alert">
          <input type="checkbox" checked={confirmed()} onChange={e => confirm(e.currentTarget.checked)} />
          {tr("Release this member’s assignments for the removed role, including pending reports.")}
        </label>
      </Show>
      <button class="btn primary" type="button" disabled={props.locked || !changed() || affected() && !confirmed()}
        onClick={() => props.run({ op: "staff", memberId: id, roles: roles() })}>{tr("Save roles")}</button>
    </>;
  }}</Show>;
}

function Dependencies(props: Editor & { row?: PlanTask }) {
  const [title, setTitle] = createSignal("");
  const [chosen, update] = createSignal(props.row?.dependsOn ?? []);
  const tasks = props.data.plan.tasks;
  const blocked = new Set(props.row ? [props.row.id] : []);
  // Omit every descendant, including transitive ones. Removing an existing
  // cancelled prerequisite must remain possible.
  if (props.row) for (const layer of planLayers(tasks)) {
    for (const task of layer) if (task.dependsOn.some(id => blocked.has(id))) blocked.add(task.id);
  }
  const eligible = tasks.filter(task => !blocked.has(task.id) &&
    (task.status !== "cancelled" || props.row?.dependsOn.includes(task.id)));
  const ready = () => !props.locked && (props.row
    ? chosen().length !== props.row.dependsOn.length || chosen().some(id => !props.row?.dependsOn.includes(id))
    : !!title().trim() && [...title().trim()].length <= 160);
  return <form class="xb-form" onSubmit={event => {
    event.preventDefault();
    if (ready()) props.run(props.row
      ? { op: "edit", task: props.row.id, dependsOn: chosen() }
      : { op: "create", task: crypto.randomUUID(), title: title().trim(), dependsOn: chosen() });
  }}>
    <Show when={!props.row}>
      <label>{tr("Task title")}<TextInput class="field" required maxLength={320} value={title()}
        onInput={e => setTitle(e.currentTarget.value)} /></label>
    </Show>
    <Show when={eligible.length}>
      <fieldset class="xe-checks">
        <legend>{tr("Wait for these tasks")} ({chosen().length}/8)</legend>
        <For each={eligible}>{task =>
          <label class="xb-confirm">
            <input type="checkbox" checked={chosen().includes(task.id)}
              disabled={!chosen().includes(task.id) && (chosen().length >= 8 || task.status === "cancelled")}
              onChange={e => update(e.currentTarget.checked ? [...chosen(), task.id] : chosen().filter(id => id !== task.id))} />
            <bdi>{task.title}</bdi>
            <Show when={done(task)}><span>{state(task.status)}</span></Show>
          </label>
        }</For>
      </fieldset>
    </Show>
    <button class="btn primary" type="submit" disabled={!ready()}>{props.row ? tr("Save dependencies") : tr("Create task")}</button>
  </form>;
}

function TaskDetail(props: Editor & { row: PlanTask; pick(task: PlanTask): void; staff(): JSX.Element }) {
  const { row, page, data } = props;
  const { id: task, stage, attempt, status, role, workflow, memberId } = row;
  const [teamResult, setTeamResult] = data.results.get(row)!;
  const lead = boardRights(page).lead;
  const mine = !lead && memberId === page.actor;
  const canDecide = status === "review" && lead && memberId && data.active.includes(memberId);
  const last = row.round === workflow.maxRounds;
  const [note, input] = createSignal("");
  const [cancel, confirm] = createSignal(false);
  const [edit, toggle] = createSignal(false);
  const busy = new Set(data.plan.tasks.filter(t => t.status === "working" || t.status === "assigned").map(t => t.memberId));
  const eligible = data.plan.members.filter(m => data.active.includes(m.memberId) && !busy.has(m.memberId) &&
    m.roles.includes(role) && (role === "reviewer" ? !row.implementers.includes(m.memberId)
      : row.implementers.length < 32 || row.implementers.includes(m.memberId)));
  const [worker, assign] = createSignal("");
  return <>
    <strong dir="auto">{row.title}</strong>
    <div class="xe-taskinfo">
      <span class="xe-state" data-state={status}>{state(status)}</span>
      <span>{tr("Round %1 of %2", row.round, workflow.maxRounds)}</span>
      <Show when={attempt}><span>{tr("Attempt %1", attempt)}</span></Show>
    </div>
    <ol class="xb-track">
      <For each={workflow.stages}>{(step, index) =>
        <li aria-current={index() + 1 === stage && !done(row) ? "step" : undefined}>
          <span>{index() + 1}</span><bdi>{step.id}</bdi><span>{roleName(row.roles[index()])}</span>
        </li>
      }</For>
    </ol>
    <Show when={memberId}><code class="xe-id" dir="ltr">{memberId}</code></Show>
    <Show keyed when={teamResult()}>{result => <SharedTeamResult result={result} />}</Show>
    <Show when={row.note}>{report =>
      <div class="xb-report">
        <b>{status === "review" ? tr("Report") : tr("Latest note")}</b>
        <p dir="auto">{report()}</p>
      </div>
    }</Show>
    <Show when={lead && (status === "ready" || status === "vacant") && eligible.length}>
      <Dropdown class="field" aria-label={tr("Assignee")} value={worker()} onChange={assign}
        options={[{ value: "", label: tr("Choose a member") }, ...eligible.map(m => ({ value: m.memberId, label: m.memberId }))]} />
      <button class="btn primary" type="button" disabled={props.locked || !worker()}
        onClick={() => props.run({ op: "assign", task, memberId: worker() })}>{tr("Assign task")}</button>
    </Show>
    <Show when={status === "vacant" && !eligible.length}>
      <p class="xb-alert">{role === "developer" ? tr("Add a developer to take this task.") : tr("Choose a reviewer who has not developed this task.")}</p>
      <Show when={lead}>{props.staff()}</Show>
    </Show>
    <Show when={status === "assigned" && role === "developer" && memberId && data.active.includes(memberId) &&
      page.protected && page.role === "owner" && page.actor === "owner" && page.epoch &&
      props.token === undefined && agentTeamsAvailable()}>
      <TeamHandoff row={row} page={page} provider={props.provider} locked={props.locked}
        shared={result => setTeamResult(previous => previous && previous.checkedAt >= result.checkedAt ? previous : result)} />
    </Show>
    <Show when={status === "assigned" && mine}>
      <button class="btn primary" type="button" disabled={props.locked} onClick={() => props.run({ op: "start", task, attempt })}>
        {tr("Start task")}
      </button>
    </Show>
    <Show when={status === "working" && mine || canDecide}>
      <Show when={canDecide}>
        <p classList={{ "xb-alert": last }}>{last ? tr("Returning this report pauses the task for a lead to restart.")
          : tr("Rework starts at %1 in round %2.", workflow.stages[stage - 1].onReturn, row.round + 1)}</p>
      </Show>
      <label>{mine ? tr("Report") : tr("What needs to change?")}
        <TextArea rows={3} class="field" maxLength={1000} value={note()} onInput={e => input(e.currentTarget.value)} />
      </label>
      <button class="btn" type="button" classList={{ primary: mine }} disabled={props.locked || !note().trim() || [...note().trim()].length > 500}
        onClick={() => props.run({ op: mine ? "submit" : "return", task, attempt, note: note().trim() })}>
        {mine ? tr("Submit report") : last ? tr("Return to lead") : tr("Return for rework")}
      </button>
      <Show when={canDecide}>
        <button class="btn primary" type="button" disabled={props.locked || !!note().trim()}
          onClick={() => props.run({ op: "accept", task, attempt })}>
          {stage < workflow.stages.length ? tr("Accept stage") : tr("Accept")}
        </button>
      </Show>
    </Show>
    <Show when={status === "escalated" && lead}>
      <button class="btn primary" type="button" disabled={props.locked} onClick={() => props.run({ op: "restart", task })}>
        {tr("Restart at the first stage")}
      </button>
    </Show>
    <Show when={row.dependsOn.length && !edit()}>
      <b>{tr("Dependencies")}</b>
      <For each={row.dependsOn}>{id => {
        const dependency = data.plan.tasks.find(t => t.id === id)!;
        return <button type="button" class="xb-pick" onClick={() => props.pick(dependency)} disabled={props.locked}>
          <bdi>{dependency.title}</bdi><span>{state(dependency.status)}</span>
        </button>;
      }}</For>
    </Show>
    <Show when={lead && ["ready", "blocked", "vacant"].includes(status) && data.plan.tasks.length > 1}>
      <button type="button" class="btn" disabled={props.locked} onClick={() => toggle(!edit())}>
        {edit() ? tr("Cancel") : tr("Edit dependencies")}
      </button>
      <Show when={edit()}><Dependencies {...props} row={row} /></Show>
    </Show>
    <Show when={lead && !done(row)}>
      <button class="btn ghost" type="button" disabled={props.locked} onClick={() => confirm(!cancel())}>
        {cancel() ? tr("Keep task") : tr("Cancel task")}
      </button>
      <Show when={cancel()}>
        <p class="xb-alert">{tr("Cancelling ends this task. Other tasks that depend on it will stay blocked.")}</p>
        <button type="button" class="btn solid-danger" disabled={props.locked} onClick={() => props.run({ op: "cancel", task })}>
          {tr("Confirm cancellation")}
        </button>
      </Show>
    </Show>
  </>;
}
