import { invoke } from "@tauri-apps/api/core";
import { createSignal, untrack } from "solid-js";
import type { SearchHost } from "./content-search-model";

export interface IndexStatus {
  progress: { state: "cold" | "starting" | "running" | "paused" | "complete" | "unavailable";
    started: number | null; elapsed_seconds: number | null; remaining_bytes: number | null; pass_seconds: number };
  coverage: { messages: number; unavailable_sources: number; evicted: boolean; used_bytes: number; file_cap_bytes: number };
  catalog: { pending_paths: number; queued_paths: number; discovery: string; decoder_pending: boolean;
    replay_pending: boolean; fts_migration_pending: boolean; unsupported_native: boolean };
}
export interface IndexJob extends SearchHost {
  status?: IndexStatus; loading?: boolean; failed?: boolean; estimate?: number; finished?: boolean;
  sample?: { bytes: number; elapsed: number };
}

export const working = (job: IndexJob) => job.online && !job.failed &&
  (job.status?.progress.state === "running" || job.status?.progress.state === "starting");

// Estimate only the measured tail of this pass. New input, a different pass,
// migration, or a pause invalidates the sample.
export function updateJob(job: IndexJob, status: IndexStatus): IndexJob {
  const { progress: p, catalog: c } = status;
  const next: IndexJob = { computer: job.computer, machine: job.machine, online: job.online, status,
    finished: p.state === "complete" && (working(job) || job.finished) };
  if (p.state !== "running" || !p.started || !p.remaining_bytes || p.elapsed_seconds == null ||
      c.discovery !== "complete" || c.decoder_pending || c.replay_pending || c.fts_migration_pending) return next;
  const start = job.sample;
  const bytes = p.remaining_bytes, elapsed = p.elapsed_seconds;
  if (!start || job.status?.progress.started !== p.started || job.status?.catalog.queued_paths !== c.queued_paths ||
      bytes > (job.status?.progress.remaining_bytes ?? 0) || elapsed < start.elapsed) {
    next.sample = { bytes, elapsed };
  } else {
    next.sample = start;
    if (elapsed - start.elapsed >= 5 && bytes < start.bytes && bytes !== job.status?.progress.remaining_bytes)
      next.estimate = Math.ceil(bytes * (elapsed - start.elapsed) / (start.bytes - bytes));
  }
  return next;
}

const [jobs, setJobs] = createSignal<IndexJob[]>([]);
const [machines, setMachines] = createSignal<SearchHost[]>([]);
export const [indexOpen, setIndexOpen] = createSignal(false);
export const visibleJobs = () => jobs().filter((job) => working(job) || job.loading ||
  machines().some((host) => host.computer === job.computer) || indexOpen());
export const resultJobs = () => jobs().filter((job) => machines().some((h) => h.computer === job.computer));
const pending = new Map<string, boolean>();
const timers = new Map<string, ReturnType<typeof setTimeout>>();
const inFlight = new Set<string>();
const byId = (id: string) => untrack(jobs).find((job) => job.computer === id);
const change = (id: string, fn: (job: IndexJob) => IndexJob) =>
  setJobs((old) => old.map((job) => job.computer === id ? fn(job) : job));

function schedule(id: string, ms: number) {
  if (timers.has(id) || pending.has(id)) return;
  timers.set(id, setTimeout(() => { timers.delete(id); enqueue(id, false); }, ms));
}
function enqueue(id: string, resume: boolean) {
  if (!byId(id)?.online) return;
  clearTimeout(timers.get(id)); timers.delete(id);
  pending.set(id, resume || !!pending.get(id));
  drain();
}
function drain() {
  for (const [id, resume] of pending) {
    if (inFlight.size >= 2) break;
    if (inFlight.has(id)) continue;
    pending.delete(id);
    if (!byId(id)?.online) continue;
    inFlight.add(id);
    if (resume) change(id, (job) => ({ ...job, loading: true, failed: false }));
    void invoke<IndexStatus>("content_search_index", { computer: id, resume }).then((status) => {
      change(id, (job) => updateJob(job, status));
      const job = byId(id);
      if (job && working(job)) schedule(id, id ? 5500 : 3000);
    }).catch(() => {
      change(id, (job) => ({ ...job, loading: false, failed: true }));
    }).finally(() => { inFlight.delete(id); drain(); });
  }
}
export const resumeIndex = (id: string) => enqueue(id, true);
export const retryIndex = (id: string) => enqueue(id, false);

export function searchMachines(hosts: SearchHost[]) {
  setMachines(hosts);
  setJobs((old) => old.flatMap((job) => {
    const host = hosts.find((h) => h.computer === job.computer);
    if (!host) return working(job) || job.loading || inFlight.has(job.computer) ? [job] : [];
    return [{ ...job, ...host }];
  }));
  for (const host of hosts) if (!host.online && !byId(host.computer)) {
    setJobs((old) => old.length < 32 ? [...old, host] : old);
  }
}

// No polling at idle. A query may start a finite worker which can outlive
// the result list. Coalesce successive keystrokes and stop when it settles.
export function monitorIndex(computer: string, machine: string) {
  if (!byId(computer)) {
    if (untrack(jobs).length >= 32) return;
    setJobs((old) => [...old, { computer, machine, online: true }]);
  } else change(computer, (job) => ({ ...job, finished: false }));
  schedule(computer, 400);
}
