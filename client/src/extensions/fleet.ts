// File contents and decisions are scoped to one open settings panel. Only
// native code parses device inventories or decides if a package matches.
import { invoke } from "@tauri-apps/api/core";
import { validPackageLabel, validPublisherKey } from "./packages";
import { normalizePackages, validVersion, type ProfilePackage } from "./profilePackages";
import { MAX_PACKAGE_PROFILE_BYTES } from "./profiles";

type Installed = ProfilePackage & {
  enabled: boolean; blocked: boolean; rollbackBlocked: boolean; rollbackWithdrawn?: boolean; withdrawn: boolean;
  compatible: boolean; rollbackVersion?: string; rollbackDigest?: string; publisherKey?: string;
};
type PackageStatus = "match" | "older" | "newer" | "disabled" | "blocked" | "targetBlocked" | "withdrawn" |
  "publisherMismatch" | "incompatible" | "permissions" | "different" | "missing";
export type Comparison = {
  id: string; desiredVersion: string; desiredPermissions: string[]; desiredDigest: string;
  status: PackageStatus; installed?: Installed;
};
export type Device = {
  device: string; group: string; client: string;
  state: "match" | "review" | "hold";
  reason: "incident" | "capacity" | "conflict" | "incompatible" | "unsupportedClient" | "unavailable" |
    "invalidOrUnsupportedSnapshot" | "wrongDevice" | "clock" | "stale" | null;
  revision?: number; capturedAt?: number; incidentCheckedAt?: number | null;
  packages?: Comparison[]; extra?: Installed[];
};
export type FleetReport = {
  apiVersion: 1; readOnly: true; scope: "packageReferences";
  page: number; nextPage: number | null; selected: number; pilot: string | null;
  groups: Record<string, number>; sha256: string; evaluatedAt: number;
  pageCounts: Record<Device["state"], number>; devices: Device[];
  publisherPins: Record<string, string>;
};
export type Request = {
  profile: string; files: string[] | null; group: string | null; page: number; pin: string | null;
};

const statuses: PackageStatus[] = ["match", "older", "newer", "disabled", "blocked", "targetBlocked", "withdrawn",
  "publisherMismatch", "incompatible", "permissions", "different", "missing"];
function installed(item: Installed) {
  return item && !!normalizePackages([{ id: item.id, version: item.version, digest: item.digest, permissions: item.permissions }])
    && [item.enabled, item.blocked, item.rollbackBlocked, item.withdrawn, item.compatible].every(x => typeof x === "boolean")
    && (item.rollbackWithdrawn === undefined || item.rollbackWithdrawn === true && !!item.rollbackDigest)
    && (item.publisherKey === undefined || validPublisherKey(item.publisherKey))
    && (item.rollbackVersion === undefined ? !item.rollbackBlocked && item.rollbackDigest === undefined :
      validVersion(item.rollbackVersion) && validPublisherKey(item.rollbackDigest));
}

function validDevice(d: Device) {
  if (!d || !validPackageLabel(d.device) || !validPackageLabel(d.group) || !validPackageLabel(d.client)) return false;
  if (!d.packages) return d.state === "hold" && !d.extra && !!d.reason;
  return ["match", "review", "hold"].includes(d.state) && (d.state === "hold" ? !!d.reason : d.reason === null)
    && Array.isArray(d.packages) && Array.isArray(d.extra) && d.extra.length <= 16
    && Number.isSafeInteger(d.revision) && Number.isSafeInteger(d.capturedAt)
    && d.packages.length <= 16 && !!normalizePackages(d.packages.map(p => ({
      id: p.id, version: p.desiredVersion, digest: p.desiredDigest, permissions: p.desiredPermissions,
    }))) && d.packages.every(p => statuses.includes(p.status)
      && (p.installed ? p.installed.id === p.id && installed(p.installed) : ["targetBlocked", "missing"].includes(p.status))
      && (d.state !== "match" || p.status === "match")) && d.extra.every(installed);
}

export async function fleetReport(request: Request) {
  const r = await invoke<FleetReport>("extension_fleet_report", { request });
  const start = (request.page - 1) * 16;
  if (r?.apiVersion !== 1 || r.readOnly !== true || r.scope !== "packageReferences"
    || r.page !== request.page || r.pilot !== request.group || !validPublisherKey(r.sha256)
    || request.pin && r.sha256 !== request.pin || !Number.isSafeInteger(r.evaluatedAt)
    || !Number.isInteger(r.selected) || r.selected <= start || r.selected > (r.pilot ? 16 : 256)
    || r.nextPage !== (r.selected > start + 16 ? r.page + 1 : null)
    || !Array.isArray(r.devices) || r.devices.length !== Math.min(r.selected - start, 16)
    || request.files === null && (r.selected !== 1 || r.devices[0].device !== "local" ||
      r.devices[0].group !== "local" || r.devices[0].client !== "desktop")
    || !r.devices.every(d => validDevice(d) && (!r.pilot || d.group === r.pilot))
    || new Set(r.devices.map(d => d.device)).size !== r.devices.length
    || !r.groups || !Object.entries(r.groups).every(([g, n]) => validPackageLabel(g) && Number.isInteger(n) && n > 0)
    || (r.pilot ? r.groups[r.pilot] : Object.values(r.groups).reduce((a,b) => a+b, 0)) !== r.selected
    || !r.publisherPins || !Object.values(r.publisherPins).every(validPublisherKey)
    || !(["match","review","hold"] as const).every(k => r.pageCounts?.[k] === r.devices.filter(d => d.state === k).length))
    throw new Error("Unconfirmed comparison");
  return r;
}

export async function fleetFiles(files: File[], profile: boolean): Promise<string[]> {
  const limit = profile ? MAX_PACKAGE_PROFILE_BYTES : 4 << 20;
  if (!files.length || files.length > (profile ? 1 : 256)
      || files.reduce((total, file) => total + file.size, 0) > limit
      || files.some(file => !file.size || files.length > 1 && file.size > 64 << 10)) throw "input";
  const texts = [];
  for (const file of files) {
    const bytes = await file.arrayBuffer();
    if (bytes.byteLength !== file.size) throw "input";
    texts.push(new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes));
  }
  return texts;
}

export function saveDevice(device: string, revision: number) {
  return invoke<boolean>("save_extension_fleet_snapshot", { device, revision });
}
