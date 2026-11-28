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
  const member = (id: string, host: string, provider: string, extra = {}) => ({ id, host, provider, label: id, signed_in: true, is_default: false, ...extra });
  const view = { accounts: [
    { provider: "kimi", label: "Kimi", members: [member("native-kimi", "local", "kimi", { is_default: true }), member("native-kimi", "mac", "kimi")] },
    { provider: "claude", label: "Claude Routim", members: [member("claude-routim", "local", "claude", { signed_in: false })] },
    { provider: "claude", label: "Calude main", members: [member("native-claude", "local", "claude", { is_default: true })] },
  ] } as unknown as AccountsView;

  it("lists the agent's accounts on the session's computer, its default first", () => {
    expect(switchAccounts(view, "local", "claude")).toEqual([
      { id: "native-claude", label: "Calude main", signedIn: true, isDefault: true },
      { id: "claude-routim", label: "Claude Routim", signedIn: false, isDefault: false },
    ]);
    expect(switchAccounts(view, "mac", "kimi").map((a) => a.id)).toEqual(["native-kimi"]);
    expect(switchAccounts(view, "local", "codex")).toEqual([]);
  });

  it("starts on another account of the session's own agent", () => {
    const list = switchAccounts(view, "local", "claude");
    expect(initialAccount(list, "claude", "claude", "native-claude")).toBe("claude-routim");
    expect(initialAccount(list, "claude", "claude", "")).toBe("claude-routim");
    expect(initialAccount(list, "claude", "kimi", "native-kimi")).toBe("native-claude");
    expect(initialAccount([], "codex", "claude", "")).toBe("");
  });
});

describe("the new session's name", () => {
  it("keeps the tag, and names an untagged session as the CLI does", () => {
    expect(defaultTag("claude/zerus/review")).toBe("review");
    expect(defaultTag("claude/zerus")).toBe("session");
  });
});
