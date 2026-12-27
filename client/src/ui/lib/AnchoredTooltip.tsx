import { onCleanup, onMount, type JSX } from "solid-js";
import { Portal } from "solid-js/web";

/** Mount only while shown. Keep the hint outside clipping scroll containers. */
export function AnchoredTooltip(props: { id: string; anchor: HTMLElement; dismiss: () => void; children: JSX.Element }) {
  function Panel() {
    let panel!: HTMLDivElement;
    onMount(() => {
      const place = () => {
        const box = props.anchor.getBoundingClientRect();
        const left = box.left + (box.width - panel.offsetWidth) / 2;
        panel.style.left = `${Math.max(8, Math.min(left, innerWidth - panel.offsetWidth - 8))}px`;
        const above = box.top - panel.offsetHeight - 6;
        panel.style.top = `${above >= 8 ? above : Math.max(8, Math.min(box.bottom + 6, innerHeight - panel.offsetHeight - 8))}px`;
      };
      place();
      const hide = props.dismiss;
      window.addEventListener("resize", place);
      window.addEventListener("scroll", hide, true);
      onCleanup(() => {
        window.removeEventListener("resize", place);
        window.removeEventListener("scroll", hide, true);
      });
    });
    return <div ref={panel} id={props.id} role="tooltip" class="anchored-tooltip">{props.children}</div>;
  }
  return <Portal><Panel /></Portal>;
}
