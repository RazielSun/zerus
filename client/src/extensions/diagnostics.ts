import { createSignal } from "solid-js";

// Each renderer owns one temporary mask. Never replace the saved preferences
// or the native package snapshot, even while the manager is unmounted.
export const [extensionsPaused, setExtensionsPaused] = createSignal(false);

function category(reason: unknown) {
  switch (reason) {
    case "configuration": return "configuration";
    case "storage": return "storage";
    case "expired": case "clock": return "clock";
    case "incompatible": return "api";
    case "permissions": return "permissions";
    case "blocked": return "blocked";
    case "withdrawn": return "withdrawn";
    case "publisher": case "delegation": case "sequence": case "metadata": return "publisher";
    case "changed": case "stale": case "version": return "changed";
    case "limit": case "limits": return "limit";
    case "repository": case "download": case "unavailable": return "source";
    case "busy": return "busy";
    case "invalid": return "manifest";
    default: return "unknown";
  }
}

export type ExtensionIssue = ReturnType<typeof category>;

// Keep only a fixed category per action. Never retain addresses, IDs, IPC
// errors or file contents. A late reply cannot erase a newer result.
function latestAttempt() {
  const [issue, setIssue] = createSignal<ExtensionIssue>();
  let latest: symbol;
  const begin = () => {
    const mine = latest = Symbol();
    return {
      succeeded() { if (latest === mine) setIssue(undefined); },
      failed(reason: unknown) { if (latest === mine) setIssue(category(reason)); },
    };
  };
  return { issue, begin };
}

export const sourceAttempt = latestAttempt();
export const packageAttempt = latestAttempt();
