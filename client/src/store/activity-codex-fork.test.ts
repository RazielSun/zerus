// @vitest-environment happy-dom
import { execFileSync } from "node:child_process";
import { createHash, randomUUID } from "node:crypto";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, it } from "vitest";
import { createActivity } from "./activity";
import { readsOlder } from "../ui/sessions/Activity";
import { buildTranscript } from "../ui/sessions/transcript";

const hgs = process.env.HGS_TEST_BIN;

it.skipIf(!hgs)("opens the native parent in desktop Activity and reads earlier with no journal rows", async () => {
  const root = mkdtempSync(join(tmpdir(), "zerus-desktop-fork-"));
  const state = join(root, "state"), home = join(root, "codex"), sessions = join(home, "sessions");
  const socket = join(root, "tmux");
  for (const dir of [state, sessions, socket]) mkdirSync(dir, { recursive: true, mode: 0o700 });
  const env = Object.fromEntries(Object.entries(process.env).filter(([key]) =>
    !key.startsWith("HGS_") && !["TMUX", "TMUX_TMPDIR", "TMUX_PANE"].includes(key)));
  Object.assign(env, { HOME: root, USERPROFILE: root, HGS_STATE_DIR: state,
    HGS_CONFIG_DIR: join(root, "config"), HGS_SELF: "desktop-fork-test", HGS_PEERS: "", TMUX_TMPDIR: socket });
  const parent = randomUUID(), conversationId = randomUUID(), runId = randomUUID();
  const name = "codex/desktop-fork/child", key = `run:${runId}`;
  const reply = (index: number) => ({ type: "event_msg", timestamp: 1_700_000_000 + index,
    payload: { type: "agent_message", id: `native-${index}`, message: `Parent reply ${index}` } });
  const log = (id: string, rows: unknown[], base?: {thread_id: string; end_byte_offset: number; end_ordinal_exclusive: number}) =>
    [{ type: "session_meta", payload: base ? { id, history_mode: "paginated", history_base: base } : { id } }, ...rows]
      .map(row => JSON.stringify(row) + "\n").join("");
  const source = log(parent, Array.from({ length: 240 }, (_, index) => reply(index)));
  const child = join(sessions, `rollout-${conversationId}.jsonl`);
  const run = (args: string[], input?: unknown) => JSON.parse(execFileSync(hgs!, args, {
    env, input: input === undefined ? undefined : JSON.stringify(input), encoding: "utf8", timeout: 10_000, maxBuffer: 2 << 20,
  }));
  const boundaries: (string | undefined)[] = [];
  const store = createActivity({
    follow: async () => {}, unfollow: async () => {},
    inheritedHistory: async (target, before) => {
      boundaries.push(before);
      return run(["history", target.name, "--json"], { request_id: randomUUID(),
        expected_run_id: target.runId, expected_conversation_id: target.conversationId,
        limit: 100, inherited_only: true, before });
    },
  });
  try {
    writeFileSync(join(sessions, `rollout-${parent}.jsonl`), source + JSON.stringify(reply(240)) + "\n", { mode: 0o600 });
    writeFileSync(child, log(conversationId, [], { thread_id: parent, end_byte_offset: Buffer.byteLength(source),
      end_ordinal_exclusive: 241 }), { mode: 0o600 });
    writeFileSync(join(state, createHash("sha256").update(name).digest("hex") + ".json"),
      JSON.stringify({ version: 1, name, agent: "codex", run_id: runId, conversation_id: conversationId,
        transcript: child, agent_home: home, state: "stopped", fork_parent_id: parent, created: 1_700_000_241 }), { mode: 0o600 });
    store.follow({ id: key, key, name, runId, conversationId, computer: "" });
    const inspection = run(["inspect", name, "--skip-processes"]);
    expect(inspection.events).toEqual([]);
    store.applyActivity([{ computer: "", key, kind: "state", payload: { value: inspection, rev: 1 } }]);
    const replies = () => buildTranscript(store.events(), store.transcriptSummary())
      .flatMap(item => item.kind === "agent" && "body" in item ? [item.body] : []);
    expect(replies()).toEqual(Array.from({ length: 100 }, (_, index) => `Parent reply ${index + 140}`));
    expect(readsOlder(store)).toBe(true);
    await store.loadOlder();
    expect(replies()).toEqual(Array.from({ length: 200 }, (_, index) => `Parent reply ${index + 40}`));
    await store.loadOlder();
    expect(replies()).toEqual(Array.from({ length: 240 }, (_, index) => `Parent reply ${index}`));
    expect(readsOlder(store)).toBe(false);
    expect(boundaries[0]).toBeUndefined();
    expect(boundaries.slice(1)).toHaveLength(2);
    expect(new Set(boundaries.slice(1)).size).toBe(2);
  } finally {
    store.follow(undefined);
    rmSync(root, { recursive: true });
  }
}, 25_000);
