// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createComponent } from "solid-js";
import { render } from "solid-js/web";
import type { ActionRow } from "./actions-ui";

const member = (id: string, provider: string, extra = {}) => ({ id, host: "local", provider, label: id, state: "ready", signed_in: true, is_default: false, ...extra });
const view = { loading: false, accounts: [
  { provider: "claude", label: "Claude main", members: [member("native-claude", "claude", { is_default: true })] },
  { provider: "claude", label: "Claude work", members: [member("claude-work", "claude")] },
  { provider: "kimi", label: "Kimi", members: [member("native-kimi", "kimi", { is_default: true })] },
  { provider: "codex", label: "Codex", members: [member("native-codex", "codex", { state: "signed-out", signed_in: false })] },
] };
vi.mock("../../store/accounts", () => ({ accountsPage: () => view, loadAccounts: vi.fn(async () => {}) }));
vi.mock("../../store/actions", () => ({ notify: vi.fn(), perform: vi.fn(async () => {}) }));
vi.mock("../../store/catalog", () => ({
  catalog: { rows: { "claude-row": { accountId: "native-claude" }, "kimi-row": { accountId: "native-kimi" } } },
  agentKind: (agent: string) => agent,
}));
vi.mock("./actions-ui", () => ({ tagProblem: () => "" }));
vi.mock("./SessionCard", () => ({
  AgentTile: (props: { agent: string }) => Object.assign(document.createElement("span"), { className: "agent-tile", title: props.agent }),
}));
vi.mock("../../i18n", () => ({ tr: (text: string, ...args: string[]) => args.reduce((out, arg, i) => out.replace(`%${i + 1}`, arg), text) }));

import SwitchDialog from "./SwitchDialog";
import { perform } from "../../store/actions";

let host: HTMLDivElement, dispose: (() => void) | undefined;
const flush = async () => { for (let i = 0; i < 5; i++) await Promise.resolve(); };
beforeEach(() => { host = document.createElement("div"); document.body.append(host); });
afterEach(() => { dispose?.(); document.body.replaceChildren(); vi.clearAllMocks(); });

function open(row: Partial<ActionRow>) {
  const full = { key: "claude-row", computer: "local", name: "claude/zerus/review", cmd: "claude", ...row } as ActionRow;
  dispose = render(() => createComponent(SwitchDialog, { row: full, close: () => {} }), host);
}
async function choices(id: string) {
  host.querySelector<HTMLButtonElement>(`#${id}`)!.click();
  await flush();
  return [...document.querySelectorAll<HTMLElement>('[role="option"]')];
}

describe("the Switch window", () => {
  it("shows each agent with its mark", async () => {
    open({});
    const agents = await choices("switch-agent");
    expect(agents.map((o) => o.dataset.value)).toEqual(["claude", "codex", "kimi"]);
    expect(agents.map((o) => o.querySelector(".agent-tile")?.getAttribute("title"))).toEqual(["claude", "codex", "kimi"]);
    expect(host.querySelector("#switch-agent .agent-tile")?.getAttribute("title")).toBe("claude");
  });

  it("does not offer the account the session already uses", async () => {
    open({});
    const accounts = await choices("switch-account");
    expect(accounts.map((o) => o.dataset.value)).toEqual(["claude-work"]);
    expect(accounts.map((o) => o.textContent)).toEqual(["Claude work"]);
  });

  it("names the archive choice for the original session and keeps it on", () => {
    open({});
    const box = host.querySelector<HTMLInputElement>('input[type="checkbox"]')!;
    expect(box.closest("label")?.textContent?.trim()).toBe("Archive original session");
    expect(box.checked).toBe(true);
  });

  it("cannot switch to the session's own agent without another account", async () => {
    open({ key: "kimi-row", name: "kimi/zerus/review", cmd: "kimi" });
    await flush();
    expect(host.textContent).toContain("Kimi has no other account on this computer.");
    const submit = host.querySelector<HTMLButtonElement>('button[type="submit"]')!;
    expect(submit.disabled).toBe(true);
    host.querySelector("form")!.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    expect(perform).not.toHaveBeenCalled();
  });

  it("marks an account Zerus knows is signed out and cannot switch to an agent with only those", async () => {
    open({});
    (await choices("switch-agent")).find((o) => o.dataset.value === "codex")!.click();
    await flush();
    expect(host.textContent).toContain("Codex has no signed-in account on this computer.");
    expect(host.querySelector<HTMLButtonElement>('button[type="submit"]')!.disabled).toBe(true);
    const account = host.querySelector<HTMLButtonElement>("#switch-account")!;
    expect([account.textContent, account.disabled]).toEqual(["Codex (signed out)", true]);
  });

  it("switches to another agent's chosen account", async () => {
    open({});
    (await choices("switch-agent")).find((o) => o.dataset.value === "kimi")!.click();
    await flush();
    host.querySelector("form")!.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    expect(perform).toHaveBeenCalledWith(expect.objectContaining({ name: "claude/zerus/review" }),
      { kind: "switch", agent: "kimi", account_id: "native-kimi", tag: "review", archive: true });
  });
});
