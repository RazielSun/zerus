import { TextInput } from "../lib/TextField";
import { For, Show, createMemo, createSignal, onCleanup, onMount } from "solid-js";
import { Icon } from "../lib/icons";
import { accountMark, accountAppearance, marksShown, saveAccountAppearance, validColor, validEmoji, MARK_STYLE, MARK_NOT_SAVED, inkFor } from "../../store/accountMarks";
import { accountEditApply, accountEditOpen } from "../../bridge";
import { settings, setSetting } from "../../store/settings";
import { AccountMarkCircle } from "../sessions/SessionCard";
import type { Account } from "../../types";
import { tr } from "../../i18n";
import AccountEmojiPicker, { rememberEmoji } from "./AccountEmojiPicker";

const SWATCHES = ["#ffcf33", "#ff9234", "#f85c63", "#e45dbf", "#a96bf5", "#6677ff", "#2b97ff", "#23c5dd", "#00aa7f", "#41c86b", "#a6cc38", "#8796aa"];

export default function AccountMarkDialog(props: { account: Account; origin?: HTMLElement; close: () => void }) {
  let dialog!: HTMLDialogElement;
  const origin = props.origin ?? document.activeElement;
  const initial = accountAppearance(settings, props.account.members);
  const [hex, setHex] = createSignal(initial.color);
  const [emoji, setEmoji] = createSignal(initial.emoji);
  const [hidden, setHidden] = createSignal(initial.hidden);
  const [enableEmoji, setEnableEmoji] = createSignal(false);
  const [error, setError] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const colorValid = () => hex() === "" || validColor(hex());
  const tabColor = () => SWATCHES.find(color => color === hex().toLowerCase()) ?? SWATCHES[0];
  const offerEmoji = () => !!emoji() && !hidden() && marksShown(settings) && settings[MARK_STYLE] !== "emoji";
  const preview = createMemo(() => {
    const member = props.account.members[0];
    const members = member ? [{ ...member, marks_supported: true, mark_color: colorValid() ? hex() : "", mark_emoji: emoji() }] : [];
    return accountMark({ ...props.account, members }, { [MARK_STYLE]: "emoji" });
  });
  const reset = () => { setHex(""); setEmoji(""); setHidden(false); setEnableEmoji(false); setError(""); };
  const stepSwatch = (event: KeyboardEvent & { currentTarget: HTMLDivElement }) => {
    if (busy() || event.altKey || event.ctrlKey || event.metaKey) return;
    const rows = [...event.currentTarget.querySelectorAll<HTMLButtonElement>(".cd-swatch:not(:disabled)")];
    const at = rows.findIndex(row => row === event.target);
    if (at < 0) return;
    const next = event.key === "ArrowDown" || event.key === "ArrowRight" ? (at + 1) % rows.length
      : event.key === "ArrowUp" || event.key === "ArrowLeft" ? (at + rows.length - 1) % rows.length
      : event.key === "Home" ? 0 : event.key === "End" ? rows.length - 1 : undefined;
    if (next === undefined) return;
    event.preventDefault(); rows[next].click(); rows[next].focus();
  };
  const apply = async () => {
    if (busy() || !colorValid() || (emoji() && !validEmoji(emoji()))) return;
    setBusy(true);
    setError("");
    try {
      const account = props.account;
      const errors = await saveAccountAppearance(account, hex().toLowerCase() || null, emoji() || null, hidden(), {
        open: accountEditOpen, apply: accountEditApply,
      });
      if (!errors.length && offerEmoji() && enableEmoji() && !await setSetting(MARK_STYLE, "emoji")) {
        errors.push(MARK_NOT_SAVED);
      }
      if (errors.length) setError(errors.map(text => text === MARK_NOT_SAVED ? tr("The account appearance could not be saved. Try again.") : text).join("\n"));
      else { rememberEmoji(emoji()); props.close(); }
    } catch (reason) { setError(String(reason)); }
    finally { setBusy(false); }
  };
  onMount(() => { dialog.showModal(); queueMicrotask(() => dialog.querySelector<HTMLInputElement>("#am-emoji")?.focus()); });
  onCleanup(() => { dialog.close(); queueMicrotask(() => { if (origin instanceof HTMLElement && origin.isConnected) origin.focus(); }); });
  return <dialog class="dlg am-dialog" ref={dialog} aria-labelledby="account-mark-title" onCancel={e => { e.preventDefault(); if (!busy()) props.close(); }}>
    <div class="dlg-head">
      <Icon name="palette" size={18} class="accent" /><h2 id="account-mark-title">{tr("Color and mark")}</h2><span class="grow" />
      <button class="icon-btn" aria-label={tr("Close")} disabled={busy()} onClick={props.close}><Icon name="x" size={16} /></button>
    </div>
    <div class="dlg-body">
      <div class="am-preview">
        <AccountMarkCircle mark={preview()} size={40} />
        <span class="am-label ell grow" title={preview().label}>{preview().label}</span>
        <button class="btn small" disabled={busy() || !emoji()} onClick={() => setEmoji("")}>{tr("Use initial")}</button>
      </div>
      <div class="am-color">
        <b>{tr("Color")}</b>
        <button class="btn small ghost" disabled={busy()} aria-pressed={!hex()} onClick={() => setHex("")}>{tr("Automatic")}</button>
        <span class="grow" />
        <label class="icon-btn cd-more" title={tr("More colors…")}>
          <Icon name="palette" size={15} />
          <input type="color" aria-label={tr("More colors…")} value={validColor(hex()) ? hex() : "#2b97ff"} disabled={busy()} onInput={e => setHex(e.currentTarget.value)} />
        </label>
        <TextInput id="am-hex" class="field mono" aria-label={tr("Hex")} maxLength={7} placeholder="#RRGGBB" value={hex()} aria-invalid={!colorValid()} disabled={busy()} onInput={e => setHex(e.currentTarget.value)} />
      </div>
      <div class="cd-swatches" role="radiogroup" aria-label={tr("Color")} onKeyDown={stepSwatch}>
        <For each={SWATCHES}>{color => <button class="cd-swatch" role="radio" aria-checked={hex().toLowerCase() === color}
          tabIndex={!busy() && color === tabColor() ? 0 : -1} aria-label={color} title={color}
          style={{ "--sw": color, color: inkFor(color) }} disabled={busy()} onClick={() => setHex(color)}>
          <Show when={hex().toLowerCase() === color}><Icon name="check" size={16} /></Show>
        </button>}</For>
      </div>
      <Show when={!colorValid()}><p role="alert" class="danger">{tr("Enter a color in #RRGGBB format.")}</p></Show>
      <AccountEmojiPicker value={emoji()} busy={busy()} pick={setEmoji} />
      <label class="check am-hide">
        <input type="checkbox" checked={!hidden()} disabled={busy()} onChange={e => setHidden(!e.currentTarget.checked)} />
        <span>{tr("Show this account on session cards")}</span>
      </label>
      <Show when={marksShown(settings) && settings[MARK_STYLE] !== "emoji"}>
        <label class="check am-style"><input type="checkbox" checked={offerEmoji() && enableEmoji()} disabled={busy() || !offerEmoji()} onChange={e => setEnableEmoji(e.currentTarget.checked)} />
          <span>{tr("Use emoji on session cards for all accounts on this desktop")}</span>
        </label>
      </Show>
      <Show when={!marksShown(settings)}><p class="muted">{tr("Account marks are off in Settings > Sessions.")}</p></Show>
      <Show when={error()}><p class="am-error danger" role="alert">{error()}</p></Show>
    </div>
    <div class="dlg-foot">
      <button class="btn ghost" disabled={busy()} onClick={reset}>{tr("Reset to default")}</button><span class="spacer" />
      <button class="btn" disabled={busy()} onClick={props.close}>{tr("Cancel")}</button>
      <button class="btn primary" disabled={busy() || !colorValid()} onClick={() => void apply()}>{busy() ? tr("Saving…") : tr("Apply")}</button>
    </div>
  </dialog>;
}
