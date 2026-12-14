import { For, Show, createMemo } from "solid-js";
import { tr } from "../../i18n";
import type { TeamMode } from "../../store/teamPlan";
import type { TeamView, TeamCard } from "../../store/teams";
import { PhasePane } from "./PhasePane";
import { orderedStages, orphanStage, stageAgrees } from "./pipeline-view";
import { laneTask } from "./lanes";
import { taskState } from "./planTasks";
import { stageLine } from "./task-line";
import { planProblem } from "./planFilters";

/** Only facts from this queue page. A successful hand-out is not a test
 * result and an integrated commit is not proof of a successful build. */
export function TeamDiagnostics(props: { view: TeamView; mode: TeamMode; setMode: (mode: TeamMode) => void; onOpen: (node: number) => void }) {
  const cards = createMemo(() => props.view.groups.flatMap(group => group.cards));
  const tests = () => props.mode === "tests";
  const checks = createMemo(() => cards().flatMap(task => {
    const stages = task.kind === "stage" ? [orphanStage(task)] : orderedStages(task);
    const matches = stages.filter(s => tests() ? s.kind === "test" : s.kind === "land" || s.kind === "land_v1");
    return matches.length || (!tests() && task.integrated) ? [{ task, matches }] : [];
  }));
  const owner = (t: TeamCard) => laneTask(t).worker;
  const workloads = createMemo(() => props.view.members.map(member => {
    const rows = cards().filter(task => owner(task) === member.id);
    return { member, rows, done: rows.filter(t => t.state === "accepted").length };
  }));
  return <section class="team-diagnostics" data-team-diagnostics={props.mode}>
    <Show when={props.view.after || props.view.truncated || props.view.next}><p role="note">{tr("This view shows only the current queue page.")}</p></Show>
    <Show when={props.mode === "profile"} fallback={<>
      <div class="team-mode-tabs">
        <button type="button" class="btn small" aria-pressed={tests()} onClick={() => props.setMode("tests")}>{tr("Tests")}</button>
        <button type="button" class="btn small" aria-pressed={!tests()} onClick={() => props.setMode("builds")}>{tr("Builds and integration")}</button>
      </div>
      <p class="dim">{tests() ? tr("Open a task for its test verdicts and findings.") : tr("Landing stages and integration receipts. External build jobs are unavailable.")}</p>
      <For each={checks()} fallback={<p role="status">{tests() ? tr("No test stages on this page.") : tr("No landing stages or integrated tasks on this page.")}</p>}>
        {({ task, matches }) => <button type="button" class="team-fact-row" onClick={() => props.onOpen(task.node)}>
          <b>#{task.node} {task.title}</b><Show when={task.integrated && !tests()}><span>{tr("Integrated")}</span></Show>
          <For each={matches}>{s => <span class="dim">{stageAgrees(task, s) ? stageLine(s) : tr("Its facts disagree with this task.")}</span>}</For>
        </button>}
      </For>
    </>}>
      <h3>{tr("Assignments on this page")}</h3>
      <For each={workloads()}>{({ member, rows, done }) => <details class="team-workload">
        <summary><b>{member.id}</b> {member.role} <span>{tr("%1 accepted of %2", done, rows.length)}</span>
          <Show when={rows.some(planProblem)}><strong>{tr("Problems")}</strong></Show></summary>
        <For each={rows} fallback={<p class="dim">{tr("No tasks on this page.")}</p>}>{task =>
          <button type="button" class="team-fact-row" onClick={() => props.onOpen(task.node)}>#{task.node} {task.title} / {taskState(task)}</button>}
        </For>
      </details>}</For>
      <PhasePane view={props.view} busy={true} profile />
    </Show>
  </section>;
}
