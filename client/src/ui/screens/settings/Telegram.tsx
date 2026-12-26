import { createSignal, Match, Show, Switch } from "solid-js";
import { telegram } from "../../../extensions/messaging/telegram";
import { tr, trNoop } from "../../../i18n";
import { createChatView } from "../../../store/externalChat";
import { TextInput } from "../../lib/TextField";
import { Actions, Row } from "./ui";

export function TelegramForm() {
  const { view, busy, problem, tested, confirming, setConfirming, run } = createChatView(telegram);
  const [token, setToken] = createSignal("");
  function connect() {
    const value = token().trim();
    if (busy() || !value) return;
    setToken("");
    void run({ op: "connect", token: value });
  }
  return <>
    <Switch>
      <Match when={!view()}>
        <Show when={busy()} fallback={<button class="btn" onClick={() => run({ op: "status" })}>{tr("Retry")}</button>}>
          <p class="set-hint">{tr("Loading…")}</p>
        </Show>
      </Match>
      <Match when={view()?.account}>
        <Row label={trNoop("Bot")} hint={tr("Use External Chat in a session menu to connect a private group.")}>
          <strong dir="ltr">@{view()?.bot?.name}</strong>
        </Row>
        <Show when={confirming()} fallback={
          <Actions>
            <button class="btn" disabled={busy()} onClick={() => run({ op: "test" })}>{tr("Test connection")}</button>
            <button class="btn" disabled={busy()} onClick={() => setConfirming(true)}>{tr("Disconnect")}</button>
            <Show when={tested() && !problem()}><span role="status">{tr("Connection successful")}</span></Show>
          </Actions>
        }>
          <p class="set-hint" role="status">{busy() ? tr("Disconnecting…") : tr("Disconnect every session and remove the saved token from this computer?")}</p>
          <Actions>
            <button class="btn" disabled={busy()} onClick={() => setConfirming(false)}>{tr("Cancel")}</button>
            <button class="btn danger" disabled={busy()} onClick={() => run({ op: "disconnect", key: view()!.account! })}>{tr("Disconnect")}</button>
          </Actions>
        </Show>
      </Match>
      <Match when={view()?.pending}>
        <Row label={tr("Confirm @%1", view()?.bot?.name ?? "")}>
          <Show when={view()?.candidate} fallback={<span role="status">{tr("Press Start in Telegram to verify your account.")}</span>}>
            {person => <bdi>{person().name ? "@" + person().name + " " : ""}({person().id})</bdi>}
          </Show>
        </Row>
        <p class="set-hint">{tr("Only confirm your own account. Connecting lets this bot read messages in every group you add it to. Use a dedicated bot.")}</p>
        <Actions>
          <button class="btn" disabled={busy()} onClick={() => run({ op: "cancel", ticket: view()!.pending! })}>{tr("Cancel")}</button>
          <button class="btn primary" disabled={busy() || !view()?.candidate} onClick={() => run({ op: "confirm", ticket: view()!.pending! })}>{tr("Confirm account")}</button>
        </Actions>
      </Match>
      <Match when={view()?.cleanup}>
        <Actions><button class="btn" disabled={busy()} onClick={() => run({ op: "status" })}>{tr("Retry")}</button></Actions>
      </Match>
      <Match when={view()}>
        <Row label={trNoop("Bot token")} for="telegram-token" hint={tr("Create a dedicated bot with /newbot in @BotFather. Its token stays in the system credential store on this computer.")}>
          <TextInput id="telegram-token" type="password" class="field set-wide-field" value={token()} autocomplete="off"
            autocapitalize="none" spellcheck={false} maxLength={150} disabled={busy()} onInput={e => setToken(e.currentTarget.value)}
            onKeyDown={e => { if (e.key === "Enter") connect(); }} />
        </Row>
        <Actions>
          <button class="btn" disabled={busy()} onClick={() => run({ op: "setup" })}>{tr("Open @BotFather")}</button>
          <button class="btn primary" disabled={busy() || !token().trim()} onClick={connect}>{tr("Connect")}</button>
        </Actions>
      </Match>
    </Switch>
    <Show when={problem()}>{issue => <p role="alert" class="dlg-error">{issue()}</p>}</Show>
  </>;
}
