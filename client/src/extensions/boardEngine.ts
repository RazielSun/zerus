import { boardExchange, boardUuid, type BoardPage, type BoardProvider } from "./boards";
import { validTeamResult, type TeamResult } from "./teamHandoff";
import {
  boardEngine, packages, validBoardEngine, validBoardWorkflow, validStageRoles,
  type BoardEngine, type BoardWorkflow, type StageRole,
} from "./packages";

export type TeamMember = { memberId: string; roles: StageRole[] };
export type PlanTask = {
  id: string; title: string; dependsOn: string[];
  status: "blocked" | "ready" | "assigned" | "working" | "review" | "accepted" | "cancelled" | "vacant" | "escalated";
  stage: number; role: StageRole; round: number; attempt: number; memberId?: string; note?: string;
  workflow: BoardWorkflow; roles: StageRole[]; implementers: string[]; teamResult?: TeamResult;
};
export type TeamPlan = { tasks: PlanTask[]; members: TeamMember[] };
export type EngineSnapshot = { plan: TeamPlan; scheduled: boolean; revision: number };
export type EngineCommand =
  | { op: "staff"; memberId: string; roles: StageRole[] }
  | { op: "assign"; task: string; memberId: string }
  | { op: "create"; task: string; title: string; dependsOn: string[] }
  | { op: "edit"; task: string; dependsOn: string[] }
  | { op: "tick" | "archive" }
  | { op: "schedule"; enabled: boolean }
  | { op: "accept" | "start"; task: string; attempt: number }
  | { op: "return" | "submit"; task: string; attempt: number; note: string }
  | { op: "cancel" | "restart"; task: string };

export function engineFor(provider: BoardProvider) {
  const snapshot = packages.snapshot();
  if (snapshot?.revision !== provider.packageRevision) return;
  const item = snapshot.packages.find(({ manifest, digest, enabled, incompatible }) =>
    enabled && !incompatible && manifest.id === provider.id && digest === provider.digest);
  return item && boardEngine(item.manifest);
}

const taskKey = (id: string) => typeof id === "string" && /^[a-z0-9][a-z0-9_-]{0,63}$/.test(id);
const distinct = (items: string[]) => new Set(items).size === items.length;

function validTask(task: PlanTask) {
  return taskKey(task?.id) && typeof task.title === "string" && !!task.title && [...task.title].length <= 160 &&
    ["blocked", "ready", "assigned", "working", "review", "accepted", "cancelled", "vacant", "escalated"].includes(task.status) &&
    validBoardWorkflow(task.workflow) && validStageRoles(task.roles, task.workflow) &&
    Number.isInteger(task.stage) && task.stage >= 1 && task.stage <= task.roles.length && task.role === task.roles[task.stage - 1] &&
    Number.isInteger(task.round) && task.round >= 1 && task.round <= task.workflow.maxRounds &&
    Number.isSafeInteger(task.attempt) && task.attempt >= 0 &&
    (task.memberId === undefined || boardUuid(task.memberId)) &&
    (task.note === undefined || typeof task.note === "string" && [...task.note].length <= 500) &&
    Array.isArray(task.implementers) && task.implementers.every(boardUuid) &&
    Array.isArray(task.dependsOn) && task.dependsOn.length <= 8 && distinct(task.dependsOn) &&
    task.dependsOn.every(id => taskKey(id) && id !== task.id);
}

// A dependency cycle is an invalid snapshot. A task may only follow a
// prerequisite in an earlier layer, even if the package changes its policy.
export function planLayers(tasks: PlanTask[]) {
  const layers: PlanTask[][] = [], placed = new Set<string>();
  while (placed.size < tasks.length) {
    const next = tasks.filter(task => !placed.has(task.id) && task.dependsOn.every(id => placed.has(id)));
    if (!next.length) throw "storage";
    layers.push(next);
    for (const task of next) placed.add(task.id);
  }
  return layers;
}

function validPlan(plan: TeamPlan, page: BoardPage) {
  if (!Array.isArray(plan?.members) || plan.members.length > 32 || !Array.isArray(plan.tasks) || plan.tasks.length > 32 ||
    !plan.members.every(member => boardUuid(member?.memberId) && Array.isArray(member.roles) &&
      member.roles.length > 0 && member.roles.length <= 2 && distinct(member.roles) &&
      member.roles.every(role => role === "developer" || role === "reviewer")) ||
    !distinct(plan.members.map(m => m.memberId)) || !plan.tasks.every(validTask) || !distinct(plan.tasks.map(t => t.id))) return false;
  for (const row of plan.tasks) {
    if (row.teamResult !== undefined && (!validTeamResult(row.teamResult) || row.role !== "developer" ||
      !row.memberId || !row.attempt || !(row.status === "assigned" || row.status === "working") ||
      !(page.role === "owner" || page.role === "lead" || page.role === "member" && page.actor === row.memberId))) return false;
  }
  planLayers(plan.tasks);
  return true;
}

export type Mutation = { requestId: string; engine: EngineCommand };
type PlanReply = Awaited<ReturnType<typeof boardExchange>> & EngineSnapshot & {
  engine: BoardEngine;
  receipt?: { op: EngineCommand["op"]; digest: string; background: boolean; command: EngineCommand };
};

function exactReceipt(provider: BoardProvider, page: BoardPage, change: Mutation, receipt: PlanReply["receipt"]) {
  const expected = Object.entries(change.engine);
  return receipt?.revision === page.revision + 1 && receipt.action === "engine" && receipt.background === false &&
    receipt.requestId === change.requestId && receipt.actor === page.actor && receipt.op === change.engine.op &&
    receipt.task === ("task" in change.engine ? change.engine.task : undefined) && receipt.digest === provider.digest &&
    !!receipt.command && Object.keys(receipt.command).length === expected.length &&
    expected.every(([key, value]) => Object.hasOwn(receipt.command, key) &&
      JSON.stringify(Reflect.get(receipt.command, key)) === JSON.stringify(value));
}

// An uncertain result authorizes one read, never a replay. A missing receipt
// is not proof of failure, even when the current snapshot looks unchanged.
export async function confirmedChange(provider: BoardProvider, page: BoardPage, token: string | undefined, change: Mutation) {
  const data = await boardExchange(provider, undefined, { action: "receipt", requestId: change.requestId }, token) as PlanReply;
  return data.revision > page.revision && data.protected && data.actor === page.actor && data.epoch === page.epoch &&
    data.role === page.role && exactReceipt(provider, page, change, data.receipt);
}

// Workspace actions never borrow a session's identity. Check the actor, plan
// and command receipt before releasing any response to interactive controls.
export async function exchangePlan(provider: BoardProvider, page: BoardPage, token?: string, change?: Mutation): Promise<EngineSnapshot> {
  const current = engineFor(provider);
  if (!current || !page.protected || !page.workflow) throw "permissions";
  const request = change ? { ...change, action: "engine", revision: page.revision } : { action: "plan" };
  const data = await boardExchange(provider, undefined, request, token) as PlanReply;
  if (data.revision !== page.revision + Number(!!change) || !data.protected || data.epoch !== page.epoch ||
    data.actor !== page.actor || data.role !== page.role) throw change ? "storage" : "stale";
  const { engine, workflow, plan, revision, scheduled, receipt } = data;
  if (!validBoardWorkflow(workflow) || !validBoardEngine(engine, workflow) || typeof scheduled !== "boolean" ||
    workflow.maxRounds !== page.workflow.maxRounds || workflow.stages.length !== page.workflow.stages.length ||
    !workflow.stages.every(({ id, onReturn }, i) => id === page.workflow!.stages[i].id && onReturn === page.workflow!.stages[i].onReturn) ||
    engine.strategy !== current.strategy || engine.roles.join() !== current.roles.join() ||
    engine.views.length !== current.views.length || !engine.views.every(({ id, kind, title }, i) =>
      current.views[i].id === id && current.views[i].kind === kind && current.views[i].title === title) ||
    !validPlan(plan, page)) throw "storage";
  if (change && !exactReceipt(provider, page, change, receipt)) throw "storage";
  return { plan, revision, scheduled };
}
