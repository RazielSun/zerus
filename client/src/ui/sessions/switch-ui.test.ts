import { describe, expect, it } from "vitest";
import type { AccountsView } from "../../types";
import type { ActionRow } from "./actions-ui";
import { defaultTag, initialAccount, switchAccounts, switchAvailable } from "./switch-ui";

const row = (fields: Partial<ActionRow>) => ({ cmd: "claude", tracked: true, state: "running", conversationId: "c1", ...fields }) as ActionRow;

describe("switch availability", () => {
  it("needs a tracked Claude, Codex or Kimi session with a conversation", () => {
    expect(switchAvailable(row({}), true, false)).toBe(true);
    expect(switchAvailable(row({ state: "paused" }), true, false)).toBe(true);
    expect(switchAvailable(row({ cmd: "dsh" }), true, false)).toBe(false);
    expect(switchAvailable(row({ conversationId: "" }), true, false)).toBe(false);
    expect(switchAvailable(row({ state: "archived" }), true, false)).toBe(false);
    expect(switchAvailable(row({ tracked: false }), true, false)).toBe(false);
    expect(switchAvailable(row({}), false, false)).toBe(false);
    expect(switchAvailable(row({}), true, true)).toBe(false);
  });
});

describe("switch accounts", () => {
  const member = (id: string, host: string, provider: string, extra = {}) => ({ id, host, provider, label: id, state: "ready", signed_in: true, is_default: false, ...extra });
  const view = { accounts: [
    { provider: "kimi", label: "Kimi", members: [member("native-kimi", "local", "kimi", { is_default: true }), member("native-kimi", "mac", "kimi")] },
    { provider: "claude", label: "Claude Routim", members: [member("claude-routim", "local", "claude", { state: "signed-out", signed_in: false })] },
    // One account signed in twice on this computer: the same subscription.
    { provider: "claude", label: "Calude main", members: [member("native-claude", "local", "claude", { is_default: true }), member("claude-copy", "local", "claude")] },
    { provider: "claude", label: "Claude work", members: [member("claude-work", "local", "claude", { state: "checking", signed_in: false })] },
  ] } as unknown as AccountsView;
  const ids = (list: { id: string }[]) => list.map((a) => a.id);

  it("lists another agent's accounts on the session's computer, its default first", () => {
    expect(switchAccounts(view, "local", "claude", { agent: "kimi", account: "native-kimi" })).toEqual([
      { id: "native-claude", label: "Calude main", signedOut: false, isDefault: true },
      { id: "claude-copy", label: "Calude main", signedOut: false, isDefault: false },
      { id: "claude-routim", label: "Claude Routim", signedOut: true, isDefault: false },
      { id: "claude-work", label: "Claude work", signedOut: false, isDefault: false },
    ]);
    expect(ids(switchAccounts(view, "mac", "kimi", { agent: "claude", account: "native-claude" }))).toEqual(["native-kimi"]);
    expect(switchAccounts(view, "local", "codex", { agent: "claude", account: "native-claude" })).toEqual([]);
  });

  it("never offers the account the session already uses", () => {
    expect(ids(switchAccounts(view, "local", "claude", { agent: "claude", account: "native-claude" }))).toEqual(["claude-routim", "claude-work"]);
    // A session without a recorded account uses the agent's own login.
    expect(ids(switchAccounts(view, "local", "claude", { agent: "claude", account: "" }))).toEqual(["claude-routim", "claude-work"]);
    expect(ids(switchAccounts(view, "local", "claude", { agent: "claude", account: "claude-work" }))).toEqual(["native-claude", "claude-copy", "claude-routim"]);
    expect(switchAccounts(view, "local", "kimi", { agent: "kimi", account: "native-kimi" })).toEqual([]);
  });

  it("starts on the first account that is not signed out", () => {
    const list = switchAccounts(view, "local", "claude", { agent: "claude", account: "native-claude" });
    expect(initialAccount(list)).toBe("claude-work");
    expect(initialAccount([])).toBe("");
  });
});

describe("the new session's name", () => {
  it("keeps the tag, and names an untagged session as the CLI does", () => {
    expect(defaultTag("claude/zerus/review")).toBe("review");
    expect(defaultTag("claude/zerus")).toBe("session");
  });
});
