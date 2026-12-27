// @vitest-environment happy-dom
import { createComponent } from "solid-js";
import { render } from "solid-js/web";
import { afterEach, expect, it, vi } from "vitest";
import { setExtensionsPaused } from "../../../extensions/diagnostics";
import { wasmMetrics, type InstalledMetric } from "../../../extensions/wasmMetrics";
import { WasmMetrics } from "./WasmMetrics";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", async original => ({ ...await original<object>(), invoke }));
const info = { id: "ember.phase-progress", version: "1.0.0", grant: "teams.progress/1" as const,
  digest: "a".repeat(64), sha256: "b".repeat(64) };
const installed = { ...info, enabled: true };
const catalog = { apiVersion: 1, kind: "zerus-wasm-catalog", catalogSha256: "c".repeat(64), releases: [] };
const offer = { ...info, title: "Phase completion", state: "available",
  link: `zerus://extension/wasm?id=${info.id}&digest=${info.digest}` };
const list = (revision: number, ...packages: InstalledMetric[]) => ({ apiVersion: 1, revision, packages, catalog });
const bundle = (revision: number, ...packages: InstalledMetric[]) => ({
  ...list(revision, ...packages), catalog: { ...catalog, releases: [offer] },
});
const calls = () => invoke.mock.calls.map(([, data]) => data.request);
const button = (label: string) => [...document.querySelectorAll("button")].find(b => b.textContent === label)!;
let dispose: () => void;
afterEach(() => {
  dispose?.();
  setExtensionsPaused(false);
  invoke.mockReset();
  document.body.replaceChildren();
});
async function mount(anchor?: string) {
  dispose = render(() => createComponent(WasmMetrics, { request: anchor ? { anchor } : undefined }), document.body);
  await vi.waitFor(() => expect(button("Refresh").disabled).toBe(false));
}
function choose(text: string) {
  const input = document.querySelector<HTMLInputElement>("input[type=file]")!;
  Object.defineProperty(input, "files", { configurable: true, value: [new File([text], "test.json")] });
  input.dispatchEvent(new Event("change", { bubbles: true }));
}

it("checks first, installs disabled, enables only after review and confirms removal", async () => {
  invoke.mockResolvedValueOnce(list(0)).mockResolvedValueOnce({ apiVersion: 1, ...info })
    .mockResolvedValueOnce(list(1, { ...info, enabled: false })).mockResolvedValueOnce(list(2, installed))
    .mockResolvedValueOnce(list(3));
  await mount();
  choose("file");
  await vi.waitFor(() => expect(document.querySelector("dialog[open]")).toBeTruthy());
  expect(calls()).toEqual([{ action: "list" }, { action: "check", text: "file" }]);
  button("Install").click();
  await vi.waitFor(() => expect(button("Enable")).toBeTruthy());
  expect(button("Run once")).toBeUndefined();
  button("Enable").click();
  expect(calls()).toHaveLength(3);
  document.querySelector<HTMLButtonElement>("[data-confirm]")!.click();
  await vi.waitFor(() => expect(button("Run once")).toBeTruthy());
  button("Remove").click();
  button("Cancel").click();
  expect(calls()).toHaveLength(4);
  button("Remove").click();
  document.querySelector<HTMLButtonElement>("[data-confirm]")!.click();
  await vi.waitFor(() => expect(button("Remove")).toBeUndefined());
  expect(calls().slice(2)).toEqual(["install", "enable", "remove"].map((action, revision) => ({
    action, revision, id: info.id, digest: info.digest, ...(action === "install" ? { text: "file" } : {}),
  })));
});

it("passes only manually entered counts, binds the response and clears it on edit", async () => {
  invoke.mockResolvedValueOnce(list(1, installed)).mockResolvedValueOnce({
    ...info, apiVersion: 1, kind: "zerus-wasm-metric", source: "module", basisPoints: 6000,
  });
  await mount();
  const fields = document.querySelectorAll<HTMLInputElement>("form input");
  function enter(i: number, s: string) {
    fields[i].value = s;
    fields[i].dispatchEvent(new Event("input", { bubbles: true }));
  }
  expect(button("Run once").disabled).toBe(true);
  enter(0, "65535"); enter(1, "2");
  expect(button("Run once").disabled).toBe(true);
  enter(0, "3");
  setExtensionsPaused(true);
  expect(button("Run once").disabled).toBe(true);
  setExtensionsPaused(false);
  button("Run once").click();
  await vi.waitFor(() => expect(document.querySelector("output")?.textContent).toContain("60%"));
  expect(calls()[1]).toEqual({ action: "run", id: info.id, digest: info.digest, grant: info.grant, first: 3, second: 2 });
  enter(0, "5");
  expect(document.querySelector("output")).toBeNull();
});

it("rejects older updates and does not retry an uncertain change", async () => {
  invoke.mockResolvedValueOnce(list(5, installed)).mockResolvedValueOnce({ apiVersion: 1, ...info })
    .mockRejectedValueOnce("unavailable");
  await mount();
  choose("older");
  await vi.waitFor(() => expect(document.body.textContent).toContain("newer version"));
  expect(document.querySelector("dialog[open]")).toBeNull();
  button("Disable").click();
  await vi.waitFor(() => expect(document.body.textContent).toContain("Change unconfirmed"));
  expect(button("Disable")).toBeUndefined();
  expect(calls().map(c => c.action)).toEqual(["list", "check", "disable"]);
});

it("rejects any metric for a different digest or old grant", async () => {
  for (const mismatch of [{ digest: "0".repeat(64) }, { grant: "activity.tool-outcomes/1" }]) {
    invoke.mockResolvedValueOnce({ apiVersion: 1, ...info, kind: "zerus-wasm-metric", source: "module", basisPoints: 1, ...mismatch });
    await expect(wasmMetrics.run(installed, 1, 1)).rejects.toThrow();
  }
});

it("a matching link opens only review, then installs disabled without accepting a file", async () => {
  invoke.mockResolvedValueOnce(bundle(0)).mockResolvedValueOnce(bundle(1, { ...installed, enabled: false }));
  await mount(`wasm-${info.id}@${info.digest}`);
  const dialog = document.querySelector("dialog[open]");
  expect(dialog?.textContent).toContain("Phase completion");
  expect(dialog?.textContent).toContain(info.digest);
  expect(dialog?.textContent).toContain(info.sha256);
  expect(document.activeElement).toBe(button("Cancel"));
  expect(calls()).toEqual([{ action: "list" }]);
  button("Cancel").click();
  expect(calls()).toHaveLength(1);
  button("Review installation").click();
  button("Install").click();
  await vi.waitFor(() => expect(button("Enable")).toBeTruthy());
  expect(calls()[1]).toEqual({ action: "cataloginstall", revision: 0, id: info.id, digest: info.digest });
  expect(button("Run once")).toBeUndefined();
  expect(document.querySelector(".wm-history")?.textContent).toContain(info.digest);
});

it("refuses a stale link and requires review of both pins on update", async () => {
  const prior = { ...installed, version: "0.9.9", digest: "5".repeat(64), grant: "activity.tool-outcomes/1" as const };
  invoke.mockResolvedValueOnce(bundle(3, prior)).mockResolvedValueOnce(bundle(4, { ...installed, enabled: false }));
  await mount(`wasm-${info.id}@${prior.digest}`);
  expect(document.querySelector("dialog[open]")).toBeNull();
  expect(document.querySelector('[role="alert"]')?.textContent).toContain("does not match");
  button("Review update").click();
  expect(document.querySelector("dialog[open]")?.textContent).toContain("Previous inputs");
  button("Update").click();
  await vi.waitFor(() => expect(button("Enable")).toBeTruthy());
  expect(calls()[1]).toEqual({ action: "catalogupdate", revision: 3, id: info.id, digest: info.digest, current: prior.digest });
  expect(button("Run once")).toBeUndefined();
});

it.each(["revoked", "withdrawn"] as const)("keeps %s entries visible without enabling or running", async blocked => {
  const copy = { ...installed, blocked };
  const entry = { ...offer, link: undefined, state: blocked };
  invoke.mockResolvedValueOnce({ ...list(2, copy), catalog: { ...catalog, releases: [entry] } });
  await mount(`wasm-${info.id}@${info.digest}`);
  expect(document.querySelector("dialog[open]")).toBeNull();
  expect(button("Enable")).toBeUndefined();
  expect(button("Disable")).toBeTruthy();
  expect(button("Remove")).toBeTruthy();
  expect(button("Run once")).toBeUndefined();
  expect(button("Review installation")).toBeUndefined();
  expect(document.querySelector(".wm-history")?.textContent).toContain(info.digest);
  await expect(wasmMetrics.run(copy, 1, 1)).rejects.toThrow();
  expect(calls()).toEqual([{ action: "list" }]);
});

it("rejects a mismatched catalog or an unexpected install URL", async () => {
  invoke.mockRejectedValueOnce("catalog-pin");
  await mount();
  expect(document.querySelector('[role="alert"]')?.textContent).toContain("different metric catalogs");
  invoke.mockResolvedValueOnce({ ...list(0), catalog: { ...catalog, releases: [{ ...offer, link: offer.link + "&run=1" }] } });
  await expect(wasmMetrics.list()).rejects.toThrow();
});
