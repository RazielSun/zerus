import { Show, createMemo } from "solid-js";
import { tr } from "../i18n";
import type { PhaseDraft } from "../store/team-phases";
import { activePackages, usePackages, validPackageId } from "./packages";

// Native already checks publication, node identity and the 4096-node bound.
// Count tasks and checks once, including archived decisions in the snapshot.
// Pipeline stages belong to other tasks. Acceptance never marks a team done.
export function phaseProgress(draft: PhaseDraft) {
  const snapshot = draft.live;
  if (!snapshot?.complete || draft.unknown_fields || draft.phase.kind !== "plan" ||
      snapshot.phase !== draft.phase.n || snapshot.revision !== draft.revision ||
      !snapshot.nodes.length || snapshot.nodes.length > 4096) return;
  let accepted = 0, remaining = 0, cancelled = 0;
  for (const node of snapshot.nodes) {
    if (node.phase !== snapshot.phase) return;
    if (node.kind === "stage") continue;
    if (node.kind !== undefined && node.kind !== "task" && node.kind !== "check") return;
    switch (node.state) {
      case "accepted": accepted++; break;
      case "cancelled": cancelled++; break;
      case "waiting": case "pending": case "in_progress": case "reported": remaining++; break;
      default: return;
    }
  }
  if (accepted + remaining + cancelled) return { accepted, remaining, cancelled };
}

// All enabled sources share one host projection. No Teams follow, action,
// task lookup, custom markup or executable hook is supplied to a package.
export function PhasePackageProgress(props: { draft: PhaseDraft }) {
  usePackages();
  const sources = createMemo(() => activePackages().filter(p => validPackageId(p.id) &&
    p.permissions.includes("teams.progress.render/1") &&
    p.contributes.some(c => c.slot === "teams.phase/1" && c.scope === "selection" && c.query === "teams.progress/1"))
    .map(p => p.id));
  const counts = createMemo(() => sources().length ? phaseProgress(props.draft) : undefined);
  return <Show when={counts()}>{value => {
    const total = () => value().accepted + value().remaining;
    return <section class="phase-package-progress" aria-label={tr("Phase progress")}>
      <strong>{tr("Phase progress")}</strong>
      <Show when={total() > 0}>
        <progress value={value().accepted} max={total()} aria-label={tr("%1 accepted of %2", value().accepted, total())} />
      </Show>
      <span>{tr("Accepted %1", value().accepted)}</span>
      <span>{tr("Remaining %1", value().remaining)}</span>
      <span>{tr("Cancelled %1", value().cancelled)}</span>
      <bdi dir="ltr" class="dim">{sources().join(", ")}</bdi>
    </section>;
  }}</Show>;
}
