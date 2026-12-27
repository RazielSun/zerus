import { createMemo } from "solid-js";
import { tr, trc } from "../../i18n";
import type { SessionVoice } from "../../store/voice";

/** Contents of the Stop button. The clock reads the original send deadline. */
export function VoiceCountdown(props: { voice: SessionVoice; descriptionId: string }) {
  const seconds = () => Math.max(1, props.voice.sendSeconds());
  const offset = createMemo(() => {
    const end = props.voice.sendDeadline();
    return end ? Math.min(0, end - performance.now() - 3000) : 0;
  });
  return <>
    <span class="vm-clock tabular" aria-hidden="true" style={{"--vm-offset":offset()+"ms"}}>
      <span class="vm-clock-half"/><span class="vm-clock-half"/>
      {seconds()}
    </span>
    <span>{trc("voice countdown", "Stop")}</span>
    <span hidden id={props.descriptionId}>{tr("Sending in %1 s", seconds())}</span>
  </>;
}
