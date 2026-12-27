import { createEffect, createSignal, onCleanup } from "solid-js";
import { tr } from "../../i18n";
import type { SessionVoice } from "../../store/voice";

/** A read-only clock. Moving a message in Activity cannot restart its send. */
export function VoiceCountdown(props: { voice: SessionVoice }) {
  const [seconds, setSeconds] = createSignal(3);
  const [offset, setOffset] = createSignal(0);
  createEffect(() => {
    const end = props.voice.sendDeadline();
    if (!end) return;
    setOffset(Math.min(0, end - performance.now() - 3000));
    let timer: ReturnType<typeof setTimeout>;
    const refresh = () => {
      const ms = end - performance.now();
      const left = Math.max(1, Math.ceil(ms / 1000));
      setSeconds(left);
      if (left > 1) timer = setTimeout(refresh, Math.ceil(ms - (left - 1) * 1000));
    };
    refresh();
    onCleanup(() => clearTimeout(timer));
  });
  return <span class="vm-countdown" role="timer" aria-label={tr("Sending in %1 s", seconds())}>
    <span class="vm-countdown-label">{tr("Sending in")}</span>
    <span class="vm-clock tabular" aria-hidden="true" style={{"--vm-offset":offset()+"ms"}}>
      <span class="vm-clock-half"/><span class="vm-clock-half"/>
      {seconds()}
    </span>
    <span class="vm-countdown-label">{tr("s")}</span>
  </span>;
}
