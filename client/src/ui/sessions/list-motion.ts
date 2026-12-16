import { ROW_HEIGHT, type ListLayout } from "./list-layout";
import { creationOfRow } from "./creations-ui";
import { motionReduced } from "../motion";
import { hold, MORPH } from "./row-motion";

const DURATION = MORPH.duration;
const rendered = (root: HTMLElement) => root.querySelectorAll<HTMLElement>(":scope > .sp-rows > .vrow[data-key]");
/** Only the mounted viewport participates. Catalog rows, selection and the scroll range are committed immediately. */
export function listMotion() {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const animations: Animation[] = [];
  let exitLayer: HTMLElement | undefined;
  const cancel = () => {
    clearTimeout(timer);
    for (const animation of animations.splice(0)) animation.cancel();
    exitLayer?.remove();
    exitLayer = undefined;
  };

  function prepare(root: HTMLElement, previous: ListLayout, next: ListLayout) {
    if (motionReduced() || typeof root.animate !== "function" || !root.clientHeight) {
      cancel();
      return;
    }
    const viewport = root.getBoundingClientRect();
    const focused = document.activeElement;
    const before = new Map<string, { top: number; opacity: number }>();
    let removed: { copy: HTMLElement; rect: DOMRect; opacity: number } | undefined;
    let skip = false;
    for (const row of rendered(root)) {
      const rect = row.getBoundingClientRect(), key = row.dataset.key!;
      const opacity = Number(getComputedStyle(row).opacity);
      if (next.has(key)) before.set(key, { top: rect.top, opacity });
      else if (creationOfRow(key) !== undefined) { skip = true; break; }
      else if (opacity > .01 && rect.bottom > viewport.top && rect.top < viewport.bottom) {
        if (removed) { skip = true; break; }
        const copy = row.cloneNode(true) as HTMLElement;
        copy.removeAttribute("data-key");
        copy.removeAttribute("role");
        copy.setAttribute("aria-hidden", "true");
        copy.inert = true;
        copy.classList.add("sp-exiting-row");
        copy.querySelectorAll("[id]").forEach((el) => el.removeAttribute("id"));
        removed = { copy, rect, opacity };
      }
    }
    // Sample the current glide before cancelling it. A new change continues
    // from the visible positions, including when two batches arrive close together.
    cancel();
    return () => {
      if (!root.isConnected || motionReduced()) return;
      if (focused instanceof HTMLElement && root.contains(focused) && document.activeElement === document.body) {
        focused.focus({ preventScroll: true });
      }
      // The live row owns the launch slot immediately. An exit copy would
      // draw the old progress card on top of it for the entire fade.
      if (skip) return;
      const viewport = root.getBoundingClientRect();
      // Read the whole mounted range before starting any animation. A
      // project reorder can send cards through each other. Only glide
      // neighbours that keep their order and move by at most one card.
      const positions = Array.from(rendered(root), row => ({
        row, key: row.dataset.key!, rect: row.getBoundingClientRect(),
      }));
      let last = -Infinity;
      let entering = false;
      let direction = 0;
      for (const { key, rect } of positions) {
        const old = before.get(key);
        if (!old) {
          if (rect.bottom <= viewport.top || rect.top >= viewport.bottom) continue;
          // A replacement or a row arriving from outside the virtual
          // window has no single vacant slot to animate into.
          if (removed || entering || previous.has(key)) return;
          entering = true;
          continue;
        }
        const dy = old.top - rect.top;
        if (old.top <= last || Math.abs(dy) > ROW_HEIGHT.card + 1) return;
        if (Math.abs(dy) > .5) {
          if (direction && direction !== Math.sign(dy)) return;
          direction = Math.sign(dy);
        }
        last = old.top;
      }
      const clip = (top: boolean) => top ? "inset(100% 0 0 0)" : "inset(0 0 100% 0)";
      const open = "inset(0 0 0 0)";
      for (const { row, key, rect } of positions) {
        const old = before.get(key);
        if (old) {
          const dy = old.top - rect.top;
          if (old.opacity < 1) {
            animations.push(hold(row, { translate: `0 ${dy}px`, opacity: old.opacity }, { translate: "none", opacity: 1 }, 0, DURATION));
          } else if (Math.abs(dy) > .5) {
            animations.push(hold(row, { translate: `0 ${dy}px` }, { translate: "none" }, 0, DURATION));
          }
        } else if (!previous.has(key) && rect.bottom > viewport.top && rect.top < viewport.bottom) {
          // Reveal the newcomer only in the space its neighbours have
          // opened. A full-height fade would still cover the next header.
          animations.push(hold(row, { opacity: 0, clipPath: clip(direction > 0) },
            { opacity: 1, clipPath: open }, 0, DURATION));
        }
      }
      if (removed) {
        // Clip the exit copies to the viewport so they cannot extend the scroll range.
        exitLayer = document.createElement("div");
        exitLayer.className = "sp-exit-layer";
        exitLayer.style.top = `${root.scrollTop}px`;
        exitLayer.style.height = `${root.clientHeight}px`;
        root.append(exitLayer);
        const { copy, rect, opacity } = removed;
        Object.assign(copy.style, {
          top: `${rect.top - viewport.top}px`, left: `${rect.left - viewport.left}px`,
          width: `${rect.width}px`, height: `${rect.height}px`, right: "auto", transform: "none",
        });
        exitLayer.append(copy);
        animations.push(hold(copy, { opacity, clipPath: open }, { opacity: 0, clipPath: clip(direction < 0) }, 0, DURATION));
      }
      if (animations.length) timer = setTimeout(cancel, DURATION + 40);
    };
  }

  return { prepare, cancel };
}
