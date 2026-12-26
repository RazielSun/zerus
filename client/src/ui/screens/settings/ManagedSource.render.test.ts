// @vitest-environment happy-dom
import { createComponent } from "solid-js";
import { render } from "solid-js/web";
import { afterEach, expect, it, vi } from "vitest";
import { ManagedSource } from "./ManagedSource";

const ipc = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", async original => ({ ...await original<object>(), invoke: ipc.invoke }));
const host = document.createElement("section");
const fingerprint = "ab".repeat(32);
const now = Math.floor(Date.now() / 1000);
const config = {
  namespace: "mint", address: "https://mirror.example.org:443", publisherKey: "09".repeat(32),
  rootSha256: "08".repeat(32), sequence: 20, digest: "07".repeat(32), validUntil: now + 600,
  mirrorId: "06".repeat(32), matches: null,
};
const ready = { config, checked: null, cached: false, issue: null, saved: null };
const saved = { source: fingerprint, lastAccepted: config.sequence, revision: "cd".repeat(32) };
const offer = {
  namespace: config.namespace, rootSha256: config.rootSha256, validUntil: config.validUntil,
  source: fingerprint, lastAccepted: config.sequence, publicKey: config.publisherKey,
  digest: config.digest, reviewId: "4c".repeat(32) };
const active = {
  ...ready, config: { ...config, matches: true }, saved, cached: true,
  checked: { issuedAt: now - 60, verifiedAt: now - 20, expiresAt: now + 600, digest: config.digest },
};
const prior = { ...saved, source: "fc".repeat(32), lastAccepted: 19 };
const replacing = { ...ready, config: { ...config, matches: false }, saved: prior };
const calls = () => ipc.invoke.mock.calls.map(([name]) => name);
const button = (text: string) => [...host.querySelectorAll("button")].find(b => b.textContent === text);
const input = () => host.querySelector("input")!;
const open = vi.fn();
const changed = vi.fn();
let dispose: () => void;

async function mount(state: object, hasFile = false) {
  ipc.invoke.mockResolvedValueOnce(state);
  document.body.append(host);
  dispose = render(() => createComponent(ManagedSource, { open, hasFile, changed }), host);
  await vi.waitFor(() => expect(host.querySelector('[aria-busy="false"]')).toBeTruthy());
}

function type(value: string) {
  input().value = value;
  input().dispatchEvent(new Event("input", { bubbles: true }));
}

afterEach(() => {
  dispose?.();
  host.remove();
  vi.restoreAllMocks();
  vi.resetAllMocks();
});

it("shows only local setup guidance until the operator supplies both files", async () => {
  await mount({ ...ready, config: null });
  expect(host.querySelector("details")?.open).toBe(false);
  expect(host.textContent).toContain("trust.json");
  expect(host.textContent).toContain("mirror.json");
  expect(host.querySelectorAll("button")).toHaveLength(1);
  expect(calls()).toEqual(["extension_source_status"]);
});

it("checks an independently entered pin then asks for explicit review before storing any authority", async () => {
  await mount(ready);
  button("Connect source…")!.click();
  expect(input().value).toBe("");
  expect(host.textContent).not.toContain(fingerprint);
  expect(button("Check source")!.disabled).toBe(true);
  type("aa");
  expect(button("Check source")!.disabled).toBe(true);
  type(fingerprint);
  expect(calls()).toEqual(["extension_source_status"]);
  ipc.invoke.mockResolvedValueOnce(offer);
  button("Check source")!.click();
  await vi.waitFor(() => expect(button("Connect source")).toBeTruthy());
  for (const item of [config.address, config.namespace, config.rootSha256, config.publisherKey, config.digest, fingerprint])
    expect(host.textContent).toContain(item);
  expect(calls()).toEqual(["extension_source_status", "extension_source_check"]);
  expect(changed).not.toHaveBeenCalled();
  ipc.invoke.mockResolvedValueOnce(saved).mockResolvedValueOnce(active);
  button("Connect source")!.click();
  await vi.waitFor(() => expect(button("Open HTTPS catalog")).toBeTruthy());
  expect(host.textContent).toContain("Last successful check");
  expect(host.textContent).toContain("requires a fresh check");
  expect(calls()).toEqual(["extension_source_status", "extension_source_check", "extension_source_apply", "extension_source_status"]);
  expect(changed).toHaveBeenCalledTimes(1);
  expect(changed.mock.invocationCallOrder[0]).toBeLessThan(ipc.invoke.mock.invocationCallOrder[2]);
  expect(open).not.toHaveBeenCalled();
});

it("discards a cancelled check even if a new entry is already open", async () => {
  await mount(ready);
  let settle!: (result: object) => void;
  ipc.invoke.mockReturnValueOnce(new Promise(resolve => { settle = resolve; }));
  button("Connect source…")!.click();
  type(fingerprint);
  button("Check source")!.click();
  button("Cancel")!.click();
  button("Connect source…")!.click();
  settle(offer);
  await new Promise(resolve => setTimeout(resolve, 0));
  expect(input().value).toBe("");
  expect(button("Connect source")).toBeUndefined();
  expect(calls()).toEqual(["extension_source_status", "extension_source_check"]);
});

it("preserves the prior checkpoint on a clock refusal and requires a new review after recovery", async () => {
  await mount(replacing);
  expect(button("Open HTTPS catalog")).toBeUndefined();
  button("Review replacement…")!.click();
  type(prior.source);
  expect(button("Check source")!.disabled).toBe(true);
  type(fingerprint);
  ipc.invoke.mockRejectedValueOnce("clock").mockResolvedValueOnce({ ...replacing, issue: "clock" });
  button("Check source")!.click();
  await vi.waitFor(() => expect(host.textContent).toContain("computer clock"));
  expect(button("Review replacement…")).toBeUndefined();
  ipc.invoke.mockResolvedValueOnce(replacing);
  button("Reload source settings")!.click();
  await vi.waitFor(() => expect(button("Review replacement…")).toBeTruthy());
  button("Review replacement…")!.click();
  expect(input().value).toBe("");
  type(fingerprint);
  ipc.invoke.mockResolvedValueOnce(offer);
  button("Check source")!.click();
  await vi.waitFor(() => expect(button("Replace source")).toBeTruthy());
  expect(host.textContent).toContain(prior.source);
  expect(host.textContent).toContain("original publisher keys");
  ipc.invoke.mockResolvedValueOnce(saved).mockResolvedValueOnce(active);
  button("Replace source")!.click();
  await vi.waitFor(() => expect(button("Open HTTPS catalog")).toBeTruthy());
  expect(ipc.invoke.mock.calls.find(([cmd]) => cmd === "extension_source_apply")?.[1]).toEqual({
    current: prior, mirrorId: config.mirrorId, fingerprint, digest: config.digest, edition: 20, reviewId: offer.reviewId,
  });
});

it("re-reads local state after a failed open and never auto-retries a failed removal", async () => {
  await mount(active, true);
  open.mockRejectedValueOnce("delegation");
  ipc.invoke.mockResolvedValueOnce(active);
  button("Replace open catalog…")!.click();
  await vi.waitFor(() => expect(host.textContent).toContain("no longer authorizes"));
  expect(open).toHaveBeenCalledExactlyOnceWith(active.config, saved);
  expect(calls()).toEqual(["extension_source_status", "extension_source_status"]);
  button("Forget HTTPS source…")!.click();
  expect(host.textContent).toContain(saved.source);
  expect(host.textContent).toContain("rollback protection");
  button("Cancel")!.click();
  button("Forget HTTPS source…")!.click();
  expect(changed).not.toHaveBeenCalled();
  ipc.invoke.mockRejectedValueOnce("storage").mockResolvedValueOnce({ ...ready, config: null });
  button("Forget HTTPS source")!.click();
  await vi.waitFor(() => expect(host.textContent).toContain("trusted current backup"));
  expect(calls().slice(2)).toEqual(["extension_source_forget", "extension_source_status"]);
  expect(changed).toHaveBeenCalledTimes(1);
  expect(changed.mock.invocationCallOrder[0]).toBeLessThan(ipc.invoke.mock.invocationCallOrder[2]);
  expect(button("Forget HTTPS source…")).toBeUndefined();
});

it("offers no reset or enrollment when the saved profile is malformed", async () => {
  await mount({ ...active, saved: { ...saved, revision: null } });
  expect(host.textContent).toContain("trusted current backup");
  expect(host.querySelectorAll("button")).toHaveLength(1);
  expect(button("Reload source settings")).toBeTruthy();
  expect(calls()).toEqual(["extension_source_status"]);
});

it("closes the confirmation window after sleep but does not expire an enrolled source", async () => {
  await mount(ready);
  button("Connect source…")!.click();
  type(fingerprint);
  ipc.invoke.mockResolvedValueOnce(offer);
  button("Check source")!.click();
  await vi.waitFor(() => expect(button("Connect source")).toBeTruthy());
  vi.spyOn(Date, "now").mockReturnValue(config.validUntil * 1000);
  window.dispatchEvent(new Event("focus"));
  expect(host.textContent).toContain("setup period has ended");
  expect(button("Connect source")!.disabled).toBe(true);
  button("Cancel")!.click();
  ipc.invoke.mockResolvedValueOnce(active);
  button("Reload source settings")!.click();
  await vi.waitFor(() => expect(button("Open HTTPS catalog")).toBeTruthy());
  expect(host.textContent).not.toContain("setup period has ended");
  expect(host.textContent).toContain("edition has expired");
  expect(calls()).toEqual(["extension_source_status", "extension_source_check", "extension_source_status"]);
});
