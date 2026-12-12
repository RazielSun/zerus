import { batch } from "solid-js";
import { expect, it, vi } from "vitest";
import { emptyBatch, type Batch } from "../types";
import { filterCounts, listRows, projectChoices, shownSummary } from "../ui/sessions/model";
import { applyBatch } from "./catalog";
import { applyGrouping } from "./organization";
import { rowOut } from "./testing";
import { setProjectFilter } from "./ui";

vi.hoisted(() => { vi.stubGlobal("location", new URL("http://localhost/")); });

// Opt in with ZERUS_LIST_ROWS=20000. Exercise the app's reactive model,
// including its subscribers, without DOM layout or transport.
const node = globalThis as unknown as {
  process: { env: Record<string, string | undefined>; stdout: { write(text: string): void } };
};
const size = Number(node.process.env.ZERUS_LIST_ROWS);
const projects = 100;
const header = (id: string) => ({
  id, name: id, color: null, accessible: true, collapsed: false, is_default: id === "ungrouped", palette: 0,
});
const row = (i: number, working = false) => rowOut("", i, {
  state: "running", project: `p${i % projects}`, run_id: `run-${i}`, conversation_id: `conv-${i}`,
  status: working ? "working" : "ready", phase: working ? "tool" : "idle", activity: working ? "busy" : "idle",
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
  const rows = Array.from({ length: size }, (_, i) => row(i));
  const groups = rows.map(({ computer, key }, i) => ({
    computer, key, group: `p${i % projects}`, rank: (Math.floor(i / projects) + 1) * 1024,
  }));
  measure("initial", () => apply({
    replaces: [{ computer: "", rows }], computers: [{ computer: "", status: "live", attempt: 0 }], groups,
    grouping: {
      loaded: true, default_project: "ungrouped", ready: true, reason: null, busy: false,
      status: "", status_error: false, conflicts: 0,
      headers: [...Array.from({ length: projects }, (_, p) => header(`p${p}`)), header("ungrouped")],
    },
  }));
  expect(shownSummary().shown).toBe(size);
  for (let i = 0; i < 10; i++) {
    measure("unchanged", () => apply({ upserts: [row(i)] }));
    measure("working", () => apply({ upserts: [row(i, true)] }));
    expect(shownSummary().working).toBe(i + 1);
    expect(filterCounts().working).toBe(i + 1);
  }
  for (let i = 0; i < 5; i++) {
    measure("filter", () => setProjectFilter([`p${i}`]));
    expect(shownSummary().shown).toBe(Math.ceil((size - i) / projects));
    measure("clear", () => setProjectFilter([]));
    expect(shownSummary().shown).toBe(size);
  }
  node.process.stdout.write(JSON.stringify({ size, projects, milliseconds: samples }) + "\n");
}, 180_000);
