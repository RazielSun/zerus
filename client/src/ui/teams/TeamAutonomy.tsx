import { Show } from "solid-js";
import { tr } from "../../i18n";
import { Dropdown } from "../lib/Dropdown";
import type { Autonomy } from "../../store/team-settings";
import { CHOICE_MINUTES } from "./team-settings";
import "./team-autonomy.css";

export const NEW_AUTONOMY: Autonomy = { lead_self_accept: true, answer_recommended: true, choice_minutes: 10 };

/** Older teams stay off. An older two-flag grant remains formatting-only
 * until a person selects a time for implementation questions. */
export function TeamAutonomy(props: {
  value?: Autonomy; delayRequired?: boolean; accept: boolean; answer: boolean; disabled: boolean; onChange: (value: Autonomy) => void;
}) {
  const value = (): Autonomy => props.value ?? { lead_self_accept: false, answer_recommended: false };
  const set = (patch: Partial<Autonomy>) => props.onChange({ ...value(), ...patch });
  return <section class="team-autonomy" data-team-autonomy>
    <h3>{tr("Team autonomy")}</h3>
    <label><input type="checkbox" data-autonomy="lead_self_accept" disabled={props.disabled}
      checked={value().lead_self_accept} onChange={e => set({ lead_self_accept: e.currentTarget.checked })} />
      <span>{tr("Lead can accept own work")}
        <small>{props.accept ? tr("Assign the lead explicitly on a pipeline without stages that ends with the lead. Required reviews still apply.") : tr("Requires permission to accept results.")}</small>
      </span>
    </label>
    <label><input type="checkbox" data-autonomy="answer_recommended" disabled={props.disabled}
      checked={value().answer_recommended} onChange={e => set({ answer_recommended: e.currentTarget.checked,
        ...(!props.value && e.currentTarget.checked ? { choice_minutes: 10 } : {}) })} />
      <span>{tr("Use recommended answers")}
        <small>{props.answer ? tr("Report formatting after 10 minutes. Optional layout choices use the delay below. This timer never grants permissions.") : tr("Requires permission to answer members.")}</small>
      </span>
    </label>
    <Show when={value().answer_recommended}>
      <div class="team-choice-delay">{tr("Layout questions")}
        <Dropdown class="field" disabled={props.disabled} aria-label={tr("Layout questions")} value={value().choice_minutes ?? 0}
          options={[...(props.delayRequired ? [] : [{ value: 0, label: tr("Wait for me") }]), ...CHOICE_MINUTES.map(value => ({ value, label: tr("%1 min", value) }))]}
          onChange={raw => {
            const minutes = CHOICE_MINUTES.find(m => String(m) === raw);
            if (!minutes && props.delayRequired) return;
            const { choice_minutes: _, ...rest } = value();
            props.onChange(minutes ? { ...rest, choice_minutes: minutes } : rest);
          }} />
      </div>
    </Show>
  </section>;
}
