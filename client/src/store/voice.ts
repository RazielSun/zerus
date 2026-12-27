import { createSignal } from "solid-js";
import * as bridge from "../bridge";
import { setSetting } from "./settings";
import { toast } from "./notices";
import { pauseMessagePlayback } from "./mediaPlayback";
import { tr } from "../i18n";

export function voiceNotice(detail: string) {
  switch (detail) {
    case "Choose a transcription provider for a combined message.": return tr("Choose a transcription provider for a combined message.");
    case "Could not transcribe the recording. The whole draft is still here.": return tr("Could not transcribe the recording. The whole draft is still here.");
    case "Transcription is unconfirmed. Check the recording again before sending.": return tr("Transcription is unconfirmed. Check the recording again before sending.");
    case "The draft or session changed. Review the message and send again.": return tr("The draft or session changed. Review the message and send again.");
    case "Other recordings are still sending. Try again when they finish.": return tr("Other recordings are still sending. Try again when they finish.");
    case "The conversation changed or cannot receive input. The recording is kept without sending.": return tr("The conversation changed or cannot receive input. The recording is kept without sending.");
    case "Could not save this recording. Keep Zerus open and try Send again.": return tr("Could not save this recording. Keep Zerus open and try Send again.");
    case "Could not save the voice request. No audio was sent.": return tr("Could not save the voice request. No audio was sent.");
    case "Voice submission is not confirmed. Check this message before trying another recording.": return tr("Voice submission is not confirmed. Check this message before trying another recording.");
    case "The computer did not accept this recording. Send voice retries the same recording and provider.": return tr("The computer did not accept this recording. Send voice retries the same recording and provider.");
    default: return detail;
  }
}

export function directOption(profile: unknown) {
  return !!profile && typeof profile === "object" && "direct" in profile && typeof profile.direct === "string";
}

export function voiceProviderLabel(provider: VoiceShown["providers"][number]) {
  return directOption(provider.profile) ? "Codex / " + tr("Direct audio") : provider.label;
}

export type VoiceState = "idle" | "starting" | "recording" | "saving" | "preview" | "submitting" | "uncertain";
export interface VoiceClip { id: string; waveform: number[]; duration_ms: number; transcript: string; checking?: boolean }
export interface VoiceShown {
  clips?: VoiceClip[];
  combined?: boolean;
  handed?: boolean;
  key: string; id: string; state: VoiceState; recording: boolean; hint: string | null;
  /** Recording: Stop and preview keeps the recording for review (Qt's voiceStopPreview). */
  stop_preview?: boolean;
  countdown?: number | null;
  video_preview: boolean; voice_enabled: boolean; voice_icon: string; voice_label: string; voice_detail: string;
  needs_save?: boolean; review_provider?: boolean; duration_ms?: number; waveform?: number[]; checking_providers?: boolean; retry_authorized?: boolean;
  mode_visible: boolean; mode_enabled: boolean; mode_icon: string; mode_label: string;
  cancel_visible: boolean; preview: string | null; play_label: string; play_enabled: boolean;
  discard_enabled: boolean; discard_label: string; providers: { label: string; profile: unknown }[];
  provider: number | null; provider_enabled: boolean; provider_placeholder: string; provider_tooltip: string;
  refresh_enabled: boolean; refresh_label: string; send_label: string; send_enabled: boolean;
  notice_visible: boolean; notice_label: string; notice_detail: string;
  /** The notice is the microphone permission's: its chip reopens the recovery. */
  notice_permission?: boolean;
}
export type VoiceAsk = { kind: "direct_audio"; host: string; account: string; model: string; warning: string; ticket: number } | { kind: "cold_cache"; warning: string; ticket: number } | { kind: "discard"; session: string; ticket: number };
export type VoiceInput = { kind: "update"; input_visible: boolean } | { kind: "press" | "finish_recording" | "send" | "discard" | "refresh" }
  | { kind: "countdown_elapsed"; ticket: number }
  | { kind: "save_again" | "discard_clip" | "transcribe"; id: string } | { kind: "stop"; forget_send: boolean } | { kind: "choose_provider"; index: number }
  | { kind: "confirm"; ticket: number; confirmed: boolean } | { kind: "playing"; playing: boolean }
  | { kind: "inserted"; token: number; inserted: "refused" };
export type VoiceOut = { kind: "background_failure"; session: string; detail: string }
  | { kind: "shown"; shown: VoiceShown } | { kind: "level"; rms: number; peak: number }
  | { kind: "preview"; mirrored: boolean } | { kind: "ask"; ask: VoiceAsk }
  | { kind: "message"; key: string; message: unknown } | { kind: "insert"; token: number; text: string; id: string; revision: number }
  | { kind: "permission_recovery" | "pause_messages" | "stop_playback" }
  | { kind: "remember_profile"; profile: { machine_id?: string; profile_id?: string; profile_revision?: number } };
export interface VoiceContext { handle: number; key: string; visible: boolean; revision?: string }
export interface VoicePort {
  open(key: string, out: (event: VoiceOut) => void, frame: (bytes: Uint8Array) => void): Promise<void>;
  input(key: string, handle: number, input: VoiceInput): Promise<void>;
  close(key: string): Promise<void>;
  remember(profile: Extract<VoiceOut, { kind: "remember_profile" }>["profile"]): void;
  notice(text: string): void;
}

// Only the native target lookup can report this during a selection change.
// Refresh the binding, never replay the user's command or choose another target.
const notCurrent = (failure: unknown) =>
  (failure instanceof Error ? failure.message : String(failure)) === "The voice composer is not current.";
const rebindDelays = [80, 250, 600, 1500, 3000];

/** One mounted main composer, one driver, latest context only, and no retry of an action. */
export function createVoice(port: VoicePort, owner: string = crypto.randomUUID()) {
  const [shown, setShown] = createSignal<VoiceShown>();
  // The driver can clear the draft before the next composer snapshot.
  // Bridge that gap for this one preview, never across session changes.
  const [receipt, setReceipt] = createSignal<Record<string, unknown>>();
  const [ask, setAsk] = createSignal<VoiceAsk>();
  const [permission, setPermission] = createSignal(false);
  /** The notice text the chip opened, as it read then (Qt's modal showResult). */
  const [notice, setNotice] = createSignal<string>();
  const [error, setError] = createSignal("");
  const [frame, setFrame] = createSignal<Uint8Array>();
  const [mirrored, setMirrored] = createSignal(false);
  const [stopPlayback, setStopPlayback] = createSignal(0);
  let context: VoiceContext | undefined, scope = "", closed = false;
  let opened: Promise<void> | undefined, changing = false, pending = false;
  let rebind: ReturnType<typeof setTimeout> | undefined;
  let attempts = 0;
  let nextSnapshotRetry = Infinity;
  const resetRebind = () => {
    clearTimeout(rebind);
    rebind = undefined;
    attempts = 0;
    nextSnapshotRetry = Infinity;
  };
  // One clock per composer. Activity can virtualize or remount the card.
  // Never run this timer from restored metadata or from a card component.
  const [sendDeadline, setSendDeadline] = createSignal(0);
  const [sendSeconds, setSendSeconds] = createSignal(0);
  let timer: ReturnType<typeof setTimeout> | undefined;
  const clearTimer = () => {
    clearTimeout(timer);
    timer = undefined;
    setSendDeadline(0);
    setSendSeconds(0);
  };
  const input = async (command: VoiceInput) => {
    if (closed || !context || !opened) return;
    if (command.kind === "stop" || command.kind === "discard" || command.kind === "refresh"
        || command.kind === "discard_clip" || command.kind === "transcribe"
        || command.kind === "choose_provider" || (command.kind === "playing" && command.playing)) clearTimer();
    const target = context;
    try {
      await opened;
      if (!closed && context?.key === target.key && context.handle === target.handle)
        await port.input(owner, target.handle, command.kind === "update" ? { ...command, input_visible: context.visible } : command);
    } catch (failure) {
      if (!notCurrent(failure)) { port.notice(String(failure)); return; }
      if (!closed && context === target) {
        resetRebind();
        pending = true;
        void update();
      }
      port.notice(tr("The session changed before Zerus could apply the voice action."));
    }
  };
  const stopCountdown = () => {
    if (sendDeadline() && shown()?.countdown != null) void input({ kind:"stop", forget_send:false });
  };
  const arm = (next: VoiceShown) => {
    clearTimer();
    const ticket = next.countdown;
    if (ticket == null || !next.id || next.state !== "preview") return;
    const deadline = performance.now() + 3000;
    setSendSeconds(3);
    setSendDeadline(deadline);
    // Both the status line and Stop read this clock. A delayed tick skips
    // expired seconds and never extends the original deadline.
    const tick = () => {
      if (closed || shown()?.countdown !== ticket || shown()?.id !== next.id || context?.key !== next.key) return;
      const left = deadline - performance.now();
      if (left > 0) {
        const seconds = Math.ceil(left / 1000);
        setSendSeconds(seconds);
        timer = setTimeout(tick, Math.ceil(left - (seconds - 1) * 1000));
        return;
      }
      timer = undefined;
      setSendSeconds(0);
      // The host checks the time, the ticket and the current conversation again.
      void input({kind:"countdown_elapsed", ticket});
    };
    timer = setTimeout(tick, 1000);
  };
  const receive = (event: VoiceOut) => {
    if (closed) return;
    switch (event.kind) {
      case "background_failure": port.notice(tr("%1\n%2", event.session, voiceNotice(event.detail))); break;
      case "shown":
        if (event.shown.key === context?.key) {
          if (!event.shown.video_preview || event.shown.state !== "recording") setFrame(undefined);
          if (event.shown.id && event.shown.id !== receipt()?.id) setReceipt(undefined);
          if (shown()?.countdown !== event.shown.countdown || shown()?.id !== event.shown.id) arm(event.shown);
          setShown(event.shown);
        }
        break;
      case "message": {
        const message = event.message as Record<string, unknown> | null;
        const current = shown();
        if (event.key === context?.key && current?.id && message?.id === current.id
            && (!current.video_preview || (message.video && typeof message.video === "object")))
          setReceipt(message);
        break;
      }
      case "ask":
        if (shown()?.key === context?.key && context) setAsk(event.ask);
        else void input({ kind: "confirm", ticket: event.ask.ticket, confirmed: false });
        break;
      case "permission_recovery": if (shown()?.key === context?.key && context) setPermission(true); break;
      case "preview": setMirrored(event.mirrored); break;
      case "stop_playback": setStopPlayback((n) => n + 1); break;
      case "pause_messages":
        pauseMessagePlayback();
        break;
      case "remember_profile": port.remember(event.profile); break;
      // Session delivery never inserts dictation into a text draft.
      case "insert": void input({ kind: "inserted", token: event.token, inserted: "refused" }); break;
    }
  };
  const update = async () => {
    if (changing || closed || !opened) return;
    changing = true;
    try {
      await opened;
      while (pending && !closed && context) {
        pending = false;
        const next = context;
        try {
          await port.input(owner, next.handle, { kind: "update", input_visible: next.visible });
          if (!closed && context === next) {
            resetRebind();
            setError("");
          }
        } catch (failure) {
          // A newer selection may already be queued while the old IPC fails.
          // Let the loop take it immediately instead of dropping its update.
          if (closed || context !== next || pending) continue;
          if (!notCurrent(failure)) { setError(String(failure)); continue; }
          setError(tr("Waiting for the session…"));
          if (!next.visible) continue;
          if (attempts >= rebindDelays.length) {
            // After a slow catalog reconnect, accept a fresh native snapshot
            // with identical fields. Do not keep polling a detached view.
            nextSnapshotRetry = performance.now() + 5000;
            continue;
          }
          rebind = setTimeout(() => {
            rebind = undefined;
            if (closed || context !== next) return;
            pending = true;
            void update();
          }, rebindDelays[attempts++]);
        }
      }
    } catch (failure) { if (!closed) setError(String(failure)); pending = false; }
    finally { changing = false; }
  };
  return {
    shown, receipt, ask, permission, notice, frame, mirrored, error, stopPlayback, owner, sendDeadline, sendSeconds, stopCountdown,
    follow(next: VoiceContext | undefined) {
      const identity = JSON.stringify(next);
      if (closed) return;
      if (identity === scope) {
        if (next?.visible && performance.now() >= nextSnapshotRetry) {
          nextSnapshotRetry = Infinity;
          pending = true;
          void update();
        }
        return;
      }
      resetRebind();
      setError("");
      const moved = next?.key !== context?.key;
      const previous = context;
      scope = identity; context = next;
      if (!next && previous && opened) {
        void opened.then(() => { if (!closed && !context) return port.input(owner, previous.handle, { kind: "stop", forget_send: true }); }).catch(() => {});
      }
      if (moved) { clearTimer(); setReceipt(undefined); setShown(undefined); setFrame(undefined); setAsk(undefined); setPermission(false); setNotice(undefined); setStopPlayback((n) => n + 1); }
      if (!next) return;
      if (!opened) {
        opened = port.open(owner, receive, (bytes) => {
          const current = shown();
          if (!closed && current?.video_preview && current.state === "recording" && current.key === context?.key) setFrame(bytes);
        });
      }
      pending = true; void update();
    },
    input,
    confirm(confirmed: boolean) { const current = ask(); setAsk(undefined); if (current) void input({ kind: "confirm", ticket: current.ticket, confirmed }); },
    closePermission() { setPermission(false); },
    /** The notice chip: the microphone recovery for a permission notice, else the full notice (Qt's showResult). */
    openNotice() {
      const current = shown();
      if (!current?.notice_visible || current.key !== context?.key) return;
      if (current.notice_permission) setPermission(true);
      else setNotice(current.notice_detail);
    },
    closeNotice() { setNotice(undefined); },
    async close() {
      resetRebind();
      clearTimer();
      closed = true; context = undefined; setReceipt(undefined); setShown(undefined); setFrame(undefined); setAsk(undefined); setNotice(undefined);
      try { await opened; if (opened) await port.close(owner); } catch { /* Opening failed; no action to retry. */ }
    },
  };
}

export const voicePort: VoicePort = {
  open: (...args) => bridge.voiceOpen(...args), input: (...args) => bridge.voiceInput(...args), close: (...args) => bridge.voiceClose(...args),
  notice: (text) => { toast(tr("Voice notice"), text, "error", true); },
  remember: (profile) => {
    if (profile.machine_id !== undefined) void setSetting("speech/machine_id", profile.machine_id);
    if (profile.profile_id !== undefined) void setSetting("speech/profile", profile.profile_id);
    if (profile.profile_revision !== undefined) void setSetting("speech/profile_revision", profile.profile_revision);
  },
};

export type SessionVoice = ReturnType<typeof createVoice>;
