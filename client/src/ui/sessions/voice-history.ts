import type { ActivityEvent, LocalMessage } from "../../types";
import { ownMessageText } from "./full-own-text";

// Inspection supplies up to 100 recordings separately from the native journal.
// Keep the original creation time and media ID through the composer handoff.
const LIMIT = 100;
const prompts = new Set(["UserPromptSubmit", "UserPromptQueued", "UserMessage", "TurnStarted"]);
type Voice = Record<string, unknown> & {
  id: string; created_at: number; revision: number; conversation_id: string; run_id: string;
};
type Recording = ActivityEvent & { voice: Voice };

function recording(event: ActivityEvent, conversation: string): event is Recording {
  const v = event.voice, id = v?.id;
  if (event.source !== "hgs_voice" || event.type !== "UserMessage" || event.inherited_from
    || !v || typeof id !== "string" || !id || event.message_id !== id || event.request_id !== id
    || v.conversation_id !== conversation || !v.run_id || typeof v.run_id !== "string"
    || typeof v.created_at !== "number" || !Number.isFinite(v.created_at) || v.created_at <= 0
    || !Number.isSafeInteger(v.revision)) return false;
  const audio = v.audio as Record<string, unknown> | undefined;
  const video = v.video as Record<string, unknown> | undefined;
  return audio?.request_id === id && audio.index === 0 && (!video || (video.request_id === id && video.index === 1));
}

// Journal sequence or an exact provider identity is the host's persisted proof.
// An offset or matching transcription on its own cannot identify an echo.
function bindings(v: Voice): string[] {
  const b = v.native_binding as Record<string, unknown> | undefined;
  // The terminal receipt can arrive one inspection before the journal binding.
  if (!b) return ["r" + v.id];
  const keys: string[] = [];
  if (v.direct_audio === true && b.provider_source === "codex_transcript" && typeof b.turn_id === "string" && b.turn_id
    && typeof b.provider_message_id === "string" && b.provider_message_id) keys.push("t" + b.turn_id);
  if (typeof b.journal_seq === "number" && Number.isSafeInteger(b.journal_seq) && b.journal_seq > 0) keys.push("s" + b.journal_seq);
  if (typeof b.provider_source === "string" && b.provider_source
    && typeof b.provider_message_id === "string" && b.provider_message_id) keys.push(JSON.stringify([b.provider_source, b.provider_message_id]));
  return keys;
}

function echoes(events: readonly ActivityEvent[], rows: Recording[]): Set<ActivityEvent> {
  const proofs = new Map<string, Voice | null>();
  for (const { voice } of rows) {
    if (voice.state !== "submitted" || (voice.direct_audio !== true && (typeof voice.transcript !== "string" || !voice.transcript.trim()))) continue;
    for (const key of bindings(voice)) proofs.set(key, proofs.has(key) ? null : voice);
  }
  const matches = new Map<string, ActivityEvent | null>();
  if (proofs.size) for (const e of events) {
    if (!prompts.has(e.type ?? "") || e.inherited_from || e.origin || (e.turn_origin && e.turn_origin !== "user")
      || (e.agent_id && e.agent_id !== "main") || e.attachments?.length || e.attachment_request_id
      || e.delivery_state === "queued" || e.delivery_state === "not_delivered") continue;
    const journal = !e.source || e.source === "journal";
    const key = journal ? "s" + e.seq : JSON.stringify([e.source, e.message_id]);
    const v = proofs.has(key) ? proofs.get(key) :
      journal && e.codex_activity_turn && e.run_id && proofs.has("t" + e.codex_activity_turn) ? proofs.get("t" + e.codex_activity_turn) :
      journal && e.codex_terminal_request_id && e.run_id && e.conversation_id ? proofs.get("r" + e.codex_terminal_request_id) : undefined;
    if (!v || (e.run_id && e.run_id !== v.run_id) || (e.conversation_id && e.conversation_id !== v.conversation_id)
      || (e.codex_terminal_request_id && e.codex_terminal_request_id !== v.id)
      || (e.request_id && e.request_id !== v.id) || ownMessageText(e).trim() !== (v.direct_audio === true ? "[Voice message]" : String(v.transcript).trim())) continue;
    matches.set(v.id, matches.has(v.id) ? null : e);
  }
  return new Set([...matches.values()].filter((e): e is ActivityEvent => !!e));
}

export function mergeVoiceHistory(events: readonly ActivityEvent[], summary: Record<string, unknown> | undefined,
  local: readonly LocalMessage[], recordings = new Map<string, Recording>()): readonly ActivityEvent[] {
  const conversation = summary?.conversation_id ?? "";
  if (typeof conversation !== "string") return events;
  // An empty conversation alone never identifies a display target. Only
  // first-message receipts from this exact Codex launch can appear here.
  const inScope = (v: Voice) => v.conversation_id === conversation && (!!conversation
    || (summary?.agent === "codex" && !!summary.session_id && !!summary.run_id
      && v.first_session_id === summary.session_id && v.run_id === summary.run_id));
  const inspected = Array.isArray(summary?.voice_messages) ? summary.voice_messages.slice(-LIMIT) : [];
  // Local and Watch updates arrive independently. Retain the newest revision
  // only for this display target and never carry a recording across a clear.
  for (const [id, row] of recordings) if (!inScope(row.voice)) recordings.delete(id);
  const admit = (e: ActivityEvent) => {
    if (!recording(e, conversation) || !inScope(e.voice)) return;
    const old = recordings.get(e.voice.id);
    if (!old || e.voice.revision > old.voice.revision
      || (e.voice.revision === old.voice.revision && !old.voice.native_binding && e.voice.native_binding)) {
      recordings.set(e.voice.id, { ...e, at: e.voice.created_at });
    }
  };
  for (const row of local) if (row.source === "hgs_voice" && row.conversation_id === conversation && row.voice) {
    admit({ type: "UserMessage", source: row.source, message_id: row.message_id ?? undefined, request_id: row.message_id,
      voice: row.voice, detail: row.text });
  }
  for (const e of inspected) if (e && typeof e === "object") admit(e);
  if (!recordings.size) return events;
  const rows = [...recordings.values()].sort((a, b) => a.voice.created_at - b.voice.created_at);
  for (const old of rows.splice(0, Math.max(0, rows.length - LIMIT))) recordings.delete(old.voice.id);
  const hidden = echoes(events, rows);
  const result: ActivityEvent[] = [];
  let i = 0;
  for (const e of events) {
    if (hidden.has(e) || (e.source === "hgs_voice" && !e.inherited_from && e.message_id && recordings.has(e.message_id))) continue;
    while (i < rows.length && rows[i].voice.created_at < (e.at ?? 0)) result.push(rows[i++]);
    result.push(e);
  }
  return result.concat(rows.slice(i));
}

export const voiceWindow = () => new Map<string, Recording>();
