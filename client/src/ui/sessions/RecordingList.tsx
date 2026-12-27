import { For, Show, createEffect, createMemo, createSignal, on } from "solid-js";
import { tr } from "../../i18n";
import { pageHidden } from "../../store/visibility";
import type { SessionVoice, VoiceClip } from "../../store/voice";
import { Icon } from "../lib/icons";
import { ChipPopover } from "./ChipPopover";
import { mediaTime, RecordingStrip } from "./RecordingStrip";

/** Draft players only exist while this composer's recording list is open.
 * Closing the list also releases the active player and its local media URL. */
export function RecordingList(props: { voice: SessionVoice; clips: VoiceClip[]; issue?: string }) {
  let anchor!: HTMLButtonElement;
  let closeButton: HTMLButtonElement | undefined;
  const [open, setOpen] = createSignal(false);
  const [expanded, setExpanded] = createSignal<string>();
  const count = () => props.clips.length;
  const label = () => count() === 1 ? tr("%n recording", 1) : tr("%n recordings", count());
  const duration = createMemo(() => mediaTime(props.clips.reduce((ms, c) => ms + c.duration_ms, 0)));
  const summary = () => tr("%1, %2", label(), duration());
  const close = (focus = false) => {
    setOpen(false);
    setExpanded(undefined);
    if (focus) anchor.focus({ preventScroll: true });
  };
  const toggle = () => {
    if (open()) return close();
    props.voice.stopCountdown();
    setOpen(true);
  };
  createEffect(on(createMemo(() => props.voice.shown()?.key), () => close(), { defer: true }));
  // The dialog normally restores focus to the trash button. If that row was
  // removed, keep keyboard navigation in the list without selecting Delete.
  createEffect(on(count, (size, previous) => {
    if (!open() || !size || previous === undefined || size >= previous) return;
    queueMicrotask(() => {
      if (closeButton?.isConnected && document.activeElement === document.body)
        closeButton.focus({ preventScroll: true });
    });
  }));
  // A new warning must not be hidden under the open list.
  createEffect(on(createMemo(() => props.issue), issue => { if (issue) close(); }, { defer: true }));
  createEffect(() => {
    if (pageHidden() || props.voice.shown()?.recording) close();
  });

  return <>
    <button ref={anchor} type="button" class="tchip cmp-clips accent" classList={{ on:open() }}
      disabled={props.voice.shown()?.recording} aria-haspopup="dialog"
      aria-expanded={open()} aria-label={summary()} title={summary()} onClick={toggle}>
      <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor"
        stroke-width="2" stroke-linecap="round" aria-hidden="true">
        <path d="M3 10v4m4-8v12m5-15v18m5-14v10m4-7v4"/>
      </svg>
      <span class="tabular">{count()}</span>
    </button>
    <ChipPopover open={open()} anchor={anchor} fitComposer width={456} keyboard
      suspendOutsideDismiss={props.voice.ask()?.kind === "discard"}
      label={tr("Voice recordings")} class="cmp-clip-pop" onClose={close}>
      <div class="att-head">
        <b>{tr("Voice recordings")}</b>
        <span class="dim tabular">{summary()}</span>
        <button ref={closeButton} type="button" class="icon-btn" aria-label={tr("Close")} onClick={() => close(true)}>
          <Icon name="x" size={15}/>
        </button>
      </div>
      <div class="cmp-recordings">
        <For each={props.clips.map(c => c.id)}>{(id, index) =>
          <RecordingStrip clip={props.clips.find(c => c.id === id)!} voice={props.voice}
            number={index() + 1} expanded={expanded() === id} onExpand={show => setExpanded(show ? id : undefined)}/>
        }</For>
      </div>
    </ChipPopover>
  </>;
}
