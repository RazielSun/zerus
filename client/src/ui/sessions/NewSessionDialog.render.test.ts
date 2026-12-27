// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createComponent } from "solid-js";
import { render } from "solid-js/web";
import type { NewSessionState } from "../../store/newSession";
import type { AccountRow } from "./newsession-ui";

// Real dialog/TextInput; edits publish a model echo and an asynchronous form
// answer, without a native bridge or any session creation.
const fixture = vi.hoisted(() => ({
  read: () => undefined as NewSessionState | undefined,
  write: (_state: NewSessionState | undefined) => {},
  refresh: () => {},
}));
vi.mock("../../store/newSession", async () => {
  const { createSignal } = await import("solid-js");
  const [state, setState] = createSignal<NewSessionState>();
  fixture.read = state;
  fixture.write = (value) => { setState(value); };
  fixture.refresh = () => setState((s) => s && ({ ...s, form: s.form && { ...s.form } }));
  const update = (patch: Partial<NewSessionState>) => {
    setState((s) => s && ({ ...s, ...patch }));
    queueMicrotask(fixture.refresh);
  };
  return {
    newSession: state, closeNewSession: () => setState(undefined), startNewSession: vi.fn(),
    newSessionActions: {
      chooseProject: vi.fn((project: number) => update({ project })),
      showHiddenAgents: vi.fn(() => update({ hiddenAgents: false })),
      chooseAccount: vi.fn((account: number) => update({ account })),
      setLaunchOptions: (launchOptions: NewSessionState["launchOptions"]) => update({ launchOptions }),
      setOpenTerminal: (openTerminal: boolean) => update({ openTerminal }),
      setName: (name: string) => update({ name }), setUrl: (url: string) => update({ url }),
      setDestination: (destination: string) => update({ destination }),
      setNewProjectName: (newProjectName: string) => update({ newProjectName }),
      setSource: (repository: boolean) => {
        const s = state();
        if (!s || s.repository === repository) return;
        update({ repository, newProjectVisible: repository, newProjectRow: repository,
          focusUrl: s.focusUrl + Number(repository) });
      },
    },
  };
});
import { newSessionActions, startNewSession } from "../../store/newSession";
import { NewSessionDialog } from "./NewSessionDialog";

let dispose: (() => void) | undefined;
const settle = async () => { for (let i = 0; i < 4; i++) await Promise.resolve(); };
const input = (id: string) => document.getElementById(id) as HTMLInputElement;
function state(): NewSessionState {
  return {
    projects: [{ id: "fixture", name: "Fixture", color: null, palette: 0, newProject: false }], project: 0,
    newProjectVisible: false, newProjectRow: false, newProjectName: "Fixture clone",
    computers: [{ target: "", label: "Fixture PC", online: true }], computer: 0, host: "", style: "posix", noMachine: false,
    repository: false, url: "https://example.invalid/team/project.git", destination: "/fixture/clone", repositoryParent: "/fixture", focusUrl: 0,
    folders: [{ key: "fixture", path: "/fixture/project", name: "Project", tooltip: "/fixture/project" }], folder: 0, folderPath: "/fixture/project", autoPreferred: true,
    worktrees: { catalog: {}, chooseVisible: false, createVisible: false }, accounts: [], account: -1, accountStatus: "", refreshEnabled: true,
    launchOptions: {model:"", effort:"", speed:""}, optionsError:"",
    agent: "codex", accountId: "", name: "fixture-session", branch: "fixture", openTerminal: false,
    form: { fields_enabled: true, cancel_enabled: true, start_enabled: false, start_text: { source: "Start session" }, automatic: true,
      auto_enabled: true, none_enabled: true, worktree_options_enabled: false, browse_enabled: true, open_terminal_enabled: true,
      open_terminal_tooltip: { source: "" }, notice: null, name_problem: null, preview: null, outside_project: false,
      worktree_target: "", worktree_tooltip: null, choose_existing_enabled: false, create_manually_enabled: false, clone_launch_due: false },
    error: "", starting: false, submitted: false, models: [], model: "", modelVisible: false, modelEnabled: false, modelButton: "", pickerOpen: false,
    picker: { groups: [], notice: "", all: { checked: false, enabled: false, tooltip: "" }, selected: undefined, query: "", favoritesAvailable: false },
    effortVisible: false, effort: "", efforts: [], service: { visible: false, reason: "", offer: false, text: "", enabled: false, tooltip: "" },
  };
}
beforeEach(async () => {
  vi.mocked(newSessionActions.chooseProject).mockClear();
  vi.mocked(newSessionActions.chooseAccount).mockClear();
  vi.mocked(startNewSession).mockClear();
  fixture.write(state());
  vi.spyOn(HTMLDialogElement.prototype, "showModal").mockImplementation(function (this: HTMLDialogElement) { this.open = true; });
  vi.spyOn(HTMLDialogElement.prototype, "close").mockImplementation(function (this: HTMLDialogElement) { this.open = false; });
  const host = document.createElement("div"); document.body.append(host);
  dispose = render(() => createComponent(NewSessionDialog, {}), host);
  await settle();
});

describe("New session account picker", () => {
  const account: AccountRow = {
    key: "codex\nwork", id: "work", provider: "codex", host: "", shell: false,
    profile: undefined, members: [], usage: undefined, name: "work@example.invalid", summary: "limits n/a",
    tone: undefined, tooltip: "work@example.invalid", accessible: "Codex work@example.invalid",
  };
  const shell: AccountRow = {
    ...account, key: "sh\n", id: "", provider: "sh", shell: true, name: "Run shell",
    summary: "Interactive terminal session", tooltip: "", accessible: "Run shell",
  };

  it("shows inherited speed and allows an explicit switch and flag removal", async () => {
    fixture.write({...fixture.read()!, launchCatalog:{
      models:[{id:"fixture",label:"Fixture",effort_options:["high"],speed_options:["standard","fast","ultrafast"]}],
      defaults:{model:"fixture",effort:"high",speed:"fast",native_arguments:["--search"]},
      provider_defaults:{model:"",effort:""},effort_supported:true,native_argument_options:["--search"]
    }});
    await settle();
    expect(input("ns-advanced").textContent).toContain("Fast");
    expect(input("ns-speed")).toBeNull();
    input("ns-advanced").click(); await settle();
    const speed = document.querySelector<HTMLElement>("#ns-speed")!;
    expect(speed.textContent).toContain("Fast");
    expect(speed.dataset.speed).toBe("fast");
    speed.dispatchEvent(new KeyboardEvent("keydown",{key:"ArrowDown",bubbles:true}));
    await settle();
    expect(input("ns-advanced").querySelector("[data-speed=ultrafast]")?.textContent).toContain("Ultrafast");
    expect(input("ns-speed").dataset.speed).toBe("ultrafast");
    input("ns-speed").dispatchEvent(new KeyboardEvent("keydown",{key:"ArrowUp",bubbles:true}));
    await settle();
    speed.dispatchEvent(new KeyboardEvent("keydown",{key:"ArrowUp",bubbles:true}));
    await settle();
    expect(fixture.read()?.launchOptions).toMatchObject({model:"fixture",effort:"high",speed:"standard"});
    const flag = document.querySelector<HTMLInputElement>(".agent-options input")!;
    expect(flag.checked).toBe(true);
    flag.click();
    await settle();
    expect(fixture.read()?.launchOptions.native_arguments).toEqual([]);
    document.querySelector<HTMLInputElement>(".ns-terminal input")!.click();
    input("ns-speed").dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    await settle();
    expect(input("ns-advanced").textContent).toContain("Standard +2");
    expect(input("ns-advanced").querySelector("[data-speed]")).toBeNull();
    expect(input("ns-speed")).toBeNull();
    expect(document.activeElement).toBe(input("ns-advanced"));
    input("ns-advanced").click(); await settle();
    document.querySelector<HTMLButtonElement>(".ns-reset")!.click(); await settle();
    expect(fixture.read()?.launchOptions).toMatchObject({model:"fixture",effort:"high",speed:"fast",native_arguments:undefined});
    expect(fixture.read()?.openTerminal).toBe(false);
    expect(document.querySelector<HTMLInputElement>(".agent-options input")!.checked).toBe(true);
  });

  const row = (provider: string, id: string): AccountRow => ({
    ...account, key: provider + "\n" + id, provider, id, name: id, accessible: id,
  });
  const text = (id: string, value: string) => {
    input(id).value = value;
    input(id).dispatchEvent(new Event("input", { bubbles: true }));
  };
  const buttons = (selector: string) => Array.from(document.querySelectorAll<HTMLButtonElement>(selector));

  it("reserves the model row through pending, empty, failed and filtered account choices", async () => {
    const accounts = [account, row("codex", "Other"), row("claude", "Review"), shell];
    const base = { ...state(), accounts, account: 0 };
    fixture.write({ ...base, launchCatalog: {
      models: [{ id: "original", label: "Original", effort_options: ["high"] }],
      defaults: { model: "original", effort: "high" }, provider_defaults: { model: "", effort: "" }, effort_supported: true,
    } });
    await settle();
    const slot = () => document.querySelector(".ns-model-slot.has-models");
    const reserved = slot();
    expect(reserved?.contains(input("ns-codex-model"))).toBe(true);
    const name = input("ns-name");
    fixture.write({ ...base, account: 1, optionsLoading: true });
    await settle();
    expect(input("ns-codex-model")).toBeNull();
    expect(input("ns-codex-effort")).toBeNull();
    expect(reserved?.textContent).toContain("Loading");
    expect(reserved?.querySelector("button")).toBeNull();
    fixture.write({ ...base, account: 1, optionsError: "Unavailable" });
    expect(reserved?.textContent).toBe("Unavailable");
    fixture.write({ ...base, account: 2, agent: "claude" });
    text("ns-find", "Review");
    await settle();
    expect(slot()).toBe(reserved);
    expect(reserved?.textContent).toBe("");
    expect(input("ns-name")).toBe(name);
    fixture.write({ ...base, accounts: [shell], agent: "sh" });
    expect(slot()).toBeNull();
  });

  it("filters only the visible catalog and resolves clicks and keyboard choices against the original rows", async () => {
    const accounts = [account, row("claude", "Review"), row("codex", "Other"), row("claude", "Review lab"), shell];
    fixture.write({ ...state(), accounts, account: 0, form: { ...state().form!, start_enabled: true } });
    await settle();
    expect(buttons(".ns-quick button").map(b => b.textContent)).toEqual(["All","Codex","Claude"]);
    buttons(".ns-quick button")[2].click(); await settle();
    expect(newSessionActions.chooseAccount).not.toHaveBeenCalled();
    expect(buttons(".ns-start")[0].disabled).toBe(true);
    document.querySelector("form")!.dispatchEvent(new Event("submit", { bubbles:true, cancelable:true }));
    expect(startNewSession).not.toHaveBeenCalled();
    text("ns-find", "LAB review"); await settle();
    expect(document.querySelectorAll(".ns-accounts li")).toHaveLength(1);
    input("ns-account-0").click(); await settle();
    expect(newSessionActions.chooseAccount).toHaveBeenLastCalledWith(3);
    expect(buttons(".ns-start")[0].disabled).toBe(false);
    text("ns-find", "missing"); await settle();
    input("ns-find").dispatchEvent(new KeyboardEvent("keydown",{key:"Enter",bubbles:true}));
    expect(startNewSession).not.toHaveBeenCalled();
    expect(newSessionActions.chooseAccount).toHaveBeenCalledTimes(1);
    buttons(".ns-current")[0].click(); await settle();
    expect(input("ns-account-3").getAttribute("aria-selected")).toBe("true");
    expect(input("ns-account-4").textContent).toContain("Run shell");
    text("ns-find", "other"); await settle();
    input("ns-find").dispatchEvent(new KeyboardEvent("keydown",{key:"Enter",bubbles:true}));
    expect(newSessionActions.chooseAccount).toHaveBeenLastCalledWith(2);
    expect(startNewSession).not.toHaveBeenCalled();
    // A choice made from a DOM event must not keep reading the closed form.
    fixture.write(undefined);
    await settle();
    expect(document.querySelector(".ns-form")).toBeNull();
  });

  it("keeps three stable shortcuts, pins an extension, and clears unavailable filters on computer change", async () => {
    const accounts = [account, row("claude","Review"), row("opencode","Build"),
      ...Array.from({length:80}, (_,i) => row("fixture-" + i, "Desk " + i)), shell];
    fixture.write({ ...state(), accounts, account:0 });
    await settle();
    const quick = () => buttons(".ns-quick button").map(b => b.textContent);
    expect(quick()).toEqual(["All","Codex","Claude","OpenCode","+80"]);
    buttons(".ns-more-agents")[0].click(); await settle();
    expect(document.activeElement).toBe(input("ns-agent-search"));
    text("ns-agent-search","fixture-79"); await settle();
    expect(buttons(".ns-agent-choice")).toHaveLength(1);
    buttons(".ns-pin")[0].click(); await settle();
    expect(quick()[1]).toBe("fixture-79");
    text("ns-agent-search","fixture-78"); await settle();
    input("ns-agent-search").dispatchEvent(new KeyboardEvent("keydown",{key:"Enter",bubbles:true}));
    await settle();
    expect(quick().slice(1,4)).toEqual(["fixture-79","Codex","Claude"]);
    expect(buttons(".ns-more-agents")[0].getAttribute("aria-pressed")).toBe("true");
    expect(input("ns-account-0").textContent).toContain("Desk 78");
    const item = input("ns-account-0");
    fixture.write({ ...fixture.read()!, accounts: accounts.map(a => ({ ...a, summary: "updated" })) }); await settle();
    expect(input("ns-account-0")).toBe(item);
    expect(item.textContent).toContain("updated");
    expect(newSessionActions.chooseAccount).not.toHaveBeenCalled();
    fixture.write({ ...fixture.read()!, host:"mac", accounts:[account,shell] }); await settle();
    expect(quick()).toEqual([]);
    expect(input("ns-account-0").textContent).toContain("work@example.invalid");
    expect(input("ns-account-1").textContent).toContain("Run shell");
  });

  it("reveals hidden agents only on request", async () => {
    fixture.write({ ...fixture.read()!, hiddenAgents: true });
    await settle();
    const button = () => document.querySelector<HTMLButtonElement>('[title="Show hidden agents in this dialog only"]');
    expect(button()?.textContent).toContain("Show hidden agents");
    button()!.click();
    await settle();
    expect(newSessionActions.showHiddenAgents).toHaveBeenCalledOnce();
    expect(button()).toBeNull();
  });

  it("keeps the existing choice, arrows, launch and in-place refresh", async () => {
    const state = fixture.read()!;
    fixture.write({ ...state, accounts: [account, shell], account: 0, form: { ...state.form!, start_enabled: true } });
    await settle();
    const list = document.querySelector<HTMLElement>('[role="listbox"][aria-label="Account and agent"]')!;
    const first = list.querySelector("#ns-account-0")!;
    const shellOption = list.querySelector<HTMLElement>("#ns-account-1")!;
    expect(first.getAttribute("aria-selected")).toBe("true");
    expect(shellOption.textContent).toContain("Run shell");
    list.focus();
    expect(newSessionActions.chooseAccount).not.toHaveBeenCalled();

    fixture.write({ ...fixture.read()!, accounts: [{ ...account, summary: "$6.20" }, shell] });
    await settle();
    expect(list.querySelector("#ns-account-0")).toBe(first);
    expect(first.textContent).toContain("$6.20");

    list.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }));
    await settle();
    expect(newSessionActions.chooseAccount).toHaveBeenLastCalledWith(1);
    expect(shellOption.getAttribute("aria-selected")).toBe("true");
    list.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    expect(startNewSession).toHaveBeenCalledOnce();
    (first as HTMLElement).click();
    expect(newSessionActions.chooseAccount).toHaveBeenLastCalledWith(0);
  });
});

describe("explicit Destination choices", () => {
  const button = () => document.querySelector<HTMLButtonElement>('[aria-controls="ns-project-list"]')!;
  const options = () => document.querySelectorAll<HTMLElement>("#ns-project-list [role=option]");
  const destinations = async () => {
    const s = fixture.read()!;
    fixture.write({ ...s, projects: [
      { id: "ungrouped", name: "General", color: null, palette: 0, newProject: false },
      { id: "zerus", name: "Zerus", color: null, palette: 1, newProject: false },
    ], project: 0 });
    await settle();
  };

  it.each(["pointer", "open keyboard", "closed keyboard"])("records reselecting renamed Inbox by %s", async (method) => {
    await destinations();
    if (method === "closed keyboard") {
      button().dispatchEvent(new KeyboardEvent("keydown", { key: "Home", bubbles: true }));
    } else {
      button().click(); await settle();
      expect(options()[0].textContent).toContain("General");
      expect(options()[0].getAttribute("aria-selected")).toBe("true");
      if (method === "pointer") options()[0].click();
      else button().dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    }
    await settle();
    expect(newSessionActions.chooseProject).toHaveBeenCalledExactlyOnceWith(0);
    expect(fixture.read()!.project).toBe(0);
    expect(button().getAttribute("aria-expanded")).toBe("false");
  });

  it("records choosing another project", async () => {
    await destinations();
    button().click(); await settle();
    options()[1].click(); await settle();
    expect(newSessionActions.chooseProject).toHaveBeenCalledExactlyOnceWith(1);
    expect(fixture.read()!.project).toBe(1);
  });

  it("keeps the default untouched when the list is only opened and dismissed", async () => {
    await destinations();
    button().click(); await settle();
    fixture.refresh(); await settle();
    button().click(); await settle();
    expect(newSessionActions.chooseProject).not.toHaveBeenCalled();
    expect(fixture.read()!.project).toBe(0);
  });
});
afterEach(() => { dispose?.(); dispose = undefined; fixture.write(undefined); document.body.replaceChildren(); vi.restoreAllMocks(); });

async function type(id: string, key: "name" | "url" | "destination" | "newProjectName") {
  const field = input(id), before = field.value;
  field.focus();
  for (const char of "abc") {
    field.value += char;
    field.setSelectionRange(field.value.length, field.value.length);
    field.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: char }));
    await settle();
    expect(document.activeElement, id).toBe(field);
    expect(input(id), "typing keeps the original editor").toBe(field);
    expect(field.disabled).toBe(false);
    fixture.refresh(); await settle();
    expect(document.activeElement, `${id} after form refresh`).toBe(field);
  }
  expect(field.value).toBe(before + "abc");
  expect(fixture.read()![key]).toBe(before + "abc");
}

describe("New session text focus", () => {
  it.each([
    ["ns-name", "name"], ["ns-url", "url"], ["ns-destination", "destination"], ["ns-new-project", "newProjectName"],
  ] as const)("keeps typing in %s through repository-form answers", async (id, key) => {
    newSessionActions.setSource(true); await settle();
    expect(document.activeElement).toBe(input("ns-url"));
    expect(fixture.read()!.focusUrl).toBe(1);
    await type(id, key);
    expect(fixture.read()!.focusUrl).toBe(1);
  });

  it("keeps folder-source name focus and focuses URL once for each explicit repository transition", async () => {
    await type("ns-name", "name");
    newSessionActions.setSource(true); await settle();
    expect(document.activeElement).toBe(input("ns-url"));
    input("ns-name").focus();
    newSessionActions.setSource(true); fixture.refresh(); await settle();
    expect(document.activeElement).toBe(input("ns-name"));
    newSessionActions.setSource(false); await settle();
    await type("ns-name", "name");
    newSessionActions.setSource(true); await settle();
    expect(fixture.read()!.focusUrl).toBe(2);
    expect(document.activeElement).toBe(input("ns-url"));
  });

  it("keeps the core's field lock enforced", async () => {
    newSessionActions.setSource(true); await settle();
    const s = fixture.read()!;
    fixture.write({ ...s, form: { ...s.form!, fields_enabled: false } }); await settle();
    for (const id of ["ns-name", "ns-url", "ns-destination", "ns-new-project"]) expect(input(id).disabled).toBe(true);
  });
});
