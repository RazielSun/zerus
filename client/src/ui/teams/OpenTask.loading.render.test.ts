// @vitest-environment happy-dom
import { afterEach, expect, it, vi } from "vitest";
import { createComponent, createSignal } from "solid-js";
import { render } from "solid-js/web";
import { OPEN_NODE_PAGES, TeamWorkspace } from "./TeamTab";
import { openTeamNode, setOpenTeamNode } from "./openNode";
import { teamView } from "./fixtures";
import type { TeamView } from "./types";

let dispose: (() => void) | undefined;
afterEach(() => { dispose?.(); dispose = undefined; setOpenTeamNode(null); document.body.replaceChildren(); });

// The core can publish the team's status before its bounded queue read.
const loading = { ...teamView, groups: teamView.groups.map((group) => ({ ...group, cards: [] })), queue_pending: true };
const empty = (after: string | null = null, next: string | null = null): TeamView => ({
  ...teamView, groups: loading.groups, after, next,
});
const found = (node: number, after: string | null): TeamView => ({
  ...empty(after), groups: [{ state: "pending", cards: [{ ...teamView.groups.flatMap((group) => group.cards)[0], node, title: `Task ${node}` }] }],
});
function setup(initial: TeamView = loading) {
  const [view, setView] = createSignal(initial);
  const host = document.createElement("div"); document.body.append(host);
  const page = vi.fn(), action = vi.fn();
  dispose = render(() => createComponent(TeamWorkspace, {
    get view() { return view(); }, busy: false, failure: null,
    onAction: action, onPage: page, onAddTask: vi.fn(),
  }), host);
  return { host, setView, page, action };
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
  const { host, setView, page, action } = setup(empty(null, "q1"));
  const request = { team: teamView.bar.id, node: 42 };
  setOpenTeamNode(request);
  expect(page).toHaveBeenCalledExactlyOnceWith("q1");
  setView(found(42, null));
  expect(openTeamNode()).toBe(request);
  expect(host.querySelector("[data-team-detail]")).toBeNull();
  expect(page).toHaveBeenCalledTimes(1);
  setView(found(42, "q1"));
  expect(host.querySelector("[data-team-detail] h3")?.textContent).toBe("Task 42");
  expect(openTeamNode()).toBeNull(); expect(action).not.toHaveBeenCalled();
});

it("gives a new request its own cursor and the same bounded page budget", () => {
  const { host, setView, page, action } = setup(empty(null, "old1"));
  setOpenTeamNode({ team: teamView.bar.id, node: 42 });
  setView(empty("old1", "old2"));
  setView(empty("old2", "old3"));
  const request = { team: teamView.bar.id, node: 43 };
  setOpenTeamNode(request);
  expect(page.mock.calls.map(([cursor]) => cursor)).toEqual(["old1", "old2", "old3", null]);
  // The previous lookup's late response cannot satisfy the newer lookup.
  setView(found(43, "old3"));
  expect(openTeamNode()).toBe(request);
  expect(host.querySelector("[data-team-detail]")).toBeNull();
  setView(empty(null, "new1"));
  for (let n = 1; n < OPEN_NODE_PAGES - 1; n++) setView(empty(`new${n}`, `new${n + 1}`));
  expect(page.mock.calls.slice(3).map(([cursor]) => cursor)).toEqual([null, "new1", "new2", "new3"]);
  expect(page.mock.calls.slice(3)).toHaveLength(OPEN_NODE_PAGES);
  setView(found(43, "new3"));
  expect(host.querySelector("[data-team-detail] h3")?.textContent).toBe("Task 43");
  expect(openTeamNode()).toBeNull(); expect(action).not.toHaveBeenCalled();
});

it("a cancelled request can be opened again without borrowing its earlier pending cursor", () => {
  const { host, setView, page } = setup(empty(null, "old"));
  const request = { team: teamView.bar.id, node: 42 };
  setOpenTeamNode(request);
  expect(page).toHaveBeenCalledExactlyOnceWith("old");
  setOpenTeamNode(null);
  setView(empty(null, "fresh"));
  setOpenTeamNode(request);
  expect(page.mock.calls.map(([cursor]) => cursor)).toEqual(["old", "fresh"]);
  setView(found(42, "old"));
  expect(openTeamNode()).toBe(request);
  expect(host.querySelector("[data-team-detail]")).toBeNull();
  setView(found(42, "fresh"));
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
