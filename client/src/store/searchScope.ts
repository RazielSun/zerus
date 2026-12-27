import { batch, createSignal } from "solid-js";
import type { Session } from "../ui/sessions/types";
import { clearSearchPreview } from "./searchSelection";

export type Category = "mine" | "reply" | "tool" | "output" | "peer" | "log" | "unknown";
export type SearchFilter = "chat" | "all" | Category;
export interface SearchScope {
  filter: SearchFilter;
  target?: { name: string; run_id: string; conversation_id: string; archive_id: string };
}
export const [searchFilter, setSearchFilter] = createSignal<SearchFilter>("chat");
export const [searchPin, setSearchPin] = createSignal<{
  computer: string; machine: string; title: string; target: NonNullable<SearchScope["target"]>;
}>();
export const searchMetadata = () => !searchPin() && (searchFilter() === "chat" || searchFilter() === "all");

export function pinSearch(row?: Session) {
  setSearchPin(row && {
    computer: row.computer, machine: row.machine, title: row.title,
    target: { name: row.name, run_id: row.runId ?? "", conversation_id: row.conversationId ?? "", archive_id: row.archiveId ?? "" },
  });
}

export function resetSearchScope() {
  batch(() => { pinSearch(); setSearchFilter("chat"); clearSearchPreview(); });
}
