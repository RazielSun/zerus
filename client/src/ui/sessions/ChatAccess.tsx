import { createSignal, createUniqueId, For, Match, onCleanup, onMount, Show, Switch } from "solid-js";
import { Portal } from "solid-js/web";
import { externalChat, type AccessAction, type ChatAccess, type ChatSelection } from "../../bridge";
import { telegram } from "../../extensions/messaging/telegram";
import { tr } from "../../i18n";
import { chatError } from "../../store/externalChat";
import { Icon } from "../lib/icons";
import "../styles/telegram.css";

type Target = {
  summary?: string; scopeKey: string; count?: number; project?: string | null; selection?: ChatSelection;
  title: string; group: string; bot: string; disabled: boolean; refresh?: () => void;
};

export function AccessButton(props: Target) {
  const [open, setOpen] = createSignal(false);
  return <>
    <button class={props.summary ? "chat-access" : "btn"} disabled={props.disabled}
      aria-label={props.summary ? undefined : tr("Access for %1", props.title)} onClick={() => setOpen(true)}>
      <Icon name="lock" size={props.summary ? 17 : 14} />
      <Show when={props.summary} fallback={<>{tr("Access")}{props.count && props.count > 1 ? " (" + props.count + ")" : ""}</>}>
        <strong>{tr("Who can message the bot")}</strong><span>{props.summary}</span><Icon name="chevron-right" size={15} />
      </Show>
    </button>
    <Show when={open()}><AccessDialog target={props} close={() => { setOpen(false); props.refresh?.(); }} /></Show>
  </>;
}

function AccessDialog(props: { target: Target; close: () => void }) {
  // Pin the destination for the lifetime of this dialog, including Telegram's
  // asynchronous response. A rebind must make the old ticket unusable.
  const { scopeKey: key, project = null, selection, title, group, bot } = props.target;
  const [view, setView] = createSignal<ChatAccess>();
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal("");
  const [manager, setManager] = createSignal(false);
  const [confirm, setConfirm] = createSignal<{ action: AccessAction; prompt: string }>();
  const id = createUniqueId();
  let dialog!: HTMLDialogElement;
  let closed = false, timer: ReturnType<typeof setTimeout> | undefined;
  const request = (action: AccessAction) => externalChat(telegram.id, { op: "access", key, project, action }, selection);
  function cancel(ticket: string) { void request({ kind: "cancel", ticket }).catch(() => undefined); }
  async function run(action: AccessAction, poll = false) {
    if (busy() || closed) return;
    clearTimeout(timer);
    if (!poll) setBusy(true);
    setError("");
    const previous = view()?.ticket;
    try {
      const result = (await request(action)).access;
      if (!result) throw new Error();
      if (closed) {
        if (action.kind === "choose" && result.ticket) cancel(result.ticket);
        return;
      }
      if (poll && previous !== view()?.ticket) return;
      if (poll && previous !== result.ticket) setError(tr("Account selection expired. Choose the account again."));
      if (previous !== result.ticket) setManager(false);
      setView(result);
      setConfirm(undefined);
      if (result.ticket && !result.candidate) timer = setTimeout(() => void run({ kind: "status" }, true), 900);
    } catch (reason) {
      if (!closed) setError(chatError(telegram, reason));
    } finally { if (!poll) setBusy(false); }
  }
  onMount(() => { dialog.showModal(); void run({ kind: "status" }); });
  onCleanup(() => {
    closed = true;
    clearTimeout(timer);
    const ticket = view()?.ticket;
    if (ticket) cancel(ticket);
    dialog.close();
  });
  const help = () => tr("Group admins you authorize can reply to a member’s message with /allow or /revoke to manage guests in that session. Only you can change this list.");
  const who = (p: ChatAccess["owner"]) => <bdi>{p.name} <span dir="ltr">({p.id})</span></bdi>;
  return <Portal>
    <dialog ref={dialog} class="dlg tg-access" aria-labelledby={id} onCancel={e => { e.preventDefault(); props.close(); }}>
      <div class="dlg-head">
        <Icon name="lock" size={17} class="accent" /><h2 id={id}>{tr("Who can message the agent?")}</h2><span class="grow" />
        <button class="icon-btn" aria-label={tr("Close")} onClick={props.close}><Icon name="x" /></button>
      </div>
      <div class="dlg-body">
        <div class="tg-route"><strong><bdi>{title}</bdi></strong><Icon name="arrow-right" /><bdi>{group}</bdi></div>
        <p class="dlg-detail">{tr("Trusted accounts can send messages and forwards with the agent’s current permissions. Everyone in the group can read replies.")}</p>
        <Show when={view()} fallback={<Show when={busy()}><p>{tr("Loading…")}</p></Show>}>{panel => <>
          <Show when={panel().can_inherit && !panel().ticket && !confirm()}>
            <div class="tg-line tg-inherit">
              <span>{panel().inherited ? tr("Using the group list") : tr("Separate access list")}</span>
              <Show when={panel().inherited} fallback={
                <button class="btn" disabled={busy()} onClick={() => setConfirm({ action: { kind: "inherit" }, prompt: tr("Delete this list and use the group list? This can give other accounts access.") })}>{tr("Use group list")}</button>
              }>
                <button class="btn" disabled={busy()} onClick={() => setConfirm({ action: { kind: "customize" }, prompt: tr("Start a separate list with only you? Accounts on the group list will lose access here.") })}>{tr("Use separate list")}</button>
              </Show>
            </div>
          </Show>
          <div class="tg-line tg-member">
            <strong>{who({ ...panel().owner, name: panel().owner.name ? "@" + panel().owner.name : "" })}</strong>
            <span class="tg-status">{tr("Owner")}</span>
          </div>
          <For each={panel().members}>{row => <div class="tg-line tg-member">
            <div class="tg-copy">{who(row.person)}
              <span class="tg-status">{row.manager ? tr("Guest manager") : row.guest ? tr("Session guest") : tr("Trusted account")}</span>
            </div>
            <Show when={!confirm() && !panel().ticket && (!panel().inherited || row.guest)}>
              <div class="tg-buttons">
                <Show when={!row.guest}>
                  <button class="btn ghost" disabled={busy()} onClick={() => setConfirm({ action: {kind: "manage", key: row.key, enabled: !row.manager},
                    prompt: row.manager ? tr("Stop %1 managing guests? Their guests will lose access.", row.person.name) : tr("Let %1 manage session guests?", row.person.name) })}>
                    {row.manager ? tr("Stop managing") : tr("Allow managing guests")}
                  </button>
                </Show>
                <button class="btn ghost" disabled={busy()} onClick={() => setConfirm({ action: {kind: "remove", key: row.key},
                  prompt: tr("Revoke access for %1 and cancel their queued messages?", row.person.name || String(row.person.id)) })}>{tr("Revoke")}</button>
              </div>
            </Show>
          </div>}</For>
          <Switch>
            <Match when={confirm()}>{choice => <>
              <p><bdi>{choice().prompt}</bdi></p>
              <Show when={choice().action.kind === "manage"}><p class="dlg-detail">{help()}</p></Show>
              <div class="tg-buttons">
                <button class="btn primary" disabled={busy()} onClick={() => run(choice().action)}>{tr("Confirm")}</button>
                <button class="btn" disabled={busy()} onClick={() => setConfirm(undefined)}>{tr("Cancel")}</button>
              </div>
            </>}</Match>
            <Match when={panel().ticket}>{ticket => <div class="tg-pick">
              <Show when={panel().candidate} fallback={<p role="status">{tr("Open your private chat with @%1 in Telegram, tap Choose account, then return here.", bot)}</p>}>
                {person => <>
                  <strong>{who(person())}</strong>
                  <label class="check"><input type="checkbox" checked={manager()} onChange={e => setManager(e.currentTarget.checked)} />
                    {tr("Allow managing guests")}
                  </label>
                  <p class="dlg-detail">{help()}</p>
                </>}
              </Show>
              <div class="tg-buttons">
                <Show when={panel().candidate}>
                  <button class="btn primary" disabled={busy()} onClick={() => run({ kind: "confirm", ticket: ticket(), manager: manager() })}>{tr("Grant access")}</button>
                </Show>
                <button class="btn" disabled={busy()} onClick={() => run({ kind: "cancel", ticket: ticket() })}>{tr("Cancel")}</button>
              </div>
            </div>}</Match>
            <Match when={!panel().inherited}>
              <div class="tg-buttons"><button class="btn primary" disabled={busy()} onClick={() => run({ kind: "choose" })}>
                <Icon name="plus" />{tr("Add account via Telegram")}
              </button></div>
            </Match>
          </Switch>
          <Show when={panel().members.some(m => m.manager) && !confirm() && !panel().ticket}><p class="dlg-detail">{help()}</p></Show>
        </>}</Show>
        <Show when={error()}><div role="alert" class="dlg-error">{error()}</div>
          <button class="btn" disabled={busy()} onClick={() => run({ kind: "status" })}>{tr("Retry")}</button></Show>
      </div>
    </dialog>
  </Portal>;
}
