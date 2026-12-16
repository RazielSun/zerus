import { For, Show, createEffect, createSignal, on } from "solid-js";
import { tr } from "../../i18n";
import { TextInput } from "../lib/TextField";
import type { TeamCard, TeamDependency } from "../../store/teams";
import { orphanStage } from "./pipeline-view";
import { canSetDeps, dependencyEditCause } from "./planTasks";

/** The complete edge list, including endpoints outside the graph's page. */
export function TaskDependencies(props: { cards?: TeamCard[]; onOpen?: (node: number) => void; task: TeamCard; status: string; busy: boolean; onSetDeps: (deps: TeamDependency[]) => void }) {
  const [number, setNumber] = createSignal("");
  /** A soft dependency orders the work without blocking its start (zerus-63rru.199 B5). */
  const [soft, setSoft] = createSignal(false);
  createEffect(on(() => props.task.node, () => { setNumber(""); setSoft(false); }, { defer: true }));
  const editable = () => canSetDeps(props.task, props.status, props.busy);
  const id = () => Number(number());
  const valid = () => editable() && Number.isInteger(id()) && id() > 0 && id() <= 0xffff_ffff && id() !== props.task.node && !props.task.deps?.some((dep) => dep.node === id());
  const blocked = () => props.cards?.filter(t => t.deps?.some(dep => dep.node === props.task.node && dep.kind !== "soft")) ?? [];
  const related = (node: number) => {
    const target = () => props.cards?.find(row => row.node === node);
    return <Show when={props.onOpen} fallback={<span>#{node}</span>}>
      <button type="button" class="team-related" onClick={() => props.onOpen?.(node)}>#{node} {target()?.title}</button>
    </Show>;
  };
  return <section data-task-dependencies>
    <Show when={props.task.kind === "stage" && orphanStage(props.task).target}>{target =>
      <p data-pending-parent={target()}>{tr("Parent task pending verification")} {related(target())}</p>
    }</Show>
    <h4>{tr("Dependencies")}</h4>
    <Show when={dependencyEditCause(props.task, props.status)}>{(cause) => <p role="note" data-dependency-edit-cause>{cause()}</p>}</Show>
    <For each={props.task.deps ?? []}>{(dep) => <p>
      <span>{related(dep.node)}<Show when={dep.kind === "soft"}> ({tr("soft")})</Show></span>{" "}
      <Show when={editable()}><button type="button" class="btn small" aria-label={tr("Remove dependency on #%1", dep.node)}
        onClick={() => props.onSetDeps((props.task.deps ?? []).filter((edge) => edge.node !== dep.node))}>{tr("Remove")}</button></Show>
    </p>}</For>
    <Show when={blocked().length}><h4>{tr("Blocks on this page")}</h4>
      <For each={blocked()}>{item => <p>{related(item.node)}</p>}</For>
    </Show>
    <Show when={editable()}><form onSubmit={(event) => {
      event.preventDefault();
      if (valid()) { props.onSetDeps([...(props.task.deps ?? []), soft() ? { node: id(), kind: "soft" } : { node: id() }]); setNumber(""); setSoft(false); }
    }}>
      <label>{tr("Dependency task number")} <TextInput historyKey={`team-dependency-${props.task.node}`} class="field" type="number" min="1" max="4294967295" step="1" value={number()} onInput={(event) => setNumber(event.currentTarget.value)} /></label>{" "}
      <label class="check"><input type="checkbox" data-dependency-soft checked={soft()} onChange={(event) => setSoft(event.currentTarget.checked)} /> {tr("Soft: does not block the start")}</label>{" "}
      <button type="submit" class="btn small" disabled={!valid()}>{tr("Add dependency")}</button>
    </form></Show>
  </section>;
}
