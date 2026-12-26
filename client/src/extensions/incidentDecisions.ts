import type { PackagePreview } from "./packages";

export type Decision = {
  case: number; at: number; id: string; version: string; digest: string;
  action: "block" | "clear";
  reason: "privacy" | "safety" | "integrity" | "false-alarm" | "resolved";
};
export type SafetyJournal = { checkedAt: number; issuedAt: number; expiresAt: number; events: Decision[] };
export type Pin = Pick<Decision, "id" | "version" | "digest">;
export function safetyBlock(journal: SafetyJournal | undefined, pin: Pin) {
  const match = journal?.events.findLast(row => row.digest === pin.digest);
  return match && match.id === pin.id && match.version === pin.version && match.action === "block" ? match : undefined;
}
export function blockedCopy(journal: SafetyJournal | undefined, item: PackagePreview) {
  return safetyBlock(journal, { id: item.manifest.id, version: item.manifest.version, digest: item.digest });
}

// A report has a fixed allowlist. Do not spread an IPC object, add free
// text or attach any session, device, endpoint or account metadata.
export function privateReport(item: PackagePreview) {
  return JSON.stringify({ schema: 1, kind: "zerus-extension-report",
    id: item.manifest.id, version: item.manifest.version, digest: item.digest }, null, 2);
}
