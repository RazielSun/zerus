// @vitest-environment happy-dom
import { createComponent, createSignal } from "solid-js";
import { render } from "solid-js/web";
import { afterEach, expect, it, vi } from "vitest";
import { ServicePreview } from "./ServicePreview";
import { snapshots } from "./snapshots";

const page = {
  title: "Workspace", rows: [{ label: "Queue", value: "<img src=x>" }],
  actions: [{ id: 8, label: "Inspect" }],
};
const tab = { title: "Details", rows: [], actions: [{ id: 9, label: "Hold" }] };
const frame = { revision: 14, page, tab };
const read = (input: unknown) => snapshots(new File([JSON.stringify(input)], "export.json"));

let dispose: (() => void) | undefined;
afterEach(() => {
  dispose?.();
  dispose = undefined;
  document.body.replaceChildren();
});

it("renders plain text and exposes only the displayed revision and numeric action", async () => {
  const pending = { text: "zerus://session?example", token: "hidden" };
  const frames = await read([{ ...frame, pending, state: "private" }, {
    ...frame, revision: 16, page: { ...page, actions: [] },
  }]);
  expect(frames[0]).toEqual({ ...frame, message: pending.text });
  const [current, select] = createSignal(frames[0]);
  const onAction = vi.fn();
  dispose = render(() => createComponent(ServicePreview, { get snapshot() { return current(); }, onAction }), document.body);
  expect(document.querySelector("dd")?.textContent).toBe("<img src=x>");
  expect(document.querySelector("aside")?.textContent).toContain(pending.text);
  expect(document.querySelector("img, a")).toBeNull();
  const buttons = document.querySelectorAll("button");
  expect(buttons).toHaveLength(2);
  buttons[0].click();
  buttons[1].click();
  select(frames[1]);
  expect(buttons[0].isConnected).toBe(false);
  expect(document.querySelector("aside")).toBeNull();
  document.querySelector("button")!.click();
  expect(onAction.mock.calls).toEqual([[14, 8], [14, 9], [16, 9]]);
});

it("refuses ambiguous actions, malformed or oversized data and partial recordings", async () => {
  expect(await read(frame)).toEqual([frame]);
  for (const bad of [
    [], Array(129).fill(frame), [frame, {}], { ...frame, revision: Number.MAX_SAFE_INTEGER + 1 },
    { ...frame, tab: { ...tab, title: "invalid\u202eorder" } },
    { ...frame, tab: { ...tab, title: "а".repeat(41) } },
    { ...frame, page: { ...page, rows: Array(13).fill(page.rows[0]) } },
    { ...frame, tab: { ...tab, actions: [{ id: "approve", label: "Request" }] } },
    { ...frame, tab: { ...tab, actions: [{ id: 0, label: "Request" }] } },
    { ...frame, tab: { ...tab, actions: page.actions } },
    { ...frame, tab: { ...tab, actions: [...tab.actions, ...tab.actions] } },
  ]) await expect(read(bad)).rejects.toThrow("snapshot");
  await expect(read("a".repeat(1024 * 1024))).rejects.toThrow("1 MiB");
});

it("makes revoked views historical and distinguishes an admitted message from a new proposal", async () => {
  const [disabled, admitted] = await read([
    { ...frame, enabled: false }, { ...frame, admitted: true, pending: { text: "Hello" } },
  ]);
  const [current, select] = createSignal(disabled);
  dispose = render(() => createComponent(ServicePreview, { get snapshot() { return current(); }, onAction: vi.fn() }), document.body);
  expect(document.body.textContent).toContain("Extension disabled");
  expect(document.querySelector("button")).toBeNull();
  select(admitted);
  expect(document.body.textContent).toContain("Awaiting receipt");
  expect(document.body.textContent).not.toContain("Proposed message");
  expect(document.querySelector("button")).toBeNull();
});
