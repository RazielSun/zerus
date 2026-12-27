import { blockedMessage } from "./ExtensionSafety";
import { createMemo, createSignal, createUniqueId, For, Show } from "solid-js";
import {
  extensionsPaused, packageAttempt, setExtensionsPaused, sourceAttempt, type ExtensionIssue,
} from "../../../extensions/diagnostics";
import { packages } from "../../../extensions/packages";
import { extensionIds, extensions, extensionsReady, featureSupported } from "../../../extensions/registry";
import { tr } from "../../../i18n";
import { settingsAvailable } from "../../../store/settings";
import { Icon } from "../../lib/icons";
import "../../styles/extension-diagnostics.css";

export function diagnosticAdvice(issue: ExtensionIssue | undefined) {
  switch (issue) {
    case "api": return tr("The required API is unavailable. Check Features and versions or ask the author for a compatible package.");
    case "publisher": return tr("The signature or publisher history could not be verified. Check the current edition with the publisher.");
    case "source": return tr("Check your connection and reopen the catalog from Sources.");
    case "configuration": return tr("Ask your administrator to check the source files and their access permissions.");
    case "storage": return tr("Keep your files. Ask your administrator to check the profile and its latest backup.");
    case "permissions": return tr("The permissions do not match the features. Ask the author to correct the manifest.");
    case "changed": return tr("The versions or source changed. Review the current offer again.");
    case "blocked": return blockedMessage();
    case "withdrawn": return tr("This version was withdrawn. Ask the publisher for a replacement.");
    case "clock": return tr("Check the computer clock and request a current edition from the publisher.");
    case "limit": return tr("A size or capacity limit was reached. Check the package and catalog limits with the author.");
    case "busy": return tr("Another check is in progress. Try again when it finishes.");
    case "manifest": return tr("Ask the author to check the package format using the Zerus CLI.");
    case "unknown": return tr("Check the current state before trying again. Contact Zerus support if the problem persists.");
  }
}

function Findings() {
  const incompatible = createMemo(() => packages.snapshot()?.packages.filter(item => item.incompatible) ?? []);
  const withdrawn = createMemo(() => packages.snapshot()?.packages.filter(item =>
    item.advisories?.some(warning => warning.digest === item.digest)) ?? []);
  const unsupported = extensionIds.filter(id => !featureSupported(id));
  return <ul>
    <Show when={extensionsReady() && !settingsAvailable()}>
      <li>{tr("Zerus could not read preferences. Check access to your profile and reopen Zerus.")}</li>
    </Show>
    <Show when={packages.failed()}>
      <li>{tr("Could not read the package list. Retry in Local packages. If it persists, check the profile with your administrator.")}</li>
    </Show>
    <For each={unsupported}>{id =>
      <li><strong>{tr(extensions[id].label)}</strong> {diagnosticAdvice("api")}</li>
    }</For>
    <For each={incompatible()}>{item =>
      <li><bdi>{item.manifest.id}</bdi> {diagnosticAdvice("api")}</li>
    }</For>
    <For each={withdrawn()}>{item =>
      <li><bdi>{item.manifest.id}</bdi> {diagnosticAdvice("withdrawn")}</li>
    }</For>
    <Show when={diagnosticAdvice(sourceAttempt.issue())}>{message =>
      <li><strong>{tr("Last repository check")}</strong> {message()}</li>
    }</Show>
    <Show when={diagnosticAdvice(packageAttempt.issue())}>{message =>
      <li><strong>{tr("Last package change")}</strong> {message()}</li>
    }</Show>
  </ul>;
}

// Keep diagnostics reachable even when settings or the native reader fail.
// The manager already owns the package subscription. No probes on disclosure.
export function ExtensionDiagnostics(props: { expanded?: boolean; toggle?(open: boolean): void }) {
  const [local, setLocal] = createSignal(false);
  const open = () => props.expanded ?? local();
  const setOpen = (next: boolean) => props.toggle ? props.toggle(next) : setLocal(next);
  const panel = createUniqueId();
  return <section class="extension-diagnostics" data-setting="extension-diagnostics" data-paused={extensionsPaused()} data-open={open()}>
    <header>
      <button class="btn small" type="button" aria-expanded={open()} aria-controls={panel}
        onClick={() => setOpen(!open())}>
        <Icon name="activity" size={15} />{tr("Troubleshoot extensions")}
        <Icon name={open() ? "chevron-down" : "chevron-right"} size={14} />
      </button>
      <Show when={extensionsPaused()}>
        <strong role="status">{tr("Paused for diagnostics")}</strong>
      </Show>
      <Show when={extensionsPaused() || open()}>
        <button class="btn small" type="button" onClick={() => setExtensionsPaused(!extensionsPaused())}>
          <Icon name={extensionsPaused() ? "play" : "pause"} size={14} />
          {extensionsPaused() ? tr("Resume extensions") : tr("Pause in this window")}
        </button>
      </Show>
    </header>
    <Show when={extensionsPaused()}>
      <p>{tr("Optional views and previews are paused in this window. Switches show your saved choices. Agents keep running.")}</p>
    </Show>
    <div id={panel} hidden={!open()}>
      <Show when={open()}>
        <Findings />
        <p>{extensionsPaused()
          ? tr("Try the affected view again. If the problem disappears, resume and turn off one feature at a time to isolate it.")
          : tr("Temporarily hide built-in extras and package views. This keeps your preferences, data and running agents intact.")}</p>
        <p>{tr("Resume here or reload this window to end diagnostics. Other windows are unaffected.")}</p>
      </Show>
    </div>
  </section>;
}
