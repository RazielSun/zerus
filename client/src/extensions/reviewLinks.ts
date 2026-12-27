import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { inTauri } from "../bridge";

interface ReviewPort {
  subscribe: (wake: () => void) => Promise<() => void>;
  take: () => Promise<string | null>;
  open: (anchor: string) => Promise<void>;
}

// Listen before taking the initial destination. A wakeup is never authoritative.
// Keep one read active even if several OS activations arrive during startup.
export function watchReviewLinks(port: ReviewPort) {
  let stopped = false, reading = false, again = false;
  let unsubscribe: (() => void) | undefined;
  async function drain() {
    if (stopped) return;
    if (reading) { again = true; return; }
    reading = true;
    try {
      let latest: string | null = null;
      do {
        again = false;
        const anchor = await port.take();
        latest = anchor ?? latest;
        if (!stopped && !again && latest && /^(?:install|wasm)-[a-z][a-z0-9.-]{2,95}@[a-f0-9]{64}$/.test(latest)) {
          await port.open(latest);
          latest = null;
        }
      } while (!stopped && again);
    } catch { /* Older and replay hosts have no catalog activation. */ }
    finally { reading = false; }
  }
  void port.subscribe(() => void drain()).then(stop => {
    if (stopped) { stop(); return; }
    unsubscribe = stop;
    void drain();
  }).catch(() => {});
  return () => { stopped = true; unsubscribe?.(); };
}

export function startExtensionReviewLinks() {
  if (!inTauri()) return () => {};
  return watchReviewLinks({
    subscribe: wake => listen("extension-review-requested", wake),
    take: () => invoke<string | null>("take_extension_review"),
    open: async anchor => {
      const { openSettings } = await import("../ui/screens/settings/sections");
      if (!document.querySelector("dialog[open]")) openSettings("extensions", anchor);
    },
  });
}
