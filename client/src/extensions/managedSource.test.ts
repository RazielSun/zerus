// @vitest-environment happy-dom
import { afterEach, expect, it, vi } from "vitest";
import { applyManaged, checkManaged, forgetManaged, managedStatus, type ManagedStatus } from "./managedSource";

const now = Math.floor(Date.now() / 1000);
const fingerprint = "f1".repeat(32);
const saved = { source: fingerprint, lastAccepted: 24, revision: "cd".repeat(32) };
const config = {
  namespace: "mint", address: "https://mirror.example.org:443", publisherKey: "ab".repeat(32),
  rootSha256: "1a".repeat(32), sequence: 24, digest: "bc".repeat(32), validUntil: now + 60,
  mirrorId: "2b".repeat(32), matches: null,
};
const offer = {
  namespace: config.namespace, rootSha256: config.rootSha256, validUntil: config.validUntil,
  source: fingerprint, publicKey: config.publisherKey, lastAccepted: 24, digest: config.digest, reviewId: "43".repeat(32) };
const source: ManagedStatus = { saved: null, config, checked: null, cached: false, issue: null };
const checked = { issuedAt: now - 60, verifiedAt: now - 30, expiresAt: now - 1, digest: config.digest };
const enrolled = { ...source, saved, config: { ...config, matches: true }, checked, cached: true };

function setup() {
  const invoke = vi.fn();
  vi.stubGlobal("__TAURI_INTERNALS__", { invoke });
  return invoke;
}

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

it("keeps local receipts available after expiry and validates exact profile and endpoint projections", async () => {
  const invoke = setup().mockResolvedValueOnce(enrolled);
  const result = await managedStatus();
  expect(result).toStrictEqual(enrolled);
  for (const part of [result, result.config, result.saved, result.checked]) expect(Object.isFrozen(part)).toBe(true);
  for (const bad of [
    { ...source, unexpected: true }, { ...source, checked }, { ...source, cached: true },
    { ...enrolled, issue: "details with internal path" }, { ...enrolled, config },
    { ...enrolled, saved: { ...saved, revision: undefined } },
    ...[{ digest: fingerprint }, { verifiedAt: checked.expiresAt }, { extra: true }].map(patch =>
      ({ ...enrolled, checked: { ...checked, ...patch } })),
  ]) {
    invoke.mockResolvedValueOnce(bad);
    await expect(managedStatus()).rejects.toMatch(/storage|configuration/);
  }
  for (const patch of [
    { namespace: "root" }, { namespace: "../private" }, { sequence: 0 }, { rootSha256: "" },
    { validUntil: now + 0.5 }, { mirrorId: "bad" }, { matches: false }, { fingerprint },
    ...["http://mirror.example.org:443", "https://x@example.com:443", "https://mirror.example.org:443/file",
      "https://127.0.0.1:443", "https://mirror.example.org:65536", "https://mirror.example.org:443?q=x"].map(address => ({ address })),
  ]) {
    invoke.mockResolvedValueOnce({ ...source, config: { ...config, ...patch } });
    await expect(managedStatus()).rejects.toBe("configuration");
  }
  expect(invoke.mock.calls.every(([cmd]) => cmd === "extension_source_status")).toBe(true);
});

it("checks independent input before IPC and never sends endpoint data or keys", async () => {
  const invoke = setup();
  for (const input of ["", "a".repeat(65), fingerprint.toUpperCase(), fingerprint + "\n"]) {
    await expect(checkManaged(source, input)).rejects.toBe("changed");
  }
  await expect(checkManaged({ ...source, config: { ...config, validUntil: now } }, fingerprint)).rejects.toBe("expired");
  await expect(checkManaged({ ...source, config: { ...config, validUntil: now + 31 * 86400 } }, fingerprint)).rejects.toBe("clock");
  await expect(checkManaged(enrolled, "ef".repeat(32))).rejects.toBe("changed");
  await expect(checkManaged({ ...source, issue: "clock" }, fingerprint)).rejects.toBe("changed");
  expect(invoke).not.toHaveBeenCalled();
  const args = { fingerprint, current: null, mirrorId: config.mirrorId };
  invoke.mockResolvedValueOnce(offer).mockResolvedValueOnce(saved).mockResolvedValueOnce(null);
  const review = await checkManaged(source, fingerprint);
  expect(Object.isFrozen(review)).toBe(true);
  await expect(applyManaged(source, fingerprint, review)).resolves.toStrictEqual(saved);
  await expect(forgetManaged(saved)).resolves.toBeUndefined();
  expect(invoke.mock.calls.map(([cmd, args]) => [cmd, args])).toEqual([
    ["extension_source_check", args],
    ["extension_source_apply", { ...args, edition: 24, digest: offer.digest, reviewId: offer.reviewId }],
    ["extension_source_forget", { current: saved }],
  ]);
});

it("requires a strictly later replacement and exact matching publisher, digest and edition on review and apply", async () => {
  const invoke = setup();
  const old = { ...saved, source: "ed".repeat(32) };
  const change = { ...enrolled, saved: old, config: { ...config, matches: false } };
  await expect(checkManaged(change, fingerprint)).rejects.toBe("changed");
  const replacement = { ...change, saved: { ...old, lastAccepted: 23 } };
  await expect(checkManaged(replacement, old.source)).rejects.toBe("changed");
  expect(invoke).not.toHaveBeenCalled();
  for (const patch of [
    { source: old.source }, { publicKey: old.source }, { lastAccepted: 25 },
    { namespace: "old" }, { rootSha256: old.source }, { validUntil: 1 },
    { digest: old.source }, { extra: 1 }, { reviewId: "bad" },
  ]) {
    invoke.mockResolvedValueOnce({ ...offer, ...patch });
    await expect(checkManaged(replacement, fingerprint)).rejects.toBe("changed");
    await expect(applyManaged(replacement, fingerprint, { ...offer, ...patch })).rejects.toBe("changed");
  }
  expect(invoke.mock.calls.every(([cmd]) => cmd === "extension_source_check")).toBe(true);
  invoke.mockResolvedValueOnce(offer).mockResolvedValueOnce(old).mockRejectedValueOnce("raw transport detail");
  const review = await checkManaged(replacement, fingerprint);
  await expect(applyManaged(replacement, fingerprint, review)).rejects.toBe("changed");
  await expect(forgetManaged(saved)).rejects.toBe("unavailable");
});
