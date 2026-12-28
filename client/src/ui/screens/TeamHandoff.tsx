import { For, Show, createMemo, createResource, createSignal, onCleanup, onMount } from "solid-js";
import { agentTeamsAvailable } from "../../extensions/agentTeamAccess";
import { teamWorkspaces } from "../../extensions/boardWorkspace";
import { boardUuid, type BoardPage, type BoardProvider } from "../../extensions/boards";
import type { PlanTask } from "../../extensions/boardEngine";
import { packages } from "../../extensions/packages";
import {
  checkHandoff, handoffHistory, lookupHandoff, sendHandoff, type Assignment, type Handoff,
} from "../../extensions/teamHandoff";
import { tr } from "../../i18n";
import { machineCards } from "../../store/machines";
import { headerOf } from "../../store/organization";
import { openTasks } from "../../store/taskNavigation";
import { teams, type TeamSummary } from "../../store/teams";
import { pageHidden } from "../../store/visibility";
import { Dropdown } from "../lib/Dropdown";
import { Icon } from "../lib/icons";
import "../styles/team-handoff.css";

const projectName = (id: string) => headerOf(id)?.name || id;
const describe = {
  queued: () => tr("Project task queued for the team."),
  created: () => tr("Task created but not queued. Open it in Tasks to see what happened."),
  refused: () => tr("The team declined the request. No task was created."),
  unknown: () => tr("Delivery unconfirmed. Checking reads the original result without sending again."),
};

function HandoffResult(props: { item: Handoff }) {
  const [item, setItem] = createSignal(props.item);
  const [checking, setChecking] = createSignal(false);
  const [failed, setFailed] = createSignal(false);
  const { source, requestId } = props.item;
  const teamName = () => teams.list()?.teams.find(t => t.id === source.team && t.project === source.project)?.name ?? source.team;
  async function check() {
    if (checking() || item().status !== "unknown") return;
    setChecking(true);
    setFailed(false);
    try { setItem(await checkHandoff(item())); }
    catch { setFailed(true); }
    finally { setChecking(false); }
  }
  return <div class="th-result">
    <strong role="status" data-outcome={item().status}>{describe[item().status]()}</strong>
    <div><bdi>{teamName()}</bdi> / <bdi>{projectName(source.project)}</bdi></div>
    <Show when={item().status === "unknown"}>
      <button type="button" class="btn small" disabled={checking()} onClick={check}>
        {checking() ? tr("Checking…") : tr("Check result")}
      </button>
      <Show when={failed()}><p role="alert">{tr("Could not check the original request.")}</p></Show>
    </Show>
    <Show when={item().status === "queued" || item().status === "created"}>
      <button type="button" class="btn small" onClick={() => openTasks(source.project, undefined, requestId)}>
        {tr("Open in Tasks")}<Icon name="arrow-up-right" size={13} />
      </button>
    </Show>
    <details>
      <summary>{tr("Request details")}</summary>
      <p>{tr("Board task")}　<bdi>{source.task}</bdi> / {tr("Attempt %1", source.attempt)}</p>
      <p>{tr("Team")}　<code>{source.team}</code></p>
      <p>{tr("Request ID")}　<code>{requestId}</code></p>
    </details>
  </div>;
}

// The history lives in Settings and reads only one page on demand. Removing
// the package (or losing its board credentials) must not hide an unknown.
export function TeamHandoffs() {
  const [cursor, setCursor] = createSignal<number>();
  const [page, { refetch }] = createResource(() => ({ before: cursor() }), async ({ before }) => {
    try { return await handoffHistory(before); }
    catch { return undefined; }
  });
  return <section class="th-history">
    <header>
      <h3>{tr("Team handoffs")}</h3>
      <button type="button" class="btn small" disabled={page.loading}
        onClick={() => cursor() ? setCursor(undefined) : void refetch()}>{cursor() ? tr("Latest") : tr("Refresh")}</button>
    </header>
    <p>{tr("Tasks sent from boards on this computer stay in this history after an extension is removed.")}</p>
    <Show when={!page.loading} fallback={<p role="status">{tr("Loading…")}</p>}>
      <Show when={page()} fallback={<p role="alert">{tr("Could not read team handoffs.")}</p>}>{result => <>
        <For each={result().items} fallback={<p>{tr("No team handoffs yet.")}</p>}>{item =>
          <article>
            <small>{item.source.id} / {tr("Attempt %1", item.source.attempt)}</small>
            <h4 dir="auto">{item.title}</h4>
            <HandoffResult item={item} />
          </article>
        }</For>
        <Show when={result().next}>{next =>
          <button type="button" class="btn small" onClick={() => setCursor(next())}>{tr("Older")}</button>
        }</Show>
      </>}</Show>
    </Show>
  </section>;
}

function eligibleTeams() {
  const here = machineCards[""]?.machine_id;
  if (!boardUuid(here) || !agentTeamsAvailable() || teams.readFailureFor("list")) return [];
  return teams.list()?.teams.filter(t => t.home === here && boardUuid(t.id) && !!t.project &&
    (t.status === "running" || t.status === "paused")) ?? [];
}

// A name (including the project name) may be shared by two live teams.
function choices(rows: TeamSummary[]) {
  const entries = rows.map(t => ({ value: t.id, label: t.name + " / " + projectName(t.project) +
    (t.status === "paused" ? " (" + tr("Paused") + ")" : "") }));
  return entries.map(({ value, label }) => {
    const peers = entries.filter(entry => entry.label === label && entry.value !== value);
    if (!peers.length) return { value, label };
    let length = 8;
    while (length < value.length && peers.some(peer => peer.value.slice(-length) === value.slice(-length))) length += 4;
    return { value, label: label + " (" + value.slice(-length) + ")" };
  });
}

function sendError(reason: unknown, lookup = false) {
  switch (reason) {
    case "stale": return tr("This board changed. Refresh before continuing.");
    case "conflict": return tr("This assignment already has a handoff. Check Team handoffs in Extensions.");
    case "invalidTitle": return tr("This title is too long for a project task. The limit is 512 bytes.");
    case "busy": return tr("Another operation is in progress. Refresh the board in a moment.");
    case "unavailable": return tr("Connect this window to its desktop service before changing a team.");
    case "invalid":
    case "storage": break;
    default: if (typeof reason === "string" && reason.trim()) return reason;
  }
  return lookup ? tr("Could not check previous handoffs for this assignment.")
    : tr("Check Team handoffs in Extensions before continuing.");
}

// Mounted only for owner access in the full workspace. Changing the plan or
// selection disposes the controls. An old callback cannot target a new task.
export function TeamHandoff(props: {
  provider: BoardProvider; page: BoardPage; row: PlanTask; locked: boolean;
}) {
  const { provider, page, row } = props;
  const source: Assignment = {
    id: provider.id, digest: provider.digest, packageRevision: provider.packageRevision,
    epoch: page.epoch!, revision: page.revision, task: row.id, memberId: row.memberId!,
    attempt: row.attempt, stage: row.stage, round: row.round,
  };
  const [item, setItem] = createSignal<Handoff | null>();
  const [error, fail] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const [choice, choose] = createSignal<TeamSummary>();
  const destinations = createMemo(eligibleTeams);
  const options = createMemo(() => [{ value: "", label: tr("Choose a team") }, ...choices(destinations())]);
  const current = () => {
    const picked = choice();
    return picked && destinations().find(t => t.id === picked.id && t.home === picked.home &&
      t.project === picked.project && t.revision === picked.revision && t.status === picked.status);
  };
  let closed = false;
  onCleanup(() => { closed = true; });
  async function load() {
    if (busy() || closed) return;
    setBusy(true); fail("");
    try { setItem(await lookupHandoff(source)); }
    catch (reason) { fail(sendError(reason, true)); }
    finally { setBusy(false); }
  }
  onMount(load);
  async function send() {
    const team = current();
    if (closed || pageHidden() || props.locked || busy() || item() !== null || !team || packages.saving() ||
      !teamWorkspaces().some(p => p.id === provider.id && p.digest === provider.digest && p.packageRevision === provider.packageRevision)) return;
    setBusy(true);
    setItem(undefined);
    try { setItem(await sendHandoff({ ...source, project: team.project, team: team.id })); }
    catch (reason) { fail(sendError(reason)); }
    finally { setBusy(false); }
  }
  return <section class="th-action">
    <Show when={busy()}><p role="status">{tr("Checking…")}</p></Show>
    <Show when={error()}>
      <p role="alert">{error()}</p>
      <button type="button" class="btn small" disabled={props.locked || busy()} onClick={load}>{tr("Check handoff")}</button>
    </Show>
    <Show keyed when={item()}>{receipt => <HandoffResult item={receipt} />}</Show>
    <Show when={item() === null}>
      <details>
        <summary>{tr("Send to a team…")}</summary>
        <p>{tr("Create a project task using this title. The team chooses its own worker. The board assignment stays unchanged.")}</p>
        <Show when={teams.list()?.next || teams.list()?.truncated}>
          <p>{tr("Only teams on the first page are shown.")}</p>
        </Show>
        <Show when={destinations().length} fallback={<p>{tr("No available teams in the current list.")}</p>}>
          <Dropdown class="field" aria-label={tr("Team and project")} disabled={props.locked} value={current()?.id ?? ""}
            onChange={id => choose(destinations().find(t => t.id === id))}
            options={options()} />
          <Show when={current()}>{team => <code>{team().id}</code>}</Show>
          <button class="btn primary" type="button" disabled={props.locked || !current() || packages.saving()} onClick={send}>
            {tr("Review and send…")}
          </button>
        </Show>
      </details>
    </Show>
  </section>;
}
