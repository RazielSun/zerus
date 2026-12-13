// @vitest-environment happy-dom
// Regression from the independent tester: use the production form/editor
// lifecycle, with only native form I/O and surrounding readiness stores faked.
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { createComponent } from "solid-js";
import { render } from "solid-js/web";
import type { Session } from "../sessions/types";
import type { FormKind, FormSubmit } from "../../store/taskForms";
import type { TaskEditorView } from "../../store/taskEditor";
import type { TeamBar } from "../../store/teams";

const f = vi.hoisted(() => ({ setSelected: (_row: Session) => {}, open: vi.fn(), files: vi.fn(), image: vi.fn(), edit: vi.fn(), submit: vi.fn(), cancel: vi.fn(), notify: vi.fn(), inspector: vi.fn() }));
const TEAM = "33333333-3333-4333-8333-333333333333";
const OTHER = "22222222-2222-4222-8222-222222222222";
vi.mock("../../bridge", async (original) => ({
  ...await original<typeof import("../../bridge")>(), taskFormOpen: f.open, taskFormFiles: f.files, clipboardImage: f.image, taskFormEdit: f.edit, taskFormSubmit: f.submit, taskFormCancel: f.cancel,
}));
vi.mock("../../store/actions", () => ({ notify: f.notify }));
vi.mock("../../store/ui", async () => {
  const { createSignal } = await import("solid-js");
  const [selected, setSelected] = createSignal<Session>();
  f.setSelected = setSelected;
  return { selected };
});
vi.mock("../../store/organization", () => ({ groupOf: () => "example-project" }));
vi.mock("../../store/taskNavigation", () => ({ requestTaskDescription: vi.fn(), openTask: vi.fn() }));
vi.mock("../../store/taskBoard", () => ({ sendToTeam: vi.fn(), writingTask: () => undefined }));
vi.mock("./task-view-read", () => ({ readSelectedTask: vi.fn() }));
vi.mock("../../store/inspector", () => ({ openInspector: f.inspector }));
vi.mock("../../store/tasks", () => ({ tasks: { project: () => "example-project", find: () => undefined } }));
vi.mock("../../store/taskAssignment", () => ({ draggedTask: () => undefined, readTaskDrag: vi.fn(), setDraggedTask: vi.fn(), TASK_MIME: "application/x-zerus-task" }));
vi.mock("../../store/teams", () => ({ teams: {
  available: () => true,
  list: () => ({ teams: [
    { id: "33333333-3333-4333-8333-333333333333", project: "example-project", name: "Fixes", status: "running", revision: 1 },
    { id: "22222222-2222-4222-8222-222222222222", project: "example-project", name: "Reserved team", status: "paused", revision: 1 },
  ] }), team: () => undefined,
} }));
import { requestTeamTask } from "../../store/teamTaskIntake";
import TaskCreate from "./TaskCreate";
import { TaskSessionSelect } from "./TaskSessionSelect";
import { newCard } from "../../store/taskForms";
import { flag, setSetting } from "../../store/settings";
import { teamTaskCreation, setTeamTaskCreation } from "../../store/taskCreation";
import { teamView } from "../teams/fixtures";

const requestedTeam: TeamBar = { ...teamView.bar, id: TEAM };
const view = (handle: number, over: Partial<TaskEditorView<FormKind>> = {}): TaskEditorView<FormKind> => ({
  project: "example-project", task: "", mode: "new_card", handle, rev: 1, text: "Retained draft", position: 14, anchor: 14,
  files: [], error: "", recovery: false, blocked: false, saved: true, ...over,
});
const tick = async () => { for (let n = 0; n < 60; n++) await Promise.resolve(); };
let dispose: (() => void) | undefined;
let release: (() => void) | undefined;
const row = (id: string, over: Partial<Session> = {}) => ({
  key: id, name: "codex/example/" + id, title: id, agent: "codex", status: "ready", caption: "Ready", tracked: true, state: "running",
  computer: "local", runId: id, conversationId: "conversation-" + id, catalogKey: "run:" + id, ...over,
} as Session);
function mount(sessions: readonly Session[] = []) {
  const host = document.createElement("div"); document.body.append(host);
  dispose = render(() => createComponent(TaskCreate, { sessions, project: "example-project", scope: "Tasks", backlog: false, accessible: true, children: null }), host);
  return host;
}
beforeEach(async () => {
  f.setSelected(row("current"));
  await setSetting("tasks/assignToActivity", false);
  await setSetting("tasks/reviewBeforeClosing", false);
  newCard.follow(); await tick();
  f.cancel.mockReset();
  f.open.mockReset(); f.files.mockReset(); f.image.mockReset(); f.edit.mockReset(); f.submit.mockReset(); f.notify.mockReset(); f.inspector.mockClear(); setTeamTaskCreation(undefined);
});
afterEach(async () => {
  release?.(); release = undefined; dispose?.(); dispose = undefined;
  newCard.follow(); await tick(); setTeamTaskCreation(undefined); document.body.replaceChildren();
});
const enter = (host: HTMLElement) => host.querySelector("input.tk-newtitle")!.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
const cancelButton = (host: HTMLElement) => host.querySelector<HTMLButtonElement>(".tk-create-actions .ghost")!;

it("offers an unassigned task alongside the current session without pinning a target", async () => {
  f.open.mockResolvedValueOnce(view(79));
  f.submit.mockResolvedValueOnce(view(79, { text: "", saved: true }));
  const host = mount(); await tick();
  const choice = host.querySelector<HTMLButtonElement>('[aria-label="Task executor"]')!;
  expect(choice.textContent).toContain("Unassigned");
  enter(host); await tick();
  expect(f.submit).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({
    target: null, catalog_key: null, session_id: null, recover: false,
  }));
});

const picker = (host: HTMLElement) => host.querySelector<HTMLButtonElement>('[aria-label="Task executor"]')!;
const choices = () => [...document.querySelectorAll<HTMLButtonElement>('.tk-session-menu [role="option"]')];
const press = (key: string) => document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));

it("keeps required recovery choices inside the modal without an Unassigned option", async () => {
  const dialog = document.createElement("dialog");
  document.body.append(dialog);
  const worker = row("worker"), onChange = vi.fn();
  dispose = render(() => createComponent(TaskSessionSelect, { sessions: [worker], required: true, disabled: false, onChange }), dialog);
  expect(picker(dialog).textContent).toContain("Choose an executor.");
  picker(dialog).click(); await tick();
  expect(choices().map(o => o.title)).toEqual([worker.name]);
  expect(dialog.contains(choices()[0])).toBe(true);
  choices()[0].click();
  expect(onChange).toHaveBeenCalledExactlyOnceWith(worker);
});

it("pins the chosen project session for this card, then follows Activity until Unassigned is chosen", async () => {
  f.open.mockResolvedValueOnce(view(81));
  f.submit.mockResolvedValueOnce(view(81, { text: "", saved: true }));
  f.cancel.mockResolvedValueOnce(view(81, { text: "", rev: 2 }));
  const host = mount([row("current"), row("worker", { computer: "remote" }), row("next")]); await tick();
  picker(host).click(); await tick();
  expect(choices().map(o => o.title)).toEqual(["", "codex/example/current", "codex/example/worker", "codex/example/next"]);
  expect(choices()[1].textContent).toContain("Activity");
  expect(choices()[2].querySelector(".agent-tile")).toBeTruthy();
  expect(choices()[2].querySelector(".session-picker-host")?.textContent).toBe("@remote");
  choices()[2].click(); await tick();
  f.setSelected(row("next"));
  expect(picker(host).title).toBe("codex/example/worker");
  expect(flag("tasks/assignToActivity")).toBe(true);
  enter(host); await tick();
  expect(f.submit).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({
    target: { name: "codex/example/worker", computer: "remote", run_id: "worker", conversation_id: "conversation-worker" },
    catalog_key: "run:worker", session_id: "run_id:worker", recover: false,
  }));
  host.querySelector<HTMLButtonElement>(".tk-head .add")!.click(); await tick();
  expect(picker(host).title).toBe("codex/example/next");
  f.setSelected(row("current"));
  expect(picker(host).title).toBe("codex/example/current");
  picker(host).click(); await tick();
  press("ArrowUp"); press("Enter"); await tick();
  expect(picker(host).textContent).toContain("Unassigned");
  expect(flag("tasks/assignToActivity")).toBe(false);
  cancelButton(host).click(); await tick();
  dispose!(); await tick();
  f.setSelected(row("next")); f.open.mockResolvedValueOnce(view(82));
  const next = mount(); await tick();
  expect(picker(next).textContent).toContain("Unassigned");
});

it("pages and searches eligible project sessions and rejects a replaced target without losing the draft", async () => {
  f.open.mockResolvedValueOnce(view(83));
  const workers = Array.from({ length: 40 }, (_, i) => row("worker-" + i));
  const host = mount([row("archived", { state: "archived" }), row("untracked", { tracked: false }),
    row("missing", { runId: "" }), ...workers]); await tick();
  picker(host).click(); await tick();
  expect(choices()).toHaveLength(34);
  expect(choices()[2].title).toBe("codex/example/worker-0");
  document.querySelector<HTMLButtonElement>(".tk-session-menu .session-picker-paging button:last-child")!.click();
  expect(choices()).toHaveLength(10);
  expect(choices()[2].title).toBe("codex/example/worker-32");
  press("Escape"); await tick();
  expect(choices()).toHaveLength(0);
  expect(document.activeElement).toBe(picker(host));
  picker(host).click(); await tick();
  const search = document.querySelector<HTMLInputElement>(".tk-session-menu input")!;
  search.value = "WORKER-38";
  search.dispatchEvent(new Event("input", { bubbles: true }));
  expect(choices()).toHaveLength(1);
  press("Enter"); await tick();
  expect(picker(host).title).toBe("codex/example/worker-38");
  picker(host).click(); await tick();
  expect(choices().find(o => o.getAttribute("aria-selected") === "true")?.title).toBe("codex/example/worker-38");
  press("Escape"); await tick();
  workers[38].runId = "replacement";
  enter(host); await tick();
  expect(f.submit).not.toHaveBeenCalled();
  expect(host.querySelector(".tk-create-error")?.textContent).toContain("session changed");
  expect(host.querySelector<HTMLInputElement>(".tk-newtitle")!.value).toBe("Retained draft");
});

it("finds a task executor after the first scan, without committing an intermediate search", async () => {
  f.open.mockResolvedValueOnce(view(87));
  const host = mount(Array.from({ length: 318 }, (_, i) => row("worker-" + i)));
  await tick();
  picker(host).click(); await tick();
  const search = document.querySelector<HTMLInputElement>(".tk-session-menu input")!;
  for (const needle of ["worker-1", "worker-317"]) {
    search.value = needle;
    search.dispatchEvent(new Event("input", { bubbles: true }));
  }
  press("Enter");
  expect(picker(host).textContent).toContain("Unassigned");
  await vi.waitFor(() => expect(choices().map(o => o.title)).toEqual(["codex/example/worker-317"]));
  press("Enter"); await tick();
  expect(picker(host).title).toBe("codex/example/worker-317");
  expect(f.submit).not.toHaveBeenCalled();
});

it("remembers review after creation, Cancel and remount until explicitly switched off", async () => {
  const empty = { text: "", description: "", manual: false };
  let card = view(75, empty);
  f.open.mockResolvedValueOnce(card);
  f.edit.mockImplementation(async (_kind, input) => card = { ...card, ...input });
  f.submit.mockImplementation(async ({ handle, rev }) => card = view(handle, { ...empty, rev: rev + 1 }));
  f.cancel.mockImplementation(async (_kind, _handle, rev) => card = view(75, { ...empty, rev: rev + 1 }));
  let host = mount(); await tick();
  const open = () => host.querySelector<HTMLButtonElement>(".tk-head .add")!.click();
  const checkbox = () => host.querySelector<HTMLInputElement>(".tk-manual input")!;
  const type = () => {
    const title = host.querySelector<HTMLInputElement>(".tk-newtitle")!;
    title.value = "Test";
    title.dispatchEvent(new Event("input", { bubbles: true }));
  };
  open(); await tick();
  expect(checkbox().checked).toBe(false);
  checkbox().click(); await tick();
  expect(flag("tasks/reviewBeforeClosing")).toBe(true);
  expect(f.edit).not.toHaveBeenCalled();
  type(); enter(host); await tick();
  expect(f.edit).toHaveBeenLastCalledWith("new_card", expect.objectContaining({ manual: true }));
  open(); await tick();
  expect(checkbox().checked).toBe(true);
  type(); cancelButton(host).click(); await tick();
  dispose!(); await tick();
  f.open.mockResolvedValueOnce(card = view(76, empty));
  host = mount(); await tick();
  expect(host.querySelector(".tk-create")).toBeNull();
  open(); await tick();
  expect(checkbox().checked).toBe(true);
  checkbox().click(); await tick();
  expect(flag("tasks/reviewBeforeClosing")).toBe(false);
  type(); enter(host); await tick();
  expect(f.edit).toHaveBeenLastCalledWith("new_card", expect.objectContaining({ manual: false }));
  open(); await tick();
  expect(checkbox().checked).toBe(false);
});

it("keeps a restored draft's own choice and applies the default to a files-first draft", async () => {
  await setSetting("tasks/reviewBeforeClosing", true);
  f.open.mockResolvedValueOnce(view(77, { manual: false }));
  f.cancel.mockResolvedValueOnce(view(77, { text: "", rev: 2 }));
  const host = mount(); await tick();
  const checkbox = () => host.querySelector<HTMLInputElement>(".tk-manual input")!;
  expect(checkbox().checked).toBe(false);
  expect(f.edit).not.toHaveBeenCalled();
  cancelButton(host).click(); await tick();
  host.querySelector<HTMLButtonElement>(".tk-head .add")!.click(); await tick();
  expect(checkbox().checked).toBe(true);
  const file = view(77, { text: "", rev: 3, description: "[File #1]", files: [
    { name: "proof.txt", mime: "text/plain", path: "", bytes: 42, thumbnail: false, reference: "[File #1]" },
  ] });
  f.files.mockResolvedValueOnce(file);
  f.edit.mockImplementationOnce(async (_kind, input) => ({ ...file, ...input }));
  host.querySelector<HTMLButtonElement>(".cmp-attachments")!.click();
  await newCard.flushForExit(); await tick();
  expect(f.edit).toHaveBeenCalledExactlyOnceWith("new_card", expect.objectContaining({ manual: true, description: "[File #1]" }));
  await setSetting("tasks/reviewBeforeClosing", false);
  expect(checkbox().checked).toBe(true);
  expect(newCard.view()?.manual).toBe(true);
});

it("explains review on hover and keyboard focus without toggling or dismissing the form", async () => {
  f.open.mockResolvedValueOnce(view(78));
  const host = mount(); await tick();
  const info = host.querySelector<HTMLButtonElement>(".tk-review-info")!;
  info.dispatchEvent(new MouseEvent("mouseenter"));
  expect(document.querySelector('[role="tooltip"]')?.textContent).toContain("In review");
  info.dispatchEvent(new MouseEvent("mouseleave"));
  expect(document.querySelector('[role="tooltip"]')).toBeNull();
  info.focus();
  expect(document.querySelector('[role="tooltip"]')?.id).toBe(info.getAttribute("aria-describedby"));
  info.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
  expect(document.querySelector('[role="tooltip"]')).toBeNull();
  expect(host.querySelector<HTMLInputElement>(".tk-manual input")!.checked).toBe(false);
  expect(f.edit).not.toHaveBeenCalled();
});

it("Cancel clears a restored draft including the last edit and files before New task reopens", async () => {
  const card = view(70, { description: "See [File #1]", manual: true, files: [
    { name: "proof.txt", mime: "text/plain", path: "", bytes: 42, thumbnail: false, reference: "[File #1]" },
  ] });
  f.open.mockResolvedValueOnce(card);
  f.edit.mockImplementationOnce((_kind, input) => new Promise(resolve => {
    release = () => resolve({ ...card, ...input });
  }));
  f.cancel.mockResolvedValueOnce(view(70, { text: "", description: "", manual: false, rev: 3 }));
  const host = mount(); await tick();
  const title = host.querySelector<HTMLInputElement>(".tk-newtitle")!;
  title.value = "Last change";
  title.dispatchEvent(new Event("input", { bubbles: true }));
  title.blur();
  cancelButton(host).click(); await tick();
  expect(f.cancel).not.toHaveBeenCalled();
  expect(cancelButton(host).disabled).toBe(true);
  release!(); release = undefined; await tick();
  expect(f.cancel).toHaveBeenCalledExactlyOnceWith("new_card", 70, 2);
  expect(host.querySelector(".tk-create")).toBeNull();
  host.querySelector<HTMLButtonElement>(".tk-head .add")!.click(); await tick();
  expect(host.querySelector<HTMLInputElement>(".tk-newtitle")!.value).toBe("");
  expect(host.querySelector<HTMLTextAreaElement>("textarea")!.value).toBe("");
  expect(host.querySelector<HTMLInputElement>(".tk-manual input")!.checked).toBe(false);
  expect(host.querySelector(".cmp-attachments")!.textContent).toBe("");
  expect(f.submit).not.toHaveBeenCalled();
});

it("Escape keeps the draft, a rejected Cancel stays visible, and retry resets the team", async () => {
  f.open.mockResolvedValueOnce(view(71));
  requestTeamTask(requestedTeam);
  const host = mount(); await tick();
  host.querySelector(".tk-newtitle")!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  expect(host.querySelector(".tk-create")).toBeNull();
  host.querySelector<HTMLButtonElement>(".tk-head .add")!.click(); await tick();
  expect(host.querySelector("button.tk-team")?.textContent).toContain("Fixes");
  expect(f.cancel).not.toHaveBeenCalled();
  f.cancel.mockRejectedValueOnce("Draft changed");
  cancelButton(host).click(); await tick();
  expect(host.querySelector(".tk-create-error")?.textContent).toContain("Draft changed");
  expect(host.querySelector<HTMLInputElement>(".tk-newtitle")!.value).toBe("Retained draft");
  f.cancel.mockResolvedValueOnce(view(71, { text: "", rev: 2 }));
  cancelButton(host).click(); await tick();
  host.querySelector<HTMLButtonElement>(".tk-head .add")!.click(); await tick();
  expect(host.querySelector("button.tk-team")?.textContent).toContain("No team");
  expect(host.querySelector(".tk-create-error")).toBeNull();
});

it("finishes an explicit Cancel on the original card even if the pane closes during autosave", async () => {
  f.open.mockResolvedValueOnce(view(73)).mockResolvedValueOnce(view(74, { text: "Other draft" }));
  f.edit.mockImplementationOnce((_kind, input) => new Promise(resolve => {
    release = () => resolve(view(73, input));
  }));
  f.cancel.mockResolvedValueOnce(view(73, { text: "", rev: 3 }));
  const host = mount(); await tick();
  newCard.edit("Changed", 7, 7);
  cancelButton(host).click();
  dispose!(); dispose = undefined;
  const next = mount(); await tick();
  release!(); release = undefined; await tick();
  expect(f.cancel).toHaveBeenCalledExactlyOnceWith("new_card", 73, 2);
  expect(next.querySelector<HTMLInputElement>(".tk-newtitle")!.value).toBe("Other draft");
});

it("only closes a reserved card and keeps its recovery action", async () => {
  f.open.mockResolvedValueOnce(view(72, { recovery: true, read_only: true }));
  const host = mount(); await tick();
  expect(cancelButton(host).textContent).toBe("Close");
  expect(picker(host)).toBeNull();
  cancelButton(host).click(); await tick();
  expect(host.querySelector(".tk-create")).toBeNull();
  host.querySelector<HTMLButtonElement>(".tk-head .add")!.click(); await tick();
  expect(host.querySelector(".tk-create-actions .primary")?.textContent).toBe("Recover task");
  expect(f.cancel).not.toHaveBeenCalled();
  expect(f.submit).not.toHaveBeenCalled();
});

it("selects the requested team through the production editor on a cold open", async () => {
  f.open.mockResolvedValueOnce(view(1)); f.submit.mockResolvedValueOnce(view(1, { text: "", created: "44444444-4444-4444-8444-444444444444" }));
  requestTeamTask(requestedTeam); expect(f.inspector).toHaveBeenCalledWith("tasks");
  const host = mount(); await tick();
  expect(host.querySelector("button.tk-team")?.textContent).toContain("Fixes");
  enter(host); await tick();
  expect(f.submit).toHaveBeenCalledWith(expect.objectContaining({ team: TEAM, handle: 1, recover: false }));
});

it.each([false, true])("waits for a pending-save remount before selecting the team (reserved card: %s)", async (reserved) => {
  f.open.mockResolvedValueOnce(view(10)); mount(); await tick();
  expect(newCard.view()?.handle).toBe(10);
  f.edit.mockImplementationOnce((_kind: FormKind, input: Partial<TaskEditorView<FormKind>>) => new Promise((resolve) => {
    release = () => resolve(view(10, { ...input, saved: true }));
  }));
  newCard.edit("Unsaved title", 13, 13); void newCard.flush(); await tick();
  expect(f.edit).toHaveBeenCalledTimes(1);
  dispose!(); dispose = undefined;
  f.open.mockResolvedValueOnce(view(11, { text: "Unsaved title", recovery: reserved, team: reserved ? OTHER : null }));
  f.submit.mockResolvedValueOnce(view(11, { text: "", created: "55555555-5555-4555-8555-555555555555" }));
  requestTeamTask(requestedTeam);
  const host = mount(); await tick();
  expect(newCard.opening()).toBe(true); expect(newCard.view()?.handle).toBe(10);
  expect(teamTaskCreation()).toEqual({ project: "example-project", team: TEAM });
  release!(); release = undefined; await tick();
  expect(newCard.opening()).toBe(false); expect(newCard.view()?.handle).toBe(11);
  expect(teamTaskCreation()).toBeUndefined();
  const chooser = host.querySelector<HTMLButtonElement>("button.tk-team")!;
  expect(chooser.textContent).toContain(reserved ? "Reserved team" : "Fixes");
  expect(chooser.disabled).toBe(reserved);
  enter(host); await tick();
  expect(f.submit).toHaveBeenCalledTimes(1);
  const submitted = f.submit.mock.calls[0][0] as FormSubmit;
  expect(submitted).toMatchObject({ handle: 11, recover: reserved });
  if (reserved) expect(submitted).not.toHaveProperty("team");
  else expect(submitted).toMatchObject({ team: TEAM, target: null, catalog_key: null, session_id: null });
});

it("creates from one editor and submits the latest text, policy and attachment revision", async () => {
  let card = view(42, { text: "" });
  f.open.mockResolvedValueOnce(card);
  f.edit.mockImplementation(async (_kind, input) => card = { ...card, ...input });
  f.files.mockImplementation(async (_handle, rev) => card = { ...card, rev: rev + 1,
    description: card.description + " [Image #1]", files: [{ name: "proof.png", mime: "image/png",
      path: "", bytes: 42, thumbnail: false, reference: "[Image #1]" }] });
  f.submit.mockResolvedValueOnce(view(42, { text: "", saved: true }));
  const host = mount(); await tick();
  host.querySelector<HTMLButtonElement>(".tk-head .add")!.click();
  const type = (selector: string, value: string) => {
    const field = host.querySelector<HTMLInputElement>(selector)!;
    field.value = value;
    field.dispatchEvent(new Event("input", { bubbles: true }));
  };
  type(".tk-newtitle", "Inspect output");
  type(".tk-create textarea", "See");
  host.querySelector<HTMLInputElement>(".tk-manual input")!.click();
  host.querySelector<HTMLButtonElement>(".tk-create-actions button")!.click();
  await tick();
  expect(f.edit).toHaveBeenLastCalledWith("new_card", expect.objectContaining({ text: "Inspect output", description: "See", manual: true }));
  expect(f.files).toHaveBeenCalledWith(42, 4, { kind: "pick", start: 3, end: 3 });
  const chip = host.querySelector<HTMLButtonElement>(".tk-create-actions .cmp-attachments")!;
  expect(chip.textContent).toBe("1");
  expect(host.textContent).not.toContain("proof.png");
  chip.click(); await tick();
  const panel = document.querySelector<HTMLElement>(".att-pop")!;
  expect(panel.querySelector(".att-row")?.textContent).toContain("proof.png");
  expect(panel.querySelector(".att-thumb")).not.toBeNull();
  panel.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
  expect(document.querySelector(".att-pop")).toBeNull();
  expect(document.activeElement).toBe(chip);
  expect(host.querySelector<HTMLTextAreaElement>(".tk-create textarea")?.value).toBe("See [Image #1]");
  host.querySelector<HTMLButtonElement>(".tk-create-actions .primary")!.click();
  await tick();
  expect(f.submit).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({ handle: 42, rev: 5, recover: false }));
});

it("pastes an image from an empty WebKitGTK event only into the original form", async () => {
  const agent = vi.spyOn(navigator, "userAgent", "get").mockReturnValue("WebKit Linux");
  try {
    f.open.mockResolvedValueOnce(view(50, { description: "See" }));
    f.files.mockResolvedValueOnce(view(50, { description: "See [Image #1]", rev: 2 }));
    const host = mount(); await tick();
    const editor = host.querySelector<HTMLTextAreaElement>(".tk-create textarea")!;
    editor.setSelectionRange(3, 3);
    const paste = () => {
      const event = new Event("paste", { bubbles: true, cancelable: true });
      Object.defineProperty(event, "clipboardData", { value: { files: [], items: [], types: [] } });
      editor.dispatchEvent(event);
      expect(event.defaultPrevented).toBe(true);
    };
    const image = new File(["test"], "pasted-image.png", { type: "image/png" });
    f.image.mockResolvedValueOnce(image);
    paste();
    await newCard.flushForExit();
    expect(f.files).toHaveBeenCalledExactlyOnceWith(50, 1, {
      kind: "paste", start: 3, end: 3, files: [{ name: "pasted-image.png", data_base64: "dGVzdA==" }],
    });
    let finish!: (file: File) => void;
    f.image.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
    paste(); await tick();
    dispose?.(); dispose = undefined;
    finish(image); await newCard.flushForExit();
    expect(f.files).toHaveBeenCalledTimes(1);
  } finally { agent.mockRestore(); }
});

it("keeps description focus and insertion point through image paste, typing and draft saves", async () => {
  let card = view(60, { description: "See below" });
  f.open.mockResolvedValueOnce(card);
  f.edit.mockImplementation(async (_kind, input) => card = { ...card, ...input });
  f.files.mockImplementation(async (_handle, rev) => card = { ...card, rev: rev + 1,
    description: "See [Image #1] below", files: [{ name: "shot.png", mime: "image/png",
      path: "/fixture/shot.png", bytes: 42, thumbnail: true, reference: "[Image #1]" }] });
  const host = mount(); await tick();
  const title = host.querySelector<HTMLInputElement>(".tk-newtitle")!;
  const editor = () => host.querySelector<HTMLTextAreaElement>("textarea")!;
  expect(document.activeElement).toBe(title);
  editor().focus();
  editor().setSelectionRange(4, 4);
  const event = new Event("paste", { bubbles: true, cancelable: true });
  Object.defineProperty(event, "clipboardData", { value: { files: [new File(["test"], "shot.png", { type: "image/png" })] } });
  editor().dispatchEvent(event);
  await newCard.flushForExit(); await tick();
  expect(f.files).toHaveBeenCalledTimes(1);
  expect(editor().value).toBe("See [Image #1] below");
  expect(document.activeElement === editor()).toBe(true);
  expect(editor().selectionStart).toBe("See [Image #1] ".length);
  for (const letter of "тест") {
    const at = editor().selectionStart;
    editor().value = editor().value.slice(0, at) + letter + editor().value.slice(editor().selectionEnd);
    editor().setSelectionRange(at + 1, at + 1);
    editor().dispatchEvent(new Event("input", { bubbles: true }));
    await tick();
    expect(document.activeElement === editor()).toBe(true);
    expect(editor().selectionStart).toBe(at + 1);
  }
  await newCard.flush(); await tick();
  expect(document.activeElement === editor()).toBe(true);
  expect(editor().value).toBe("See [Image #1] тестbelow");
  expect(title.value).toBe("Retained draft");
  expect(card.description).toBe(editor().value);
});

it("previews and removes files inside the paperclip without closing the task", async () => {
  const shot = { name: "shot.png", mime: "image/png", path: "/fixture/shot.png", bytes: 42, thumbnail: true, reference: "[Image #1]" };
  const doc = { name: "plan.txt", mime: "text/plain", path: "/fixture/plan.txt", bytes: 74, thumbnail: false, reference: "[File #2]" };
  f.open.mockResolvedValueOnce(view(61, { files: [shot, doc] }));
  f.files.mockResolvedValueOnce(view(61, { files: [doc], rev: 2 })).mockResolvedValueOnce(view(61, { rev: 3 }));
  const host = mount(); await tick();
  const chip = host.querySelector<HTMLButtonElement>(".tk-create .cmp-attachments")!;
  expect(chip.textContent).toBe("2");
  chip.click(); await tick();
  const rows = () => [...document.querySelectorAll<HTMLElement>(".att-pop .att-row")];
  expect(rows()).toHaveLength(2);
  rows()[0].dispatchEvent(new MouseEvent("mouseenter"));
  expect(document.querySelector(".att-preview")?.textContent).toContain(shot.name);
  rows()[0].querySelector<HTMLButtonElement>(".att-remove")!.click(); await tick();
  expect(f.files).toHaveBeenLastCalledWith(61, 1, { kind: "remove", index: 0 });
  expect(chip.textContent).toBe("1");
  expect(rows()[0].textContent).toContain(doc.name);
  expect(document.activeElement).toBe(rows()[0]);
  rows()[0].dispatchEvent(new KeyboardEvent("keydown", { key: "Delete", bubbles: true }));
  await tick();
  expect(f.files).toHaveBeenLastCalledWith(61, 2, { kind: "remove", index: 0 });
  expect(chip.textContent).toBe("");
  expect(document.querySelector(".att-pop")).toBeNull();
  expect(host.querySelector(".tk-create")).not.toBeNull();
  expect(f.submit).not.toHaveBeenCalled();
});
