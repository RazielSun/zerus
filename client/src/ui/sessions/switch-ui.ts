// Switch (`hgs switch`): which sessions can switch and the account choices of
// its window. Pure; no store reads.
import type { Account } from "../../types";
import type { ActionRow } from "./actions-ui";

export const SWITCH_AGENTS = ["claude", "codex", "kimi"] as const;

const LABELS: Record<string, string> = { claude: "Claude", codex: "Codex", kimi: "Kimi" };
export const agentLabel = (agent: string | undefined): string => LABELS[agent ?? ""] ?? agent ?? "";

/** A tracked Claude, Codex or Kimi session with a conversation, on a reachable computer. */
export function switchAvailable(row: Pick<ActionRow, "cmd" | "tracked" | "state" | "conversationId">, online: boolean, busy: boolean): boolean {
  return online && !busy && row.tracked !== false && row.state !== "archived" && !!row.conversationId
    && (SWITCH_AGENTS as readonly string[]).includes(row.cmd ?? "");
}

export interface SwitchAccount { id: string; label: string; signedOut: boolean; isDefault: boolean; current: boolean }

/** Every account of `agent` among one computer's launch accounts (New
 * session's groups), each profile its own choice, its default first. The
 * account the session already uses is marked current. Only an account Zerus
 * read as signed out is marked signed out; one still being read is not. */
export function switchAccounts(groups: readonly Account[], agent: string, current: { agent: string; account: string }): SwitchAccount[] {
  const own = current.account || `native-${current.agent}`;
  const found = new Map<string, SwitchAccount>();
  for (const group of groups) for (const member of group.members) {
    if (member.provider !== agent || found.has(member.id)) continue;
    found.set(member.id, { id: member.id, label: member.label || group.label || member.id, signedOut: member.state === "signed-out",
      isDefault: member.is_default, current: agent === current.agent && member.id === own });
  }
  return [...found.values()].sort((a, b) => Number(b.isDefault) - Number(a.isDefault) || a.label.localeCompare(b.label));
}

/** The account the window starts on: another signed-in account, else the
 * session's own, else the first listed; "" when none is listed. */
export function initialAccount(list: readonly SwitchAccount[]): string {
  return (list.find((a) => !a.current && !a.signedOut) ?? list.find((a) => !a.signedOut) ?? list[0])?.id ?? "";
}

/** The new session's default tag: the current one, or `session` for an
 * untagged name, as `hgs switch` chooses. */
export function defaultTag(name: string): string {
  return name.split("/").slice(2).join("/") || "session";
}
