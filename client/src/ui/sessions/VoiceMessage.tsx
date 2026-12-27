import { Show, createMemo, createSignal, createUniqueId, onCleanup, useContext } from "solid-js";
import { voiceDelivery } from "../../bridge";
import { toast } from "../../store/notices";
import { menu, now, setMenu, type MenuEntry } from "../../store/ui";
import { directOption, voiceNotice, voiceProviderLabel, type SessionVoice, type VoiceShown } from "../../store/voice";
import { tr, trc } from "../../i18n";
import { Icon } from "../lib/icons";
import type { MediaMessage } from "./types";
import { VoiceCountdown } from "./VoiceCountdown";
import { VoiceFeed } from "./voice-draft";
import { voiceStateDetail, voiceStateLabel } from "./transcript";
import { extensionEnabled } from "../../extensions/registry";

function choices(v: VoiceShown) {
  return (v.providers ?? []).filter(option => {
    const profile = option.profile as { profile_id?: string; machine_id?: string } | null;
    return (!v.combined && directOption(option.profile)) || (profile?.machine_id && profile.profile_id);
  });
}

/** Never grant retry or infer a failed provider from an elapsed timer. */
export function draftStatus(v: VoiceShown) {
  if (v.countdown != null) return { icon:"clock", label:tr("Scheduled to send"), action:"stop" };
  if (v.handed && v.state === "uncertain") return { icon:"circle-alert", tone:"review", label:tr("Delivery is unconfirmed. Check the conversation before discarding the saved recordings.") };
  if (v.state === "uncertain") return { icon:"circle-alert", tone:"review", label:v.video_preview ? tr("Video delivery unconfirmed") : tr("Audio receipt unconfirmed"), action:"check" };
  if (v.state === "submitting") return { icon:"arrow-up", label:tr("Sending recording…") };
  if (v.state === "saving") return { icon:"clock", label:tr("Saving recording…") };
  if (v.state !== "preview") return { icon:"clock", label:tr("Voice message") };
  if (v.needs_save) return { icon:"circle-alert", tone:"error", label:tr("Could not save recording"), action:"save" };
  if (v.checking_providers) return { icon:"clock", label:tr("Checking speech services…") };
  if (v.video_preview && v.provider_tooltip === "Update hgs on the conversation computer to send video messages.")
    return { icon:"circle-alert", tone:"error", label:tr("Update Zerus on the session computer to send video."), action:"refresh" };
  if (v.retry_authorized) return { icon:"circle-alert", tone:"error", label:tr("Recording not accepted"), action:v.send_enabled ? "retry" : "refresh" };
  const provider = v.provider != null ? v.providers?.[v.provider] : undefined;
  const needsTranscription = v.combined && directOption(provider?.profile);
  if (v.provider_tooltip || !provider || needsTranscription) {
    if (v.provider_enabled && choices(v).length) {
      const label = needsTranscription ? tr("This message needs a transcript. Choose a speech service.")
        : v.provider_tooltip ? tr("The previous speech service changed or is unavailable. Choose a service.")
        : tr("Choose how to process this recording.");
      return { icon:"circle-alert", tone:"review", label, action:"choose" };
    }
    return { icon:"circle-alert", tone:"error", label:v.provider_tooltip || tr("No speech service available"), action:"refresh" };
  }
  // The recorder can stop before discovery finishes. If the selected route
  // is now valid, the next gesture is Send, not another provider selection.
  if (v.review_provider && v.send_enabled) {
    return { icon:"info", tone:"review", label:tr("Press Send to use %1.", voiceProviderLabel(provider)), action:"send" };
  }
  if (v.notice_visible && v.notice_detail && !v.review_provider) {
    return { icon:"circle-alert", tone:"error", label:voiceNotice(v.notice_detail), action:v.send_enabled ? "send" : undefined };
  }
  return { icon:"mic", label:tr("Voice draft"), action:v.send_enabled ? "send" : undefined };
}

const duration = (start: number) => {
  const sec = Math.max(0, Math.floor(now()-start));
  return Math.floor(sec / 60) + ":" + String(sec % 60).padStart(2, "0");
};

interface Player {
  canPlay(): boolean;
  playing(): boolean;
  play(): void;
  expanded(): boolean;
  toggle(): void;
}

export function voiceControls(it: MediaMessage, player: Player, editor?: { voice: SessionVoice; send(): void }) {
  const feed = useContext(VoiceFeed);
  const driver = () => editor?.voice ?? feed?.driverFor(it);
  const shown = () => driver()?.shown();
  const [busy, setBusy] = createSignal(false);
  const delivery = () => {
    const current = feed?.scope(), d = it.delivery;
    return current && d && !it.inherited && current.run === d.run && current.conversation === d.conversation
      ? { ...current, id:d.id } : undefined;
  };
  const lost = () => delivery()?.offline && !["submitted","failed","cancelled","uncertain"].includes(it.state);
  const canCancel = () => delivery() && !lost() && ["queued","transcribing","ready","waiting_agent"].includes(it.state);
  const canRecord = () => {
    const v = feed?.session()?.shown();
    return delivery() && v?.state === "idle" && v.voice_enabled && v.voice_icon === "microphone" && extensionEnabled("composer.recording");
  };
  const status = createMemo(() => {
    const v = shown();
    if (v?.state === "preview" && v.countdown == null && !v.needs_save && feed?.scope()?.offline)
      return { icon:"wifi-off", tone:"review", label:tr("Connection lost"), action:"refresh" };
    if (v) return draftStatus(v);
    const state = it.state;
    if (lost()) return { icon:"wifi-off", tone:"review", label:tr("Connection lost"), action:"status" };
    const icon = state === "submitted" ? "check" : state === "cancelled" ? "x"
      : state === "failed" || state === "uncertain" ? "circle-alert"
      : state === "transcribing" ? "activity" : state === "delivering" || state === "uploading" ? "arrow-up"
      : state === "ready" ? "message-square" : state === "waiting_agent" ? "hourglass" : "clock";
    return { icon, tone:state === "failed" ? "error" : state === "uncertain" ? "review" : undefined,
      label:state === "failed" && it.error ? it.error : voiceStateLabel(state),
      action:state === "uncertain" && delivery() ? "status" : state === "failed" && canRecord() ? "record" : undefined };
  });
  const title = () => {
    const v = shown();
    if (v?.review_provider) return status().label;
    return (v?.notice_detail && voiceNotice(v.notice_detail)) || v?.provider_tooltip || it.error
      || (v || lost() ? status().label : voiceStateDetail(it.state));
  };
  const timing = () => {
    const v = shown();
    if (v) return v.checking_providers || v.state === "submitting" || v.state === "saving";
    return !["submitted","failed","uncertain","cancelled"].includes(it.state);
  };
  let owned: MenuEntry[] | undefined;
  onCleanup(() => { if (owned && menu()?.items === owned) setMenu(undefined); });
  const [question, setQuestion] = createSignal<{ text:string; confirm?:() => void }>();
  const check = async (cancel: boolean) => {
    const target = delivery();
    if (!target || busy() || (cancel && !canCancel())) return;
    setBusy(true);
    try { await voiceDelivery(target.handle, target.run, target.conversation, target.id, cancel); }
    catch (error) { toast(tr("Voice notice"), String(error), "error", true); }
    finally { setBusy(false); }
  };
  const actions = (anchor: HTMLElement, providersOnly = false) => {
    const voice = driver(), v = voice?.shown(), id = it.id, target = delivery();
    const safe = (fn: () => void) => () => {
      if (id === it.id && voice === driver() && voice?.shown() === v && target?.handle === delivery()?.handle) fn();
    };
    const items: MenuEntry[] = [];
    if (!providersOnly) {
      items.push({ heading:v?.video_preview ? tr("Video recording") : v ? tr("Voice message") : voiceStateLabel(it.state) });
      if (player.canPlay()) items.push({ label:player.playing() ? trc("media playback","Pause") : trc("media playback","Play"),
        icon:player.playing() ? "pause" : "play", action:safe(player.play) });
      if (it.transcript) items.push({ label:player.expanded() ? tr("Hide transcript") : tr("Show transcript"), action:safe(player.toggle) });
      if (it.error || (v?.notice_visible && !v.review_provider))
        items.push({ label:tr("Details"), icon:"info", action:safe(() => setQuestion({ text:title() })) });
    }
    if (voice && v?.provider_enabled && choices(v).length) {
      items.push({ heading:tr("Voice provider") });
      const available = new Set(choices(v));
      v.providers.forEach((p,index) => {
        if (available.has(p)) items.push({ label:voiceProviderLabel(p), checked:index === v.provider,
          action:() => {
            // More computers can arrive while this menu is open. An index is
            // still valid only for the same recording and exact service.
            const current = voice.shown();
            if (voice === driver() && id === it.id && current?.provider_enabled && current.key === v.key
              && current.id === v.id && current.provider === v.provider
              && JSON.stringify(current.providers[index]?.profile) === JSON.stringify(p.profile))
              void voice.input({ kind:"choose_provider", index });
          } });
      });
    }
    if (!providersOnly && voice && v?.refresh_enabled)
      items.push({ label:tr("Refresh providers"), icon:"refresh-cw", action:safe(() => { void voice.input({kind:"refresh"}); }) });
    if (!providersOnly && (canCancel() || (voice && v?.state === "uncertain" && v.discard_enabled))) {
      if (items.length) items.push({ separator:true });
      if (v?.handed && voice) items.push({label:tr("Discard recordings"),icon:"trash",danger:true,action:safe(() => void voice.input({kind:"discard"}))});
      else items.push({ label:tr("Cancel delivery"), icon:"x", danger:true, action:safe(() => setQuestion({
        text:tr("Cancel delivery of this voice message? The recording will stay in Activity."),
        confirm:safe(() => { if (voice) void voice.input({kind:"discard"}); else void check(true); }),
      })) });
    }
    if (!items.length) return;
    const rect = anchor.getBoundingClientRect();
    owned = items;
    setMenu({ x:Math.max(8,rect.right-232), y:rect.bottom+4, items });
  };
  const act = () => status().action;
  const click = (button: HTMLElement) => {
    if (act() === "status") { void check(false); return; }
    if (act() === "record" && canRecord()) { void feed?.session()?.input({kind:"press"}); return; }
    const voice = driver(), v = shown();
    if (!voice || !v) return;
    if (act() === "stop") voice.stopCountdown();
    else if (act() === "choose") actions(button,true);
    else if (act() === "save") void voice.input({kind:"save_again", id:v.id});
    else if (act() === "refresh") { if (v.refresh_enabled) void voice.input({kind:"refresh"}); }
    else if (["check","send","retry"].includes(act() ?? "") && v.send_enabled) { if (editor) editor.send(); else void voice.input({kind:"send"}); }
  };
  const dialog = () => <Show when={question()}>{ask =>
    <dialog class="dlg" role="alertdialog" aria-label={tr("Voice message")} onClose={() => setQuestion(undefined)}
      ref={el => queueMicrotask(() => { if (el.isConnected) el.showModal(); })}>
      <div class="dlg-body confirm-body">{ask().text}</div>
      <div class="dlg-foot"><span class="spacer" />
        <Show when={ask().confirm}>{confirm =>
          <button type="button" class="btn solid-danger" onClick={() => { confirm()(); setQuestion(undefined); }}>{tr("Cancel delivery")}</button>
        }</Show>
        <button type="button" class="btn primary" autofocus onClick={() => setQuestion(undefined)}>{tr("Close")}</button>
      </div>
    </dialog>
  }</Show>;
  const more = () => <Show when={shown()?.countdown == null && (it.media === "voice" || it.error || canCancel())}>
    <button type="button" class="icon-btn vm-more" aria-haspopup="menu" aria-label={shown()?.video_preview ? tr("Video message actions") : tr("Voice message actions")}
      onClick={e=>actions(e.currentTarget)}><Icon name="ellipsis" size={17}/></button>
  </Show>;
  const head = () => <>
    <Show when={shown()?.countdown == null && (!editor || status().tone)}>
      <span class="vm-state" data-state={shown()?.state ?? it.state} classList={{issue:!!status().tone, review:status().tone==="review"}}
        role="img" aria-label={status().label} title={title()}>
        <Icon name={status().icon} size={15}/>
        <Show when={timing() && it.createdAt}>{start => <time class="tabular">{duration(start())}</time>}</Show>
        <Show when={status().tone}><span class="vm-warning" role="status">{status().label}</span></Show>
      </span>
    </Show>
    {!editor && more()}
    <Show when={!editor && shown()?.state === "preview" && shown()?.discard_enabled}>
      <button type="button" class="icon-btn vm-trash" title={tr("Delete draft")} aria-label={tr("Delete draft")}
        onClick={() => void driver()?.input({kind:"discard"})}><Icon name="trash" size={16}/></button>
    </Show>
  </>;
  const standaloneVideo = () => shown()?.video_preview && !shown()?.combined;
  const countdownId = createUniqueId();
  const primary = () => <Show when={act()}>{action=>
    <button type="button" class="btn vm-action" classList={{small:!editor,"cmp-send":!!editor,primary:action()==="send" || action()==="choose", "vm-countdown":action()==="stop"}}
      aria-describedby={action()==="stop" ? countdownId : undefined}
      disabled={busy() || (action()==="refresh" ? !shown()?.refresh_enabled : ["check","send","retry"].includes(action()) && !shown()?.send_enabled)}
      title={action()==="stop" ? tr("Stop sending and keep the recording") : undefined}
      onClick={e=>{ if (e.detail <= 1 || action() === "stop") click(e.currentTarget); }}>
      <Show when={action()==="stop" && driver()} fallback={<>
        <span>{action()==="send" ? standaloneVideo() ? tr("Send video") : tr("Send") : action()==="retry" ? tr("Retry") : action()==="choose" ? tr("Choose")
          : action()==="record" ? tr("Record again") : action()==="save" ? tr("Save") : tr("Check")}</span>
        <Show when={action()!=="send" || !standaloneVideo()}>
          <Icon name={action()==="send" ? "arrow-up" : action()==="choose" ? "chevron-down" : action()==="record" ? "mic" : "refresh-cw"} size={16} stroke={2.4} />
        </Show>
      </>}>
        {voice => <VoiceCountdown voice={voice()} descriptionId={countdownId}/>}
      </Show>
    </button>
  }</Show>;
  return { driver, shown, head, primary, action:act, dialog, more, issue:() => status().tone ? status().label : undefined };
}
