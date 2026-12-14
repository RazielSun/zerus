import { For, Show, createEffect, createMemo, createSignal, on, onCleanup } from "solid-js";
import { tr } from "../../i18n";
import { readTaskEvidence, type EvidencePort, type EvidenceStage, type TaskEvidenceView } from "../../store/teamEvidence";
import { waitingNote } from "./decisions";
import { choiceStatus } from "./ChoicePrompt";
import { openTeamTask } from "./team-task-navigation";
import { LandReceipt } from "./LandReceipt";
import type { TaskView } from "./types";
import "../styles/team-evidence.css";

// The evidence beside a task's decision (zerus-5gcbh): the member's latest
// report and each stage's latest verdict (who gave it, passed or returned, its
// findings), from one bounded read for the task the inspector shows. It reads
// again when the task or the team's revision changes; an earlier task's
// answer never shows. A stage card shows its own facts and reads nothing.

function reportMismatch(evidence: TaskEvidenceView) {
  if (!evidence.report) return;
  if (evidence.generation === undefined) return tr("Report attempt unconfirmed");
  if (evidence.generation !== evidence.report.generation) return tr("Report from a previous attempt");
}

function acceptReason(evidence?: TaskEvidenceView) {
  if (evidence && reportMismatch(evidence)) return tr("Waiting for a ready report");
  switch (evidence?.report?.outcome) {
    case "blocked": return tr("Work is blocked. Return or reassign this task.");
    case "review_required": return tr("The original task still requires review.");
    case "unresolved": return tr("The report is unconfirmed. Return or reassign this task.");
  }
  if (evidence?.report?.outcome !== "ready" || !evidence.report.attempt) return tr("Waiting for a ready report");
  if (evidence.task_review && evidence.task_review.state !== "passed")
    return tr("The original task still requires review.");
}

function reviewStatus(state: string) {
  switch (state) {
    case "passed": return tr("Passed");
    case "returned": return tr("Returned");
    case "no_ready_report": return tr("Waiting for a ready report");
    case "awaiting_stages": return tr("Waiting for checks");
    case "awaiting_review": return tr("In review");
    case "superseded": return tr("No longer active");
    default: return state;
  }
}

type Shown = { team: string; node: number; loading: boolean; evidence?: TaskEvidenceView; error?: string };

function stageTitle(stage: EvidenceStage): string {
  switch (stage.kind) {
    case "review": return tr("Review, round %1", stage.round);
    case "test": return tr("Test, round %1", stage.round);
    case "land": return tr("Legacy landing, round %1", stage.round);
    case "land_v1": return tr("Landing, round %1", stage.round);
    default: return tr("Stage, round %1", stage.round);
  }
}
function verdictLabel(stage: EvidenceStage): string {
  const verdict = stage.verdict;
  if (!verdict) return tr("No verdict yet");
  if (verdict.member) return verdict.pass ? tr("Passed by %1", verdict.member) : tr("Returned by %1", verdict.member);
  return verdict.pass ? tr("Passed") : tr("Returned");
}

export function TaskEvidence(props: { team: string; card: TaskView; revision: number; read?: EvidencePort; onUpdating?: (updating: boolean) => void;
  onAcceptBlocked?: (why?: string) => void; onCards?: (card: number) => void; onReports?: () => void;
}) {
  const [shown, setShown] = createSignal<Shown>();
  let generation = 0;
  const load = (node: number) => {
    const asked = ++generation, team = props.team;
    // The same task's evidence stays in view while a newer revision is read.
    setShown((previous) => previous?.team === team && previous.node === node && previous.evidence ? previous : { team, node, loading: true });
    const port = props.read ?? readTaskEvidence;
    Promise.resolve().then(() => port(team, node)).then(
      (evidence) => {
        if (asked !== generation) return;
        if (evidence.team !== team || evidence.node !== node) {
          setShown({ team, node, loading: false, error: tr("The evidence names another team or task.") });
        } else setShown({ team, node, loading: false, evidence });
      },
      (error: unknown) => { if (asked === generation) setShown({ team, node, loading: false, error: error instanceof Error ? error.message : String(error) }); },
    );
  };
  // A refreshed view hands a new card object for the same task; only a new
  // team, task or revision reads again.
  const node = createMemo(() => props.card.kind === "stage" ? 0 : props.card.node);
  createEffect(on([() => props.team, node, () => props.revision], ([, asked]) => {
    if (asked) load(asked);
    else { generation++; setShown(undefined); }
  }));
  // Evidence of another revision than the decision shown (kept in view while
  // the newer one is read, or newer than the board) is marked as updating,
  // and the inspector offers no Accept or Return beside it (review of #2531).
  const updating = createMemo(() => {
    const state = shown();
    return props.card.kind !== "stage" && !!state?.evidence && state.node === node() && state.evidence.revision !== props.revision;
  });
  createEffect(() => props.onUpdating?.(updating()));
  createEffect(() => {
    const current = shown();
    props.onAcceptBlocked?.(props.card.kind === "stage" ? undefined :
      current?.loading ? tr("Reading the evidence…") : acceptReason(current?.evidence));
  });
  onCleanup(() => { generation++; props.onUpdating?.(false); props.onAcceptBlocked?.(); });
  return (
    <Show when={props.card.kind !== "stage" && shown()}>
      {(state) => (
        <section class="team-evidence" classList={{ "team-evidence-updating": updating() }} data-task-evidence
          data-evidence-updating={updating() ? "" : undefined} aria-label={tr("Report and verdicts")} aria-busy={updating()}>
          <h4>{tr("Report and verdicts")}</h4>
          <Show when={updating()}><p class="dim" role="status" data-evidence-reading>{tr("Reading the evidence…")}</p></Show>
          <Show when={!state().loading} fallback={<p class="dim">{tr("Reading the evidence…")}</p>}>
            <Show when={state().evidence} fallback={
              <div class="team-evidence-error" role="alert">
                <span data-evidence-error>{tr("The evidence could not be read: %1", state().error ?? "")}</span>
                <button type="button" class="btn small" data-evidence-retry onClick={() => load(state().node)}>{tr("Read again")}</button>
              </div>
            }>
              {(evidence) => (
                <>
                  <Show when={evidence().task_review}>{review =>
                    <div class="team-evidence-item" data-task-review>
                      <header><b>{review().owner === "person" ? tr("Personal review") : tr("Technical review")}</b>
                        <span class="dim">{review().reviewer}</span>
                        <span>{reviewStatus(review().state)}</span></header>
                      <span>{review().criterion}</span>
                      <Show when={review().findings}>{text => <pre class="team-drawer-text">{text()}</pre>}</Show>
                      <Show when={props.onCards && review().card && review().state === "awaiting_review"}>
                        <button class="btn small" type="button" onClick={() => props.onCards?.(review().card!)}>{tr("Open review card")}</button>
                      </Show>
                    </div>
                  }</Show>
                  <For each={evidence().choices}>{c =>
                    <div class="team-evidence-item" data-evidence-choice={c.card}>
                      <b>{c.prompt}</b><span class="dim">{choiceStatus(c)}</span>
                      <Show when={props.onCards && (c.state === "waiting" || c.state === "manual")}>
                        <button class="btn small" type="button" onClick={() => props.onCards?.(c.card)}>{tr("View answers")}</button>
                      </Show>
                    </div>}
                  </For>
                  <Show when={evidence().more_choices}><p class="dim">{tr("Only recent questions are shown.")}</p></Show>
                  <Show when={evidence().report} fallback={<Show when={!evidence().stages.length}><p class="dim">{tr("No report or verdict yet.")}</p></Show>}>
                    {(report) => (
                      <div class="team-evidence-item">
                        <header>
                          <b data-evidence-report-by>{report().member ? tr("Report by %1", report().member!) : tr("Report")}</b>
                          <span class="mono dim" data-evidence-commit title={report().commit}>{report().commit.slice(0, 12)}</span>
                        </header>
                        <Show when={!reportMismatch(evidence())} fallback={<span class="dim" data-report-history>{reportMismatch(evidence())}</span>}>
                          <Show when={report().outcome}>{status =>
                            <span data-report-outcome={status()}>{status() === "ready" ? tr("Ready") : acceptReason(evidence())}</span>
                          }</Show>
                        </Show>
                        <pre class="team-drawer-text" data-evidence-report>{report().text}</pre>
                        <Show when={report().text_truncated}><p class="dim" data-evidence-cut>{tr("Only the beginning of this text is shown.")}</p></Show>
                        <For each={report().notes}>{(note) => <p class="dim">{waitingNote(note)}</p>}</For>
                      </div>
                    )}
                  </Show>
                  <For each={evidence().stages}>
                    {(stage) => (
                      <div class="team-evidence-item" data-evidence-stage-node={stage.node}>
                        <header>
                          <b data-evidence-stage>{stageTitle(stage)}</b>
                          <span class="team-evidence-verdict" data-evidence-verdict data-pass={stage.verdict ? String(stage.verdict.pass) : undefined}>{verdictLabel(stage)}</span>
                        </header>
                        <Show when={props.card.task?.project && stage.task_uuid}>{uuid =>
                          <button type="button" class="btn small" onClick={() => openTeamTask(props.card.task!.project, uuid())}>{tr("Open stage task")}</button>
                        }</Show>
                        <Show when={stage.land_receipt}>{(receipt) => <LandReceipt receipt={receipt()} />}</Show>
                        <Show when={stage.verdict}>
                          {(verdict) => (
                            <>
                              <pre class="team-drawer-text" data-evidence-findings>{verdict().text}</pre>
                              <Show when={verdict().text_truncated}><p class="dim" data-evidence-cut>{tr("Only the beginning of this text is shown.")}</p></Show>
                            </>
                          )}
                        </Show>
                      </div>
                    )}
                  </For>
                  <Show when={evidence().more_stages}><p class="dim" data-evidence-more>{tr("Earlier stages are not shown.")}</p></Show>
                  <Show when={props.onReports}><button class="btn small" type="button" onClick={props.onReports}>{tr("Team reports")}</button></Show>
                </>
              )}
            </Show>
          </Show>
        </section>
      )}
    </Show>
  );
}
