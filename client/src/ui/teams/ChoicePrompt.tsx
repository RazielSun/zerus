import { Show } from "solid-js";
import { tr } from "../../i18n";
import type { TeamChoice, WaitingItem } from "../../store/teams";
import { openChoice } from "./decisions";

export function choiceStatus(choice: TeamChoice): string {
  if (choice.state === "superseded") return tr("No longer active");
  if (choice.state === "answered") {
    const label = choice.options.find(o => o.id === choice.chosen_id)?.label;
    if (label && choice.source === "team_policy") return tr("Team policy selected “%1”", label);
    if (label && choice.source === "person") return tr("You selected “%1”", label);
    return tr("Answered");
  }
  if (choice.state === "waiting" && choice.deadline_ms) {
    const label = choice.options.find(o => o.id === choice.recommended)?.label;
    if (label) return tr("If unanswered, the team can use “%1” after %2.", label, new Date(choice.deadline_ms).toLocaleString());
  }
  return tr("Waiting for your answer");
}

export function ChoicePrompt(props: { item: WaitingItem }) {
  return <Show when={openChoice(props.item)} fallback={<>
    <p class="waiting-text">{props.item.text}</p>
    <p class="dim">{tr("The available answers could not be verified. Refresh the cards.")}</p>
  </>}>{c => <>
    <p class="waiting-text">{c().prompt}</p>
    <p class="dim" data-choice-status>{choiceStatus(c())}</p>
  </>}</Show>;
}
