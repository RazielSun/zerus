import { Show, createEffect, createSignal, on, onCleanup, onMount } from "solid-js";
import { voicePreview } from "../../bridge";
import { tr } from "../../i18n";
import { mediaPlayback } from "../../store/mediaPlayback";
import type { SessionVoice } from "../../store/voice";
import { Icon } from "../lib/icons";
import { mediaTime, TranscriptButton } from "./RecordingStrip";
import { recordingBlob } from "./voice-playback";

/** Mounted only for the open panel, keyed by the native recording ID. */
export function VideoRecording(props: { id: string; voice: SessionVoice }) {
  const voice = props.voice;
  const [playing, setPlaying] = createSignal(false);
  const [position, setPosition] = createSignal(0);
  const [ready, setReady] = createSignal(false);
  const [failed, setFailed] = createSignal(false);
  const duration = () => voice.shown()?.duration_ms ?? 0;
  const playable = () => voice.shown()?.play_enabled && ready() && !failed();
  const uncertain = () => voice.shown()?.state === "uncertain" && !voice.shown()?.handed;
  const clip = () => voice.shown()?.combined ? voice.shown()?.clips?.[0] : undefined;
  const [expanded, setExpanded] = createSignal(false);
  const transcript = () => {
    if (clip()?.transcript) return setExpanded(!expanded());
    if (voice.shown()?.state !== "preview") return;
    voice.stopCountdown();
    setExpanded(true);
    void voice.input({kind:"transcribe", id:props.id});
  };
  const playLabel = () => playing() ? tr("Pause video message (%1)", mediaTime(duration())) : tr("Play video message (%1)", mediaTime(duration()));
  let player!: HTMLVideoElement, url = "", disposed = false;
  let claim: ReturnType<typeof mediaPlayback.take> | undefined;
  const pause = () => {
    player.pause();
    claim?.release();
    claim = undefined;
    setPlaying(false);
  };
  const load = async () => {
    setFailed(false);
    setReady(false);
    setPosition(0);
    try {
      const bytes = await voicePreview(voice.owner, props.id);
      if (disposed || voice.shown()?.id !== props.id) return;
      if (url) URL.revokeObjectURL(url);
      url = URL.createObjectURL(recordingBlob(bytes, true));
      player.src = url;
    } catch { if (!disposed) setFailed(true); }
  };
  const toggle = async () => {
    if (!playable()) return;
    if (claim?.current()) { pause(); return; }
    voice.stopCountdown();
    const mine = claim = mediaPlayback.take(pause);
    try { await player.play(); }
    catch {
      if (mine.current()) { pause(); setFailed(true); }
    }
  };
  onMount(() => { void load(); });
  createEffect(on(voice.stopPlayback, pause, {defer:true}));
  onCleanup(() => {
    disposed = true;
    pause();
    player.removeAttribute("src");
    player.load();
    if (url) URL.revokeObjectURL(url);
  });
  return <div class="cmp-video-player">
    <button type="button" class="cmp-video-screen" aria-label={playLabel()} aria-pressed={playing()}
      disabled={!playable()} aria-busy={!ready() && !failed()} onClick={() => void toggle()}>
      <video ref={player} playsinline preload="auto" aria-hidden="true"
        onLoadedData={() => setReady(true)} onTimeUpdate={() => setPosition(player.currentTime * 1000)}
        onPlaying={() => { if (claim?.current()) setPlaying(true); else player.pause(); }}
        onPause={() => { if (player.paused) { claim?.release(); claim = undefined; setPlaying(false); } }}
        onEnded={pause} onError={() => { if (!disposed) { pause(); setFailed(true); } }}/>
      <span><Icon name={failed() ? "video" : !ready() ? "clock" : playing() ? "pause" : "play"} size={20}/></span>
    </button>
    <Show when={failed()}>
      <div role="alert">{tr("Video preview unavailable.")} <button type="button" class="btn small" onClick={() => void load()}>{tr("Retry")}</button></div>
    </Show>
    <div class="recording-line">
      <span class="vp-caption tabular">{mediaTime(position())}</span>
      <input type="range" min="0" max={duration()} step="100" value={position()} disabled={!playable()}
        aria-label={tr("Seek")} aria-valuetext={mediaTime(position())}
        onInput={e => { player.currentTime = e.currentTarget.valueAsNumber / 1000; setPosition(player.currentTime * 1000); }}/>
      <Show when={clip() && (clip()?.transcript || voice.shown()?.state === "preview" || clip()?.checking)}>
        <Show when={clip()?.checking} fallback={<TranscriptButton open={expanded() && !!clip()?.transcript} onToggle={transcript}/>}>
          <span class="vm-tbtn" role="status" aria-label={tr("Transcribing…")}><Icon name="clock" size={16}/></span>
        </Show>
      </Show>
      <button type="button" class="icon-btn vm-trash" disabled={!voice.shown()?.discard_enabled}
        aria-label={uncertain() ? tr("Cancel delivery") : tr("Delete recording")}
        title={uncertain() ? tr("Cancel delivery") : tr("Delete recording")}
        onClick={() => { pause(); void voice.input({kind:"discard"}); }}>
        <Icon name={uncertain() ? "x" : "trash"} size={16}/>
      </button>
    </div>
    <Show when={expanded() && clip()?.transcript}><p class="vm-text" tabindex={0}>{clip()?.transcript}</p></Show>
  </div>;
}
