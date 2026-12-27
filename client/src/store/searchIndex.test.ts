import { expect, it } from "vitest";
import { updateJob, working, type IndexStatus } from "./searchIndex";

const host = { computer: "", machine: "here", online: true };
const status = (elapsed: number, bytes: number | null, started = 10) => ({
  progress: { state: "running", started, elapsed_seconds: elapsed, remaining_bytes: bytes },
  catalog: { discovery: "complete", queued_paths: 20, pending_paths: 4 },
}) as IndexStatus;

it("measures a stable pass and drops stale estimates on growth, pause or a new pass", () => {
  const first = updateJob(host, status(1, 200));
  expect(first.estimate).toBeUndefined();
  const next = updateJob(first, status(6, 150));
  expect(next.estimate).toBe(15);
  for (const sample of [status(10, null), status(11, 150), status(10, 160), status(10, 110, 20)])
    expect(updateJob(next, sample).estimate).toBeUndefined();
  const paused = status(120, 110);
  paused.progress.state = "paused";
  const stopped = updateJob(next, paused);
  expect(stopped.estimate).toBeUndefined();
  expect(working(stopped)).toBe(false);
  expect(working({ ...next, online: false })).toBe(false);
  const complete = status(9, null);
  complete.progress.state = "complete";
  expect(updateJob(next, complete).finished).toBe(true);
  expect(updateJob(host, complete).finished).toBeFalsy();
});
