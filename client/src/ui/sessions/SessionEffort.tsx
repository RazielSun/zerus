import { Show } from "solid-js";
import { acceleratedSpeed, speedLabel } from "./speed";
import type { Session } from "./types";

/** Reuse the effort chip's space. Some models report speed without effort. */
export function SessionEffort(props: { session: Session; chip?: boolean }) {
  const speed = () => acceleratedSpeed(props.session.speed);
  const label = () => {
    const value = speed();
    return value && speedLabel(value);
  };
  return <Show when={props.session.effort || speed()}>
    <span class={props.chip ? "sc-effort session-speed" : "session-speed"} data-speed={speed()} title={label()}>
      {props.session.effort || label()}
    </span>
  </Show>;
}
