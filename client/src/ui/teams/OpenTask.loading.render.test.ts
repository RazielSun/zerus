// @vitest-environment happy-dom
import { afterEach, expect, it, vi } from "vitest";
import { createComponent, createSignal } from "solid-js";
import { render } from "solid-js/web";
import { OPEN_NODE_PAGES, TeamWorkspace } from "./TeamTab";
import { openTeamNode, setOpenTeamNode } from "./openNode";
import { teamView } from "./fixtures";
import type { TeamView } from "./types";
import { openPhase, phaseFocus, takePhaseFocus } from "../../store/team-phases";

let dispose: (() => void) | undefined;
afterEach(() => { dispose?.(); dispose = undefined; setOpenTeamNode(null); const focus = phaseFocus(); if (focus) takePhaseFocus(focus.team); document.body.replaceChildren(); });

// The core can publish the team's status before its bounded queue read.
const loading = { ...teamView, groups: teamView.groups.map((group) => ({ ...group, cards: [] })), queue_pending: true };
const empty = (after: string | null = null, next: string | null = null): TeamView => ({
  ...teamView, groups: loading.groups, after, next,
});
const found = (node: number, after: string | null): TeamView => ({
  ...empty(after), groups: [{ state: "pending", cards: [{ ...teamView.groups.flatMap((group) => group.cards)[0], node, title: `Task ${node}` }] }],
});
const recovered = (view: TeamView, after: string, id = "recovery-1"): TeamView => ({ ...view, queue_recovery: { after, id } });
function setup(initial: TeamView = loading) {
  const [view, setView] = createSignal(initial);
  const [failure, setFailure] = createSignal<{ code: string; message: string } | null>(null);
  const host = document.createElement("div"); document.body.append(host);
  const page = vi.fn(), action = vi.fn();
  dispose = render(() => createComponent(TeamWorkspace, {
    get view() { return view(); }, busy: false, get failure() { return failure(); },
    onAction: action, onPage: page, onAddTask: vi.fn(),
  }), host);
  // Scripted immediate replies echo their selected request. Delayed/stale
  // replies below use setView with the token captured before replacement.
  const reply = (next: TeamView) => {
    expect(page.mock.lastCall?.[1]).toEqual(expect.any(String));
    setView({ ...next, queue_request: page.mock.lastCall![1] });
  };
  return { host, setView, reply, setFailure, page, action };
}

it("keeps the exact Open task request through status-only reads until the first queue page arrives", () => {
  const request = { team: teamView.bar.id, node: 2 };
  setOpenTeamNode(request);
  const { host, setView, page, action } = setup();
  expect(openTeamNode()).toBe(request);
  expect(host.querySelector("[data-team-open-notice]")?.textContent).not.toContain("is not on");
  setView({ ...loading, revision: teamView.revision + 1 });
  expect(openTeamNode()).toBe(request);
  expect(page).not.toHaveBeenCalled();
  setView(teamView);
  expect(host.querySelector("[data-team-detail] h3")?.textContent).toBe("Task 2");
  expect(host.querySelector('[data-node="2"]')?.getAttribute("aria-pressed")).toBe("true");
  expect(openTeamNode()).toBeNull();
  expect(action).not.toHaveBeenCalled();
});

it("distinguishes a completed empty first page from its pending status-only view", () => {
  const request = { team: teamView.bar.id, node: 2 };
  setOpenTeamNode(request);
  const { host, setView, page, action } = setup();
  expect(openTeamNode()).toBe(request);
  setView(empty());
  expect(openTeamNode()).toBeNull();
  expect(host.querySelector("[data-team-open-notice]")?.textContent).toContain("Task #2 is not on");
  expect(host.querySelector("[data-team-detail]")).toBeNull();
  expect(page).not.toHaveBeenCalled(); expect(action).not.toHaveBeenCalled();
});

it("waits for the requested cursor even if an older page contains the target", () => {
  const { host, reply, page, action } = setup(empty(null, "q1"));
  const request = { team: teamView.bar.id, node: 42 };
  setOpenTeamNode(request);
  expect(page).toHaveBeenCalledExactlyOnceWith("q1", expect.any(String));
  reply(found(42, null));
  expect(openTeamNode()).toBe(request);
  expect(host.querySelector("[data-team-detail]")).toBeNull();
  expect(page).toHaveBeenCalledTimes(1);
  reply(found(42, "q1"));
  expect(host.querySelector("[data-team-detail] h3")?.textContent).toBe("Task 42");
  expect(openTeamNode()).toBeNull(); expect(action).not.toHaveBeenCalled();
});

it("accepts the recovered first page after the current reader refuses its continuation", () => {
  const { host, reply, setFailure, page, action } = setup(empty(null, "stale"));
  setOpenTeamNode({ team: teamView.bar.id, node: 42 });
  expect(page).toHaveBeenCalledExactlyOnceWith("stale", expect.any(String));
  setFailure({ code: "cursor_reset", message: "The first page will be shown." });
  reply(recovered(found(42, null), "stale"));
  expect(host.querySelector("[data-team-detail] h3")?.textContent).toBe("Task 42");
  expect(openTeamNode()).toBeNull();
  expect(page).toHaveBeenCalledTimes(1); expect(action).not.toHaveBeenCalled();
});

it("does not consume an older cursor reset or renew the page budget on a current reset", () => {
  const { host, reply, setFailure, page } = setup(empty(null, "current"));
  const request = { team: teamView.bar.id, node: 42 };
  setOpenTeamNode(request);
  setFailure({ code: "cursor_reset", message: "The first page will be shown." });
  reply(recovered(found(42, null), "older"));
  expect(openTeamNode()).toBe(request);
  expect(host.querySelector("[data-team-detail]")).toBeNull();
  setFailure({ code: "cursor_reset", message: "The first page will be shown." });
  reply(recovered(empty(null, "q1"), "current"));
  for (let n = 1; n < OPEN_NODE_PAGES; n++) reply(empty(`q${n}`, `q${n + 1}`));
  expect(page.mock.calls.map(([cursor]) => cursor)).toEqual(["current", "q1", "q2", "q3"]);
  expect(page).toHaveBeenCalledTimes(OPEN_NODE_PAGES);
  expect(openTeamNode()).toBeNull();
  expect(host.querySelector("[data-team-open-notice]")?.textContent).toContain("is not on");
});

it("accepts a correlated recovery when the cursor-reset notice was coalesced away", () => {
  const { host, reply, page } = setup(empty(null, "stale"));
  setOpenTeamNode({ team: teamView.bar.id, node: 42 });
  reply(recovered(found(42, null), "stale"));
  expect(host.querySelector("[data-team-detail] h3")?.textContent).toBe("Task 42");
  expect(openTeamNode()).toBeNull(); expect(page).toHaveBeenCalledTimes(1);
});

it("does not borrow a previous request's recovery identity on a status refresh", () => {
  const { host, reply, page } = setup(recovered(empty(null, "current"), "current", "old-recovery"));
  const request = { team: teamView.bar.id, node: 42 };
  setOpenTeamNode(request);
  reply(recovered(found(42, null), "current", "old-recovery"));
  expect(openTeamNode()).toBe(request);
  expect(host.querySelector("[data-team-detail]")).toBeNull();
  reply(recovered(found(42, null), "current", "fresh-recovery"));
  expect(host.querySelector("[data-team-detail] h3")?.textContent).toBe("Task 42");
  expect(openTeamNode()).toBeNull(); expect(page).toHaveBeenCalledTimes(1);
});

it("does not let an unseen older recovery for the same cursor settle its replacement request", () => {
  const { host, setView, page } = setup(empty(null, "shared"));
  setOpenTeamNode({ team: teamView.bar.id, node: 41 });
  const oldPageRequest = page.mock.calls[0][1];
  const replacement = { team: teamView.bar.id, node: 42 };
  setOpenTeamNode(replacement);
  const newPageRequest = page.mock.calls[1][1];
  setView({ ...recovered(empty(null, "shared"), "shared", "delayed-old-recovery"), queue_request: oldPageRequest } as TeamView);
  expect(openTeamNode()).toBe(replacement);
  expect(host.querySelector("[data-team-detail]")).toBeNull();
  expect(oldPageRequest).toEqual(expect.any(String));
  expect(newPageRequest).not.toBe(oldPageRequest);
  setView({ ...found(42, "shared"), queue_request: newPageRequest } as TeamView);
  expect(host.querySelector("[data-team-detail] h3")?.textContent).toBe("Task 42");
  expect(openTeamNode()).toBeNull();
});

it("manual paging cancels an automatic lookup without adopting its late result", () => {
  const { host, setView, page } = setup(empty(null, "shared"));
  setOpenTeamNode({ team: teamView.bar.id, node: 42 });
  const request = page.mock.calls[0][1];
  [...host.querySelectorAll<HTMLButtonElement>("button")].find((button) => button.textContent === "More…")!.click();
  expect(openTeamNode()).toBeNull();
  expect(page.mock.calls[1]).toEqual(["shared"]);
  setView({ ...found(42, "shared"), queue_request: request });
  expect(host.querySelector("[data-team-detail]")).toBeNull();
});

it("resets the team before opening its requested phase and preserves a later manual mode choice", () => {
  const other = "00000000-0000-4000-8000-00000000cafe";
  const { host, setView, page, action } = setup(teamView);
  openPhase(other, 3);
  const incoming = { ...teamView, bar: { ...teamView.bar, id: other } };
  setView(incoming);
  const mode = (name: string) => [...host.querySelectorAll<HTMLButtonElement>("button")].find((button) => button.textContent === name)!;
  expect(mode("Layers").getAttribute("aria-pressed")).toBe("true");
  mode("Board").click();
  setView({ ...incoming, revision: incoming.revision + 1 });
  expect(mode("Board").getAttribute("aria-pressed")).toBe("true");
  expect(page).not.toHaveBeenCalled(); expect(action).not.toHaveBeenCalled();
});

it("gives a new request its own cursor and the same bounded page budget", () => {
  const { host, setView, reply, page, action } = setup(empty(null, "old1"));
  setOpenTeamNode({ team: teamView.bar.id, node: 42 });
  reply(empty("old1", "old2"));
  reply(empty("old2", "old3"));
  const request = { team: teamView.bar.id, node: 43 };
  setOpenTeamNode(request);
  expect(page.mock.calls.map(([cursor]) => cursor)).toEqual(["old1", "old2", "old3", null]);
  // The previous lookup's late response cannot satisfy the newer lookup.
  setView(found(43, "old3"));
  expect(openTeamNode()).toBe(request);
  expect(host.querySelector("[data-team-detail]")).toBeNull();
  reply(empty(null, "new1"));
  for (let n = 1; n < OPEN_NODE_PAGES - 1; n++) reply(empty(`new${n}`, `new${n + 1}`));
  expect(page.mock.calls.slice(3).map(([cursor]) => cursor)).toEqual([null, "new1", "new2", "new3"]);
  expect(page.mock.calls.slice(3)).toHaveLength(OPEN_NODE_PAGES);
  reply(found(43, "new3"));
  expect(host.querySelector("[data-team-detail] h3")?.textContent).toBe("Task 43");
  expect(openTeamNode()).toBeNull(); expect(action).not.toHaveBeenCalled();
});

it("a cancelled request can be opened again without borrowing its earlier pending cursor", () => {
  const { host, setView, reply, page } = setup(empty(null, "old"));
  const request = { team: teamView.bar.id, node: 42 };
  setOpenTeamNode(request);
  expect(page).toHaveBeenCalledExactlyOnceWith("old", expect.any(String));
  setOpenTeamNode(null);
  setView(empty(null, "fresh"));
  setOpenTeamNode(request);
  expect(page.mock.calls.map(([cursor]) => cursor)).toEqual(["old", "fresh"]);
  setView(found(42, "old"));
  expect(openTeamNode()).toBe(request);
  expect(host.querySelector("[data-team-detail]")).toBeNull();
  reply(found(42, "fresh"));
  expect(host.querySelector("[data-team-detail] h3")?.textContent).toBe("Task 42");
  expect(openTeamNode()).toBeNull();
});

it("never adopts another team's late page with the same node number", () => {
  const other = "00000000-0000-4000-8000-00000000cafe";
  const request = { team: other, node: 2 };
  setOpenTeamNode(request);
  const { host, setView, page, action } = setup();
  setView(teamView);
  expect(openTeamNode()).toBe(request);
  expect(host.querySelector("[data-team-detail]")).toBeNull();
  setView({ ...loading, bar: { ...teamView.bar, id: other } });
  expect(openTeamNode()).toBe(request);
  setView(teamView); // Earlier team's response arrives after navigation.
  expect(openTeamNode()).toBe(request);
  expect(host.querySelector("[data-team-detail]")).toBeNull();
  setView({ ...teamView, bar: { ...teamView.bar, id: other } });
  expect(host.querySelector("[data-team-detail] h3")?.textContent).toBe("Task 2");
  expect(openTeamNode()).toBeNull();
  expect(page).not.toHaveBeenCalled(); expect(action).not.toHaveBeenCalled();
});

it.each(["escape", "blank"])("%s dismisses the pending first-page request without reopening on a late page", (how) => {
  setOpenTeamNode({ team: teamView.bar.id, node: 2 });
  const { host, setView, page, action } = setup();
  expect(openTeamNode()).not.toBeNull();
  if (how === "escape") host.querySelector("[data-team-tab]")!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
  else host.querySelector<HTMLElement>("[data-team-board]")!.click();
  expect(openTeamNode()).toBeNull();
  setView(teamView);
  expect(host.querySelector("[data-team-detail]")).toBeNull();
  expect(host.querySelector("[data-team-open-notice]")).toBeNull();
  expect(page).not.toHaveBeenCalled(); expect(action).not.toHaveBeenCalled();
});
