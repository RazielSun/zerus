import { For, Show, batch, createMemo, createSignal, onCleanup, onMount } from "solid-js";
import { tr } from "../../i18n";
import { orderedRows } from "../../store/catalog";
import { machineCards } from "../../store/machines";
import type { Session } from "../sessions/types";
import { newRequestId, teams, type TeamSummary, type TeamView } from "../../store/teams";
import { setDetailTab, setPage, setSelectedKey } from "../../store/ui";
import { openWorktreeReview } from "../../store/worktreeCleanup";
import { TeamConfirmation } from "./TeamConfirmDialog";
import { openTeamPage } from "./team-navigation";
import { rowSessionKeys, sessionKey } from "./session-binding";

// Each row is spelled out in the native prompt (team-plan DELETE_BATCH).
const BATCH = 10;
type Preview = Pick<TeamView, "members" | "bar"> & { tasks: { node: number; title: string }[] };
function project(view: TeamView): Preview {
  const tasks = view.groups.flatMap(group => group.cards)
    .filter(card => card.kind !== "stage" && card.task && card.title)
    .slice(0, 3).map(({ node, title }) => ({ node, title }));
  return { bar: view.bar, members: view.members, tasks };
}

export const archiveSource = "teams-delete-archives";
export const unresolvedArchives = () => teams.unresolved().filter(entry => entry.call.action.kind === "delete_archived");

export function ArchiveCleanup(props: { rows: TeamSummary[]; single?: boolean; close: () => void }) {
  // Pin the reviewed page. Never add teams that arrived while the dialog was open.
  const rows = props.rows;
  const [picked, setPicked] = createSignal(new Set<string>(props.single ? [rows[0].id] : []));
  const [views, setViews] = createSignal(new Map<string, Preview | null>());
  const selected = () => rows.filter(row => picked().has(row.id));
  const current = () => (teams.listPage() ?? teams.list())?.teams;
  const stale = (row: TeamSummary) => !current()?.some(item => item.id === row.id && item.status === "archived"
    && item.revision === row.revision && item.name === row.name);
  const sessions = createMemo(() => {
    const wanted = new Set([...views().values()].flatMap(view => view?.members.map(m => sessionKey(m.session)).filter(Boolean) ?? []));
    const matches = new Map<string, Session>();
    if (wanted.size) for (const row of orderedRows()) {
      for (const key of rowSessionKeys(row)) if (wanted.has(key)) matches.set(key, row);
    }
    return matches;
  });
  let reading = false, disposed = false;
  onCleanup(() => { disposed = true; });
  // Borrow the single followed team sequentially, only for selected rows.
  async function preview() {
    if (reading) return;
    reading = true;
    try {
      while (!disposed) {
        const row = selected().find(item => !views().has(item.id) && !stale(item));
        if (!row) break;
        const view = await teams.readTeamSnapshot(row.id, row.revision, true).catch(() => undefined);
        if (disposed) return;
        const result = view?.bar.id === row.id && view.bar.status === "archived" && view.revision === row.revision
          && view.bar.name === row.name ? project(view) : null;
        if (picked().has(row.id)) setViews(old => new Map(old).set(row.id, result));
      }
    } finally { reading = false; }
  }
  onMount(() => { void preview(); });
  function pick(ids: Set<string>) {
    setPicked(ids);
    setViews(old => new Map([...old].filter(([id]) => ids.has(id))));
    void preview();
  }
  function retry(row: TeamSummary) {
    setViews(old => { const next = new Map(old); next.delete(row.id); return next; });
    void preview();
  }
  const ready = () => picked().size > 0 && !unresolvedArchives().length && !teams.busy()
    && selected().every(row => {
      const view = views().get(row.id);
      return view && !view.bar.archive_cleanup_pending && !stale(row);
    });
  function submit() {
    if (!ready()) return;
    const targets = selected().map(({ id, name, revision }) => ({ id, name, revision }));
    const first = targets[0];
    props.close();
    void teams.run({ team: first.id, team_name: first.name, expected_revision: first.revision,
      request_id: newRequestId(), action: { kind: "delete_archived", targets } }, archiveSource);
  }
  return <TeamConfirmation name="delete-archives" title={tr("Delete archived teams?")}
    text={tr("Team history will be removed permanently. Tasks, sessions, worktrees, branches and audit records stay.")}
    action={tr("Delete permanently")} disabled={!ready()} onCancel={props.close} onConfirm={submit}>
    <div class="team-cleanup">
      <Show when={unresolvedArchives().length}><p role="alert">{tr("Check the previous deletion result on the Teams page first.")}</p></Show>
      <Show when={!props.single}><div class="cleanup-tools">
        <b aria-live="polite">{tr("Selected (%1)", picked().size)}</b>
        <Show when={rows.length <= BATCH} fallback={<span class="dim">{tr("Select up to %1 teams on this page.", BATCH)}</span>}>
          <button class="btn ghost small" onClick={() => pick(new Set(rows.map(row => row.id)))}>{tr("Select all")}</button>
        </Show>
        <button class="btn ghost small" onClick={() => pick(new Set())}>{tr("Clear selection")}</button>
      </div></Show>
      <For each={rows}>{row => <section class="cleanup-team">
        <label class="check cleanup-choice">
          <Show when={!props.single}><input type="checkbox" checked={picked().has(row.id)} disabled={!picked().has(row.id) && picked().size >= BATCH}
            onChange={event => {
              const next = new Set(picked());
              if (event.currentTarget.checked) next.add(row.id); else next.delete(row.id);
              pick(next);
            }} /></Show>
          <span><b>{row.name}</b> <span class="dim">{row.project}</span><small>{row.id}</small></span>
        </label>
        <Show when={picked().has(row.id)}>
          <Show when={!stale(row)} fallback={<p role="alert">{tr("This team changed. Close this dialog and review the current list.")}</p>}>
            <Show when={views().get(row.id)} fallback={<Show when={views().has(row.id)} fallback={<p class="dim" role="status">{tr("Reading team…")}</p>}>
              <span class="dim">{tr("The team preview is unavailable.")}</span>{" "}
              <button class="btn small" onClick={() => retry(row)}>{tr("Retry")}</button>
            </Show>}>{view => {
              const members = view().members.filter(m => m.session || m.worktree);
              const nodes = view().bar.counts.nodes;
              const tasks = row.progress ? String(row.progress.tasks) + (row.progress.tasks_more ? "+" : "") : Object.values(nodes).reduce((a,b) => a+b, 0);
              return <div class="cleanup-preview">
                <Show when={view().bar.archive_cleanup_pending}><p class="warn" role="alert">
                  {tr("This team still has pending work or decisions. Check its status before deleting it.")}{" "}
                  <button class="btn small" onClick={() => retry(row)}>{tr("Check again")}</button>
                </p></Show>
                <div class="cleanup-stats">
                  <button class="btn small ghost" onClick={() => { props.close(); openTeamPage(row.id); }}>{tr("View tasks (%1)", tasks)}</button>
                  <span>{tr("Sessions (%1)", members.filter(m => m.session).length)}</span>
                  <Show when={view().bar.integration_branch}><code>{view().bar.integration_branch}</code></Show>
                </div>
                <For each={view().tasks}>{task => <div class="cleanup-task">
                  <span class="dim">#{task.node}</span> {task.title}
                </div>}</For>
                <For each={members}>{member => {
                  const session = () => sessions().get(sessionKey(member.session));
                  const folder = () => member.worktree || session()?.cwdPath;
                  const computer = () => session()?.computer ?? (member.session?.machine && member.session.machine === machineCards[""]?.machine_id ? "" : undefined);
                  return <div class="cleanup-session">
                    <span>
                      <Show when={session()} fallback={<>
                        <b>{member.lead ? tr("Lead") : member.role}</b> {member.agent}
                        <Show when={member.session}><small>{member.session!.session_id}</small></Show>
                      </>}>{s => <button class="btn ghost small" onClick={() => {
                        const key = s().key;
                        props.close();
                        batch(() => { setPage("sessions"); setSelectedKey(key); setDetailTab("activity"); });
                      }}>{s().name}</button>}</Show>
                      <small>{folder() || session()?.cwd}</small>
                    </span>
                    <Show when={folder() && computer() !== undefined}><button class="btn small" onClick={() => {
                      const host = computer(), path = folder();
                      if (host === undefined || !path) return;
                      props.close();
                      void openWorktreeReview(host, path, path);
                    }}>{tr("Review worktree…")}</button></Show>
                  </div>;
                }}</For>
              </div>;
            }}</Show>
          </Show>
        </Show>
      </section>}</For>
    </div>
  </TeamConfirmation>;
}
