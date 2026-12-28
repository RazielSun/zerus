import { For, Show } from "solid-js";
import type { BoardEngine, BoardWorkflow } from "../../extensions/packages";
import { tr } from "../../i18n";
import "../styles/board-workflow.css";

export function assignmentOrder(strategy: BoardEngine["strategy"]) {
  if (strategy === "fifo") return tr("Oldest ready tasks first");
  if (strategy === "lifo") return tr("Newest ready tasks first");
  const labels = strategy.slice("priority:".length).split(",").map(key => {
    switch (key) {
      case "review": return tr("Review stages");
      case "rework": return tr("Higher rounds");
      case "unblocks": return tr("Most direct dependents");
      case "chain": return tr("Longest unfinished chain");
    }
  });
  return [...labels, tr("Oldest ready tasks first")].join(" → ");
}

// Show the same rules during package review and before creating a task.
export function BoardWorkflowPreview(props: { workflow: BoardWorkflow; engine?: BoardEngine }) {
  return <section class="xb-workflow">
    <header>
      <b>{tr("Workflow for new tasks")}</b>
      <span>{props.workflow.maxRounds === 1 ? tr("One round") : tr("Up to %n rounds", props.workflow.maxRounds)}</span>
    </header>
    <ol>
      <For each={props.workflow.stages}>{(stage, index) =>
        <li>
          <bdi dir="ltr">{index() + 1}. {stage.id}</bdi>
          <Show when={props.engine}>{engine =>
            <span>{engine().roles[index()] === "developer" ? tr("Developer") : tr("Reviewer")}</span>
          }</Show>
          <Show when={props.workflow.maxRounds > 1}>
            <span>{tr("Rework starts at %1", stage.onReturn)}</span>
          </Show>
        </li>
      }</For>
    </ol>
    <p>{tr("A return in the last round requires a lead to reassign the task.")}</p>
    <Show when={props.engine}>{engine => <>
      <b>{tr("Team workspace")}</b>
      <div class="xb-line"><For each={engine().views}>{view => <bdi>{view.title}</bdi>}</For></div>
      <p>{tr("Team assignments require board protection. Automatic assignment is off until a lead enables it.")}</p>
      <p>{assignmentOrder(engine().strategy)}</p>
    </>}</Show>
  </section>;
}
