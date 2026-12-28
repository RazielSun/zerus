import { invoke } from "@tauri-apps/api/core";
import { boardWorkflow, packages, validBoardWorkflow, type BoardWorkflow } from "./packages";
import { extensionsPaused } from "./diagnostics";

export type BoardProvider = { id: string; digest: string; packageRevision: number };
export type BoardBinding = { machine: string; conversation: string };
export type BoardLink = { machine: string; project: string; task: string };
export type BoardAccess = { protected: boolean; epoch: string; role: "owner" | "lead" | "member" | "local"; actor: string };
export type BoardMember = { memberId: string; role: "lead" | "member" };
export type BoardCredential = BoardMember & { token: string };
export type AccessChange = { action: "protect" } | { action: "grant"; role: BoardMember["role"] } | { action: "revoke"; memberId: string };
export type BoardTask = {
  task: string; title: string; assignee: string;
  status: "todo" | "working" | "review" | "accepted"; attempt: number; binding?: BoardBinding;
  stages?: string[]; stage?: number; memberId?: string; submittedBy?: string; link?: BoardLink;
  workflow?: BoardWorkflow; round?: number; escalated?: boolean;
};
export type BoardChange =
  | { action: "create"; task: string; title: string; assignee: string; memberId?: string; stages?: string[]; link?: BoardLink }
  | ({ task: string; attempt?: number; stage?: number } & (
    | { action: "start" | "accept" | "unlink" }
    | { action: "submit" | "return"; note: string }
    | { action: "reassign"; assignee: string; memberId?: string }
    | { action: "link"; link: BoardLink }
  ));
type Transition = { round?: number; nextStage?: number; nextRound?: number; escalated?: boolean };
export type BoardEvent = Transition & {
  revision: number; action: BoardChange["action"]; task: string; attempt: number;
  assignee: string; note?: string; stage?: number; stageName?: string; actor?: string;
};
export type BoardPage = Partial<BoardAccess> & { revision: number; tasks: BoardTask[]; next?: number; workflow?: BoardWorkflow };
export type BoardHistory = { revision: number; events: BoardEvent[]; next?: number };

// Presentation policy only. The native transaction verifies the principal,
// current task, stage and attempt again before admitting any changes.
export function boardRights(page: BoardPage, task?: BoardTask) {
  const lead = page.protected ? page.role === "owner" || page.role === "lead" : page.role == null || page.role === "local";
  const work = lead ? !task?.memberId : page.role === "member" && !!task?.memberId && task.memberId === page.actor;
  const review = lead && !task?.escalated && (!page.protected || !!task?.submittedBy && task.submittedBy !== page.actor);
  return { lead, work, review };
}

export const boardUuid = (s: unknown): s is string => typeof s === "string" &&
  /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/.test(s) && s !== "00000000-0000-0000-0000-000000000000";
export const validBoardToken = (s: unknown): s is string => typeof s === "string" && /^[a-f0-9]{64}$/.test(s);
const validActor = (s: unknown) => s === "owner" || s === "local" || boardUuid(s);
const validMember = (m: BoardMember) => !!m && boardUuid(m.memberId) && (m.role === "lead" || m.role === "member");
const validStage = (n: unknown) => Number.isInteger(n) && Number(n) > 0 && Number(n) <= 12;
export const validStages = (stages: string[]) => Array.isArray(stages) && validStage(stages.length) &&
  stages.every(label => typeof label === "string" && !!label && label === label.trim() && [...label].length <= 60 &&
    !/[\p{Cc}\u2028-\u202e\u2066-\u2069]/u.test(label)) &&
  new Set(stages.map(label => label.toLowerCase())).size === stages.length;
const validRound = (n: unknown) => Number.isInteger(n) && Number(n) > 0 && Number(n) <= 8;
function validTransition(event: Transition) {
  const { round, nextStage, nextRound, escalated } = event;
  if ([round, nextStage, nextRound, escalated].every(field => field === undefined)) return true;
  return validRound(round) && validStage(nextStage) && validRound(nextRound) && typeof escalated === "boolean";
}

// The active package determines new task rules, even on a session tab.
// Each existing task keeps the rules under which it was created.
function matchesWorkflow(provider: BoardProvider, workflow?: BoardWorkflow) {
  const item = packages.snapshot()?.packages.find(p => p.manifest.id === provider.id && p.digest === provider.digest);
  if (!item) return false;
  const expected = boardWorkflow(item.manifest);
  if (!expected) return workflow === undefined;
  return validBoardWorkflow(workflow) && expected.maxRounds === workflow.maxRounds &&
    expected.stages.length === workflow.stages.length && expected.stages.every(({ id, onReturn }, i) =>
      workflow.stages[i].id === id && workflow.stages[i].onReturn === onReturn);
}

function validTask(t: BoardTask) {
  if (t.stages !== undefined && !validStages(t.stages)) return false;
  if ((t.stage !== undefined || t.stages) && (!validStage(t.stage) || t.stage! > (t.stages?.length ?? 1))) return false;
  if (t.workflow !== undefined) {
    if (!validBoardWorkflow(t.workflow) || !validRound(t.round) || t.round! > t.workflow.maxRounds ||
      typeof t.escalated !== "boolean" || t.escalated && (t.status !== "review" || t.round !== t.workflow.maxRounds) ||
      t.status === "accepted" && t.stage !== t.workflow.stages.length ||
      t.stages?.length !== t.workflow.stages.length || !t.workflow.stages.every((s, i) => s.id === t.stages![i])) return false;
  } else if (t.round !== undefined || t.escalated !== undefined) return false;
  if (t.memberId !== undefined && !boardUuid(t.memberId)) return false;
  if (t.submittedBy !== undefined && !validActor(t.submittedBy)) return false;
  if (t.binding !== undefined && (!boardUuid(t.binding?.conversation) || !boardUuid(t.binding?.machine))) return false;
  return t.link === undefined || (boardUuid(t.link?.task) && boardUuid(t.link?.machine) &&
    typeof t.link.project === "string" && !!t.link.project.trim() && [...t.link.project].length <= 160);
}

export function boardProviders(scope: "page" | "tab"): BoardProvider[] {
  const snapshot = packages.snapshot();
  if (extensionsPaused() || !snapshot || packages.failed()) return [];
  const slot = scope === "page" ? "workspace.page/1" : "session.tab/1";
  return snapshot.packages.filter(p => p.enabled && !p.incompatible && p.manifest.contributes.some(c => c.slot === slot))
    .map(p => ({ id: p.manifest.id, digest: p.digest, packageRevision: snapshot.revision }));
}

type Receipt = Transition & { requestId: string; revision: number; action: string; task?: string; stage?: number; attempt?: number; note?: string;
  assignee?: string; memberId?: string; role?: string; actor?: string };
type Reply = BoardPage & BoardHistory & {
  job?: unknown;
  apiVersion: number; kind: string; receipt?: Receipt; id: string; digest: string; api: string; action: string; packageRevision: number;
  requestId?: string; changed?: boolean; binding?: BoardBinding; task?: string; members?: BoardMember[]; credential?: BoardCredential;
};
const exact = (a?: BoardBinding, b?: BoardBinding) => a?.machine === b?.machine && a?.conversation === b?.conversation;
const integer = (n: unknown) => Number.isSafeInteger(n) && Number(n) >= 0;

async function exchange(provider: BoardProvider, binding: BoardBinding | undefined, fields: {
  action: string; cursor?: number; task?: string; requestId?: string; revision?: number;
}, token?: string): Promise<Reply> {
  const api = binding ? "board.assigned/1" : "board.tasks/1";
  const { id, digest, packageRevision } = provider;
  const active = () => boardProviders(binding ? "tab" : "page").some(p =>
    p.id === id && p.digest === digest && p.packageRevision === packageRevision);
  if (!active()) throw "stale";
  if (token !== undefined && !validBoardToken(token)) throw "invalid";
  const text = JSON.stringify({ api, id, digest, packageRevision, binding, ...fields, token });
  const reply = await invoke<Reply>("extension_board", { text });
  if (!active()) throw "stale";
  if (reply?.apiVersion !== 1 || reply.kind !== "zerus-board" || reply.api !== api || reply.packageRevision !== packageRevision ||
    reply.id !== id || reply.digest !== digest || !exact(reply.binding, binding) || reply.action !== fields.action ||
    reply.requestId !== fields.requestId || reply.task !== fields.task || !integer(reply.revision) ||
    (reply.next !== undefined && (!integer(reply.next) || reply.next < 1 || reply.next > reply.revision ||
      (fields.cursor !== undefined && reply.next >= fields.cursor)))) throw "storage";
  return reply;
}
export { exchange as boardExchange };

export async function readBoard(provider: BoardProvider, binding?: BoardBinding, cursor?: number, token?: string): Promise<BoardPage> {
  const data = await exchange(provider, binding, { action: "list", cursor }, token);
  const { actor, role, epoch } = data;
  const legacy = !token && [actor, role, epoch, data.protected].every(value => value === undefined);
  if (!legacy && (!validBoardToken(epoch) || typeof data.protected !== "boolean" ||
    (token ? !data.protected || !boardUuid(actor) || (role !== "member" && role !== "lead")
      : data.protected ? role !== "owner" || actor !== "owner" : role !== "local" || actor !== "local"))) throw "storage";
  if (!matchesWorkflow(provider, data.workflow) || !Array.isArray(data.tasks) || data.tasks.length > 20 || data.tasks.some(t =>
    !t || !integer(t.attempt) || !["todo", "working", "review", "accepted"].includes(t.status) ||
    !t.task || !t.title || !t.assignee || !validTask(t) || (!data.protected && t.memberId !== undefined) ||
    (binding && !exact(binding, t.binding)))) throw "storage";
  return data;
}

export async function boardHistory(provider: BoardProvider, task: string, binding?: BoardBinding, cursor?: number, token?: string): Promise<BoardHistory> {
  const data = await exchange(provider, binding, { action: "history", task, cursor }, token);
  if (!Array.isArray(data.events) || data.events.length > 20 || data.events.some(e =>
    !e || e.task !== task || !integer(e.attempt) || !integer(e.revision) || e.revision < 1 || e.revision > data.revision || !e.assignee ||
    (e.stage !== undefined && !validStage(e.stage)) || (e.stageName !== undefined && typeof e.stageName !== "string") ||
    (e.actor !== undefined && !validActor(e.actor)) || !validTransition(e) ||
    !["create", "start", "submit", "return", "accept", "reassign", "link", "unlink"].includes(e.action))) throw "storage";
  return data;
}

export async function changeBoard(provider: BoardProvider, revision: number, change: BoardChange, binding?: BoardBinding, token?: string) {
  const requestId = crypto.randomUUID();
  const data = await exchange(provider, binding, { ...change, revision, requestId }, token);
  const receipt = data.receipt;
  if (data.revision !== revision + 1 || !receipt || receipt.revision !== data.revision ||
    receipt.requestId !== requestId || receipt.action !== change.action || receipt.task !== change.task ||
    !integer(receipt.attempt) || !receipt.assignee || !validTransition(receipt) ||
    ("stage" in change && change.stage !== undefined && receipt.stage !== change.stage) ||
    ("attempt" in change && change.attempt !== undefined && receipt.attempt !== change.attempt + Number(change.action === "start")) ||
    ("assignee" in change && change.assignee !== receipt.assignee) ||
    ("note" in change && change.note !== receipt.note)) throw "storage";
  return data.revision;
}

export async function watchBoard(provider: BoardProvider, binding: BoardBinding | undefined, revision: number, token?: string) {
  const data = await exchange(provider, binding, { action: "watch", revision }, token);
  if (data.changed !== (data.revision !== revision)) throw "storage";
  return data.changed;
}

export async function boardMembers(provider: BoardProvider, revision: number, token?: string) {
  const data = await exchange(provider, undefined, { action: "members" }, token);
  if (data.revision !== revision) throw "stale";
  if (!Array.isArray(data.members) || data.members.length > 128 || !data.members.every(validMember) ||
    new Set(data.members.map(m => m.memberId)).size !== data.members.length) throw "storage";
  return data.members.map(({ memberId, role }) => ({ memberId, role }));
}

export async function changeBoardAccess(provider: BoardProvider, revision: number, change: AccessChange, token?: string) {
  const requestId = crypto.randomUUID();
  const data = await exchange(provider, undefined, { ...change, revision, requestId }, token);
  const receipt = data.receipt;
  if (data.revision !== revision + 1 || !receipt || receipt.revision !== data.revision || receipt.requestId !== requestId ||
    receipt.action !== change.action || !validActor(receipt.actor) || receipt.actor !== data.actor) throw "storage";
  if (change.action === "revoke") {
    if (receipt.memberId !== change.memberId || data.credential !== undefined) throw "storage";
    return;
  }
  const issued = data.credential;
  if (!issued || !validMember(issued) || !validBoardToken(issued.token) || issued.memberId !== receipt.memberId || issued.role !== receipt.role ||
    issued.role !== (change.action === "protect" ? "lead" : change.role)) throw "storage";
  return issued;
}
