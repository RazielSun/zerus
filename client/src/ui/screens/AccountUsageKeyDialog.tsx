import { TextInput } from "../lib/TextField";
import { For, Show, createSignal, onMount, onCleanup } from "solid-js";
import { Icon } from "../lib/icons";
import type { UsageKeyPrompt } from "../../store/accountUsageKeys";
import type { UsageKeyValues } from "../../bridge";
import { tr } from "../../i18n";

/** The key form of AccountSetupDialog's API-key variant, for the Z.ai Coding
 * Plan key of one computer. Add and Replace take an optional name and the key,
 * which is never shown back; Remove asks first, and only its own button removes.
 * The key form's rows are AccountSetupDialog's by ruling D2-P36: a change to
 * them is made in both dialogs. */
export default function AccountUsageKeyDialog(props: { prompt: UsageKeyPrompt; busy: boolean; applied: () => boolean; close(handle: string): void; confirm(values: UsageKeyValues, handle: string): void }) {
  const view = props.prompt, remove = view.action === "remove";
  const [name, setName] = createSignal(view.label), [key, setKey] = createSignal("");
  const accounts = view.action === "add" ? view.accounts ?? [] : [];
  const [account, setAccount] = createSignal("");
  const canSave = () => account() ? accounts.some(a => a.id === account() && !a.saved) : !!key().trim();
  let dialog!: HTMLDialogElement, keyInput: HTMLInputElement | undefined;
  // The first focus is the key field, or Cancel for a removal.
  onMount(() => {
    dialog.showModal();
    queueMicrotask(() => dialog.querySelector<HTMLElement>("[data-initial]")?.focus());
  });
  /** Empties the key field and its signal: a typed key must not stay in a field the dialog leaves behind. */
  const forgetKey = () => { if (keyInput) keyInput.value = ""; setKey(""); };
  onCleanup(() => {
    forgetKey();
    dialog.close();
    const origin = view.origin.isConnected ? view.origin : undefined;
    const applied = props.applied();
    if (remove && applied) {
      document.querySelector<HTMLElement>("[data-usage-key-add]")?.focus();
      return;
    }
    const row = document.querySelector<HTMLElement>(".acct-sub-row[aria-current='true']");
    const target = view.action === "add" && applied ? row ?? origin : origin ?? row;
    (target ?? document.querySelector<HTMLElement>("[data-usage-key-add]"))?.focus();
  });
  const submit = (event: Event) => {
    event.preventDefault();
    // A removal has nothing to submit; only its Remove key button removes.
    if (remove) { props.close(view.handle); return; }
    if (props.busy || !canSave()) return;
    props.confirm(account() ? { label: name().trim(), account: account() }
      : { label: name().trim(), api_key: key().trim() }, view.handle);
    forgetKey();
  };
  return <dialog ref={dialog} class="dlg" style={{ width: "460px" }} aria-labelledby="accounts-usage-key-title"
    onCancel={(event) => { event.preventDefault(); if (!props.busy) props.close(view.handle); }} onClose={() => props.close(view.handle)}>
    <form onSubmit={submit}>
      <div class="dlg-head"><Icon name={remove ? "triangle-alert" : "key-round"} size={18} class="accent" />
        <h2 id="accounts-usage-key-title">{remove ? tr("Remove the Z.ai Coding Plan key on %1", view.machine) : tr("Z.ai Coding Plan key on %1", view.machine)}</h2><span class="grow" />
        <button type="button" class="icon-btn" aria-label={tr("Close")} disabled={props.busy} onClick={() => props.close(view.handle)}><Icon name="x" size={16} /></button>
      </div>
      <div class="dlg-body"><Show when={remove} fallback={<>
        <p>{tr("Sessions that use the Z.ai Coding Plan show its limits. The key stays on this computer and is not given to any agent.")}</p>
        <Show when={accounts.length > 0}>
          <div class="form-row"><label for="ak-source">{tr("Key source")}</label>
            <select id="ak-source" class="field" data-initial disabled={props.busy} value={account()}
              onChange={event => {
                const id = event.currentTarget.value;
                const pick = accounts.find(a => a.id === id && !a.saved);
                forgetKey();
                setAccount(pick?.id ?? "");
                setName(pick?.label ?? "");
              }}>
              <option value="">{tr("Paste a key")}</option>
              <optgroup label={tr("From an account")}>
                <For each={accounts}>{a => <option value={a.id} disabled={a.saved}>
                  {a.saved ? tr("%1 (already saved)", a.label) : a.label}
                </option>}</For>
              </optgroup>
            </select>
          </div>
          <Show when={account()}><p class="muted">{tr("Zerus saves a separate copy. Changes to the account will not update this key.")}</p></Show>
        </Show>
        <div class="form-row"><label for="ak-name">{tr("Name (optional)")}</label>
          <TextInput id="ak-name" class="field" maxLength={160} disabled={props.busy} value={name()} onInput={(event) => setName(event.currentTarget.value)} /></div>
        <Show when={!account()}><div class="form-row"><label for="ak-key">{tr("API key")}</label>
          <TextInput ref={keyInput} data-initial id="ak-key" class="field" type="password" maxLength={4096} autocomplete="off" disabled={props.busy} value={key()} onInput={(event) => setKey(event.currentTarget.value)} /></div></Show>
      </>}>
        <div class="confirm-body">
          <p><b>{tr("Remove the saved key from %1?", view.machine)}</b></p>
          <Show when={(view.key_count ?? 0) > 1} fallback={
          <p class="muted" style={{ "white-space": "pre-line" }}>{tr("Sessions that use the Z.ai Coding Plan on %1 show no limits until a key is saved again.\n\nOpenCode and other tools keep their own keys. Zerus only forgets the copy it saved.", view.machine)}</p>}>
            <p class="muted">{tr("Only the saved copy of %1 will be removed. Other keys and accounts will stay unchanged.", view.label || view.name)}</p>
            <Show when={view.opencode}><p class="muted">{view.key_count === 2
              ? tr("The remaining key becomes the default for OpenCode limits.")
              : tr("Choose another key to show limits in OpenCode sessions.")}</p></Show>
          </Show>
        </div>
      </Show></div>
      <div class="dlg-foot"><span class="spacer" />
        <Show when={remove} fallback={<>
          <button type="button" class="btn" disabled={props.busy} onClick={() => props.close(view.handle)}>{tr("Cancel")}</button>
          <button type="submit" class="btn primary" disabled={!canSave() || props.busy}>{props.busy ? tr("Saving on %1…", view.machine) : tr("Save on %1", view.machine)}</button>
        </>}>
          <button type="button" class="btn solid-danger" disabled={props.busy} onClick={() => props.confirm({}, view.handle)}>{tr("Remove key")}</button>
          <button type="button" class="btn primary" data-initial autofocus disabled={props.busy} onClick={() => props.close(view.handle)}>{tr("Cancel")}</button>
        </Show>
      </div>
    </form>
  </dialog>;
}
