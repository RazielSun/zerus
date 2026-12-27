import { invoke } from "@tauri-apps/api/core";
import { validPackageId } from "./packages";

type Grant = "teams.progress/1" | "activity.tool-outcomes/1";
export type Metric = { id: string; version: string; grant: Grant; sha256: string; digest: string };
type Block = "revoked" | "withdrawn";
export type InstalledMetric = Metric & { enabled: boolean; blocked?: Block };
export type Release = Metric & { title: string; state: "available" | "older" | Block; link?: string };
export type Inventory = { revision: number; packages: InstalledMetric[]; releases: Release[] };
export type Change = { action: "install" | "update" | "enable" | "disable" | "remove"; metric: Metric; text?: string; offer?: Release };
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
function release(value: unknown): value is Release {
  const r = value as Release;
  if (!metric(r) || typeof r.title !== "string" || !/^[a-zA-Z0-9 -]{1,64}$/.test(r.title)) return false;
  return r.state === "available"
    ? r.link === `zerus://extension/wasm?id=${r.id}&digest=${r.digest}`
    : r.link === undefined && (r.state === "older" || r.state === "revoked" || r.state === "withdrawn");
}
function inventory(reply: Reply): Inventory {
  const { revision, packages } = reply;
  const catalog = reply.catalog as Reply | undefined;
  const releases = catalog?.releases;
  if (catalog?.apiVersion !== 1 || catalog.kind !== "zerus-wasm-catalog" || !hash(catalog.catalogSha256) ||
    !Array.isArray(releases) || releases.length > 32 || !releases.every(release) ||
    releases.length !== new Set(releases.map(r => r.digest)).size) throw Error();
  const active = releases.filter(r => r.state === "available");
  if (active.length !== new Set(active.map(r => r.id)).size) throw Error();
  if (typeof revision !== "number" || !Number.isSafeInteger(revision) || revision < 0 ||
    !Array.isArray(packages) || packages.length > 32 ||
    !packages.every(p => metric(p) && "enabled" in p && typeof p.enabled === "boolean" &&
      (!("blocked" in p) || p.blocked === "withdrawn" || p.blocked === "revoked")) ||
    packages.length !== new Set(packages.map(p => p.id)).size) throw Error();
  return { revision, packages, releases };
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
      if ((action === "update") !== !!current) throw Error();
      if (change.offer) {
        if (text !== undefined || change.offer !== change.metric || change.offer.state !== "available" ||
          !before.releases.includes(change.offer)) throw Error();
        request.action = "catalog" + action;
      } else {
        if (!text) throw Error();
        request.text = text;
      }
      if (current) request.current = current.digest;
    } else if (current?.digest !== digest || (action === "enable" && current.blocked)) throw Error();
    const after = inventory(await call(request));
    const item = after.packages.find(p => p.id === id);
    if (after.revision !== before.revision + 1 ||
      (action === "remove" ? !!item : item?.digest !== digest || item.enabled !== (action === "enable"))) throw Error();
    return after;
  },
  async run(item: InstalledMetric, first: number, second: number) {
    if (!item.enabled || item.blocked || ![first, second].every(n => Number.isInteger(n) && n >= 0) || first + second > 65535) throw Error();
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
