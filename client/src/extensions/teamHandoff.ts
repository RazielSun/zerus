import { invoke } from "@tauri-apps/api/core";
import { boardUuid, validBoardToken, type BoardProvider } from "./boards";
import { validPackageId } from "./packages";

// Only the trusted window can offer one exact assignment for native review.
// The package never receives this result, a native credential or a task command.
export type Assignment = BoardProvider & {
  epoch: string; revision: number; task: string; memberId: string; attempt: number; stage: number; round: number;
};
export type HandoffSource = Assignment & { project: string; team: string };
export type Handoff = {
  source: HandoffSource; title: string; requestId: string; status: "queued" | "created" | "refused" | "unknown";
};
type Page = { items: Handoff[]; next?: number };
const workStates = ["waiting", "pending", "in_progress", "reported", "accepted", "cancelled"] as const;
type Outcome = { state: typeof workStates[number]; report: boolean };
export type TeamResult = Outcome & { checkedAt: number };
export type TeamWork = Outcome & {
  requestId: string; node: number; generation: number; revision: number;
  worker?: string; archived: boolean; fingerprint: string; changed: boolean;
};

const positive = (v: number) => Number.isSafeInteger(v) && v > 0;
const bounded = (s: string, limit: number) => typeof s === "string" && s.length <= limit && !!s.trim() &&
  !/[\p{Cc}\u2028-\u202e\u2066-\u2069]/u.test(s);
function valid(item: Handoff) {
  const s = item?.source;
  return !!s && boardUuid(item.requestId) && bounded(item.title, 512) &&
    ["queued", "created", "refused", "unknown"].includes(item.status) &&
    validPackageId(s.id) && validBoardToken(s.digest) && validBoardToken(s.epoch) &&
    positive(s.packageRevision) && positive(s.revision) && positive(s.attempt) &&
    positive(s.stage) && s.stage <= 12 && positive(s.round) && s.round <= 8 &&
    typeof s.task === "string" && /^[a-z0-9][a-z0-9_-]{0,63}$/.test(s.task) &&
    boardUuid(s.memberId) && bounded(s.project, 128) && boardUuid(s.team);
}

const sameAttempt = (a: Assignment, b: Assignment) => a.id === b.id && a.epoch === b.epoch && a.task === b.task &&
  a.memberId === b.memberId && a.attempt === b.attempt && a.stage === b.stage && a.round === b.round;
const sameSource = (a: HandoffSource, b: HandoffSource) => sameAttempt(a, b) &&
  a.project === b.project && a.team === b.team && a.digest === b.digest &&
  a.packageRevision === b.packageRevision && a.revision === b.revision;

export async function lookupHandoff(source: Assignment) {
  const row = await invoke<Handoff | null>("extension_team_handoff", { request: { op: "lookup", source } });
  // An assignment survives a package update. Native lookup resolves the
  // installation and returns the pins captured at the original confirmation.
  if (row !== null && (!valid(row) || !sameAttempt(row.source, source))) throw "invalid";
  return row;
}

export async function sendHandoff(source: HandoffSource) {
  const row = await invoke<Handoff>("extension_team_handoff", { request: { op: "send", source } });
  if (!valid(row) || !sameSource(row.source, source)) throw "invalid";
  return row;
}

export async function checkHandoff(original: Handoff) {
  const requestId = original.requestId;
  const row = await invoke<Handoff>("extension_team_handoff", { request: { op: "check", requestId } });
  if (!valid(row) || row.requestId !== requestId || !sameSource(row.source, original.source) ||
    row.title !== original.title) throw "invalid";
  return row;
}

// Only the desktop sees the native worker and the exact evidence fingerprint.
// The planner may receive a dated status after separate owner confirmation.
export function validTeamResult(value: TeamResult) {
  return !!value && Object.keys(value).length === 3 && workStates.includes(value.state) &&
    typeof value.report === "boolean" && positive(value.checkedAt) && value.checkedAt <= 8_640_000_000_000_000;
}

export async function checkTeamWork(item: Handoff) {
  if (item.status !== "queued") throw "invalid";
  const requestId = item.requestId;
  const work = await invoke<TeamWork>("extension_team_handoff", { request: { op: "work", requestId } });
  if (work?.requestId !== requestId || !workStates.includes(work.state) || !positive(work.revision) ||
    !positive(work.node) || work.node > 0xffffffff || !positive(work.generation) || work.generation > 0xffffffff ||
    typeof work.archived !== "boolean" || typeof work.report !== "boolean" || typeof work.changed !== "boolean" ||
    !validBoardToken(work.fingerprint) || (work.worker === undefined ? work.report :
      work.changed || !bounded(work.worker, 128) || new TextEncoder().encode(work.worker).length > 128)) throw "invalid";
  return work;
}

export async function shareTeamWork(item: Handoff, source: Assignment, work: TeamWork) {
  if (item.status !== "queued" || work.changed || !work.worker || !sameAttempt(item.source, source) ||
      item.requestId !== work.requestId) throw "invalid";
  const { requestId, fingerprint } = work;
  const response = await invoke<{ requestId: string; teamResult: TeamResult }>("extension_team_handoff", {
    request: { op: "share", source, requestId, fingerprint },
  });
  if (response?.requestId !== requestId || !validTeamResult(response.teamResult) ||
    response.teamResult.state !== work.state || response.teamResult.report !== work.report) throw "invalid";
  return response.teamResult;
}

export async function handoffHistory(before?: number) {
  const request = before === undefined ? { op: "history" } : { op: "history", before };
  const page = await invoke<Page>("extension_team_handoff", { request });
  if (!Array.isArray(page?.items) || page.items.length > 20 || !page.items.every(valid) ||
    new Set(page.items.map(row => row.requestId)).size !== page.items.length ||
    page.next !== undefined && (!positive(page.next) || before !== undefined && page.next >= before)) throw "invalid";
  return page;
}
