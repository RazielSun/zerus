import { VoiceFeed } from "./voice-draft";
import { type JSX, Show, createEffect, createSignal, onCleanup, useContext } from "solid-js";
import { Icon } from "../lib/icons";
import * as bridge from "../../bridge";
import { recordingLauncher } from "../../extensions/recording";
import type { SessionVoice, VoiceShown } from "../../store/voice";
import { tr } from "../../i18n";

const icon = (name: string) => ({ microphone: "mic", stop: "square", send: "arrow-up" }[name] ?? name);

/** Use the action latched at recording start, even after a settings edit. */
export const recordingHint = (shown: VoiceShown) => shown.voice_icon === "send"
  ? tr("Recording. Space starts a 3-second countdown. Esc keeps a preview.")
  : tr("Recording. Space or Esc to preview.");

export function VoiceToolbar(props: { voice: SessionVoice; hasAudio: boolean; children: JSX.Element }) {
  const shown = () => props.voice.shown();
  const recording = () => shown()?.state === "recording";
  const append = () => shown()?.state === "preview" && !shown()?.video_preview;
  const isVideo = () => !props.hasAudio && video();
  const notice = () => !!shown()?.notice_visible && !shown()?.recording && !shown()?.preview;
  const stopPreview = () => !!shown()?.stop_preview && shown()?.voice_icon !== "stop";
  const captureControls = () => stopPreview() || !!shown()?.cancel_visible;
  const { enabled, video, support, changing: changingMode, switchMode } = recordingLauncher(bridge.voiceVideo);
  // Never unmount Stop, Send, Cancel or recovery as a result of a preference
  // change. The composer owns the driver, preview and pending decisions.
  const retained = () => recording() || notice() || captureControls() || shown()?.state === "starting" || shown()?.state === "saving";
  const title = () => recording() ? recordingHint(shown()!)
    : append() && (shown()?.clips?.length ?? 0) >= 5 ? tr("Up to five recordings per message.")
    : props.voice.error() || (isVideo() && support()?.available === false ? support()?.reason : undefined)
    || (shown()?.voice_enabled === false ? shown()?.voice_detail : undefined)
    || (append() ? tr("Record another") : isVideo() ? tr("Click to start a video recording.") : tr("Click to start a voice recording."));
  const label = () => {
    const current = shown();
    if (current?.state === "recording" && current.duration_ms != null) {
      const seconds = Math.floor(current.duration_ms / 1000);
      const time = Math.floor(seconds/60) + ":" + String(seconds%60).padStart(2,"0");
      return current.voice_icon === "send" ? tr("Finish %1",time) : tr("Stop %1",time);
    }
    return recording() || current?.state === "starting" || current?.state === "saving"
      ? current?.voice_label : isVideo() ? tr("Video") : tr("Voice");
  };
  const modeLabel = () => video() ? tr("Switch to voice recording") : tr("Switch to video recording");
  return <Show when={enabled() || retained()} fallback={props.children}>
    <button type="button" class="tchip rec-slot" classList={{ rec: recording(), warn: notice() }}
      title={notice() ? shown()?.notice_detail : title()} aria-label={notice() ? shown()?.notice_label : append() ? tr("Record another") : label()}
      aria-haspopup={notice() ? "dialog" : undefined}
      disabled={!notice() && (changingMode() || !shown()?.voice_enabled || (!recording() && isVideo() && support()?.available === false))}
      onClick={() => { if (notice()) props.voice.openNotice(); else if (recording()) void props.voice.input({kind:"finish_recording"}); else if (enabled()) { if (append()) props.voice.stopCountdown(); void props.voice.input({kind:"press"}); } }}>
      <Icon name={notice() ? "circle-alert" : recording() ? icon(shown()?.voice_icon ?? "stop") : isVideo() ? "video" : "mic"} size={13} />
      <span class="rec-label ell">{notice() ? shown()?.notice_label : label()}</span>
    </button>
    {props.children}
    <Show when={captureControls()} fallback={
      <button type="button" hidden={props.hasAudio} class="tchip icon" disabled={changingMode() || !shown()?.mode_enabled || recording()}
        aria-label={modeLabel()} title={modeLabel()}
        onClick={() => void switchMode(() => props.voice.input({ kind:"update", input_visible:true }))}>
        <Icon name={video() ? "mic" : "video"} size={13}/>
      </button>
    }>
      <Show when={stopPreview()}>
        <button type="button" class="tchip icon" aria-label={tr("Stop and preview")}
          title={tr("Stop and keep the recording for review. Esc does the same.")}
          onClick={() => void props.voice.input({ kind:"stop", forget_send:false })}>
          <Icon name="square" size={14}/>
        </button>
      </Show>
      <Show when={shown()?.cancel_visible}>
        <button type="button" class="tchip icon rec-trash" title={tr("Cancel recording")} aria-label={tr("Cancel recording")}
          onClick={() => void props.voice.input({kind:"discard"})}><Icon name="trash" size={15}/></button>
      </Show>
    </Show>
  </Show>;
}

/** Only live camera frames float over Activity. Saved media belongs to the editor. */
export function VoicePreview(props: { voice: SessionVoice }) {
  const voice = props.voice;
  const feed = useContext(VoiceFeed);
  if (feed) onCleanup(feed.attach(voice));
  const [jpeg, setJpeg] = createSignal("");
  createEffect(() => {
    const current = voice.shown();
    const bytes = current?.video_preview && current.state === "recording" ? voice.frame() : undefined;
    if (!bytes?.length || bytes.length > 1024 * 1024) { setJpeg(""); return; }
    // Existing img-src permits data: previews. One reader/frame at most;
    // superseded JPEGs are aborted, with no CSP or protocol change.
    const reader = new FileReader();
    reader.onload = () => setJpeg(typeof reader.result === "string" ? reader.result : "");
    reader.readAsDataURL(new Blob([new Uint8Array(bytes)], { type: "image/jpeg" }));
    onCleanup(() => { reader.onload = null; reader.abort(); });
  });
  return <>
    <Show when={jpeg()}>
      <div class="cmp-voice-panel">
        <div class="cmp-voice-round">
          <img src={jpeg()} alt={tr("Live video preview")} style={{ transform: voice.mirrored() ? "scaleX(-1)" : undefined }}/>
        </div>
      </div>
    </Show>
    <VoiceDialogs voice={voice} />
  </>;
}

function VoiceDialogs(props: { voice: SessionVoice }) {
  let dialog!: HTMLDialogElement;
  const voice = props.voice;
  const [permission, setPermission] = createSignal<{ text: string; can_open: boolean }>();
  let previousFocus: HTMLElement | undefined;
  // The microphone recovery, else a question, else the notice the chip opened.
  const kind = () => voice.permission() ? "permission" : voice.ask() ? "ask" : voice.notice() !== undefined ? "notice" : undefined;
  const active = () => !!kind();
  const cancel = () => { voice.confirm(false); voice.closePermission(); voice.closeNotice(); };
  const retry = () => { cancel(); void voice.input({ kind: "press" }); };
  const canRetry = () => voice.shown()?.state === "idle" && voice.shown()?.voice_enabled;
  createEffect(() => {
    if (!dialog) return;
    if (!active()) { if (dialog.open) dialog.close(); return; }
    if (!dialog.open) { previousFocus = document.activeElement as HTMLElement; dialog.showModal(); }
    queueMicrotask(() => dialog.querySelector<HTMLElement>("[data-initial]")?.focus());
  });
  createEffect(() => { if (voice.permission()) void bridge.voicePermission().then(setPermission); });
  const video = () => voice.shown()?.video_preview;
  const shownHanded = () => voice.shown()?.handed;
  const title = () => {
    if (kind() === "permission") return tr("Microphone access");
    if (kind() === "notice") return video() ? tr("Video recording") : tr("Voice message");
    if (voice.ask()?.kind === "discard") return video() ? tr("Discard video recording?") : tr("Discard voice recording?");
    return voice.ask()?.kind === "direct_audio" ? tr("Send audio directly to Codex?") : tr("Continue with a cold cache?");
  };
  const body = () => {
    const ask = voice.ask();
    if (kind() === "permission") return permission()?.text;
    if (kind() === "notice") return voice.notice();
    if (ask?.kind === "discard") {
      if (shownHanded()) return tr("Discard the saved recordings? This will not cancel a message already sent.");
      return video() ? tr("Delete the unsent video for %1?", ask.session) : tr("Delete the saved, unsent voice recording for %1?", ask.session);
    }
    return ask?.kind === "direct_audio" ? [tr("Send the recording to %1 on %2 using %3? Codex may keep the audio in later requests. A transcript may be unavailable.", ask.model, ask.host || tr("This computer"), ask.account), ask.warning].filter(Boolean).join("\n\n") : ask?.warning;
  };
  return <dialog class="dlg" ref={dialog} role="alertdialog" aria-labelledby="voice-dialog-title" style={{ width: "520px" }}
    onCancel={(event) => { event.preventDefault(); cancel(); }} onClose={() => { cancel(); if (previousFocus?.isConnected) previousFocus.focus({ preventScroll: true }); }}>
    <div class="dlg-head"><Icon name={kind() === "ask" ? "triangle-alert" : "mic"} size={18} class="accent" /><h2 id="voice-dialog-title">{title()}</h2></div>
    <div class="dlg-body"><div class="confirm-body" style={{ "white-space": "pre-wrap" }}>{body()}</div></div>
    <div class="dlg-foot"><span class="spacer" />
      <Show when={kind() === "notice"}><button type="button" class="btn primary" data-initial onClick={() => voice.closeNotice()}>{tr("Close")}</button></Show>
      <Show when={kind() === "notice" && canRetry()}><button type="button" class="btn" onClick={retry}>{tr("Retry recording")}</button></Show>
      <Show when={kind() === "permission"} fallback={<Show when={kind() === "ask"}>
        <button type="button" class={voice.ask()?.kind === "discard" ? "btn solid-danger" : "btn"} onClick={() => voice.confirm(true)}>{voice.ask()?.kind === "discard" ? shownHanded() ? tr("Discard recordings") : tr("Discard recording") : voice.ask()?.kind === "direct_audio" ? tr("Send audio") : tr("Send with full context")}</button>
        <button type="button" class="btn primary" data-initial onClick={cancel}>{voice.ask()?.kind === "discard" ? tr("Keep draft") : tr("Cancel")}</button>
      </Show>}>
        <Show when={permission()?.can_open}><button type="button" class="btn" onClick={() => {
          void bridge.voiceOpenSettings().then(() => voice.closePermission(), () => setPermission((old) => ({ can_open: old?.can_open ?? false, text: `${tr("Could not open system settings automatically.")}\n\n${old?.text ?? ""}` })));
        }}>{tr("Open microphone settings")}</button></Show>
        <Show when={canRetry()}><button type="button" class="btn" onClick={retry}>{tr("Retry recording")}</button></Show>
        <button type="button" class="btn primary" data-initial onClick={() => voice.closePermission()}>{tr("Close")}</button>
      </Show>
    </div>
  </dialog>;
}
