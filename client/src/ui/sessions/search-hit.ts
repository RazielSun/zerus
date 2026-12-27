import { tr } from "../../i18n";
import type { SearchHit } from "../../store/content-search-model";
import { buildTranscript } from "./transcript";
import type { TranscriptItem } from "./types";

/**
 * A shown search hit's message as Activity renders it (ActivityView.cpp:664,
 * 1090; zerus-5wmh.13.17.5): the hit's own event through the transcript, so
 * a reply is Markdown with links and Copy as Markdown. An excerpt of a
 * longer message is marked, and offers no copy of the whole reply.
 */
export function searchHitItems(hit: SearchHit): TranscriptItem[] {
  // Use only the read-only preview fields. Do not copy hook tool arguments,
  // links to artifacts or native action handles into the preview.
  const event = hit.category === "tool" || hit.category === "output"
    ? { type: hit.category === "tool" ? "PreToolUse" : "PostToolUse", tool: hit.category === "tool" ? tr("Tool call") : tr("Tool output"),
        at: hit.at, detail: hit.event.detail, message_id: hit.message_id }
    : hit.event;
  return buildTranscript([event]).map((item) => (hit.content_truncated && item.kind !== "media" ? { ...item, excerpt: true } : item));
}

/** Returning from search stays available even if the live list is following. */
export function jumpButton(state: { following: boolean; unseen: number; searchShown: boolean }): { enabled: boolean; caption: string } {
  if (state.searchShown) return { enabled: true, caption: tr("Back to latest activity") };
  return {
    enabled: !state.following,
    caption: state.unseen > 0 ? tr("Jump to latest activity (%1 new)", state.unseen) : tr("Jump to latest activity"),
  };
}

/** Only show public neighbours of a unique exact hit in the loaded Activity
 * window. Neither timestamp proximity nor matching text identifies a turn. */
export function searchContext(events: readonly SearchHit["event"][], hit: SearchHit) {
  if (!hit.message_id || hit.content_truncated) return;
  let index = -1;
  for (let i = 0; i < events.length; ++i) {
    const event = events[i];
    if (event.message_id !== hit.message_id) continue;
    if (index >= 0 || event.agent_id || event.detail !== hit.event.detail) return;
    index = i;
  }
  if (index < 0) return;
  function neighbour(step: number) {
    for (let i = index + step; i >= 0 && i < events.length && Math.abs(i - index) <= 64; i += step) {
      const row = events[i];
      if (!row.detail || row.agent_id || row.origin || row.display || (row.turn_origin && row.turn_origin !== "user")) continue;
      const mine = row.type === "UserPromptSubmit" || row.type === "UserPromptQueued" || row.type === "TurnStarted";
      if (!mine && row.type !== "AgentMessage" && row.type !== "Stop") continue;
      if (row.message_id === hit.message_id || row.detail === hit.event.detail ||
          /^\s*<(?:zerus-message|teammate-message|task-notification|agent-message)/.test(row.detail)) continue;
      return { mine, text: row.detail.length <= 640 ? row.detail : row.detail.slice(0, 640) + "…" };
    }
  }
  const before = neighbour(-1), after = neighbour(1);
  return before || after ? { before, after } : undefined;
}
