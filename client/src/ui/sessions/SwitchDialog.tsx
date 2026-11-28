import { Show, createEffect, createMemo, createSignal, on, onMount } from "solid-js";
import { Icon } from "../lib/icons";
import { TextInput } from "../lib/TextField";
import { Dropdown } from "../lib/Dropdown";
import { AgentTile } from "./SessionCard";
import type { ActionRow } from "./actions-ui";
import { tagProblem } from "./actions-ui";
import { notify, perform } from "../../store/actions";
import { accountsPage, loadAccounts } from "../../store/accounts";
import { agentKind, catalog } from "../../store/catalog";
import { SWITCH_AGENTS, agentLabel, defaultTag, initialAccount, switchAccounts } from "./switch-ui";
import { tr } from "../../i18n";

/**
 * Switch (`hgs switch`): a new session in the same folder with the agent and
 * account chosen here, whose first message tells it to study what this
 * session's agent did. This session is archived unless the box is cleared.
 */
export default function SwitchDialog(props: { row: ActionRow; close(): void }) {
  const current = props.row.cmd ?? "";
  const currentAccount = catalog.rows[props.row.key]?.accountId ?? "";
  const [tag, setTag] = createSignal(defaultTag(props.row.name));
  const [agent, setAgent] = createSignal<string>(SWITCH_AGENTS.find((a) => a === current) ?? SWITCH_AGENTS[0]);
  const accounts = createMemo(() => switchAccounts(accountsPage(), props.row.computer, agent(), { agent: current, account: currentAccount }));
  const [account, setAccount] = createSignal("");
  const [archive, setArchive] = createSignal(true);
  onMount(() => { void loadAccounts(); });
  createEffect(on(accounts, (list) => {
    if (!list.some((a) => a.id === account() && !a.signedOut)) setAccount(initialAccount(list) || list[0]?.id || "");
  }));
  // The session's own agent needs another account; another agent may use its
  // default unless every account listed for it is signed out.
  const reading = () => accountsPage().loading && !accounts().length;
  const usable = () => accounts().some((a) => !a.signedOut);
  const refusal = () => reading() || usable() ? ""
    : agent() === current ? tr("%1 has no other account on this computer.", agentLabel(agent()))
    : accounts().length ? tr("%1 has no signed-in account on this computer.", agentLabel(agent())) : "";
  const accountOptions = () => reading() ? [{ value: "", label: tr("Reading accounts…"), disabled: true }]
    : accounts().length ? accounts().map((a) => ({ value: a.id, label: a.signedOut ? tr("%1 (signed out)", a.label) : a.label, disabled: a.signedOut }))
    : agent() === current ? [] : [{ value: "", label: tr("Default account") }];
  const problem = () => tagProblem(tag());
  const blocked = () => !!problem() || reading() || !!refusal();
  const submit = (event: Event) => {
    event.preventDefault();
    if (blocked()) return;
    props.close();
    notify("info", tr("Starting %1 for %2…", agentLabel(agent()), props.row.name));
    void perform(props.row, { kind: "switch", agent: agent(), account_id: account() || null, tag: tag(), archive: archive() });
  };
  return (
    <form onSubmit={submit}>
      <div class="dlg-head"><Icon name="user-round-cog" size={18} class="accent" />
        <h2 id="action-dlg-title">{tr("Switch agent or account")}</h2><span class="grow" />
        <button type="button" class="icon-btn" title={tr("Close")} aria-label={tr("Close")} onClick={props.close}><Icon name="x" size={15} /></button></div>
      <div class="dlg-body">
        <p class="muted">{tr("A new session continues this work in the same folder. Its agent first studies what this session's agent did.")}</p>
        <div class="form-row"><label for="switch-tag">{tr("New session name")}</label>
          <TextInput id="switch-tag" class="field" data-initial autofocus value={tag()} onInput={(event) => setTag(event.currentTarget.value)} /></div>
        <Show when={problem()}><div class="hint dlg-error">{problem()}</div></Show>
        <div class="form-row"><label for="switch-agent">{tr("Agent")}</label>
          <Dropdown id="switch-agent" class="field" value={agent()} onChange={setAgent}
            options={SWITCH_AGENTS.map((a) => ({ value: a, textValue: agentLabel(a), label: () => <><AgentTile agent={agentKind(a)} size={20} /><span>{agentLabel(a)}</span></> }))} /></div>
        <div class="form-row"><label for="switch-account">{tr("Account")}</label>
          <Dropdown id="switch-account" class="field" value={account()} onChange={setAccount} options={accountOptions()} /></div>
        <Show when={refusal()}><div class="hint dlg-error">{refusal()}</div></Show>
        <label class="check-row"><input type="checkbox" checked={archive()} onChange={(event) => setArchive(event.currentTarget.checked)} /> {tr("Archive original session")}</label>
      </div>
      <div class="dlg-foot"><span class="spacer" /><button type="button" class="btn" onClick={props.close}>{tr("Cancel")}</button>
        <button type="submit" class="btn primary" disabled={blocked()}>{tr("Switch")}</button></div>
    </form>
  );
}
