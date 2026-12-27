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
const list = (revision: number, ...packages: InstalledMetric[]) => ({ apiVersion: 1, revision, packages });
const calls = () => invoke.mock.calls.map(([, data]) => data.request);
const button = (label: string) => [...document.querySelectorAll("button")].find(b => b.textContent === label)!;
let dispose: () => void;
afterEach(() => {
  dispose?.();
  setExtensionsPaused(false);
  invoke.mockReset();
  document.body.replaceChildren();
});
async function mount() {
  dispose = render(() => createComponent(WasmMetrics, {}), document.body);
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
