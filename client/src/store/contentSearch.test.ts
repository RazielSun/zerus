// @vitest-environment happy-dom
import { afterEach, expect, it, vi } from "vitest";
import { applyBatch } from "./catalog";
import { setPage, setSearch, setStateFilter } from "./ui";
import { groupCalls, type SearchItem, contentSearch, searchItems, searchStatus } from "./contentSearch";
import { metadataMatches, type SearchReply } from "./content-search-model";
import { emptyBatch } from "../types";
import { rowOut } from "./testing";

const fixture = vi.hoisted(() => ({ answer: (_reply: SearchReply) => {} }));
vi.mock("./content-search-model", async (importOriginal) => {
  const model = await importOriginal<typeof import("./content-search-model")>();
  return {
    ...model, metadataMatches: vi.fn(model.metadataMatches),
    createContentSearch: () => model.createContentSearch({
      cancel() {}, read: () => new Promise((resolve) => { fixture.answer = resolve; }),
    }),
  };
});

afterEach(() => {
  setSearch(""); contentSearch.dispose(); vi.useRealTimers();
});

it("stops at the metadata cap and adds local hits without scanning the catalog again", async () => {
  vi.useFakeTimers();
  const rows = Array.from({ length: 320 }, (_, n) => rowOut("", n, { run_id: String(n) }));
  applyBatch({ ...emptyBatch(), computers: [{ computer: "", status: "live", attempt: 0 }], upserts: rows });
  setPage("sessions"); setStateFilter("all"); setSearch("sample-project");
  expect(searchItems()).toHaveLength(300);
  expect(searchStatus()).toContain("Limited history searched");
  expect(metadataMatches).toHaveBeenCalledTimes(301);
  await vi.advanceTimersByTimeAsync(150);
  const { session } = searchItems()[0];
  vi.mocked(metadataMatches).mockClear();
  fixture.answer({ query: "sample-project", truncated: false, unavailable_sessions: 0, results: [{
    name: session.name, run_id: session.runId!, conversation_id: "", archive_id: "", message_id: "one",
    at: 1, role: "assistant", snippet: "sample-project", event: { type: "AgentMessage", detail: "sample-project" },
    content_truncated: false, session: null, group: "",
  }] });
  await vi.advanceTimersByTimeAsync(0);
  expect(searchItems()[1].found?.hit.message_id).toBe("one");
  expect(metadataMatches).not.toHaveBeenCalled();
  setSearch("missing");
  expect(searchItems()).toHaveLength(0);
  expect(metadataMatches).toHaveBeenCalledTimes(320);
});

it("collapses only complete identical calls in the same session and keeps the original IDs", () => {
  const calls = ["a","a","b","a","a"].map((key, index) => ({
    id: String(index), session: { key }, found: { hit: {
      category: index === 4 ? "output" : "tool", event: { detail: "read file" }, content_truncated: index === 3,
    } },
  })) as unknown as SearchItem[];
  const grouped = groupCalls(calls, new Set());
  expect(grouped.map((item) => item.id)).toEqual(["0","2","3","4"]);
  expect(grouped[0].repeats).toBe(2);
  expect(groupCalls(calls, new Set(["0"]))).toEqual(calls);
});
