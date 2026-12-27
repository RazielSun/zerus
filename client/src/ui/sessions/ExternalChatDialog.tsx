import { createEffect, createMemo, createSignal, mapArray, Match, onCleanup, onMount, Show, Switch } from "solid-js";
import { Portal } from "solid-js/web";
import { availableMessengers } from "../../extensions/messaging";
import { tr } from "../../i18n";
import { createChatView, setChatTarget, type ChatTarget } from "../../store/externalChat";
import { Dropdown } from "../lib/Dropdown";
import { AccessButton } from "./ChatAccess";
import { Icon } from "../lib/icons";

export default function ExternalChatDialog(props: ChatTarget) {
  const clients = mapArray(availableMessengers, provider => ({
    provider, ...createChatView(provider, props.selection),
  }));
  const [picked, setPicked] = createSignal<string>();
  const configured = () => clients().filter(c => c.view()?.account);
  const integrations = () => configured().map(c => ({ value: c.provider.id, label: tr(c.provider.settings.label) }));
  const current = createMemo(() => clients().find(c => c.view()?.binding || c.view()?.pending)
    ?? configured().find(c => c.provider.id === picked()) ?? configured()[0] ?? clients()[0]);
  createEffect(() => { if (!current()) setChatTarget(undefined); });
  return <Show when={current()} keyed>{client => {
    const { provider, view, busy, problem, confirming, setConfirming, run } = client;
    const [initialUpdates, setInitialUpdates] = createSignal(false);
    const updateChoice = () => initialUpdates() ? { updates: true } : {};
    createEffect(() => { if (view()?.binding) setInitialUpdates(false); });
    const topic = () => view()?.scope === "project" || view()?.scope === "global";
    const inactive = () => props.inactive || !props.selection.run || !props.selection.conversation;
    let dialog!: HTMLDialogElement;
    const close = () => setChatTarget(undefined);
    onMount(() => dialog.showModal());
    onCleanup(() => dialog.close());
    function settings() {
      close();
      void import("../screens/settings/sections").then(m => m.openSettings(provider.settings.id));
    }
    return <Portal>
      <dialog ref={dialog} class="dlg external-chat" style={{ width: "460px" }} aria-labelledby="external-chat-title"
        onCancel={e => { e.preventDefault(); close(); }}>
        <div class="dlg-head">
          <Icon name="send" size={18} class="accent" />
          <h2 id="external-chat-title">{tr("External Chat")}</h2><span class="grow" />
          <button class="icon-btn" aria-label={tr("Close")} onClick={close}><Icon name="x" size={16} /></button>
        </div>
        <div class="dlg-body">
          <div class="dlg-detail"><bdi>{props.title}</bdi></div>
          <Show when={view()?.account}>
            <Show when={integrations().length > 1} fallback={
              <div class="set-row"><span>{tr(provider.settings.label)}</span><bdi>@{view()?.bot?.name}</bdi></div>
            }>
              <div class="set-row">
                <label for="chat-integration">{tr("Integration")}</label>
                <Dropdown id="chat-integration" class="field" value={provider.id} options={integrations()}
                  disabled={busy() || !!view()?.binding || !!view()?.pending} onChange={setPicked} />
              </div>
              <div class="set-row"><span>{tr("Bot")}</span><bdi>@{view()?.bot?.name}</bdi></div>
            </Show>
          </Show>
          <Switch>
            <Match when={!view()}><Show when={busy()}>{tr("Loading…")}</Show></Match>
            <Match when={!view()?.binding && inactive()}>{tr("Resume this session before connecting an external chat.")}</Match>
            <Match when={!view()?.account}>{tr(provider.connectHint)}</Match>
            <Match when={view()?.binding}>
              <div class="set-row"><span>{topic() ? (view()?.scope === "project" ? tr("Project group") : tr("Shared group")) : tr("Session group")}</span><bdi>{view()?.chat}</bdi></div>
              <Show when={topic()}><p class="dlg-detail">{tr("Disconnecting stops messages in both directions for this session. The topic and its history stay in Telegram.")}</p></Show>
              <div class="set-row"><span>{tr("Status")}</span>
                <strong>{view()?.paused || problem() || view()?.missed_notice ? tr("Needs attention") : tr("Connected")}</strong>
              </div>
              <Show when={provider.id === "messaging.telegram" && view()?.bot}>
                <div class="set-row">
                  <span>{tr("Trusted accounts")}</span>
                  <AccessButton scopeKey={view()!.binding!} selection={props.selection} title={props.title} group={view()!.chat!}
                    bot={view()!.bot!.name} disabled={busy() || confirming()} />
                </div>
              </Show>
              <Show when={view()?.missed_notice}>{notice =>
                <div class="set-row">
                  <span role="alert">{tr("An incoming message was not delivered to this session. Check Activity before resending.")}</span>
                  <button class="btn" disabled={busy() || confirming()} onClick={() => run({ op: "dismiss", key: view()!.binding!, notice: notice() })}>{tr("Dismiss")}</button>
                </div>}
              </Show>
              <Show when={confirming()}><span role="status">{busy() ? tr("Disconnecting…") : tr("Disconnect this session and have the bot leave the group? Chat history will be kept.")}</span></Show>
            </Match>
            <Match when={view()?.pending}>
              <Show when={view()?.group} fallback={<p role="status">{tr(provider.groupHint)}</p>}>
                {group => <div class="set-row"><span>{tr("Group")}</span><strong><bdi>{group()}</bdi></strong></div>}
              </Show>
            </Match>
            <Match when={view()?.suggested && !view()?.problem}>
              <div class="set-row">
                <span>{view()?.suggested?.project ? tr("Project group") : tr("Shared group")}</span>
                <strong><bdi>{view()?.suggested?.title}</bdi></strong>
              </div>
              <p>{tr("Connect this session to its own topic in this group. Only new messages will be shared.")}</p>
              <p class="dlg-detail">{tr("You can also choose a private group without topics for this session alone.")}</p>
            </Match>
            <Match when={view()?.account && !view()?.problem}>{tr(provider.groupHint)}</Match>
          </Switch>
          <Show when={view()?.binding || (view()?.account && !inactive() && !view()?.problem)}>
            <label class="check">
              <input type="checkbox" disabled={busy() || confirming()}
                checked={view()?.binding ? !!view()?.updates : initialUpdates()}
                onChange={event => {
                  const input = event.currentTarget;
                  const key = view()?.binding;
                  if (!key) return setInitialUpdates(input.checked);
                  const enabled = input.checked;
                  input.checked = !!view()?.updates;
                  void run({ op: "updates", key, enabled });
                }} />
              {tr("Send progress updates")}
            </label>
          </Show>
          <Show when={view()?.account && !view()?.binding && !inactive() && !view()?.problem}>
            <p class="dlg-detail">{tr("Everyone in the group can read new messages and agent replies and see attached files. You and trusted accounts can message the agent. Photos and files can include a caption. Limit of 10 MiB per file.")}</p>
          </Show>
          <Show when={(!inactive() || view()?.binding) && problem()}>{issue => <div class="dlg-error" role="alert">{issue()}</div>}</Show>
        </div>
        <div class="dlg-foot">
          <Switch>
            <Match when={!view()}><button class="btn" disabled={busy()} onClick={() => run({ op: "status" })}>{tr("Retry")}</button></Match>
            <Match when={!view()?.binding && inactive()}><button class="btn" onClick={close}>{tr("Close")}</button></Match>
            <Match when={!view()?.account}><button class="btn primary" onClick={settings}>{tr("Open settings")}</button></Match>
            <Match when={view()?.binding}>
              <Show when={confirming()} fallback={
                <button class="btn" disabled={busy()} onClick={() => run({ op: "open", key: view()!.binding! })}>{tr("Open Chat")}</button>
              }>
                <button class="btn" disabled={busy()} onClick={() => setConfirming(false)}>{tr("Cancel")}</button>
              </Show>
              <Show when={topic()} fallback={
                <button class="btn danger" disabled={busy()} onClick={() => confirming()
                  ? void run({ op: "unlink", key: view()!.binding! }) : setConfirming(true)}>{tr("Disconnect")}</button>
              }>
                <button class="btn" disabled={busy()} onClick={() => run({ op: "unlink", key: view()!.binding! })}>{tr("Disconnect session")}</button>
              </Show>
            </Match>
            <Match when={view()?.pending}>
              <button class="btn" disabled={busy()} onClick={() => run({ op: "cancel", ticket: view()!.pending! })}>{tr("Cancel")}</button>
              <button class="btn primary" disabled={busy() || !view()?.group} onClick={() => run({ op: "confirm", ticket: view()!.pending!, ...updateChoice() })}>{tr("Connect")}</button>
            </Match>
            <Match when={view()?.problem}><button class="btn" disabled={busy()} onClick={() => run({ op: "status" })}>{tr("Retry")}</button></Match>
            <Match when={view()?.account}>
              <button class="btn" classList={{ primary: !view()?.suggested }} disabled={busy() || inactive()} onClick={() => run({ op: "select", key: view()!.account! })}>
                {view()?.suggested ? tr("Choose another group…") : tr(provider.selectGroup)}
              </button>
              <Show when={view()?.suggested}>{forum =>
                <button class="btn primary" disabled={busy() || inactive()} onClick={() => run({ op: "export", key: forum().key, ...updateChoice() })}>
                  <bdi>{tr("Connect to “%1”", forum().title)}</bdi>
                </button>}
              </Show>
            </Match>
          </Switch>
        </div>
      </dialog>
    </Portal>;
  }}</Show>;
}
