import { createSignal, For, Match, Show, Switch } from "solid-js";
import type { ChatForum } from "../../../bridge";
import { telegram } from "../../../extensions/messaging/telegram";
import { tr, trNoop } from "../../../i18n";
import { createChatView } from "../../../store/externalChat";
import { grouping, headerOf } from "../../../store/organization";
import { Dropdown } from "../../lib/Dropdown";
import { Icon } from "../../lib/icons";
import { TextInput } from "../../lib/TextField";
import { Actions, Group, Row, ToggleRow } from "./ui";
import "../../styles/telegram.css";

export function TelegramForm() {
  const chat = createChatView(telegram);
  return <div class="tg-setup">
    <Show when={chat.view()?.account} fallback={<ConnectBot chat={chat} />}>
      <ConnectedBot chat={chat} />
    </Show>
    <Show when={chat.problem()}>{issue => <p role="alert" class="dlg-error">{issue()}</p>}</Show>
  </div>;
}

type Chat = ReturnType<typeof createChatView>;
const projectName = (id: string) => headerOf(id)?.name ?? tr("Unavailable project");

function ConnectBot(props: { chat: Chat }) {
  const { view, busy, run } = props.chat;
  const [token, setToken] = createSignal("");
  function connect() {
    const value = token().trim();
    if (busy() || !value) return;
    setToken("");
    void run({ op: "connect", token: value });
  }
  return <Group>
    <Switch>
      <Match when={!view()}>
        <Show when={busy()} fallback={<button class="btn" onClick={() => run({ op: "status" })}>{tr("Retry")}</button>}>
          <p class="set-hint">{tr("Loading…")}</p>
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
  </Group>;
}

function ConnectedBot(props: { chat: Chat }) {
  const { view, busy, problem, tested, confirming, setConfirming, run } = props.chat;
  const [manage, setManage] = createSignal(false);
  return <>
    <Group>
      <div class="tg-line tg-bot">
        <span class="tg-logo">{telegram.badge()}</span>
        <div class="tg-copy">
          <strong dir="ltr">@{view()?.bot?.name}</strong>
          <span class="tg-status" role="status">
            <Show when={!problem() || view()?.pending} fallback={tr("Needs attention")}>
              <Icon name="check" size={14} />{tested() ? tr("Connection successful") : tr("Bot connected")}
            </Show>
          </span>
        </div>
        <Show when={!view()?.pending && !confirming()}>
          <button class="btn ghost" aria-expanded={manage()} disabled={busy()} onClick={() => setManage(!manage())}>
            {tr("Manage bot")}<Icon name="chevron-down" />
          </button>
        </Show>
      </div>
      <Show when={manage()}>
        <Show when={confirming()} fallback={
          <Actions>
            <button class="btn" disabled={busy()} onClick={() => run({ op: "test" })}>{tr("Test connection")}</button>
            <button class="btn" disabled={busy()} onClick={() => setConfirming(true)}>{tr("Disconnect bot")}</button>
          </Actions>
        }>
          <p role="status">{busy() ? tr("Disconnecting…") : tr("Disconnect every session and remove the saved token from this computer?")}</p>
          <Actions>
            <button class="btn" disabled={busy()} onClick={() => setConfirming(false)}>{tr("Cancel")}</button>
            <button class="btn danger" disabled={busy()} onClick={() => run({ op: "disconnect", key: view()!.account! })}>{tr("Disconnect bot")}</button>
          </Actions>
        </Show>
      </Show>
    </Group>
    <Show when={!confirming()}>
      <Show when={view()?.pending} fallback={<Destinations chat={props.chat} onPick={() => setManage(false)} />}>
        <PairGroup chat={props.chat} />
      </Show>
    </Show>
  </>;
}

function PairGroup(props: { chat: Chat }) {
  const { view, busy, run } = props.chat;
  const project = () => view()?.forum_project ?? null;
  const scope = () => project() === null ? tr("All projects") : projectName(project()!);
  const previous = () => view()?.forums?.find(f => f.project === project());
  return <Group class="tg-pair">
    <div class="tg-copy" role="status">
      <Show when={view()?.group} fallback={<>
        <h3>{tr("Finish choosing a group in Telegram")}</h3>
        <strong><bdi>{scope()}</bdi></strong>
        <ol>
          <li>{tr("Select a private group with topics enabled.")}</li>
          <li>{tr("Give the bot permission to manage topics.")}</li>
          <li>{tr("Return here to confirm the group.")}</li>
        </ol>
      </>}>
        {title => <>
          <h3>{tr("Confirm the Telegram group")}</h3>
          <div class="tg-route"><bdi>{scope()}</bdi><Icon name="arrow-right" /><strong><bdi>{title()}</bdi></strong></div>
          <Show when={previous()}>{old =>
            <p>{tr("This replaces %1 for new exports. Existing sessions keep their groups.", old().title)}</p>}
          </Show>
          <p class="tg-notice"><Icon name="lock" />{tr("Everyone in this group can read exported messages and files.")}</p>
          <p>{view()?.automatic ? tr("New sessions will be exported automatically.")
            : tr("After linking, add sessions manually or turn on automatic export.")}</p>
        </>}
      </Show>
    </div>
    <Actions>
      <button class="btn" disabled={busy()} onClick={() => run({ op: "cancel", ticket: view()!.pending! })}>{tr("Cancel")}</button>
      <Show when={view()?.group} fallback={
        <button class="btn" disabled={busy()} onClick={() => run({ op: "select_forum", key: view()!.account!, project: project() })}>
          {tr("Open Telegram again")}<Icon name="external-link" />
        </button>
      }>
        <button class="btn primary" disabled={busy()} onClick={() => run({ op: "confirm", ticket: view()!.pending! })}>
          {tr("Use group")}
        </button>
      </Show>
    </Actions>
  </Group>;
}

function Destinations(props: { chat: Chat; onPick: () => void }) {
  const { view, busy, run } = props.chat;
  const forums = () => view()?.forums ?? [];
  const shared = () => forums().find(f => f.project === null);
  const projects = () => forums().filter(f => f.project !== null);
  const available = () => grouping().headers.filter(h => h.accessible && !projects().some(f => f.project === h.id));
  const [adding, setAdding] = createSignal(false);
  const [project, setProject] = createSignal("");
  const [removeKey, setRemoving] = createSignal<string>();
  const removing = () => forums().find(f => f.key === removeKey())?.key;
  const eligible = () => available().some(h => h.id === project());
  function choose(id: string | null) {
    props.onPick();
    void run({ op: "select_forum", key: view()!.account!, project: id });
  }

  function Destination(row: { forum: ChatForum }) {
    const name = () => row.forum.project ? projectName(row.forum.project) : tr("All projects");
    const inherits = () => row.forum.project && shared();
    return <div class="tg-saved">
      <div class="tg-line">
        <div class="tg-route">
          <bdi>{name()}</bdi><Icon name="arrow-right" /><strong><bdi>{row.forum.title}</bdi></strong>
        </div>
        <Show when={removing() !== row.forum.key}>
          <div class="tg-buttons">
            <Show when={!row.forum.project || headerOf(row.forum.project)?.accessible}>
              <button class="btn" disabled={busy()} aria-label={tr("Change group for %1", name())} onClick={() => choose(row.forum.project)}>
                {tr("Change group")}<Icon name="external-link" />
              </button>
            </Show>
            <button class="btn ghost" disabled={busy()} aria-label={tr("Unlink %1", row.forum.title)}
              onClick={() => { setAdding(false); setRemoving(row.forum.key); }}>{tr("Unlink")}</button>
          </div>
        </Show>
      </div>
      <Show when={removing() === row.forum.key}>
        <p role="status">{inherits() ? tr("New exports for this project will go to %1. Existing sessions keep their groups.", shared()!.title)
          : tr("Stop using this group for new exports? Existing sessions keep their groups.")}</p>
        <Actions>
          <button class="btn" disabled={busy()} onClick={() => setRemoving(undefined)}>{tr("Cancel")}</button>
          <button class="btn" disabled={busy()} onClick={() => run({ op: "remove_forum", key: row.forum.key })}>{tr("Unlink group")}</button>
        </Actions>
      </Show>
    </div>;
  }

  return <>
    <Group class="tg-groups">
      <Show when={!forums().length}>
        <p class="tg-intro">{tr("Use a private Telegram group with topics enabled. When prompted, let the bot manage topics.")}</p>
      </Show>
      <section>
        <div class="tg-line">
          <div class="tg-copy">
            <h3><Icon name="layers" size={17} />{tr("Shared group for all projects")}</h3>
            <p>{tr("Each session gets its own topic, named “Project: Session”.")}</p>
            <Show when={!shared()}><p>{tr("No group selected")}</p></Show>
          </div>
          <Show when={!shared() && !adding() && !removing()}>
            <button class="btn" classList={{ primary: !forums().length }} disabled={busy()} onClick={() => choose(null)}>
              {tr("Choose group in Telegram")}<Icon name="external-link" />
            </button>
          </Show>
        </div>
        <Show when={shared()}>{forum => <Destination forum={forum()} />}</Show>
      </section>
      <section>
        <div class="tg-line">
          <div class="tg-copy">
            <h3><Icon name="folder" size={17} />{tr("Project groups")}</h3>
            <p>{tr("A project can use its own group instead. Topics use just the session name.")}</p>
          </div>
          <Show when={!adding() && !removing() && (available().length || !projects().length)}>
            <button class="btn" disabled={busy()} onClick={() => { setProject(""); setAdding(true); }}>
              <Icon name="plus" />{tr("Add project group")}
            </button>
          </Show>
        </div>
        <Show when={adding()}>
          <div class="tg-project">
            <Show when={available().length} fallback={<p role="status">{grouping().loaded ? tr("No other projects are available.") : tr("Loading projects…")}</p>}>
              <label for="telegram-project">{tr("Zerus project")}</label>
              <Dropdown id="telegram-project" value={eligible() ? project() : ""} disabled={busy()}
                options={[{ value: "", label: tr("Choose a project"), disabled: true }, ...available().map(h => ({ value: h.id, label: h.name }))]}
                onChange={setProject} />
            </Show>
            <div class="tg-buttons">
              <button class="btn ghost" disabled={busy()} onClick={() => setAdding(false)}>{tr("Cancel")}</button>
              <Show when={eligible()}>
                <button class="btn primary" disabled={busy()} onClick={() => choose(project())}>
                  {tr("Choose group in Telegram")}<Icon name="external-link" />
                </button>
              </Show>
            </div>
          </div>
        </Show>
        <For each={projects()}>{forum => <Destination forum={forum} />}</For>
      </section>
    </Group>
    <Show when={forums().length} fallback={
      <div class="tg-copy tg-single">
        <h3>{tr("Prefer a separate group for one session?")}</h3>
        <p>{tr("Open the session menu → External Chat → Select Telegram Group. Choose a private group without topics.")}</p>
      </div>
    }>
      <Group>
        <ToggleRow label={trNoop("Automatically export new sessions")} checked={!!view()?.automatic}
          disabled={busy()} onChange={enabled => run({ op: "automatic", key: view()!.account!, enabled })}
          hint={shared() ? tr("Applies to new sessions started here in all projects. Project groups take priority.")
            : tr("Applies only to new sessions started here in projects with a group above.")} />
        <div class="tg-manual">
          <strong>{view()?.automatic ? tr("Export an existing session") : tr("Export a session manually")}</strong>
          <p>{tr("Session menu → External Chat → Add session to export")}</p>
        </div>
      </Group>
    </Show>
  </>;
}
