import { invoke } from "@tauri-apps/api/core";
import { validPackageId } from "./packages";

type Grant = "teams.progress/1" | "activity.tool-outcomes/1";
export type Metric = { id: string; version: string; grant: Grant; sha256: string; digest: string };
export type InstalledMetric = Metric & { enabled: boolean };
export type Inventory = { revision: number; packages: InstalledMetric[] };
export type Change = { action: "install" | "update" | "enable" | "disable" | "remove"; metric: Metric; text?: string };
type Reply = Record<string, unknown>;
const hash = (v: unknown) => typeof v === "string" && /^[0-9a-f]{64}$/.test(v);
function metric(v: unknown): v is Metric {
  const m = v as Partial<Metric> | undefined;
  return !!m && validPackageId(m.id) && typeof m.version === "string" && /^\d+\.\d+\.\d+$/.test(m.version)
    && hash(m.sha256) && hash(m.digest) && (m.grant === "teams.progress/1" || m.grant === "activity.tool-outcomes/1");
}
async function call(request: Reply) {
  const reply = await invoke<Reply>("extension_wasm", { request });
  if (reply?.apiVersion !== 1) throw Error();
  return reply;
}
function inventory(reply: Reply): Inventory {
  const { revision, packages } = reply;
  if (typeof revision !== "number" || !Number.isSafeInteger(revision) || revision < 0 ||
    !Array.isArray(packages) || packages.length > 32 ||
    !packages.every(p => metric(p) && "enabled" in p && typeof p.enabled === "boolean") ||
    packages.length !== new Set(packages.map(p => p.id)).size) throw Error();
  return { revision, packages };
}

export const wasmMetrics = {
  async list() { return inventory(await call({ action: "list" })); },
  async check(text: string) {
    const reply = await call({ action: "check", text });
    if (!metric(reply)) throw Error();
    return reply;
  },
  async apply(before: Inventory, change: Change) {
    const { metric: { id, digest }, action, text } = change;
    const current = before.packages.find(p => p.id === id);
    const request: Reply = { action, id, digest, revision: before.revision };
    if (action === "update" || action === "install") {
      if (!text || (action === "update") !== !!current) throw Error();
      request.text = text;
      if (current) request.current = current.digest;
    } else if (current?.digest !== digest) throw Error();
    const after = inventory(await call(request));
    const item = after.packages.find(p => p.id === id);
    if (after.revision !== before.revision + 1 ||
      (action === "remove" ? !!item : item?.digest !== digest || item.enabled !== (action === "enable"))) throw Error();
    return after;
  },
  async run(item: InstalledMetric, first: number, second: number) {
    if (!item.enabled || ![first, second].every(n => Number.isInteger(n) && n >= 0) || first + second > 65535) throw Error();
    const { id, digest, grant } = item;
    const reply = await call({ action: "run", id, digest, grant, first, second });
    const v = reply.basisPoints;
    if (reply.source !== "module" || reply.kind !== "zerus-wasm-metric" || reply.id !== id ||
      reply.digest !== digest || reply.version !== item.version || reply.sha256 !== item.sha256 || reply.grant !== grant) throw Error();
    if (v === null && !first && !second) return null;
    if (typeof v !== "number" || !Number.isInteger(v) || v < 0 || v > 10000 || first + second === 0) throw Error();
    return v;
  },
};
