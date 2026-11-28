// Switch (`hgs switch`): which sessions can switch and the account choices of
// its window. Pure; no store reads.
import type { AccountsView } from "../../types";
import type { ActionRow } from "./actions-ui";

export const SWITCH_AGENTS = ["claude", "codex", "kimi"] as const;

const LABELS: Record<string, string> = { claude: "Claude", codex: "Codex", kimi: "Kimi" };
export const agentLabel = (agent: string | undefined): string => LABELS[agent ?? ""] ?? agent ?? "";

/** A tracked Claude, Codex or Kimi session with a conversation, on a reachable computer. */
export function switchAvailable(row: Pick<ActionRow, "cmd" | "tracked" | "state" | "conversationId">, online: boolean, busy: boolean): boolean {
  return online && !busy && row.tracked !== false && row.state !== "archived" && !!row.conversationId
    && (SWITCH_AGENTS as readonly string[]).includes(row.cmd ?? "");
}

export interface SwitchAccount { id: string; label: string; signedOut: boolean; isDefault: boolean }

/** The accounts of `agent` on the session's computer, its default first. For
 * the session's own agent, the account it uses is left out, with any other
 * profile Zerus groups as that same account. Only an account Zerus knows is
 * signed out is marked; a status still being read is not. */
export function switchAccounts(view: AccountsView, computer: string, agent: string, current: { agent: string; account: string }): SwitchAccount[] {
  const own = current.account || `native-${current.agent}`;
  const found = new Map<string, SwitchAccount>();
  for (const account of view.accounts) {
    if (account.provider !== agent) continue;
    const members = account.members.filter((m) => m.provider === agent && m.host === computer);
    if (agent === current.agent && members.some((m) => m.id === own)) continue;
    for (const member of members) {
      if (found.has(member.id)) continue;
      found.set(member.id, { id: member.id, label: account.label || member.label || member.id, signedOut: member.state === "signed-out", isDefault: member.is_default });
    }
  }
  return [...found.values()].sort((a, b) => Number(b.isDefault) - Number(a.isDefault) || a.label.localeCompare(b.label));
}

/** The account the window starts on: the first that is not signed out, or ""
 * for the agent's default when none is listed. */
export function initialAccount(list: readonly SwitchAccount[]): string {
  return list.find((a) => !a.signedOut)?.id ?? "";
}

/** The new session's default tag: the current one, or `session` for an
 * untagged name, as `hgs switch` chooses. */
export function defaultTag(name: string): string {
  return name.split("/").slice(2).join("/") || "session";
}
