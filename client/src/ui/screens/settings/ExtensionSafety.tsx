import { For, Show, createSignal } from "solid-js";
import { copyVerbatim, sessionFileExternal } from "../../../bridge";
import { blockedCopy, privateReport, type Decision } from "../../../extensions/incidentDecisions";
import { packages, type PackagePreview } from "../../../extensions/packages";
import { tr, uiLanguage } from "../../../i18n";
import { Icon } from "../../lib/icons";
import "../../styles/extension-safety.css";

const privateUrl = "https://github.com/ufna/zerus/security/advisories/new";

export function PrivateReport(props: { item: PackagePreview }) {
  const [expanded, setExpanded] = createSignal(false);
  const [notice, setNotice] = createSignal("");
  const content = () => privateReport(props.item);
  async function copy() {
    try { await copyVerbatim(content()); setNotice(tr("Report copied. Nothing was sent.")); }
    catch { setNotice(tr("Select the report and copy it manually.")); }
  }
  async function open() {
    try { await sessionFileExternal(privateUrl); }
    catch { setNotice(tr("Ask the project owner for a private contact.")); }
  }
  return <details class="extension-report" onToggle={e => setExpanded(e.currentTarget.open)}>
    <summary><Icon name="chevron-right" />{tr("Report a safety issue")}</summary>
    <Show when={expanded()}>
      <p>{tr("Review these three package details. Send them privately to the publisher. For issues affecting Zerus, use the private GitHub form.")}</p>
      <pre dir="ltr">{content()}</pre>
      <div>
        <button type="button" class="btn small" onClick={() => void copy()}>{tr("Copy report")}</button>
        <a href={privateUrl} draggable={false} onAuxClick={e => e.preventDefault()}
          onClick={e => { e.preventDefault(); void open(); }}>{tr("Private GitHub form")}<Icon name="external-link" size={13} /></a>
      </div>
      <Show when={notice()}><p role="status">{notice()}</p></Show>
    </Show>
  </details>;
}

export function blockedMessage() {
  return tr("A safety decision blocks this exact copy. Choose another release.");
}

export function SafetyWarning(props: { item: PackagePreview; rollback?: boolean; enabled?: boolean }) {
  return <Show when={blockedCopy(packages.snapshot()?.incidents, props.item)}>{event =>
    <span class="safety-warning" role="alert">
      {props.rollback ? tr("Rollback to %1 is blocked.", props.item.manifest.version) :
        tr("Version %1 is blocked.", props.item.manifest.version)}
      {" "}{tr("Case %1", event().case)}
      <Show when={props.enabled}> {tr("Still enabled. Disable it or install a safe update.")}</Show>
    </span>
  }</Show>;
}

function reason(event: Decision) {
  switch (event.reason) {
    case "integrity": return tr("Package integrity");
    case "privacy": return tr("Privacy risk");
    case "safety": return tr("Safety risk");
    case "false-alarm": return tr("False alarm");
    case "resolved": return tr("Issue resolved");
  }
}

export function SafetyHistory(props: { manage(id: string): void }) {
  const snapshot = () => packages.snapshot();
  return <Show when={snapshot()?.incidents}>{journal => {
    const active = () => snapshot()?.packages.filter(item =>
      blockedCopy(journal(), item) || item.previous && blockedCopy(journal(), item.previous)) ?? [];
    const date = (n: number) => new Date(n * 1000).toLocaleString(uiLanguage());
    return <section class="eu-card safety-history">
      <h4>{tr("Safety decisions")}</h4>
      <p>{tr("Last verified on this computer: %1", date(journal().checkedAt))}</p>
      <p>{tr("Check for a new journal by %1. Blocks stay in effect until lifted.", date(journal().expiresAt))}</p>
      <For each={active()}>{item => <div>
        <header><strong><bdi>{item.manifest.id}</bdi></strong>
          <button type="button" class="btn small" onClick={() => props.manage(item.manifest.id)}>{tr("Manage")}</button></header>
        <SafetyWarning item={item} enabled={item.enabled} />
        <Show when={item.previous}>{copy => <SafetyWarning item={copy()} rollback />}</Show>
      </div>}</For>
      <details class="safety-log">
        <summary>{tr("Decision history (%1)", journal().events.length)}</summary>
        <For each={[...journal().events].reverse()}>{event =>
          <article>
            <strong>{event.action === "block" ? tr("Blocked") : tr("Block lifted")}</strong>
            <span>{tr("Case %1", event.case)} — {reason(event)}</span>
            <span><bdi>{event.id}</bdi> {event.version}</span>
            <time>{date(event.at)}</time>
            <code dir="ltr">{event.digest}</code>
          </article>
        }</For>
      </details>
    </section>;
  }}</Show>;
}
