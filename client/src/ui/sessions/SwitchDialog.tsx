import { For, Show, createEffect, createMemo, createSignal, on, onMount } from "solid-js";
import { Icon } from "../lib/icons";
import { TextInput } from "../lib/TextField";
import type { ActionRow } from "./actions-ui";
import { renameParts, tagProblem } from "./actions-ui";
import { notify, perform } from "../../store/actions";
import { accountsPage, loadAccounts } from "../../store/accounts";
import { catalog } from "../../store/catalog";
import { SWITCH_AGENTS, agentLabel, initialAccount, switchAccounts } from "./switch-ui";
import { tr } from "../../i18n";

/**
 * Switch (`hgs switch`): a new session in the same folder with the agent and
 * account chosen here, whose first message tells it to study what this
 * session's agent did. This session is archived unless the box is cleared.
 */
export default function SwitchDialog(props: { row: ActionRow; close(): void }) {
  const current = props.row.cmd ?? "";
  const currentAccount = catalog.rows[props.row.key]?.accountId ?? "";
  const [tag, setTag] = createSignal(renameParts(props.row.name).tag);
  const [agent, setAgent] = createSignal<string>(SWITCH_AGENTS.find((a) => a === current) ?? SWITCH_AGENTS[0]);
  const accounts = createMemo(() => switchAccounts(accountsPage(), props.row.computer, agent()));
  const [account, setAccount] = createSignal("");
  const [archive, setArchive] = createSignal(true);
  onMount(() => { void loadAccounts(); });
  createEffect(on([accounts, agent], ([list, chosen]) => {
    if (!list.some((a) => a.id === account())) setAccount(initialAccount(list, chosen, current, currentAccount));
  }));
  const problem = () => tagProblem(tag());
  const submit = (event: Event) => {
    event.preventDefault();
    if (problem()) return;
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
          <select id="switch-agent" class="field" value={agent()} onChange={(event) => setAgent(event.currentTarget.value)}>
            <For each={SWITCH_AGENTS}>{(a) => <option value={a}>{agentLabel(a)}</option>}</For>
          </select></div>
        <div class="form-row"><label for="switch-account">{tr("Account")}</label>
          <select id="switch-account" class="field" value={account()} onChange={(event) => setAccount(event.currentTarget.value)}>
            <Show when={!accounts().length}><option value="">{tr("Default account")}</option></Show>
            <For each={accounts()}>{(a) => <option value={a.id}>{a.signedIn ? a.label : tr("%1 (signed out)", a.label)}</option>}</For>
          </select></div>
        <label class="check-row"><input type="checkbox" checked={archive()} onChange={(event) => setArchive(event.currentTarget.checked)} /> {tr("Archive this session")}</label>
      </div>
      <div class="dlg-foot"><span class="spacer" /><button type="button" class="btn" onClick={props.close}>{tr("Cancel")}</button>
        <button type="submit" class="btn primary" disabled={!!problem()}>{tr("Switch")}</button></div>
    </form>
  );
}
