import { invoke } from "@tauri-apps/api/core";
import { sourceAttempt } from "./diagnostics";
import {
  savedRepository, validEditionWindow, type RepositoryDetails, type RepositoryRecovery, type SavedRepository,
} from "./catalogFile";
import { validPackageLabel, validPublisherKey, validPublisherSequence } from "./packages";

export type ManagedConfig = Readonly<{
  namespace: string;
  address: string;
  publisherKey: string;
  rootSha256: string;
  sequence: number;
  digest: string;
  validUntil: number;
  mirrorId: string;
  matches: boolean | null;
}>;
export type ManagedStatus = Readonly<{
  saved: SavedRepository | null;
  config: ManagedConfig | null;
  checked: RepositoryDetails["checked"];
  cached: boolean;
  issue: string | null;
}>;
export type ManagedReview = RepositoryRecovery & Readonly<{
  reviewId: string; namespace: string; rootSha256: string; validUntil: number;
}>;

const reasons = new Set([
  "busy", "changed", "clock", "configuration", "delegation", "download", "expired",
  "limits", "metadata", "publisher", "storage", "unavailable",
]);
const exact = (value: unknown, ...keys: string[]) =>
  value && typeof value === "object" && !Array.isArray(value) &&
  Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key));
export const validFingerprint = (value: unknown): value is string =>
  typeof value === "string" && /^[a-f0-9]{64}$/.test(value);

// The address can be displayed but cannot select a destination for IPC.
function validAddress(value: unknown) {
  if (typeof value !== "string" || value.length > 267) return false;
  const parsed = /^https:\/\/([a-z0-9.-]{1,253}):([1-9]\d{0,4})$/.exec(value);
  return parsed && Number(parsed[2]) <= 65535 && !/^\d+$/.test(parsed[1].split(".").at(-1)!) &&
    parsed[1].split(".").every(label => /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/.test(label));
}

async function command<T>(name: string, args?: Record<string, unknown>) {
  const attempt = name === "extension_source_check" || name === "extension_source_apply" ? sourceAttempt.begin() : undefined;
  try {
    const result = await (args ? invoke<T>(name, args) : invoke<T>(name));
    attempt?.succeeded();
    return result;
  } catch (reason) {
    attempt?.failed(reason);
    throw typeof reason === "string" && reasons.has(reason) ? reason : "unavailable";
  }
}

export async function managedStatus(): Promise<ManagedStatus> {
  const raw = await command<ManagedStatus>("extension_source_status");
  if (!exact(raw, "saved", "config", "checked", "cached", "issue")) throw "storage";
  const saved = raw.saved === null ? null : savedRepository(raw.saved);
  const { config, checked, cached, issue } = raw;
  if (typeof cached !== "boolean" || (cached && !saved) || (issue !== null && !reasons.has(issue))) throw "storage";
  if (config !== null) {
    if (!exact(config, "namespace", "address", "publisherKey", "rootSha256", "sequence", "digest",
      "validUntil", "mirrorId", "matches") ||
      !validPackageLabel(config.namespace) || ["studio", "zerus", "root", "targets", "snapshot", "timestamp"].includes(config.namespace) ||
      !validAddress(config.address) || !validPublisherKey(config.publisherKey) || !validFingerprint(config.rootSha256) ||
      !validPublisherSequence(config.sequence) || !validFingerprint(config.digest) || !validFingerprint(config.mirrorId) ||
      !Number.isSafeInteger(config.validUntil) || config.validUntil <= 0 || config.validUntil > 253_402_300_799 ||
      (saved ? typeof config.matches !== "boolean" : config.matches !== null) ||
      (saved && config.matches && config.sequence > saved.lastAccepted)) throw "configuration";
  }
  if (checked !== null) {
    if (!saved || !exact(checked, "verifiedAt", "issuedAt", "expiresAt", "digest") ||
        !validEditionWindow(checked.issuedAt, checked.expiresAt) || !Number.isSafeInteger(checked.verifiedAt) ||
        checked.verifiedAt < checked.issuedAt || checked.verifiedAt >= checked.expiresAt ||
        !validFingerprint(checked.digest) ||
        (config?.matches && config.sequence === saved.lastAccepted && config.digest !== checked.digest)) throw "storage";
  }
  return Object.freeze({ saved, config: config && Object.freeze({ ...config }),
    checked: checked && Object.freeze({ ...checked }), cached, issue });
}

// Only the independently supplied fingerprint, native mirror identity and
// exact prior checkpoint cross the boundary. The mirror supplies no keys.
function selection(status: ManagedStatus, fingerprint: string) {
  const { config, saved } = status;
  if (status.issue || !config || config.matches || !validFingerprint(fingerprint) ||
      (saved && (saved.source === fingerprint || config.sequence <= saved.lastAccepted))) throw "changed";
  const remaining = config.validUntil - Math.floor(Date.now() / 1000);
  if (remaining <= 0) throw "expired";
  if (remaining > 30 * 86400) throw "clock";
  return { current: saved, mirrorId: config.mirrorId, fingerprint };
}

function reviewed(config: ManagedConfig, fingerprint: string, offer: ManagedReview): ManagedReview {
  if (!exact(offer, "source", "lastAccepted", "digest", "publicKey", "reviewId", "namespace", "rootSha256", "validUntil") ||
      offer.rootSha256 !== config.rootSha256 || offer.validUntil !== config.validUntil || offer.namespace !== config.namespace ||
      !validFingerprint(offer.reviewId) || offer.source !== fingerprint ||
      offer.lastAccepted !== config.sequence || offer.digest !== config.digest ||
      offer.publicKey !== config.publisherKey) throw "changed";
  return Object.freeze({ ...offer });
}

export async function checkManaged(status: ManagedStatus, fingerprint: string) {
  const offer = await command<ManagedReview>("extension_source_check", selection(status, fingerprint));
  return reviewed(status.config!, fingerprint, offer);
}

export async function applyManaged(status: ManagedStatus, fingerprint: string, review: ManagedReview) {
  const request = selection(status, fingerprint);
  const { lastAccepted: edition, digest, reviewId } = reviewed(status.config!, fingerprint, review);
  const saved = savedRepository(await command<SavedRepository>("extension_source_apply", { ...request, edition, digest, reviewId }));
  if (saved.source !== fingerprint || saved.lastAccepted !== edition) throw "changed";
  return saved;
}

export async function forgetManaged(saved: SavedRepository) {
  const result = await command("extension_source_forget", { current: savedRepository(saved) });
  if (result !== null) throw "storage";
}
