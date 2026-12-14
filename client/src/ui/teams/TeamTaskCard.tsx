import { For, Show } from "solid-js";
import { tr } from "../../i18n";
import { planTone } from "./planFilters";
import { Icon } from "../lib/icons";
import { RoleChip, StageChip, TeamAgent } from "./TeamChips";
import { cardWorker, currentStage, orderedStages, orphanStage, workerOf } from "./pipeline-view";
import type { MemberView, TaskView } from "./types";

/** The stop outcome's words from its stable code (zerus-63rru.52 round 2):
 * the code maps through the catalogs and the store's refusal reason shows
 * as secondary text. */
export function stopOutcomeText(outcome: { code: string; reason?: string } | null | undefined): string {
  if (!outcome) return "";
  const reason = outcome.reason?.trim();
  switch (outcome.code) {
    case "cancelled": return tr("The team stop cancelled this task");
    case "released": return tr("The team stop released this task");
    case "cancel_refused": return reason ? tr("The team stop's cancel was refused: %1", reason) : tr("The team stop's cancel was refused");
    case "key_cleared": return tr("The team stop cleared this task's key");
    case "key_clear_refused": return reason ? tr("The team stop's key clear was refused: %1", reason) : tr("The team stop's key clear was refused");
    case "pending": return tr("The team stop has not reached this task yet");
    case "unchanged": return tr("The team stop left this finished task as it was");
    default: return tr("The team stop outcome %1", outcome.code);
  }
}

export function TeamTaskCard(props: { task: TaskView; members: readonly MemberView[]; selected: boolean; onSelect: () => void }) {
  const stage = () => currentStage(props.task);
  const worker = () => cardWorker(props.task, props.members);
  const decision = () => props.task.state === "reported" && !stage();
  const stages = () => props.task.kind === "stage" ? [orphanStage(props.task)] : orderedStages(props.task);
  const segments = () => [
    ...(props.task.kind === "stage" ? [] : [{ node: props.task.node, kind: null, state: ["reported", "accepted"].includes(props.task.state) ? "accepted" : props.task.state }]),
    ...stages(),
  ];
  return <button type="button" class="team-task-card" classList={{ "team-task-selected": props.selected, "needs-decision": decision(), "is-working": props.task.state === "in_progress" || stage()?.state === "in_progress", "is-held": props.task.held }}
    data-plan-tone={planTone(props.task)} data-node={props.task.node} title={props.task.title} data-state={props.task.state} onClick={props.onSelect} aria-pressed={props.selected} aria-label={props.task.title || tr("Task %1", props.task.node)}>
    <span class="team-task-heading"><span class="team-task-ref" title={props.task.task?.uuid}>#{props.task.node}</span>
      <span class="team-task-title" title={props.task.title}>{props.task.title || tr("Task %1", props.task.node)}</span>
    </span>
    <span class="team-task-meta">
      <Show when={props.task.kind === "stage" && orphanStage(props.task).target}>{target =>
        <span class="team-parent-refs" data-pending-parent={target()} title={tr("Parent task #%1 pending verification", target())}>
          <Icon name="git-fork" size={11} />#{target()} ?
        </span>
      }</Show>
      <Show when={props.task.deps?.length && ["pending", "waiting", "draft"].includes(props.task.state)}>
        <span class="team-parent-refs" title={tr("Depends on") + " " + props.task.deps!.map((d) => "#" + d.node).join(", ")}>
          <Icon name="git-fork" size={11} />{props.task.deps!.slice(0, 2).map((d) => "#" + d.node).join(" ")}
          <Show when={props.task.deps!.length > 2}> +{props.task.deps!.length - 2}</Show>
        </span>
      </Show>
      <Show when={props.task.role}><RoleChip role={props.task.role} /></Show>
      <Show when={worker()}>{(member) => <TeamAgent agent={member().agent} />}</Show>
      <Show when={workerOf(props.task) && workerOf(props.task) !== props.task.role}><span class="team-task-worker">{workerOf(props.task)}</span></Show>
      <Show when={props.task.kind === "stage" && props.task.implementer}><span class="team-task-worker dim" data-checks>{tr("checks the work of %1", props.task.implementer)}</span></Show>
      <Show when={props.task.state === "accepted" && props.task.decided_by} fallback={<Show when={props.task.round > 1}><span class="team-task-round">{tr("Attempt %1", props.task.round)}</span></Show>}><span class="team-task-decision">{tr("Accepted by %1", props.task.decided_by)}</span></Show>
    </span>
    <Show when={stages().length || decision() || props.task.held || props.task.provider_policy_stopped || props.task.stop_outcome || props.task.integrated}>
    <span class="team-task-stages">
      <For each={stages()}>{(stage) => <StageChip stage={stage} rounds={props.task.rounds} on={props.task} />}</For>
      <Show when={decision()}><span class="team-stage-chip team-decision-chip"><Icon name="crown" size={11} />{tr("Decision needed")}</span></Show>
      <Show when={props.task.held}><span class="team-stage-chip team-held-chip"><Icon name="lock" size={11} />{tr("held")}</span></Show>
      <Show when={props.task.provider_policy_stopped}><span class="team-stage-chip team-stop-chip">{tr("The provider blocked this attempt. Keep it stopped.")}</span></Show>
      <Show when={props.task.stop_outcome}><span class="team-stage-chip team-stop-chip" role="note">{stopOutcomeText(props.task.stop_outcome)}</span></Show>
      <Show when={props.task.integrated}><span class="team-stage-chip"><Icon name="git-merge" size={11} />{tr("merged")}</span></Show>
      <Show when={segments().length > 1}><span class="team-card-progress" role="img" aria-label={tr("Pipeline progress")}><For each={segments()}>{(segment) => <i data-state={segment.state} data-kind={segment.kind} />}</For></span></Show>
    </span>
    </Show>
  </button>;
}
