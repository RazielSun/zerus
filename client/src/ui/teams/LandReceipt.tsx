import { For } from "solid-js";
import { tr } from "../../i18n";
import type { LandReceiptView } from "../../store/teamEvidence";

// Historical audit only. This component never labels stored observations as
// current readiness and never promotes member gate claims to execution proof.
export function LandReceipt(props: { receipt: LandReceiptView }) {
  const source = () => props.receipt.qualification.source;
  return <section class="team-land-receipt" data-land-receipt={props.receipt.request_id}>
    <b>{tr("Member-reported qualification")}</b>
    <p data-land-reported-by>{tr("Reported by %1 on %2", props.receipt.session.session_id, props.receipt.session.machine)}</p>
    <dl>
      <dt>{tr("Qualified commit")}</dt><dd class="mono">{source().qualified_commit}</dd>
      <dt>{tr("Original reported commit")}</dt><dd class="mono">{source().reported_commit}</dd>
      <dt>{tr("Local main ref")}</dt><dd class="mono">{source().main_ref}</dd>
      <dt>{tr("Observed main commit")}</dt><dd class="mono">{source().main_base}</dd>
      <dt>{tr("Local observation time")}</dt><dd>{new Date(props.receipt.main_observed_at_ms).toLocaleString()}</dd>
    </dl>
    <p class="dim" data-land-freshness>{tr("Freshness must be checked again before use.")}</p>
    <ul><For each={props.receipt.qualification.gates}>{(gate) => <li>
      <span>{gate.name}</span>{" "}<b>{gate.pass ? tr("Reported pass") : tr("Reported failure")}</b>
      <code title={gate.evidence_sha256}>{gate.evidence_sha256}</code>
    </li>}</For></ul>
  </section>;
}
