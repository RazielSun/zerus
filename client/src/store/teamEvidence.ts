import { invoke } from "@tauri-apps/api/core";
import { inTauri } from "../bridge";
import type { ServiceNote, TeamChoice } from "./teams";

// The evidence beside one task's decision (zerus-5gcbh): the core's projection
// of one bounded `hgs team evidence --team ID --node N` read. Nothing is cached:
// the inspector reads it for the task it shows and reads again when the task or
// the team's revision changes.
export interface EvidenceVerdict { generation: number; member: string | null; pass: boolean; text: string; text_truncated: boolean }
export interface EvidenceStage { task_uuid?: string | null; node: number; kind: string | null; round: number; state: string; verdict: EvidenceVerdict | null; land_receipt?: LandReceiptView; legacy_land?: boolean }
export interface LandTaskScope { node: number; generation: number; task: { project: string; uuid: string }; attempt_id: string }
export interface LandReceiptView {
  version: number; request_id: string; team: string; member: string;
  session: { machine: string; session_id: string };
  main_observed_at_ms: number; reported_by: string;
  qualification: {
    stage: LandTaskScope; target: LandTaskScope;
    source: { reported_commit: string; qualified_commit: string; main_ref: string; main_base: string };
    gates: { name: string; pass: boolean; evidence_sha256: string }[];
  };
}
export interface EvidenceReport {
  outcome?: "ready" | "blocked" | "review_required" | "unresolved";
  attempt?: string | null;
  generation: number; member: string | null; commit: string; text: string; text_truncated: boolean; notes: ServiceNote[] }
export interface TaskReview {
  task: { project: string; uuid: string }; owner: "person" | "technical"; criterion: string; reviewer: string | null;
  generation: number; state: string; digest: string | null; commit: string | null; attempt: string | null;
  report_id: string | null; card: number | null; opened_ms: number | null; verdict: string | null;
  actor: { kind: string; member: string | null } | null; findings: string | null; decided_ms: number | null;
}
export interface TaskEvidenceView {
  generation?: number; choices?: TeamChoice[]; more_choices?: boolean; task_review?: TaskReview | null;
  team: string; node: number; revision: number; report: EvidenceReport | null; stages: EvidenceStage[]; more_stages: boolean }
export type EvidencePort = (team: string, node: number) => Promise<TaskEvidenceView>;

export const readTaskEvidence: EvidencePort = (team, node) => {
  if (!inTauri()) return Promise.reject(new Error("Teams need a live hgs event stream."));
  // An answer of no shape is a failed read, never empty evidence.
  return Promise.resolve(invoke<TaskEvidenceView>("teams_task_evidence", { team, node }))
    .then((answer) => answer ?? Promise.reject(new Error("The evidence answer is empty.")));
};
