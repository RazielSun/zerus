import { createEffect, createMemo, createSignal, mapArray, Match, onCleanup, onMount, Show, Switch } from "solid-js";
import { Portal } from "solid-js/web";
import { availableMessengers } from "../../extensions/messaging";
import { tr } from "../../i18n";
import { createChatView, scopeLabel, setChatTarget, type ChatTarget } from "../../store/externalChat";
import { Dropdown } from "../lib/Dropdown";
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
      <dialog ref={dialog} class="dlg" style={{ width: "460px" }} aria-labelledby="external-chat-title"
        onCancel={e => { e.preventDefault(); close(); }}>
        <div class="dlg-head">
          <Icon name="send" size={18} class="accent" />
          <h2 id="external-chat-title">{tr("External Chat")}</h2><span class="grow" />
          <button class="icon-btn" aria-label={tr("Close")} onClick={close}><Icon name="x" size={16} /></button>
        </div>
        <div class="dlg-body">
          <div class="dlg-detail"><bdi>{props.title}</bdi></div>
          <Show when={view()?.account}>
            <div class="set-row">
              <label for="chat-integration">{tr("Integration")}</label>
              <Dropdown id="chat-integration" class="field" value={provider.id} options={integrations()}
                disabled={busy() || !!view()?.binding || !!view()?.pending} onChange={setPicked} />
            </div>
            <div class="set-row"><span>{tr("Bot")}</span><bdi>@{view()?.bot?.name}</bdi></div>
          </Show>
          <Switch>
            <Match when={!view()}><Show when={busy()}>{tr("Loading…")}</Show></Match>
            <Match when={!view()?.binding && inactive()}>{tr("Resume this session before connecting an external chat.")}</Match>
            <Match when={!view()?.account}>{tr(provider.connectHint)}</Match>
            <Match when={view()?.binding}>
              <div class="set-row"><span>{scopeLabel(view()?.scope ?? "session")}</span><bdi>{view()?.chat}</bdi></div>
              <Show when={topic()}><p class="dlg-detail">{tr("Disabling export keeps the topic and other sessions. Disable it first to choose a separate group.")}</p></Show>
              <div class="set-row"><span>{tr("Status")}</span>
                <strong>{view()?.paused || problem() || view()?.missed_notice ? tr("Needs attention") : tr("Connected")}</strong>
              </div>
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
                <span>{scopeLabel(view()?.suggested?.project ? "project" : "global")}</span>
                <strong><bdi>{view()?.suggested?.title}</bdi></strong>
              </div>
              <p class="dlg-detail">{tr("The bot will use a dedicated topic for new messages in this session.")}</p>
            </Match>
            <Match when={view()?.account && !view()?.problem}>{tr(provider.groupHint)}</Match>
          </Switch>
          <Show when={view()?.account && !view()?.binding && !inactive() && !view()?.problem}>
            <p class="dlg-detail">{tr("Everyone in the group can read new messages and agent replies and see attached files. Only your messages go to the agent. Photos and files can include a caption. Limit of 10 MiB per file.")}</p>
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
                <button class="btn" disabled={busy()} onClick={() => run({ op: "unlink", key: view()!.binding! })}>{tr("Disable export")}</button>
              </Show>
            </Match>
            <Match when={view()?.pending}>
              <button class="btn" disabled={busy()} onClick={() => run({ op: "cancel", ticket: view()!.pending! })}>{tr("Cancel")}</button>
              <button class="btn primary" disabled={busy() || !view()?.group} onClick={() => run({ op: "confirm", ticket: view()!.pending! })}>{tr("Connect")}</button>
            </Match>
            <Match when={view()?.problem}><button class="btn" disabled={busy()} onClick={() => run({ op: "status" })}>{tr("Retry")}</button></Match>
            <Match when={view()?.account}>
              <button class="btn" classList={{ primary: !view()?.suggested }} disabled={busy() || inactive()} onClick={() => run({ op: "select", key: view()!.account! })}>
                {view()?.suggested ? tr("Separate group") : tr(provider.selectGroup)}
              </button>
              <Show when={view()?.suggested}>{forum =>
                <button class="btn primary" disabled={busy() || inactive()} onClick={() => run({ op: "export", key: forum().key })}>{tr("Add session to export")}</button>}
              </Show>
            </Match>
          </Switch>
        </div>
      </dialog>
    </Portal>;
  }}</Show>;
}
