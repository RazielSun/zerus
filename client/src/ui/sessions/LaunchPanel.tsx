import { onCleanup, onMount, type JSX } from "solid-js";
import { Icon } from "../lib/icons";
import { TextInput } from "../lib/TextField";
import { tr } from "../../i18n";

// Keep the panel inside the modal's focus scope and out of the form's layout.
// Its containing block is the form, including the fixed header and footer.
export function LaunchPanel(props: {
  id: string; label: string; anchor: HTMLButtonElement; onClose(): void; children: JSX.Element;
}) {
  let panel!: HTMLDivElement;
  onMount(() => {
    const form = props.anchor.form!;
    const place = () => {
      const area = form.getBoundingClientRect(), button = props.anchor.getBoundingClientRect();
      const below = area.bottom - button.bottom - 12, above = button.top - area.top - 12;
      const up = above > below;
      panel.style.maxHeight = Math.max(0, up ? above : below) + "px";
      panel.style.left = Math.max(6, Math.min(button.left - area.left, area.width - panel.offsetWidth - 6)) + "px";
      panel.style.top = up ? "auto" : (button.bottom - area.top + 4) + "px";
      panel.style.bottom = up ? (area.bottom - button.top + 4) + "px" : "auto";
    };
    const away = (event: Event) => {
      if (!panel.contains(event.target as Node) && !props.anchor.contains(event.target as Node)) props.onClose();
    };
    const observer = new ResizeObserver(place);
    observer.observe(form);
    place();
    document.addEventListener("pointerdown", away, true);
    document.addEventListener("focusin", away, true);
    window.addEventListener("blur", props.onClose);
    const body = form.querySelector(".ns-body");
    body?.addEventListener("scroll", place);
    queueMicrotask(() => {
      if (panel.isConnected) panel.querySelector<HTMLElement>("input:not(:disabled), .dropdown-trigger:not(:disabled)")?.focus({ preventScroll: true });
    });
    onCleanup(() => {
      observer.disconnect();
      document.removeEventListener("pointerdown", away, true);
      document.removeEventListener("focusin", away, true);
      window.removeEventListener("blur", props.onClose);
      body?.removeEventListener("scroll", place);
    });
  });
  return <div id={props.id} ref={panel} class="ns-panel" role="dialog" aria-label={props.label}>{props.children}</div>;
}

export function LaunchSearch(props: {
  id: string; label: string; value: string; disabled?: boolean; count?: string;
  onChange(query: string): void; onKeyDown?(event: KeyboardEvent): void;
}) {
  let field!: HTMLInputElement;
  return <div class="field ns-search">
    <Icon name="search" size={14} />
    <TextInput id={props.id} ref={field} placeholder={props.label} aria-label={props.label} autocomplete="off" spellcheck={false}
      maxLength={256} disabled={props.disabled} value={props.value} onInput={e => props.onChange(e.currentTarget.value)}
      onKeyDown={props.onKeyDown} />
    <span class="tabular" role="status">{props.count}</span>
    {props.value && <button type="button" class="icon-btn" disabled={props.disabled} aria-label={tr("Clear search")}
      onClick={() => { props.onChange(""); queueMicrotask(() => field.focus({ preventScroll: true })); }}><Icon name="x" size={14} /></button>}
  </div>;
}
