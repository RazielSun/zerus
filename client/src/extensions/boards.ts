import { invoke } from "@tauri-apps/api/core";
import { packages } from "./packages";
import { extensionsPaused } from "./diagnostics";

export type BoardProvider = { id: string; digest: string; packageRevision: number };
export type BoardBinding = { machine: string; conversation: string };
export type BoardTask = {
  task: string; title: string; assignee: string;
  status: "todo" | "working" | "review" | "accepted"; attempt: number; binding?: BoardBinding;
};
export type BoardChange =
  | { action: "create"; task: string; title: string; assignee: string }
  | { action: "start" | "accept"; task: string }
  | { action: "submit" | "return"; task: string; note: string }
  | { action: "reassign"; task: string; assignee: string };
export type BoardEvent = {
  revision: number; action: BoardChange["action"]; task: string; attempt: number;
  assignee: string; note?: string;
};
export type BoardPage = { revision: number; tasks: BoardTask[]; next?: number };
export type BoardHistory = { revision: number; events: BoardEvent[]; next?: number };

export function boardProviders(scope: "page" | "tab"): BoardProvider[] {
  const snapshot = packages.snapshot();
  if (extensionsPaused() || !snapshot || packages.failed()) return [];
  const slot = scope === "page" ? "workspace.page/1" : "session.tab/1";
  return snapshot.packages.filter(p => p.enabled && !p.incompatible && p.manifest.contributes.some(c => c.slot === slot))
    .map(p => ({ id: p.manifest.id, digest: p.digest, packageRevision: snapshot.revision }));
}

type Reply = BoardPage & BoardHistory & {
  apiVersion: number; kind: string; receipt?: BoardEvent & { requestId: string }; id: string; digest: string; api: string; action: string; packageRevision: number;
  requestId?: string; changed?: boolean; binding?: BoardBinding; task?: string;
};
const exact = (a?: BoardBinding, b?: BoardBinding) => a?.machine === b?.machine && a?.conversation === b?.conversation;
const integer = (n: unknown) => Number.isSafeInteger(n) && Number(n) >= 0;

async function exchange(provider: BoardProvider, binding: BoardBinding | undefined, fields: {
  action: string; cursor?: number; task?: string; requestId?: string; revision?: number;
}): Promise<Reply> {
  const api = binding ? "board.assigned/1" : "board.tasks/1";
  const { id, digest, packageRevision } = provider;
  const active = () => boardProviders(binding ? "tab" : "page").some(p =>
    p.id === id && p.digest === digest && p.packageRevision === packageRevision);
  if (!active()) throw "stale";
  const text = JSON.stringify({ api, id, digest, packageRevision, binding, ...fields });
  const reply = await invoke<Reply>("extension_board", { text });
  if (!active()) throw "stale";
  if (reply?.apiVersion !== 1 || reply.kind !== "zerus-board" || reply.api !== api || reply.packageRevision !== packageRevision ||
    reply.id !== id || reply.digest !== digest || !exact(reply.binding, binding) || reply.action !== fields.action ||
    reply.requestId !== fields.requestId || reply.task !== fields.task || !integer(reply.revision) ||
    (reply.next !== undefined && (!integer(reply.next) || reply.next < 1 || reply.next > reply.revision ||
      (fields.cursor !== undefined && reply.next >= fields.cursor)))) throw "storage";
  return reply;
}

export async function readBoard(provider: BoardProvider, binding?: BoardBinding, cursor?: number): Promise<BoardPage> {
  const data = await exchange(provider, binding, { action: "list", cursor });
  if (!Array.isArray(data.tasks) || data.tasks.length > 20 || data.tasks.some(t =>
    !t || !integer(t.attempt) || !["todo", "working", "review", "accepted"].includes(t.status) ||
    !t.task || !t.title || !t.assignee || (binding && !exact(binding, t.binding)))) throw "storage";
  return data;
}

export async function boardHistory(provider: BoardProvider, task: string, binding?: BoardBinding, cursor?: number): Promise<BoardHistory> {
  const data = await exchange(provider, binding, { action: "history", task, cursor });
  if (!Array.isArray(data.events) || data.events.length > 20 || data.events.some(e =>
    !e || e.task !== task || !integer(e.attempt) || !integer(e.revision) || e.revision < 1 || e.revision > data.revision || !e.assignee ||
    !["create", "start", "submit", "return", "accept", "reassign"].includes(e.action))) throw "storage";
  return data;
}

export async function changeBoard(provider: BoardProvider, revision: number, change: BoardChange, binding?: BoardBinding) {
  const requestId = crypto.randomUUID();
  const data = await exchange(provider, binding, { ...change, revision, requestId });
  const receipt = data.receipt;
  if (data.revision !== revision + 1 || !receipt || receipt.revision !== data.revision ||
    receipt.requestId !== requestId || receipt.action !== change.action || receipt.task !== change.task ||
    !integer(receipt.attempt) || !receipt.assignee ||
    ("assignee" in change && change.assignee !== receipt.assignee) ||
    ("note" in change && change.note !== receipt.note)) throw "storage";
  return data.revision;
}

export async function watchBoard(provider: BoardProvider, binding: BoardBinding | undefined, revision: number) {
  const data = await exchange(provider, binding, { action: "watch", revision });
  if (data.changed !== (data.revision !== revision)) throw "storage";
  return data.changed;
}
