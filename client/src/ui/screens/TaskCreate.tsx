import { TaskSessionSelect, taskCandidate, taskSessionKey } from "./TaskSessionSelect";
import type { Session } from "../sessions/types";
import { TaskAttachments } from "./TaskAttachments";
import { TaskReviewChoice } from "./TaskReviewChoice";
import { taskTeamChoices } from "../teams/task-choices";
import { TextInput, TextArea } from "../lib/TextField";
import { Show, createEffect, createMemo, createSignal, on, onCleanup, type JSX } from "solid-js";
import { createCard, newCard } from "../../store/taskForms";
import { createRecovery, queueRefused } from "./task-recovery";
import { selected } from "../../store/ui";
import { requestTaskDescription, openTask } from "../../store/taskNavigation";
import { Icon } from "../lib/icons";
import { tr } from "../../i18n";
import { Dropdown } from "../lib/Dropdown";
import { roleLabel, TeamChip } from "../teams/TeamChips";
import { teams } from "../../store/teams";
import { flag, setSetting } from "../../store/settings";
import { notify } from "../../store/actions";
import { teamTaskCreation, setTeamTaskCreation, type TeamTaskSource } from "../../store/taskCreation";

/** New task form; Escape retains its private per-project draft. */
export default function TaskCreate(props: { project?: string; sessions?: readonly Session[]; scope: string; backlog: boolean; accessible: boolean; children: JSX.Element }) {
  const [creating, setCreating] = createSignal(false);
  const [draftReview, setDraftReview] = createSignal<boolean>();
  const review = () => draftReview() ?? flag("tasks/reviewBeforeClosing");
  /** The team chosen in this form, for this project only. */
  const [team, setTeam] = createSignal("");
  const [pageTeam, setPageTeam] = createSignal<TeamTaskSource>();
  /** The role and pipeline for the chosen team's new card; "" is the template's default (zerus-63rru.199 B4). */
  const [role, setRole] = createSignal("");
  const [pipeline, setPipeline] = createSignal("");
  createEffect(on(team, () => { setRole(""); setPipeline(""); }, { defer: true }));
  const [refusal, setRefusal] = createSignal("");
  /** A card the command line created and the team's queue did not take: the
   * task exists, so the way on is Send to team for that task, never a new card. */
  const recovery = createRecovery();
  // A notice belongs to its form's project: leaving the project retires it,
  // and a later reply of its Send is then only told. A disposed form takes its
  // notice with it.
  createEffect(on(() => props.project, () => recovery.dismiss(), { defer: true }));
  let field!: HTMLInputElement;
  let description: HTMLTextAreaElement | undefined;
  // Only the assignment mode is a preference. A concrete session snapshot
  // belongs to this draft and is rechecked before it can become a target.
  const [picked, setPicked] = createSignal<Session | null>();
  const current = () => { const s = selected(); return taskCandidate(s) ? s : undefined; };
  const executor = () => picked() === undefined
    ? flag("tasks/assignToActivity") ? current() : undefined
    : picked() ?? undefined;
  const chooseExecutor = (session?: Session) => {
    setPicked(session ? { ...session } : null);
    setRefusal("");
    void setSetting("tasks/assignToActivity", !!session).then(saved => {
      if (!saved) notify("error", tr("Could not save the assignment preference for future tasks."));
    });
  };
  const [backlog, setBacklog] = createSignal(props.backlog);
  createEffect(on(() => [props.project, props.backlog] as const, () => setBacklog(props.backlog)));
  /** The project's teams on the list's first page, while the preview is on: the card can join one's queue. */
  const teamChoices = createMemo(() => {
    const rows = teams.list()?.teams ?? [], current = pageTeam()?.bar ?? teams.team?.()?.bar;
    // The open board may be beyond the bounded list page or chooser limit.
    const listed = current && rows.find((row) => row.id === current.id);
    const preferred = current && current.project === props.project
      ? listed && listed.revision > current.revision ? listed : { ...current, home: listed?.home || current.home || "" } : undefined;
    return taskTeamChoices(teams.available(), preferred ? [preferred, ...rows.filter((row) => row.id !== preferred.id)] : rows, props.project);
  });
  createEffect(on(() => [props.project, props.accessible] as const, ([project, accessible]) => { setCreating(false); newCard.follow(project && accessible ? { project, task: "", mode: "new_card" } : undefined); }));
  onCleanup(() => newCard.follow());
  const view = () => newCard.view()?.project === props.project ? newCard.view() : undefined;
  const content = () => !!view()?.description || !!view()?.files?.length;
  const hasDetails = () => content() || !!view()?.manual;
  const richTeam = () => !!team() && content() && !view()?.recovery;
  // A choice belongs to the form's project and to a new card: another project,
  // lost access, Teams going off or a reserved card clear it.
  // Compared by value: an edit of the title is a new view of the same card and keeps the choice.
  const binding = createMemo(() => JSON.stringify([props.project ?? "", props.accessible, teams.available() ?? null, view()?.handle ?? null, !!view()?.recovery]));
  createEffect(on(binding, () => { setTeam(""); setPageTeam(undefined); setRefusal(""); }, { defer: true }));
  createEffect(() => {
    const request = teamTaskCreation();
    if (!request) return;
    if (request.project !== props.project || !props.accessible) { setTeamTaskCreation(undefined); return; }
    // Opening may still expose the old handle while its draft save settles.
    // Apply the choice only after the active handle's binding has settled;
    // recovery retains its original team.
    if (newCard.opening() || !view()?.handle) return;
    const recovering = !!view()?.recovery;
    if (!recovering && (view()?.manual || review())) {
      setCreating(true);
      setRefusal(tr("A task with required review must be sent by the team lead."));
      setTeamTaskCreation(undefined);
      return;
    }
    if (!recovering && hasDetails()) {
      setCreating(true);
      setRefusal(tr("Finish the current task draft before creating a team task."));
      setTeamTaskCreation(undefined);
      return;
    }
    setPageTeam(recovering ? undefined : request.fromPage);
    setCreating(true); setTeam(recovering ? "" : request.team); setRefusal("");
    setTeamTaskCreation(undefined);
  });
  /** Routing comes from this team's open workspace or its one-form handoff. */
  const routing = createMemo(() => {
    const chosen = team(), open = teams.team?.(), fromPage = pageTeam();
    const source = open?.bar.id === chosen ? open : fromPage?.bar.id === chosen ? fromPage : undefined;
    return source?.routing_pipelines?.length ? source.routing_pipelines : undefined;
  });
  const roles = createMemo(() => [...new Set((routing() ?? []).map((choice) => choice.role))]);
  const pipelines = createMemo(() => (routing() ?? []).filter((choice) => choice.role === role()));
  /** A reserved card keeps the destination it was reserved with. */
  const reserved = () => view()?.recovery ? view()?.team ?? "" : undefined;
  const reservedName = () => teamChoices().find((candidate) => candidate.id === reserved())?.label ?? reserved() ?? "";
  // A new view is published on every keystroke and autosave. Only opening
  // a form or loading a different draft may move focus to its title.
  const handle = createMemo(() => view()?.handle);
  createEffect(on(handle, () => {
    setPicked(undefined);
    const restored = view()?.text || hasDetails() || view()?.recovery;
    setDraftReview(restored ? !!view()?.manual : undefined);
    if (restored) setCreating(true);
  }));
  createEffect(on([creating, handle], ([shown, draft]) => {
    if (shown && draft != null) queueMicrotask(() => {
      if (creating() && handle() === draft && document.activeElement !== description) field?.focus();
    });
  }));
  const submit = async () => {
    const project = props.project; if (!project || newCard.locked() || !view()?.text.trim() && !view()?.recovery) return;
    // Recovery sends the reserved card as it was reserved; a new card takes
    // only a team the form still offers for this project.
    const chosen = view()?.recovery ? "" : team();
    if (chosen && !teamChoices().some((candidate) => candidate.id === chosen)) {
      setTeam(""); setRefusal(tr("The chosen team is no longer offered for this project. Nothing was sent."));
      return;
    }
    if (chosen && (view()?.manual || draftReview() === true)) {
      setRefusal(tr("A task with required review must be sent by the team lead."));
      return;
    }
    const separate = richTeam();
    if (separate && role()) {
      setRefusal(tr("Select Template default to create this task with its files and description. Route it after sending."));
      return;
    }
    setRefusal(""); recovery.dismiss();
    const name = teamChoices().find((candidate) => candidate.id === chosen)?.label ?? chosen;
    const route = chosen && routing() && role() && pipeline() ? { role: role(), pipeline: pipeline() } : undefined;
    const teamCard = !!chosen || !!reserved();
    const target = chosen ? selected() : view()?.recovery ? undefined : executor();
    if (!chosen && target && picked()) {
      const row = current()?.key === target.key ? current() : props.sessions?.find(s => s.key === target.key);
      if (!taskCandidate(row) || taskSessionKey(row) !== taskSessionKey(target)) {
        setRefusal(tr("The selected session changed. Choose a session again or leave the task unassigned."));
        return;
      }
    }
    // The title-only native queue route cannot carry a rich payload. Reserve
    // one ordinary unassigned card, then offer a separate guarded send using
    // its exact returned UUID. Never send or infer a destination on recovery.
    const created = separate ? await createCard(project, false)
      : route ? await createCard(project, false, target, chosen, route)
      : await createCard(project, chosen ? false : backlog(), target, chosen || undefined);
    if (created && props.project === project) {
      // The answer settles this submit only: its project's card, and the team
      // choice it sent, never one the person made meanwhile.
      setCreating(false); setDraftReview(undefined); setPicked(undefined);
      if (team() === chosen) { setTeam(""); setPageTeam(undefined); }
      const done = newCard.view();
      const id = done?.project === project ? done.created : undefined, refused = done?.not_queued;
      if (id && refused && refused.task === id && (!chosen || refused.team === chosen)) recovery.show({ project, task: id, team: refused.team, name: refused.team === chosen ? name : teamChoices().find((candidate) => candidate.id === refused.team)?.label ?? refused.team, reason: refused.reason, code: refused.code ?? "" });
      if (id && separate) {
        recovery.show({ project, task: id, team: chosen, name, reason: "", awaitingSend: true });
      } else if (id) teamCard ? requestTaskDescription(project, id) : openTask(project, id);
    }
  };
  const locked = () => newCard.locked() || !!view()?.read_only;
  const change = (description: string) => {
    const card = view();
    if (card && !locked()) newCard.edit(card.text, card.position, card.anchor, { description, manual: !team() && review() });
  };
  // An attachment can be the first edit. Apply the choice once there is
  // content, without turning a remembered preference into an empty draft.
  createEffect(() => {
    const card = view();
    if (!creating() || !card || locked() || team() || card.recovery) return;
    if (!card.text && !hasDetails()) return;
    // A settings update from another window applies to the next task.
    if (draftReview() === undefined) setDraftReview(review());
    if (!!card.manual !== review()) change(card.description ?? "");
  });
  const paste = async (e: ClipboardEvent) => {
    if (reserved() || locked()) return;
    const target = e.target instanceof HTMLTextAreaElement ? e.target : undefined;
    const draft = handle(), tail = target ? target.value.length - target.selectionEnd : 0;
    const attached = newCard.attach(e, target);
    if (!attached || !await attached || !target || handle() !== draft || !description?.isConnected
        || document.activeElement !== description) return;
    // Insertion replaces the selected text and preserves the UTF-16 suffix.
    // TextArea can replace its DOM node when WebKit refuses a native edit.
    const caret = description.value.length - tail;
    description.setSelectionRange(caret, caret);
  };
  const hide = () => { setCreating(false); void newCard.flush().catch(() => {}); };
  const closeOnly = () => !view() || view()?.blocked || view()?.read_only || view()?.recovery;
  const cancel = async () => {
    if (newCard.opening() || newCard.busy()) return;
    if (closeOnly()) { hide(); return; }
    const draft = handle();
    setRefusal("");
    if (!await newCard.discard() || handle() !== draft) return;
    setCreating(false);
    setDraftReview(undefined);
    setTeam(""); setPageTeam(undefined);
    setBacklog(props.backlog); setPicked(undefined);
  };
  return <><div class="tk-head">
    <span class="tk-scope ell" title={props.scope}>{props.scope}</span>
    <button class="btn small primary add" aria-label={tr("New task")} title={tr("New task")} disabled={!props.project || !props.accessible} aria-expanded={creating()}
      onClick={() => { if (creating()) field?.focus(); else setCreating(true); }}><Icon name="plus" size={14} />{tr("New task")}</button>{props.children}
  </div>
  <Show when={creating() && props.project}>
    <div class="tk-create" role="group" aria-label={tr("New task")} onKeyDown={e => {
      if (e.isComposing || e.defaultPrevented) return;
      if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); hide(); }
      if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); void submit(); }
    }} onPaste={paste}
      onDragOver={e => { if (!reserved() && e.dataTransfer?.types.includes("Files")) e.preventDefault(); }}
      onDrop={e => { if (!reserved() && !locked()) void newCard.attach(e); }}>
    <TextInput ref={field} class="field tk-newtitle" maxlength={512} placeholder={tr("Task title")} aria-label={tr("New task title")} data-shortcut-context="none" value={view()?.text ?? ""} disabled={!!view()?.blocked} readOnly={newCard.opening() || newCard.busy() || view()?.read_only}
      onInput={(e) => newCard.edit(e.currentTarget.value, e.currentTarget.selectionEnd ?? 0, e.currentTarget.selectionStart ?? 0, { manual: !team() && review() })} onBlur={() => void newCard.flush().catch(() => {})}
      onKeyDown={(e) => { if (e.isComposing) return; if (e.key === "Enter") { e.preventDefault(); void submit(); } }} />
    <Show when={!reserved()}>
      <TextArea ref={description} historyKey={handle()} class="field" rows={3} data-shortcut-context="none"
        aria-label={tr("Task description")} placeholder={tr("Describe the task…")} value={view()?.description ?? ""}
        readOnly={locked()} onInput={e => change(e.currentTarget.value)} />
    </Show>
    <Show when={!team() && !reserved()}>
      <Show when={!view()?.recovery}><div class="tk-choices">
        <Dropdown aria-label={tr("Task stage")} disabled={locked()} value={backlog() ? "backlog" : "todo"}
          options={[{ value: "todo", label: tr("To do") }, { value: "backlog", label: tr("Backlog") }]} onChange={v => setBacklog(v === "backlog")} />
        <TaskSessionSelect sessions={props.sessions ?? []} current={current()} value={executor()}
          disabled={locked()} onChange={chooseExecutor} />
      </div></Show>
      <TaskReviewChoice checked={review()} disabled={locked()} onChange={value => {
        setDraftReview(value);
        void setSetting("tasks/reviewBeforeClosing", value).then(saved => {
          if (!saved) notify("error", tr("Could not save the review preference for future tasks."));
        });
      }} />
    </Show>
    <Show when={creating() && reserved() !== undefined && reserved()}>
      <Dropdown class="field tk-team" aria-label={tr("Team")} title={tr("The reserved card keeps its team")} disabled
        value={reserved()!} onChange={() => {}} options={[{ value: reserved()!, textValue: reservedName(), label: () => <TeamChip name={reservedName()} /> }]} />
    </Show><Show when={creating() && reserved() === undefined && teamChoices().length}>
      <Dropdown class="field tk-team" aria-label={tr("Team")} title={tr("Send the new task to a team's queue")}
        disabled={locked() || (!team() && review()) || !!view()?.manual} value={team()} onChange={(value) => { setTeam(value); setRefusal(""); }} options={[{ value: "", label: tr("No team") }, ...teamChoices().map((candidate) => ({ value: candidate.id, textValue: candidate.label, label: () => <TeamChip name={candidate.label} /> }))]} />
    </Show><Show when={creating() && reserved() === undefined && routing()}>
      <Dropdown class="field tk-team-role" data-new-task-role aria-label={tr("Role")} value={role()}
        onChange={value => { setRole(value); setPipeline(pipelines()[0]?.id ?? ""); }}
        options={[{ value: "", label: tr("Template default") }, ...roles().map(id => ({ value: id, label: roleLabel(id) || id }))]} />
      <Dropdown class="field tk-team-pipeline" data-new-task-pipeline aria-label={tr("Pipeline")} value={pipeline()} disabled={!role()}
        onChange={setPipeline} options={!role() ? [{ value: "", label: tr("Template default") }] : pipelines().map(c => ({ value: c.id, label: c.name || c.id }))} />
    </Show>
    <Show when={richTeam()}>
      <span class="dim" data-team-content-hint>{role()
        ? tr("Select Template default to create this task with its files and description. Route it after sending.")
        : tr("Create the task with its description and files first. Then send that task to the team.")}</span>
    </Show>
    <Show when={!team() && review() && teamChoices().length > 0 && !view()?.recovery}>
      <span class="dim">{tr("A task with required review must be sent by the team lead.")}</span>
    </Show>
    <div class="tk-create-actions">
      <Show when={!reserved()}>
        <TaskAttachments handle={handle()} files={view()?.files ?? []} locked={locked()}
          pick={() => void newCard.pick()} remove={index => void newCard.remove(index)} />
      </Show>
      <span class="grow" />
      <button class="btn small ghost" disabled={newCard.opening() || newCard.busy()} onClick={() => void cancel()}>
        {closeOnly() ? tr("Close") : tr("Cancel")}</button>
      <button class="btn small primary" disabled={!!(richTeam() && role()) || newCard.locked() || !view()?.text.trim() && !view()?.recovery} onClick={() => void submit()}>
        {view()?.recovery ? tr("Recover task") : tr("Create task")}</button>
    </div>
    </div>
  </Show>
    <Show when={(refusal() || newCard.error()) && creating()}><div class="tk-create-error" role="alert">{refusal() || newCard.error()}</div></Show>
    <Show when={recovery.notice()?.project === props.project ? recovery.notice() : undefined}>{(created) => <div class={created().awaitingSend ? "notice" : "tk-create-error"} role={created().awaitingSend ? "status" : "alert"} data-not-queued>
      <span>{created().awaitingSend
        ? tr("Task created. Send it to %1?", created().name)
        : queueRefused(created())
        ? tr("The task was created, but %1 did not queue it: %2", created().name, created().reason)
        : tr("The task was created; whether %1 queued it is not known. Send to team queues it now, and never twice.", created().name)}</span>{" "}
      <Show when={!recovery.row() && recovery.reading().state === "reading"}><span class="dim" role="status" data-recovery-reading>{tr("Reading the task…")}</span>{" "}</Show>
      <Show when={!recovery.row() ? recovery.reading() : undefined}>{(answer) => <Show when={answer().state === "failed"}>
        <span data-recovery-unread>{tr("The task could not be read: %1", (answer() as { reason: string }).reason)}</span>{" "}
        <button type="button" class="btn small" onClick={() => recovery.readAgain()}>{tr("Read again")}</button>{" "}
      </Show>}</Show>
      <Show when={recovery.refusal()}><span data-recovery-refusal>{recovery.refusal()}</span>{" "}</Show>
      <Show when={created().awaitingSend}>
        <button type="button" class="btn small" onClick={() => openTask(created().project, created().task)}>{tr("Open task")}</button>
      </Show>
      <button type="button" class="btn small" disabled={!recovery.row() || recovery.sending() || (created().awaitingSend && !teams.available())} aria-busy={!recovery.row() || recovery.sending() ? "true" : undefined}
        title={!recovery.row() ? tr("Reading the task…") : undefined} onClick={() => void recovery.send()}>{tr("Send to team")}</button>{" "}
      <button type="button" class="btn small" onClick={() => recovery.dismiss()}>{tr("Dismiss")}</button>
    </div>}</Show></>;
}
