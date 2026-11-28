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

export interface SwitchAccount { id: string; label: string; signedIn: boolean; isDefault: boolean }

/** The accounts of `agent` on the session's computer, its default first. */
export function switchAccounts(view: AccountsView, computer: string, agent: string): SwitchAccount[] {
  const found = new Map<string, SwitchAccount>();
  for (const account of view.accounts) {
    if (account.provider !== agent) continue;
    for (const member of account.members) {
      if (member.provider !== agent || member.host !== computer || found.has(member.id)) continue;
      found.set(member.id, { id: member.id, label: account.label || member.label || member.id, signedIn: member.signed_in, isDefault: member.is_default });
    }
  }
  return [...found.values()].sort((a, b) => Number(b.isDefault) - Number(a.isDefault) || a.label.localeCompare(b.label));
}

/** The account the window starts on: the target agent's default, or for the
 * session's own agent its first other account. */
export function initialAccount(list: readonly SwitchAccount[], agent: string, currentAgent: string, currentAccount: string): string {
  if (agent !== currentAgent) return list[0]?.id ?? "";
  const current = currentAccount || `native-${currentAgent}`;
  return list.find((a) => a.id !== current)?.id ?? list[0]?.id ?? "";
}

/** The new session's default tag: the current one, or `session` for an
 * untagged name, as `hgs switch` chooses. */
export function defaultTag(name: string): string {
  return name.split("/").slice(2).join("/") || "session";
}
