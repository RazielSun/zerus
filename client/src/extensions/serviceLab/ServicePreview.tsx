import { For, Show } from "solid-js";
import type { Surface } from "../serviceViews";
import type { Snapshot } from "./snapshots";

type Action = (revision: number, id: number) => void;

function Panel(props: { label: string; view: Surface; revision: number; locked: boolean; onAction: Action }) {
  // Capture the pair that produced the button, even if a click arrives late.
  const { view, revision } = props;
  return <article aria-label={props.label}>
    <header>{props.label}</header>
    <h2><bdi>{view.title}</bdi></h2>
    <dl><For each={view.rows}>{row =>
      <div><dt><bdi>{row.label}</bdi></dt><dd><bdi>{row.value}</bdi></dd></div>
    }</For></dl>
    <Show when={!props.locked && view.actions.length > 0}><footer>
      <For each={view.actions}>{action =>
        <button type="button" onClick={() => props.onAction(revision, action.id)}><bdi>{action.label}</bdi></button>
      }</For>
    </footer></Show>
  </article>;
}

export function ServicePreview(props: { snapshot: Snapshot; onAction: Action }) {
  return <Show keyed when={props.snapshot}>{frame => <>
    <Show when={frame.enabled === false}>
      <aside><strong>Extension disabled</strong><p>These are the last saved values. Monitoring has stopped.</p></aside>
    </Show>
    <div class="surfaces">
      <Panel label="Workspace page" view={frame.page} locked={frame.enabled === false || frame.admitted === true} revision={frame.revision} onAction={props.onAction} />
      <Panel label="Session tab" view={frame.tab} locked={frame.enabled === false || frame.admitted === true} revision={frame.revision} onAction={props.onAction} />
    </div>
    <Show when={frame.message}>{message =>
      <aside><strong>{frame.admitted ? "Awaiting receipt" : "Proposed message"}</strong><p><bdi>{message()}</bdi></p></aside>
    }</Show>
  </>}</Show>;
}
