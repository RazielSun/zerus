import { createContext, createMemo, createSignal } from "solid-js";
import type { SessionVoice } from "../../store/voice";
import type { MediaMessage, TranscriptItem } from "./types";
import { mediaMessage } from "./transcript";
import { messageTimeOf } from "../lib/dates";

/** Scoped to one live Activity and its mounted composer. Only the native
 * composer's own preview is allowed to expose actions or local bytes. */
export function createVoiceFeed(scope: () => {handle: number; key: string; run: string; conversation: string; offline: boolean} | undefined) {
  const [driver, setDriver] = createSignal<SessionVoice>();
  const preview = createMemo(() => {
    const current = driver()?.shown();
    return current?.id && current.preview && !current.video_preview ? current : undefined;
  });
  const draft = createMemo<MediaMessage | undefined>((previous) => {
    const v = preview(), receipt = driver()?.receipt();
    if (receipt && typeof receipt.id === "string" && typeof receipt.created_at === "number") {
      const current = scope();
      if (current && current.conversation === receipt.conversation_id && current.run === receipt.run_id) {
        const media = mediaMessage({ voice:receipt, at:receipt.created_at, message_id:receipt.id }, "v" + receipt.id);
        return { ...media, draftKey:current.key, draftId:receipt.id };
      }
    }
    if (!v) return;
    if (previous?.draftId === v.id && previous.draftKey === v.key) return previous;
    const created = new Date();
    return { kind:"media", id:"v" + v.id, draftId:v.id, draftKey:v.key, media:"voice",
      state:"uploading", at:messageTimeOf(created), createdAt:created.getTime()/1000,
      durationMs:v.duration_ms ?? 0, waveform:v.waveform ?? [] };
  });
  return {
    attach(voice: SessionVoice) {
      setDriver(voice);
      return () => setDriver(current => current === voice ? undefined : current);
    },
    draft, scope,
    session() {
      const current = driver();
      return current?.shown()?.key === scope()?.key ? current : undefined;
    },
    driverFor(item: MediaMessage) {
      const current = preview();
      if (!current) return;
      if (!item.delivery && item.draftId === current.id && item.draftKey === current.key) return driver();
      // A receipt can exist while clearing the local copy failed. Keep the
      // original driver's Check action so it can finish that cleanup.
      if (current.state === "uncertain" && item.delivery?.id === current.id && current.key === scope()?.key
        && item.delivery.conversation === scope()?.conversation && !item.inherited) return driver();
    },
  };
}

export const VoiceFeed = createContext<ReturnType<typeof createVoiceFeed>>();

/** Keep one row anchored where the recording ended as more activity arrives.
 * The native receipt takes over the same key even before the draft is cleared. */
export function voiceInsertion() {
  let anchor: { id: string; key: string; last?: string; adopted?: boolean } | undefined;
  return (items: TranscriptItem[], key?: string, draft?: MediaMessage): TranscriptItem[] => {
    if (!draft || !key || key !== draft.draftKey) { anchor = undefined; return items; }
    if (anchor?.id !== draft.id || anchor.key !== key) anchor = { id:draft.id, key, last:items.at(-1)?.id };
    if (anchor.adopted) return items;
    if (items.some(row => row.id === draft.id || (row.kind === "media" && !row.inherited && row.file?.request_id === draft.draftId))) {
      anchor.adopted = true;
      return items;
    }
    const position = anchor.last ? items.findIndex(row => row.id === anchor!.last) : -1;
    const result = items.slice();
    result.splice(anchor.last && position < 0 ? items.length : position + 1, 0, draft);
    return result;
  };
}
