import { batch } from "solid-js";
import { expect, it, vi } from "vitest";
import { emptyBatch, type Batch } from "../types";
import { filterCounts, hasParents, listRows, pickerCounts, projectChoices, shownSummary } from "../ui/sessions/model";
import { applyBatch, orderedRows } from "./catalog";
import { applyGrouping } from "./organization";
import { projectListFixture } from "./projectListFixture";
import { counts, setAccountFilter, setProjectFilter, setSelectedKey, setStateFilter } from "./ui";
import { accountBinding } from "../ui/sessions/scope-filters";
import { machineMeta } from "./testing";
import { projectSessions } from "./taskContext";

vi.hoisted(() => { vi.stubGlobal("location", new URL("http://localhost/")); });

// Opt in with ZERUS_LIST_ROWS=20000. Exercise the app's reactive model,
// including its subscribers, without DOM layout or transport.
const node = globalThis as unknown as {
  process: { env: Record<string, string | undefined>; stdout: { write(text: string): void } };
};
const size = Number(node.process.env.ZERUS_LIST_ROWS);
const projects = Number(node.process.env.ZERUS_LIST_PROJECTS ?? 100);
const updates = Number(node.process.env.ZERUS_LIST_UPDATES ?? 10);
const header = (id: string) => ({
  id, name: id, color: null, accessible: true, collapsed: false, is_default: id === "ungrouped", palette: 0,
});
function apply(part: Partial<Batch>) {
  const update = { ...emptyBatch(), ...part };
  batch(() => { applyBatch(update); applyGrouping(update); });
}

it.skipIf(!size)("measures one status change and one project filter in the session list", () => {
  expect(Number.isInteger(size) && size >= projects && size <= 100_000).toBe(true);
  const samples: Record<string, number[]> = {};
  function measure(label: string, change: () => void) {
    const start = performance.now();
    change();
    listRows();
    filterCounts();
    projectChoices();
    shownSummary();
    (samples[label] ??= []).push(performance.now() - start);
  }
  const { row, rows, initial: snapshot } = projectListFixture(size, projects);
  measure("initial", () => apply(snapshot));
  expect(shownSummary().shown).toBe(size);
  const initial = listRows();
  expect(updates).toBeLessThanOrEqual(size);
  for (let i = 0; i < updates; i++) {
    measure("unchanged", () => apply({ upserts: [row(i)] }));
    measure("working", () => apply({ upserts: [row(i, true)] }));
    expect(shownSummary().working).toBe(i + 1);
    expect(filterCounts().working).toBe(i + 1);
    expect(listRows() === initial).toBe(true);
    const first = listRows()[0];
    expect(first.type === "header" && first.working).toBe(Math.floor(i / projects) + 1);
  }
  for (let i = 0; i < 5; i++) {
    measure("select", () => setSelectedKey(rows[i].computer + "\n" + rows[i].key));
    measure("filter", () => setProjectFilter([`p${i}`]));
    expect(shownSummary().shown).toBe(Math.ceil((size - i) / projects));
    measure("clear", () => setProjectFilter([]));
    expect(shownSummary().shown).toBe(size);
  }
  node.process.stdout.write(JSON.stringify({ size, projects, updates, milliseconds: samples }) + "\n");
}, 180_000);

it("keeps live header counts across block boundaries, project moves, disconnects and replacements", () => {
  setProjectFilter([]);
  setSelectedKey(undefined);
  const { row, rows } = projectListFixture(130, 2);
  const groups = rows.map(({ computer, key }, i) => ({
    computer, key, group: i < 129 ? "first" : "second", rank: (i + 1) * 1024,
  }));
  apply({
    replaces: [{ computer: "", rows }], computers: [{ computer: "", status: "live", attempt: 0 }], groups,
    grouping: {
      loaded: true, default_project: "first", ready: true, reason: null, busy: false,
      status: "", status_error: false, conflicts: 0, headers: [header("first"), header("second")],
    },
  });
  const original = listRows();
  const first = original[0];
  expect(first.type).toBe("header");
  apply({ upserts: [row(0, true), row(64, true), row(128, true)] });
  expect(listRows() === original).toBe(true);
  expect(first.type === "header" && first.working).toBe(3);
  expect(shownSummary()).toEqual({ shown: 130, attention: 0, working: 3 });
  setProjectFilter(["second"]);
  expect(filterCounts().working).toBe(0);
  setProjectFilter([]);
  expect(listRows() === original).toBe(true);
  setProjectFilter(["second"]);
  apply({ groups: [{ ...groups[64], group: "second" }] });
  expect(filterCounts().working).toBe(1);
  expect(shownSummary().shown).toBe(2);
  expect(projectChoices().map(p => p.count)).toEqual([128, 2]);
  setProjectFilter([]);
  expect(listRows() === original).toBe(false);
  expect(listRows().slice(-2).map(row => row.id)).toEqual(["\nrun:64", "\nrun:129"]);
  setProjectFilter(["second"]);
  apply({ computers: [{ computer: "", status: "reconnecting", attempt: 1 }] });
  expect(shownSummary().working).toBe(0);
  apply({ computers: [{ computer: "", status: "live", attempt: 0 }], replaces: [{ computer: "", rows: [row(129)] }] });
  expect(shownSummary()).toEqual({ shown: 1, attention: 0, working: 0 });
  expect(projectChoices().map(p => p.count)).toEqual([0, 1]);
  setProjectFilter([]);
});

it("keeps task targets and reactive rows through same-project selection and assignment replays", () => {
  apply({ replaces: [{ computer: "", rows: [] }] });
  const { initial, row } = projectListFixture(130, 2);
  apply(initial);
  setSelectedKey("\nrun:0");
  const targets = projectSessions(), order = orderedRows(), list = listRows();
  expect(targets.length).toBe(65);
  setSelectedKey("\nrun:64");
  apply({ groups: initial.groups, upserts: [row(64, true)] });
  expect(projectSessions() === targets).toBe(true);
  expect(orderedRows() === order).toBe(true);
  expect(listRows() === list).toBe(true);
  expect(targets[32].status).toBe("working");
  expect(counts().working).toBe(1);
  const next = row(64);
  apply({ upserts: [{ ...next, row: { ...next.row, needs_attention: true, needs_action: true } }] });
  expect(counts().working).toBe(0);
  expect(shownSummary().attention).toBe(1);
  apply({ upserts: [next] });
  expect(shownSummary().attention).toBe(0);
  setSelectedKey("\nrun:1");
  expect(projectSessions()[0].key).toBe("\nrun:1");
  apply({ groups: [{ ...initial.groups[64], group: "p1" }] });
  expect(projectSessions().length).toBe(66);
  apply({ removes: [{ computer: "", key: "run:64" }] });
  expect(orderedRows().length).toBe(129);
  expect(projectSessions().length).toBe(65);
  setSelectedKey(undefined);
  expect(projectSessions()).toEqual([]);
});

it("tracks the first and last parent link and roster in a previously flat project", () => {
  const { initial, row } = projectListFixture(130, 2);
  const first = row(0), last = row(128);
  const lead = { ...first, row: { ...first.row, session_id: "lead" } };
  const parent = { machine: "box", name: lead.row.name, session_id: "lead", run_id: "run-0",
    conversation_id: "conv-0", state: "running" };
  apply({ ...initial, machines: [{ computer: "", machine: machineMeta("host", {}, { machine_id: "box" }) }],
    upserts: [lead] });
  const card = (key: string) => listRows().find(r => r.type === "card" && r.id === key);
  expect(hasParents()).toBe(false);
  expect(card("\nrun:128")).not.toHaveProperty("parentKey");
  apply({ upserts: [{ ...last, row: { ...last.row, parent } }] });
  expect(hasParents()).toBe(true);
  expect(card("\nrun:128")).toMatchObject({ parentKey: "\nrun:0", depth: 1 });
  apply({ upserts: [last] });
  expect(hasParents()).toBe(false);
  expect(card("\nrun:128")).not.toHaveProperty("parentKey");
  const sibling = card("\nrun:1");
  const roster = { subagents: { helper: { state: "working" } } };
  apply({ upserts: [{ ...last, row: { ...last.row, ...roster } }] });
  expect(card("\nrun:1")).toBe(sibling);
  expect(listRows().some(r => r.type === "child" && r.child.id === "helper")).toBe(true);
  apply({ upserts: [{ ...last, row: { ...last.row, subagents: { helper: { state: "input" } } } }] });
  expect(listRows().find(r => r.type === "child")).toMatchObject({ child: { state: "attention" } });
  apply({ upserts: [last] });
  expect(listRows().some(r => r.type === "child")).toBe(false);
  expect(card("\nrun:1")).toBe(sibling);
});

it("tracks account and state changes across count blocks without publishing identical totals", () => {
  const { initial, row } = projectListFixture(260, 2);
  apply(initial);
  const choices = pickerCounts();
  apply({ upserts: [row(128, true)] });
  expect(pickerCounts()).toBe(choices);
  expect(choices.project.get("p0")).toBe(130);
  const bound = (i: number) => {
    const next = row(i);
    return { ...next, row: { ...next.row, account_id: "other", status: "paused" } };
  };
  apply({ upserts: [bound(0), bound(128), bound(258), bound(259)] });
  const binding = accountBinding("", "claude", "other");
  expect(pickerCounts().account.get(binding)).toBe(4);
  setProjectFilter(["p0"]);
  expect(pickerCounts().account.get(binding)).toBe(3);
  setAccountFilter([binding]);
  expect(shownSummary().shown).toBe(3);
  expect([...pickerCounts().project.values()]).toEqual([3, 1]);
  setStateFilter("paused");
  apply({ upserts: [row(128)] });
  expect(shownSummary().shown).toBe(2);
  expect(pickerCounts().machine.get("")).toBe(2);
  setStateFilter("all");
  setAccountFilter([]);
  setProjectFilter([]);
});
