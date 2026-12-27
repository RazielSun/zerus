import { createSignal, createUniqueId, Show } from "solid-js";
import { AnchoredTooltip } from "../lib/AnchoredTooltip";
import { tr } from "../../i18n";
import { Icon } from "../lib/icons";

/** The policy is the same in New task and Task View. Each owns its write. */
export function TaskReviewChoice(props: { checked: boolean; disabled: boolean; onChange: (review: boolean) => void }) {
  const [shown, show] = createSignal(false);
  const id = createUniqueId();
  let info!: HTMLButtonElement;
  const hint = () => tr("On completion, the task moves to In review until you approve it. With this off, a successful report closes it automatically.");
  return <div class="tk-manual">
    <label><input type="checkbox" checked={props.checked} disabled={props.disabled}
      onChange={event => {
        const checked = event.currentTarget.checked;
        event.currentTarget.checked = props.checked;
        props.onChange(checked);
      }} />
      {tr("Review before closing")}</label>
    <button ref={info} type="button" class="icon-btn tk-review-info" aria-label={tr("How task review works")}
      aria-describedby={shown() ? id : undefined} onMouseEnter={() => show(true)} onMouseLeave={() => show(false)}
      onFocus={() => show(true)} onBlur={() => show(false)} onClick={() => show(true)}
      onKeyDown={event => {
        if (event.key === "Escape" && shown()) { event.preventDefault(); event.stopPropagation(); show(false); }
      }}><Icon name="info" size={14} /></button>
    <Show when={shown()}><AnchoredTooltip id={id} anchor={info} dismiss={() => show(false)}>{hint()}</AnchoredTooltip></Show>
  </div>;
}
