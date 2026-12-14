// @vitest-environment happy-dom
import { afterEach, expect, it } from "vitest";
import { createComponent } from "solid-js";
import { render } from "solid-js/web";
import type { DrawerRow } from "../../store/teamDrawers";
import type { WaitingItem } from "../../store/teams";
import { ProposalCards } from "./ProposalCards";
import saved from "./fixtures/deepseek-host-cards-legacy.json";
import current from "./fixtures/deepseek-host-cards.json";

let dispose: (() => void) | undefined;
afterEach(() => { dispose?.(); dispose = undefined; document.body.replaceChildren(); });

function row(card: WaitingItem): DrawerRow {
  return { seq: card.card, kind: card.kind, by: card.by, text: card.text, text_truncated: false,
    at_ms: card.created_ms, node: card.node, generation: null, state: card.state, reply: null, notes: [], card };
}

it.each([
  ["saved member", saved.member, "remove this member and add a replacement"],
  ["saved lead", saved.lead, "stop this team and create a new one"],
  ["current member", current.member, "remove this member and add a replacement"],
  ["current lead", current.lead, "stop this team and create a new one"],
] as const)("shows one explanation and the recovery action for a %s card", (_, card, action) => {
  const host = document.createElement("div");
  document.body.append(host);
  dispose = render(() => createComponent(ProposalCards, { rows: [row(card as WaitingItem)], busy: false, onAction: () => {} }), host);
  const article = host.querySelector("[data-proposal]")!;
  const heading = `Member ${card.parameters[0][1]} needs a DeepSeek host with Agent Teams support.`;
  expect(article.textContent?.split(heading)).toHaveLength(2);
  expect(article.textContent).not.toMatch(/invalid_state|\/work\/example\/\.dsh/);
  expect(article.querySelector(".team-drawer-text")?.textContent).toBe(
    `Stop idle DeepSeek sessions or restart the host yourself, then ${action} once the host is back, since Zerus will not retry this start.`,
  );
});

it.each(["answered", "superseded"] as const)("shows a read-only %s choice without asking for another decision", state => {
  const host = document.createElement("div");
  const card: WaitingItem = { ...current.member as WaitingItem, kind: "implementation_choice",
    text: "Manual answer needed", node: 42, state: "closed", decisions: ["tab", "above"],
    choice: {
      card: current.member.card, node: 42, generation: 1, task_uuid: "task", attempt: "attempt", holder: "m1",
      kind: "placement", mode: "routine", state, prompt: "Where should saved cards appear?",
      options: [{ id: "tab", label: "Separate tab" }, { id: "above", label: "Above the form" }],
      opened_ms: current.member.created_ms, deadline_ms: null, recommended: "above",
      source: state === "answered" ? "team_policy" : null, chosen_id: state === "answered" ? "above" : null,
      settled_ms: state === "answered" ? current.member.created_ms + 1000 : null,
    } };
  dispose = render(() => createComponent(ProposalCards, { rows: [row(card)], busy: false, onAction: () => {} }), host);
  expect(host.querySelector("[data-choice-history]")?.textContent).toBe(state === "answered" ? "Team policy selected “Above the form”" : "No longer active");
  expect(host.textContent).not.toMatch(/could not be verified|needs a choice|Manual answer needed/);
  expect(host.querySelector("[data-card-decision]")).toBeNull();
});
