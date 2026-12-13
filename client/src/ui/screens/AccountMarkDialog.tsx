import { TextInput } from "../lib/TextField";
import { For, Show, createMemo, createSignal, onCleanup, onMount } from "solid-js";
import { Icon } from "../lib/icons";
import { accountMark, accountAppearance, marksShown, saveAccountAppearance, validColor, validEmoji, MARK_STYLE, MARK_NOT_SAVED, inkFor } from "../../store/accountMarks";
import { accountEditApply, accountEditOpen } from "../../bridge";
import { settings, setSetting } from "../../store/settings";
import { AccountGlyph } from "../sessions/SessionCard";
import type { Account } from "../../types";
import { tr } from "../../i18n";
import AccountEmojiPicker, { rememberEmoji } from "./AccountEmojiPicker";

const SWATCHES = [
  "#ffcf33", "#ff9234", "#f85c63", "#e45dbf", "#a96bf5", "#6677ff",
  "#ffe598", "#ffbb82", "#fba2a3", "#f598d6", "#d0affc", "#abb0ff",
  "#2b97ff", "#23c5dd", "#00aa7f", "#41c86b", "#a6cc38", "#8796aa",
  "#92caff", "#80e3f2", "#84e5c4", "#95e6a1", "#d0ed86", "#ced5df",
];

export default function AccountMarkDialog(props: { account: Account; origin?: HTMLElement; close: () => void }) {
  let dialog!: HTMLDialogElement;
  const origin = props.origin ?? document.activeElement;
  const initial = accountAppearance(settings, props.account.members);
  const [hex, setHex] = createSignal(initial.color);
  const [emoji, setEmoji] = createSignal(initial.emoji);
  const [emojiMode, setEmojiMode] = createSignal(!!initial.emoji);
  const [hidden, setHidden] = createSignal(initial.hidden);
  const [enableEmoji, setEnableEmoji] = createSignal(false);
  const [error, setError] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const colorValid = () => hex() === "" || validColor(hex());
  const tabColor = () => SWATCHES.find(color => color === hex().toLowerCase()) ?? SWATCHES[0];
  // Keep the draft of each option while the dialog is open. An emoji never
  // applies a hidden color edit to desktops that still show initials.
  const activeEmoji = () => emojiMode() ? emoji() : "";
  const activeColor = () => emojiMode() ? initial.color : hex();
  const canApply = () => emojiMode() ? validEmoji(emoji()) : colorValid();
  const offerEmoji = () => !!activeEmoji() && !hidden() && marksShown(settings) && settings[MARK_STYLE] !== "emoji";
  const preview = createMemo(() => {
    const member = props.account.members[0];
    const members = member ? [{ ...member, marks_supported: true, mark_color: validColor(activeColor()) ? activeColor() : "", mark_emoji: activeEmoji() }] : [];
    return accountMark({ ...props.account, members }, { [MARK_STYLE]: "emoji" });
  });
  const reset = () => { setEmojiMode(false); setHex(""); setEmoji(""); setHidden(false); setEnableEmoji(false); setError(""); };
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
    if (busy() || !canApply()) return;
    setBusy(true);
    setError("");
    try {
      const account = props.account;
      const errors = await saveAccountAppearance(account, activeColor().toLowerCase() || null, activeEmoji() || null, hidden(), {
        open: accountEditOpen, apply: accountEditApply,
      });
      if (!errors.length && offerEmoji() && enableEmoji() && !await setSetting(MARK_STYLE, "emoji")) {
        errors.push(MARK_NOT_SAVED);
      }
      if (errors.length) setError(errors.map(text => text === MARK_NOT_SAVED ? tr("The account appearance could not be saved. Try again.") : text).join("\n"));
      else { rememberEmoji(activeEmoji()); props.close(); }
    } catch (reason) { setError(String(reason)); }
    finally { setBusy(false); }
  };
  onMount(() => { dialog.showModal(); queueMicrotask(() => dialog.querySelector<HTMLInputElement>(emojiMode() ? "#am-emoji" : ".am-modes input:checked")?.focus()); });
  onCleanup(() => { dialog.close(); queueMicrotask(() => { if (origin instanceof HTMLElement && origin.isConnected) origin.focus(); }); });
  return <dialog class="dlg am-dialog" ref={dialog} aria-labelledby="account-mark-title" onCancel={e => { e.preventDefault(); if (!busy()) props.close(); }}>
    <div class="dlg-head">
      <Icon name="palette" size={18} class="accent" /><h2 id="account-mark-title">{tr("Color and mark")}</h2><span class="grow" />
      <button class="icon-btn" aria-label={tr("Close")} disabled={busy()} onClick={props.close}><Icon name="x" size={16} /></button>
    </div>
    <div class="dlg-body">
      <div class="am-preview">
        <Show when={emojiMode() && !emoji()} fallback={<AccountGlyph mark={preview()} size={40} />}>
          <span class="am-placeholder muted"><Icon name="sparkles" size={24} /></span>
        </Show>
        <span class="col grow">
          <span class="am-label ell" title={preview().label}>{preview().label}</span>
          <span class="muted am-description">{emojiMode()
            ? emoji() ? tr("Emoji without a background") : tr("Choose an emoji below")
            : tr("Initial in a colored circle")}</span>
        </span>
      </div>
      <div class="am-modes" role="radiogroup" aria-label={tr("Account mark")}>
        <label><input type="radio" name="mark-style" value="circle" checked={!emojiMode()} disabled={busy()} onChange={() => setEmojiMode(false)} />
          <span>{tr("Colored circle")}</span></label>
        <label><input type="radio" name="mark-style" value="emoji" checked={emojiMode()} disabled={busy()} onChange={() => setEmojiMode(true)} />
          <span>{tr("Emoji")}</span></label>
      </div>
      <Show when={emojiMode()} fallback={<div class="am-palette">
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
      </div>}>
        <AccountEmojiPicker value={emoji()} busy={busy()} pick={setEmoji} />
      </Show>
      <label class="check am-hide">
        <input type="checkbox" checked={!hidden()} disabled={busy()} onChange={e => setHidden(!e.currentTarget.checked)} />
        <span>{tr("Show this account on session cards")}</span>
      </label>
      <Show when={marksShown(settings) && settings[MARK_STYLE] !== "emoji"}>
        <label class="check am-style" classList={{ "am-inactive": !emojiMode() }}><input type="checkbox" checked={offerEmoji() && enableEmoji()} disabled={busy() || !offerEmoji()} onChange={e => setEnableEmoji(e.currentTarget.checked)} />
          <span>{tr("Use emoji on session cards for all accounts on this desktop")}</span>
        </label>
      </Show>
      <Show when={!marksShown(settings)}><p class="muted">{tr("Account marks are off in Settings > Sessions.")}</p></Show>
      <Show when={error()}><p class="am-error danger" role="alert">{error()}</p></Show>
    </div>
    <div class="dlg-foot">
      <button class="btn ghost" disabled={busy()} onClick={reset}>{tr("Reset to default")}</button><span class="spacer" />
      <button class="btn" disabled={busy()} onClick={props.close}>{tr("Cancel")}</button>
      <button class="btn primary" disabled={busy() || !canApply()} onClick={() => void apply()}>{busy() ? tr("Saving…") : tr("Apply")}</button>
    </div>
  </dialog>;
}
