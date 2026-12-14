import { request } from "./api";
import { untrack } from "solid-js";
import { catalog } from "../../store/catalog";
import { machineCards } from "../../store/machines";
import { groupOf, grouping } from "../../store/organization";
import { accountFiltersView } from "../../bridge";
import { accountsPage } from "../../store/accounts";
import { accountMark } from "../../store/accountMarks";
import { settings } from "../../store/settings";
import type { Label, Query, Result, Page } from "./report";
import UsageWorker from "./usage.worker?worker";

// A direct visit need not have mounted Accounts. Ask for the local catalog
// only, without starting quota checks or subscribing to the Accounts screen.
async function localAccounts(stopped: () => boolean) {
  const cached = accountsPage().accounts;
  if (cached.some((a) => a.members.some((m) => m.host === ""))) return cached;
  try {
    let view = await accountFiltersView(true, [""]);
    for (let i = 0; i < 8 && view.catalog_loading; i++) {
      if (stopped() || view.accounts.some((a) => a.members.some((m) => m.host === ""))) break;
      await new Promise((resolve) => setTimeout(resolve, 100));
      if (stopped()) break;
      view = await accountFiltersView(false, [""]);
    }
    return view.accounts;
  } catch {
    // Missing labels must not hide recorded totals.
    return cached;
  }
}

// No catalog subscriptions and no per-session IPC. Resolve only the IDs
// needed for a user-requested snapshot, yielding between bounded chunks.
export function loader(onResult: (r: Result, q: Query) => void, failed: () => void) {
  const worker = new UsageWorker();
  let stopped = false,
    seq = 0;
  // Coalesce bursts while an earlier aggregation is running.
  let running: Query | undefined, latest: Query | undefined;
  const query = (q: Query) => {
    if (stopped) return;
    if (running) {
      latest = q;
      return;
    }
    running = q;
    worker.postMessage({ query: q, seq: ++seq });
  };
  let ack: ((r: Message) => void) | undefined;
  interface Message {
    meta: Page;
    remaining: number;
    failed?: boolean;
    seq: number;
    result?: Result;
  }
  function stop() {
    stopped = true;
    worker.terminate();
    ack?.({ failed: true } as Message);
    ack = undefined;
  }
  worker.onerror = () => {
    stop();
    failed();
  };
  worker.onmessage = ({ data }: MessageEvent<Message>) => {
    if (data.failed) {
      stop();
      failed();
      return;
    }
    if (data.result) {
      const completed = running;
      running = undefined;
      if (latest) {
        const next = latest;
        latest = undefined;
        query(next);
      } else if (data.seq === seq && completed) onResult(data.result, completed);
      return;
    }
    const cb = ack;
    ack = undefined;
    cb?.(data);
  };
  function send(body: object) {
    if (stopped) throw Error();
    return new Promise<Message>((resolve, reject) => {
      ack = (r) => (r.failed ? reject(Error()) : resolve(r));
      worker.postMessage(body);
    });
  }
  async function load(time: number[], machine: string) {
    const from = time[0],
      until = time[time.length - 1];
    let cursor: unknown,
      meta!: Page,
      remaining = 0;
    for (let i = 0; i < 64; i++) {
      if (stopped) throw Error();
      const page = await request({ action: "read", from, until, cursor }, () => stopped);
      ({ meta, remaining } = await send({ page }));
      cursor = meta.next;
      if (!cursor) break;
    }
    if (cursor) throw Error();
    if (!remaining) return meta;
    const accounts: Label[] = [];
    for (const a of await localAccounts(() => stopped))
      for (const m of a.members) {
        if (m.host !== "" || !m.id) continue;
        const mark = accountMark(a, settings, m.machine);
        accounts.push({
          id: m.id,
          name: m.label || m.id,
          agent: m.provider,
          machine: m.machine,
          mark: mark.emoji || mark.glyph,
          color: mark.color,
        });
      }
    await send({ accounts, machine: machineCards[""]?.host || machine });
    const seen = new Set<string>();
    const headers = new Map(grouping().headers.map((h) => [h.id, h.name]));
    const length = untrack(() => catalog.order.length);
    for (let start = 0; start < length && remaining > 0; start += 256) {
      if (stopped) throw Error();
      const sessions: Label[] = [],
        projects: Label[] = [];
      for (let i = start; i < Math.min(start + 256, length); i++) {
        const s = catalog.rows[catalog.order[i]];
        if (!s || s.computer || !s.conversationId || !["codex", "claude"].includes(s.cmd)) continue;
        const project = groupOf(s.key);
        if (!seen.has(project)) {
          seen.add(project);
          const header = headers.get(project);
          if (header) projects.push({ id: project, name: header });
        }
        sessions.push({ id: s.conversationId, agent: s.cmd, name: s.title || s.name, project, machine: s.machine });
      }
      ({ remaining } = await send({ sessions, projects }));
    }
    return meta;
  }
  return { load, stop, query };
}
