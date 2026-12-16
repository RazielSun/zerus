import { Dropdown } from "../lib/Dropdown";
import { TeamSelect } from "./TeamSelect";
import { For, Show, createMemo, createSignal, onCleanup, onMount } from "solid-js";
import { tr } from "../../i18n";
import { TextArea, TextInput } from "../lib/TextField";
import type { TeamMember, TeamOutcome } from "../../store/teams";
import { removeDraftNode, type DraftInput, type DraftNode, type DraftRoute } from "../../store/team-phases";

// The fork's EditPhaseDialog adapted to our draft input. Runtime task fields
// never enter this editor; the whole save retains its original revision.
export interface DraftSnapshot {
  phase: number; revision: number; generation: number | null; next_node: number; input: DraftInput;
  correction?: { publication: string; rework: string };
}

export function PhaseDraftEditor(props: {
  snapshot: DraftSnapshot; routes: DraftRoute[]; members: TeamMember[];
  close: () => void; submit: (snapshot: DraftSnapshot, input: DraftInput) => Promise<TeamOutcome>;
}) {
  let dialog!: HTMLDialogElement;
  const frozen = props.snapshot;
  const [title, setTitle] = createSignal(frozen.input.title);
  const [barrier, setBarrier] = createSignal(frozen.input.barrier);
  const [nodes, setNodes] = createSignal<DraftNode[]>(structuredClone(frozen.input.nodes));
  const [selected, setSelected] = createSignal<number | null>(nodes()[0]?.id ?? null);
  const [removing, setRemoving] = createSignal<number | null>(null);
  const [pending, setPending] = createSignal(false), [locked, setLocked] = createSignal(false);
  const [notice, setNotice] = createSignal("");
  const byId = createMemo(() => new Map(nodes().map(n => [n.id, n])));
  const current = createMemo(() => { const id = selected(); return id == null ? undefined : byId().get(id); });
  const update = (id: number, patch: Partial<DraftNode>) => setNodes(nodes().map((n) => n.id === id ? { ...n, ...patch } : n));
  const leadAllowed = (node: DraftNode) => !frozen.correction && node.kind === "task" &&
    props.routes.some(r => r.role === node.role && r.pipeline === node.pipeline && r.lead_assignable);
  const valid = () => title().trim() && nodes().length > 0 && nodes().length <= 200
    && nodes().every((n) => (!props.members.some(m => m.lead && m.id === n.assignee) || leadAllowed(n)) && n.title.trim() && n.criteria.length > 0 && n.criteria.every((c) => c.trim()) && n.role && n.pipeline && Number.isInteger(n.estimate_minutes) && n.estimate_minutes >= 0);
  onMount(() => dialog.showModal());
  onCleanup(() => { if (dialog.open) dialog.close(); });
  const add = () => {
    const id = Math.max(frozen.next_node - 1, ...nodes().map((n) => n.id)) + 1;
    const route = props.routes[0];
    setNodes([...nodes(), { id, title: "", text: "", criteria: [""], role: route?.role ?? "", pipeline: route?.pipeline ?? "", deps: [], assignee: null, writes: [], estimate_minutes: 0, kind: "task" }]);
    setSelected(id);
  };
  const remove = () => {
    const id = removing(); if (id === null) return;
    const next = removeDraftNode(nodes(), id, frozen.next_node);
    setNodes(next); setSelected(next[0]?.id ?? null); setRemoving(null);
  };
  const save = async () => {
    if (pending() || locked() || !valid()) return;
    setPending(true); setNotice("");
    try {
      const result = await props.submit(frozen, { title: title(), barrier: barrier(), nodes: structuredClone(nodes()) });
      if (result.outcome === "done") { props.close(); return; }
      if (result.outcome === "uncertain" || result.outcome === "pending") {
        setLocked(true); setNotice(tr("The change is unconfirmed. Close this editor and use Check in the team's unresolved actions."));
      } else if (result.outcome === "failed") {
        setLocked(result.code === "stale_revision");
        setNotice(result.code === "stale_revision" ? tr("The draft changed. Close this editor and read again; your text stays here to copy.") : result.detail);
      }
    } catch {
      setLocked(true); setNotice(tr("The change is unconfirmed. Close this editor and use Check in the team's unresolved actions."));
    } finally { setPending(false); }
  };
  return (
    <dialog ref={dialog} class="dlg phase-editor" aria-labelledby="phase-editor-title" onCancel={(e) => { e.preventDefault(); if (!pending()) props.close(); }}>
      <div class="dlg-head"><h2 id="phase-editor-title">{frozen.correction ? tr("Phase corrections") : frozen.generation === null ? tr("New phase draft") : tr("Edit phase draft")}</h2></div>
      <div class="dlg-body">
        <p class="dim">{tr("Drafts create no tasks until the phase is approved.")}</p>
        <label class="phase-field">{tr("Phase title")}<TextInput class="field" value={title()} maxLength={200} disabled={pending()} data-phase-title onInput={(e) => setTitle(e.currentTarget.value)} /></label>
        <label class="check"><input type="checkbox" checked={barrier()} disabled={pending() || !!frozen.correction} onChange={(e) => setBarrier(e.currentTarget.checked)} /> {tr("Waits for earlier phases (barrier)")}</label>
        <div class="phase-editor-grid">
          <nav class="phase-editor-list" aria-label={tr("Draft tasks")}>
            <For each={[...byId().keys()]}>{(id) =>
              <button type="button" class="btn ghost" aria-pressed={selected() === id} disabled={pending()} onClick={() => setSelected(id)}>
                {byId().get(id)?.title || tr("Draft task #%1", id)}
              </button>
            }</For>
            <button type="button" class="btn" disabled={pending() || locked() || nodes().length >= 200} data-add-draft-task onClick={add}>{tr("Add draft task")}</button>
          </nav>
          <Show when={current()}>{(n) => <section class="phase-editor-task" data-draft-node={n().id}>
            <label class="phase-field">{tr("Task title")}<TextInput historyKey={n().id} class="field" value={n().title} maxLength={200} disabled={pending()} data-node-title onInput={(e) => update(n().id, { title: e.currentTarget.value })} /></label>
            <label class="phase-field">{tr("Description")}<TextArea historyKey={n().id} class="field" rows={4} value={n().text} disabled={pending()} onInput={(e) => update(n().id, { text: e.currentTarget.value })} /></label>
            <label class="phase-field">{tr("Acceptance criteria, one per line")}<TextArea historyKey={n().id} class="field" rows={3} value={n().criteria.join("\n")} disabled={pending()} data-node-criteria onInput={(e) => update(n().id, { criteria: e.currentTarget.value.split("\n") })} /></label>
            <TeamSelect fieldClass="phase-field" label={tr("Pipeline")} value={n().pipeline} disabled={pending()}
              options={props.routes.map(r => ({ value: r.pipeline, label: r.pipeline }))} onChange={value => {
                const route = props.routes.find(r => r.pipeline === value);
                if (route) update(n().id, { pipeline: route.pipeline, role: route.role, assignee: null });
              }} />
            <TeamSelect fieldClass="phase-field" label={tr("Assigned to")} value={n().assignee ?? ""} disabled={pending()}
              onChange={value => update(n().id, { assignee: value || null })} options={[
                { value: "", label: tr("A free member of the role") },
                ...props.members.filter(m => m.lead ? m.state === "active" && !!m.session?.session_id && leadAllowed(n()) :
                  m.state !== "removed" && m.role === n().role).map(m => ({ value: m.id, label: m.lead ? tr("Team lead") : m.id })),
              ]} />
            <fieldset class="phase-dependencies"><legend>{tr("Dependencies")}</legend>
              <For each={nodes().filter((other) => other.id !== n().id).map((other) => other.id)}>{(id) => <div class="phase-dependency">
                <label class="check"><input type="checkbox" checked={n().deps.some((d) => d.node === id)} disabled={pending()} onChange={(e) => update(n().id, { deps: [...n().deps.filter((d) => d.node !== id), ...(e.currentTarget.checked ? [{ node: id, kind: "hard" as const }] : [])] })} /> {byId().get(id)?.title || tr("Draft task #%1", id)}</label>
                <Dropdown aria-label={tr("Dependency kind")}
                  value={n().deps.find(d => d.node === id)?.kind ?? "hard"} disabled={pending() || !n().deps.some(d => d.node === id)}
                  onChange={value => update(n().id, { deps: n().deps.map(d => d.node === id ? { ...d, kind: value as "hard" | "soft" } : d) })}
                  options={[{ value: "hard", label: tr("Hard") }, { value: "soft", label: tr("Soft") }]} />
              </div>}</For>
              <For each={n().deps.filter((d) => !nodes().some((other) => other.id === d.node))}>{(dep) => <div class="phase-dependency"><span>{tr("Task #%1 in another phase", dep.node)}</span><button type="button" class="btn ghost small" disabled={pending()} onClick={() => update(n().id, { deps: n().deps.filter((d) => d.node !== dep.node) })}>{tr("Remove dependency")}</button></div>}</For>
            </fieldset>
            <label class="phase-field">{tr("Write paths, one per line")}<TextArea historyKey={n().id} class="field" rows={2} value={n().writes.join("\n")} disabled={pending()} onInput={(e) => update(n().id, { writes: e.currentTarget.value ? e.currentTarget.value.split("\n") : [] })} /></label>
            <label class="phase-field">{tr("Estimate in minutes")}<TextInput historyKey={n().id} class="field" type="number" min={0} max={525600} step={1} value={n().estimate_minutes} disabled={pending()} onInput={(e) => update(n().id, { estimate_minutes: Number(e.currentTarget.value) })} /></label>
            <button type="button" class="btn ghost danger" disabled={pending() || locked()} onClick={() => setRemoving(n().id)}>{tr("Remove draft task…")}</button>
          </section>}</Show>
        </div>
        <Show when={removing() !== null}><div class="notice" role="alertdialog" aria-label={tr("Remove draft task?")}>
          <p>{tr("Remove this draft task and its local dependency links? Save applies the change.")}</p>
          <button type="button" class="btn danger" onClick={remove}>{tr("Remove draft task")}</button><button type="button" class="btn" onClick={() => setRemoving(null)}>{tr("Keep task")}</button>
        </div></Show>
        <Show when={notice()}><p class="danger" role="status">{notice()}</p></Show>
      </div>
      <div class="dlg-foot"><button type="button" class="btn" disabled={pending()} onClick={props.close}>{tr("Close")}</button><span class="spacer" /><button type="button" class="btn primary" disabled={pending() || locked() || !valid()} data-save-phase onClick={() => void save()}>{tr("Save draft")}</button></div>
    </dialog>
  );
}
