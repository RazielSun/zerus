import { createMemo, createSignal, Show } from "solid-js";
import { supportsVersion } from "../../../extensions/apiVersions";
import type { ProviderAdapter } from "../../../extensions/providerAdapters";
import { tr, trNoop } from "../../../i18n";
import { accountsPage } from "../../../store/accounts";
import { catalog } from "../../../store/catalog";
import type { AccountHost, ProviderStatus } from "../../../types";
import { Select } from "./ui";

// The version of the desktop does not identify a peer's available handlers.
// Compare each required interface to that peer's own last complete reply.
export function adapterSupport(entry: ProviderAdapter, host: AccountHost) {
  const snapshot = host.provider_status;
  const facts = snapshot?.providers[entry.agent];
  if (!snapshot?.reported) return tr("Not reported");
  if (!facts?.contracts) return tr("Adapter not available");
  if (!entry.contracts.every(({ slot, required }) =>
    supportsVersion(facts.contracts?.[slot.slice("provider.".length)], required))) {
    return tr("Different adapter capabilities");
  }
  return tr("All required features reported");
}

function signIn(status: ProviderStatus["sign_in"]) {
  switch (status) {
    case "ready": return tr("Signed in");
    case "key": return tr("API key configured");
    case "out": return tr("Signed out");
    case "expired": return tr("Sign-in expired");
    case "varies": return tr("Varies by account");
    default: return tr("Not reported");
  }
}

function modelSource(observation: ProviderStatus["catalog"]) {
  if (!observation) return;
  const [kind, stamp] = observation;
  const at = new Date(stamp * 1000).toLocaleString(undefined, { dateStyle: "short", timeStyle: "short" });
  if (kind === "machine_file") return tr("Machine cache file modified %1", at);
  if (kind === "service") return tr("Service snapshot from %1", at);
  return tr("Last known catalog from %1.", at);
}

// This panel is deliberately passive. A missing or failed snapshot never
// causes an account request or a provider probe, even on a host change.
export function ProviderHosts(props: { entry: ProviderAdapter }) {
  const [chosen, choose] = createSignal<string>();
  const hosts = createMemo(() => accountsPage().hosts);
  const options = createMemo(() => hosts().map(host => ({ value: host.computer, label: host.label })));
  const current = createMemo(() => chosen() === undefined ? hosts()[0] : hosts().find(host => host.computer === chosen()));
  const facts = () => current()?.provider_status?.providers[props.entry.agent];
  const stale = () => {
    const host = current();
    if (!host?.online || host.provider_status?.stale) return true;
    const connection = catalog.computers[host.computer];
    return !!connection && !["live", "polled"].includes(connection.status);
  };
  return <section class="adapter-hosts" aria-label={tr("Last account snapshot")}>
    <Show when={hosts().length} fallback={<p>{tr("Open Accounts to see the last reported setup on each computer.")}</p>}>
      <div class="adapter-location">
        <strong>{tr("Last account snapshot")}</strong>
        <Select label={trNoop("Computer")} value={current()?.computer ?? chosen() ?? ""} options={options()} onChange={choose} />
      </div>
      <Show when={current()} fallback={<p>{tr("Choose a computer to see its setup.")}</p>}>{host => <>
        <Show when={stale()}><p>{tr("Current status unavailable. Showing the last known setup.")}</p></Show>
        <dl>
          <dt>{tr("Host adapter")}</dt><dd>{adapterSupport(props.entry, host())}</dd>
          <dt>{tr("Agent program")}</dt><dd>{facts()?.installed === true ? tr("Installed") :
            facts()?.installed === false ? tr("Not installed") : tr("Not reported")}</dd>
          <Show when={facts()?.blocked || facts()?.enabled === false}>
            <dt>{tr("New session")}</dt><dd>{facts()?.blocked ? tr("Agent unsupported on this computer") : tr("Preview disabled")}</dd>
          </Show>
          <dt>{tr("Sign-in")}</dt><dd>{props.entry.agent === "opencode" ? tr("Managed in OpenCode") :
            stale() ? tr("Unknown") : signIn(facts()?.sign_in)}</dd>
          <Show when={modelSource(facts()?.catalog)}>{source => <>
            <dt>{tr("Model catalog")}</dt><dd>{source()}</dd>
          </>}</Show>
        </dl>
      </>}</Show>
    </Show>
  </section>;
}
