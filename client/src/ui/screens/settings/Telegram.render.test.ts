// @vitest-environment happy-dom
import { afterEach, expect, it, vi } from "vitest";
import { createComponent } from "solid-js";
import { render } from "solid-js/web";
import { applyGrouping, emptyGrouping } from "../../../store/organization";
import { emptyBatch } from "../../../types";
import type { ChatView } from "../../../bridge";
import { setExtensionEnabled } from "../../../extensions/registry";
import { TelegramForm } from "./Telegram";
import ExternalChatDialog from "../../sessions/ExternalChatDialog";

const mock = vi.hoisted(() => vi.fn());
vi.mock("../../../bridge", async importOriginal => ({
  ...await importOriginal<typeof import("../../../bridge")>(), externalChat: mock,
}));
const empty: ChatView = {
  account: null, bot: null, binding: null, chat: null,
  paused: false, pending: null, candidate: null, group: null, problem: null,
};
const connected: ChatView = { ...empty, account: "account", bot: { id: 8, name: "fixture_bot" } };
const linked: ChatView = { ...connected, binding: "binding", chat: "Group A" };
const target = { title: "codex/example", selection: { computer: "", run: "r", session: "s", conversation: "c" } };
let dispose: (() => void) | undefined;

function mount(session = false, inactive = false) {
  const host = document.createElement("div");
  document.body.append(host);
  dispose = render(() => session ? createComponent(ExternalChatDialog, { ...target, inactive }) : createComponent(TelegramForm, {}), host);
}
function button(label: string) {
  return [...document.querySelectorAll("button")].find(el => el.textContent === label)!;
}
afterEach(() => {
  dispose?.();
  dispose = undefined;
  document.body.replaceChildren();
  mock.mockReset();
  vi.useRealTimers();
});

it("closes a pairing when its extension is disabled and releases its ticket", async () => {
  mock.mockResolvedValue({ ...connected, pending: "t" });
  mount(true);
  await vi.waitFor(() => expect(button("Cancel")).toBeTruthy());
  try {
    await setExtensionEnabled("messaging.telegram", false);
    expect(document.querySelector("dialog")).toBeNull();
    expect(mock).toHaveBeenLastCalledWith("messaging.telegram", { op: "cancel", ticket: "t" }, target.selection);
    dispose?.();
    dispose = undefined;
    mock.mockClear();
    mount(true);
    expect(mock).not.toHaveBeenCalled();
    expect(document.querySelector("dialog")).toBeNull();
  } finally {
    dispose?.();
    dispose = undefined;
    await setExtensionEnabled("messaging.telegram", true);
  }
});

it("keeps the connected settings minimal and explicitly confirms a global disconnect", async () => {
  mock.mockResolvedValue(connected);
  mount();
  await vi.waitFor(() => expect(button("Test connection")).toBeTruthy());
  expect(document.querySelector("input")).toBeNull();
  expect(document.body.textContent).toContain("@fixture_bot");
  expect(document.body.textContent).not.toContain("Connected chats");
  button("Test connection").click();
  await vi.waitFor(() => expect(document.body.textContent).toContain("Connection successful"));
  button("Disconnect").click();
  expect(mock).toHaveBeenCalledTimes(2);
  button("Disconnect").click();
  expect(mock).toHaveBeenLastCalledWith("messaging.telegram", { op: "disconnect", key: "account" }, undefined);
  expect(document.body.textContent).toContain("Disconnecting…");
  expect(button("Disconnect").disabled).toBe(true);
});

it("keeps a polling error visible when the bot configuration passes its test", async () => {
  const problem = "Telegram rate limit reached. Try again later.";
  mock.mockResolvedValue({ ...connected, problem });
  mount();
  await vi.waitFor(() => expect(button("Test connection")).toBeTruthy());
  button("Test connection").click();
  await vi.waitFor(() => expect(button("Test connection").disabled).toBe(false));
  expect(mock).toHaveBeenCalledTimes(2);
  expect(document.body.textContent).toContain(problem);
  expect(document.body.textContent).not.toContain("Connection successful");
});

it("requires a matching Telegram user before accepting the bot and clears the token field", async () => {
  mock.mockResolvedValueOnce(empty).mockResolvedValueOnce({
    ...empty, bot: connected.bot, pending: "t", candidate: { id: 4, name: "owner" },
  }).mockResolvedValue(connected);
  mount();
  await vi.waitFor(() => expect(document.querySelector("input")).toBeTruthy());
  const token = document.querySelector("input")!;
  expect(token.type).toBe("password");
  token.value = "private-fixture";
  token.dispatchEvent(new Event("input", { bubbles: true }));
  button("Connect").click();
  await vi.waitFor(() => expect(button("Confirm account")).toBeTruthy());
  expect(document.body.textContent).toContain("@owner");
  expect(document.body.innerHTML).not.toContain("private-fixture");
  button("Confirm account").click();
  expect(mock).toHaveBeenLastCalledWith("messaging.telegram", { op: "confirm", ticket: "t" }, undefined);
});

it("offers settings when there is no configured integration", async () => {
  mock.mockResolvedValue(empty);
  mount(true);
  await vi.waitFor(() => expect(button("Open settings")).toBeTruthy());
  expect(button("Select Telegram Group")).toBeUndefined();
});

it("confirms one group for the selected session and disconnects only that binding", async () => {
  mock.mockResolvedValueOnce(connected).mockResolvedValueOnce({ ...connected, pending: "t", group: "Group A" })
    .mockResolvedValueOnce(linked).mockResolvedValue(connected);
  mount(true);
  await vi.waitFor(() => expect(button("Select Telegram Group")).toBeTruthy());
  expect(document.body.textContent).toContain("private Telegram group without topics");
  button("Select Telegram Group").click();
  await vi.waitFor(() => expect(button("Connect")).toBeTruthy());
  expect(document.body.textContent).toContain("Everyone in the group can read");
  expect(document.body.textContent).toContain("Only your messages go to the agent");
  expect(document.body.textContent).toContain("10 MiB per file");
  expect(mock).toHaveBeenLastCalledWith("messaging.telegram", { op: "select", key: "account" }, target.selection);
  expect(document.body.textContent).toContain("Group A");
  button("Connect").click();
  await vi.waitFor(() => expect(button("Open Chat")).toBeTruthy());
  expect(mock).toHaveBeenLastCalledWith("messaging.telegram", { op: "confirm", ticket: "t" }, target.selection);
  button("Disconnect").click();
  button("Disconnect").click();
  expect(mock).toHaveBeenLastCalledWith("messaging.telegram", { op: "unlink", key: "binding" }, target.selection);
  expect(document.body.textContent).toContain("Disconnecting…");
  expect(button("Disconnect").disabled).toBe(true);
});

it("cancels the pending selection if the session window is closed", async () => {
  mock.mockResolvedValue({ ...connected, pending: "t" });
  mount(true);
  await vi.waitFor(() => expect(button("Connect")?.disabled).toBe(true));
  dispose?.();
  dispose = undefined;
  expect(mock).toHaveBeenLastCalledWith("messaging.telegram", { op: "cancel", ticket: "t" }, target.selection);
});

it("keeps disconnect available for an archived binding and prevents pairing it again", async () => {
  mock.mockResolvedValueOnce(linked).mockResolvedValue(connected);
  mount(true, true);
  await vi.waitFor(() => expect(button("Disconnect")).toBeTruthy());
  button("Disconnect").click();
  button("Disconnect").click();
  await vi.waitFor(() => expect(document.body.textContent).toContain("Resume this session"));
  expect(button("Select Telegram Group")).toBeUndefined();
});

it("replaces a stale Connected status on refresh failure and recovers on success", async () => {
  vi.useFakeTimers();
  const problem = "Could not save external chat state. Delivery stopped.";
  mock.mockResolvedValueOnce(linked).mockRejectedValueOnce(problem).mockResolvedValue(linked);
  mount(true);
  await vi.advanceTimersByTimeAsync(0);
  expect(document.body.textContent).toContain("Connected");
  await vi.advanceTimersByTimeAsync(2500);
  expect(document.body.textContent).toContain(problem);
  expect(document.body.textContent).toContain("Needs attention");
  expect(document.body.textContent).not.toContain("Connected");
  await vi.advanceTimersByTimeAsync(2500);
  expect(document.body.textContent).toContain("Connected");
  expect(document.body.textContent).not.toContain(problem);
});

it("refreshes connection status without dismissing a pending confirmation", async () => {
  vi.useFakeTimers();
  mock.mockResolvedValueOnce(linked).mockResolvedValue({ ...linked, paused: true,
    problem: "This connection is paused. Disconnect and pair again." });
  mount(true);
  await vi.advanceTimersByTimeAsync(0);
  button("Disconnect").click();
  await vi.advanceTimersByTimeAsync(2500);
  expect(document.body.textContent).toContain("Needs attention");
  expect(document.body.textContent).toContain("This connection is paused");
  expect(button("Cancel")).toBeTruthy();
  dispose?.();
  dispose = undefined;
  await vi.advanceTimersByTimeAsync(5000);
  expect(mock).toHaveBeenCalledTimes(2);
});

it("offers cleanup retry without a token field when the credential store was locked", async () => {
  mock.mockResolvedValueOnce({ ...empty, cleanup: true,
    problem: "Unlock the credential store and retry removing the saved token." }).mockResolvedValue(empty);
  mount();
  await vi.waitFor(() => expect(document.body.textContent).toContain("Unlock the credential store"));
  expect(document.querySelector("input")).toBeNull();
  button("Retry").click();
  await vi.waitFor(() => expect(button("Connect")).toBeTruthy());
  expect(mock).toHaveBeenLastCalledWith("messaging.telegram", { op: "status" }, undefined);
});

it("explains an ineligible session before opening a Telegram selector", async () => {
  mock.mockResolvedValue({ ...connected, problem: "External Chat is unavailable for this agent." });
  mount(true);
  await vi.waitFor(() => expect(document.body.textContent).toContain("unavailable for this agent"));
  expect(button("Select Telegram Group")).toBeUndefined();
  expect(mock).toHaveBeenCalledTimes(1);
});

for (const session of [false, true]) {
  const page = session ? "External Chat" : "Telegram settings";
  const ready = session ? connected : empty;
  const waiting = session
    ? { ...connected, pending: "t", group: "Fixture" }
    : { ...empty, pending: "t", bot: connected.bot, candidate: { id: 8, name: "owner" } };

  it(`returns to ${page} when cancelling an expired selection`, async () => {
    mock.mockResolvedValueOnce(waiting).mockRejectedValueOnce("Pairing expired. Start again.").mockResolvedValue(ready);
    mount(session);
    await vi.waitFor(() => expect(button("Cancel")).toBeTruthy());
    button("Cancel").click();
    await vi.waitFor(() => expect(button("Cancel")).toBeUndefined());
    expect(mock).toHaveBeenLastCalledWith("messaging.telegram", { op: "status" }, session ? target.selection : undefined);
    expect(document.body.textContent).toContain("Pairing expired");
    expect(button(session ? "Select Telegram Group" : "Connect")).toBeTruthy();
  });

  it(`refreshes ${page} once when the selected ticket expires`, async () => {
    vi.useFakeTimers();
    mock.mockResolvedValueOnce({ ...waiting, expires_in_ms: 5000 }).mockResolvedValue(ready);
    mount(session);
    await vi.advanceTimersByTimeAsync(4900);
    expect(mock).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(1000);
    expect(mock).toHaveBeenCalledTimes(2);
    expect(button("Cancel")).toBeUndefined();
    expect(document.body.textContent).toContain("Pairing expired");
  });
}

it("acknowledges only the visible delivery failure on the current binding", async () => {
  mock.mockResolvedValueOnce({ ...linked, missed_notice: "refusal" }).mockResolvedValue(linked);
  mount(true);
  await vi.waitFor(() => expect(button("Dismiss")).toBeTruthy());
  expect(document.body.textContent).toContain("Needs attention");
  expect(document.body.textContent).toContain("not delivered");
  button("Dismiss").click();
  expect(mock).toHaveBeenLastCalledWith("messaging.telegram", { op: "dismiss", key: "binding", notice: "refusal" }, target.selection);
  await vi.waitFor(() => expect(button("Dismiss")).toBeUndefined());
  expect(document.body.textContent).toContain("Connected");
});

it("pairs and confirms an all-project forum before enabling automatic exports", async () => {
  const forum = { key: "all", project: null, title: "Workspace" };
  const ready = { ...connected, forums: [forum] };
  mock.mockResolvedValueOnce(connected)
    .mockResolvedValueOnce({ ...connected, pending: "pick", group: forum.title })
    .mockResolvedValueOnce(ready)
    .mockResolvedValueOnce({ ...ready, automatic: true })
    .mockResolvedValue(connected);
  mount();
  await vi.waitFor(() => expect(button("Choose topic group")).toBeTruthy());
  const toggle = () => document.querySelector<HTMLButtonElement>('[role="switch"]')!;
  expect(toggle().disabled).toBe(true);
  button("Choose topic group").click();
  await vi.waitFor(() => expect(button("Use group")).toBeTruthy());
  expect(mock).toHaveBeenLastCalledWith("messaging.telegram", { op: "select_forum", key: "account", project: null }, undefined);
  expect(document.body.textContent).toContain("Workspace");
  expect(document.body.textContent).toContain("Everyone in the group");
  button("Use group").click();
  await vi.waitFor(() => expect(toggle().disabled).toBe(false));
  expect(mock).toHaveBeenLastCalledWith("messaging.telegram", { op: "confirm", ticket: "pick" }, undefined);
  expect(toggle().getAttribute("aria-checked")).toBe("false");
  toggle().click();
  await vi.waitFor(() => expect(toggle().getAttribute("aria-checked")).toBe("true"));
  expect(mock).toHaveBeenLastCalledWith("messaging.telegram", { op: "automatic", key: "account", enabled: true }, undefined);
  button("Clear default").click();
  await vi.waitFor(() => expect(toggle().disabled).toBe(true));
  expect(mock).toHaveBeenLastCalledWith("messaging.telegram", { op: "remove_forum", key: "all" }, undefined);
});

it("adds and disables a project topic without asking the bot to leave the group", async () => {
  const suggested = { key: "project-key", project: "design", title: "Design forum" };
  const ready = { ...connected, suggested };
  mock.mockResolvedValueOnce(ready)
    .mockResolvedValueOnce({ ...linked, chat: suggested.title, scope: "project" })
    .mockResolvedValue(ready);
  mount(true);
  await vi.waitFor(() => expect(button("Add session to export")).toBeTruthy());
  expect(document.body.textContent).toContain(suggested.title);
  expect(document.body.textContent).toContain("Project override");
  expect(button("Separate group")).toBeTruthy();
  button("Add session to export").click();
  await vi.waitFor(() => expect(button("Disable export")).toBeTruthy());
  expect(mock).toHaveBeenLastCalledWith("messaging.telegram", { op: "export", key: "project-key" }, target.selection);
  expect(button("Disconnect")).toBeUndefined();
  button("Disable export").click();
  await vi.waitFor(() => expect(button("Add session to export")).toBeTruthy());
  expect(mock).toHaveBeenLastCalledWith("messaging.telegram", { op: "unlink", key: "binding" }, target.selection);
});

it("uses the selected Zerus project ID for the topic group, even after the name changes", async () => {
  const setName = (name: string) => applyGrouping({ ...emptyBatch(), grouping: { ...emptyGrouping(), loaded: true,
    headers: [{ id: "p", name, color: null, accessible: true, collapsed: false, is_default: false, palette: 0 }] } });
  setName("Design");
  try {
    mock.mockResolvedValue(connected);
    mount();
    await vi.waitFor(() => expect(button("Choose topic group")).toBeTruthy());
    document.getElementById("telegram-scope")!.click();
    await vi.waitFor(() => expect(button("Design")).toBeTruthy());
    button("Design").click();
    setName("Redesign");
    expect(document.getElementById("telegram-scope")?.textContent).toContain("Redesign");
    button("Choose topic group").click();
    expect(mock).toHaveBeenLastCalledWith("messaging.telegram", { op: "select_forum", key: "account", project: "p" }, undefined);
  } finally {
    applyGrouping({ ...emptyBatch(), grouping: emptyGrouping() });
  }
});
