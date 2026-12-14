import { invoke } from "@tauri-apps/api/core";
import type { Status } from "./report";

// Serialize page reads across period changes. A closed view can have at
// most one in-flight request. Do not retry commands on ambiguous outcomes.
let pending = Promise.resolve();
export function request(request: object, cancelled?: () => boolean) {
  const next = pending.then(() => {
    if (cancelled?.()) throw Error();
    return invoke<string>("token_usage", { request });
  });
  pending = next.then(
    () => {},
    () => {},
  );
  return next;
}
export async function policy(payload: object = { action: "status" }): Promise<Status> {
  return JSON.parse(await request(payload));
}
