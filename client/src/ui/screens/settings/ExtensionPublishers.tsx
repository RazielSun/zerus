import { For, Show, createMemo, createResource, createSignal, onMount, type JSX } from "solid-js";
import { sessionFileExternal } from "../../../bridge";
import type { Publisher } from "../../../extensions/publisherDirectory";
import { tr } from "../../../i18n";
import { appBuildInfo, refreshAppBuildInfo } from "../../../store/buildInfo";
import { Icon } from "../../lib/icons";
import "../../styles/extension-publishers.css";

// The live review queue and registry have a separate repository. Historical
// records still refer to the Zerus build and its original commits.
const upstream = "https://github.com/ufna/zerus/";
const registry = "https://github.com/ufna/zerus-extensions/";
const states = { active: () => tr("Accepting submissions"), frozen: () => tr("Suspended"), retired: () => tr("Support ended") };
const decisions: Record<string, () => string> = {
  bootstrap: () => tr("Original publisher"), register: () => tr("Namespace registered"),
  grant: () => tr("Maintainer added"), revoke: () => tr("Maintainer removed"),
  transfer: () => tr("Ownership transferred"), freeze: () => tr("Publishing suspended"),
  reinstate: () => tr("Publishing restored"), retire: () => tr("Support ended"),
};
type Decision = Publisher["events"][number];
type Release = Publisher["releases"][number];

// Only a known upstream route or a typed registry reference can leave the app.
function reference(event: Decision) {
  if (event.source && /^[a-f0-9]{40}$/.test(event.source)) return "commit/" + event.source;
  const match = /^(issue|pr):([1-9][0-9]{0,9})$/.exec(event.evidence ?? "");
  if (match) return (match[1] === "pr" ? "pull/" : "issues/") + match[2];
}
function revision() {
  const build = appBuildInfo();
  return build?.sourceDirty === false && build.sourceCommit?.match(/^[a-f0-9]{40}$/) ? build.sourceCommit : "main";
}
function GitHub(props: { path: string; label: string; registry?: boolean }) {
  const [failed, setFailed] = createSignal(false);
  async function open() {
    setFailed(false);
    try { await sessionFileExternal((props.registry ? registry : upstream) + props.path); }
    catch { setFailed(true); }
  }
  return <>
    <button class="ep-link" type="button" onClick={() => void open()}>{props.label}<Icon name="external-link" size={13} /></button>
    <Show when={failed()}><span role="alert">{tr("Could not open GitHub.")}</span></Show>
  </>;
}

function Paged<T>(props: { rows: T[]; label: string; children: (item: T) => JSX.Element }) {
  const [page, setPage] = createSignal(0);
  const size = 10;
  const pages = () => Math.ceil(props.rows.length / size);
  const current = () => Math.max(0, Math.min(page(), pages() - 1));
  const slice = createMemo(() => props.rows.slice(current() * size, (current() + 1) * size));
  return <>
    <For each={slice()}>{props.children}</For>
    <Show when={pages() > 1}>
      <nav class="ep-pages" aria-label={props.label}>
        <button type="button" class="btn small" disabled={!current()} onClick={() => setPage(current() - 1)}>{tr("Previous")}</button>
        <span aria-live="polite">{tr("Page %1 of %2", current() + 1, pages())}</span>
        <button type="button" class="btn small" disabled={current() + 1 === pages()} onClick={() => setPage(current() + 1)}>{tr("Next")}</button>
      </nav>
    </Show>
  </>;
}

function ReleaseDetails(props: { release: Release; namespace: string }) {
  const r = () => props.release;
  return <div class="ep-release">
    <For each={r().packages}>{item =>
      <details class="ep-item">
        <summary><bdi dir="ltr">{item.id}</bdi> <span>{item.version}</span></summary>
        <div class="ep-meta">
          <strong>{tr("Required interfaces")}</strong>
          <For each={Object.entries(item.requires)}>{([slot, floor]) => <code>{slot}.{floor}</code>}</For>
          <strong>{tr("Permissions")}</strong>
          <For each={item.permissions}>{grant => <code>{grant}</code>}</For>
          <strong>{tr("Package fingerprint")}</strong><code>{item.digest}</code>
        </div>
      </details>
    }</For>
    <Show when={r().withdrawn.length}>
      <h5>{tr("Withdrawn versions (%1)", r().withdrawn.length)}</h5>
      <For each={r().withdrawn}>{item =>
        <details class="ep-item ep-retired">
          <summary><bdi dir="ltr">{item.id}</bdi> <span>{item.version}</span></summary>
          <code>{item.digest}</code>
        </details>
      }</For>
    </Show>
    <details class="ep-item">
      <summary>{tr("Catalog release details")}</summary>
      <div class="ep-meta"><strong>{tr("Catalog SHA-256")}</strong><code>{r().sha256}</code>
        <GitHub path={`blob/${revision()}/catalog/${props.namespace}/releases/${r().catalogVersion}/review.json`}
          label={tr("View record on GitHub")} />
      </div>
    </details>
  </div>;
}

function PublisherCard(props: { publisher: Publisher; expanded: boolean }) {
  const p = () => props.publisher;
  const latest = () => p().releases[0];
  const [opened, setOpened] = createSignal(props.expanded);
  return <details class="ep-publisher" open={props.expanded} onToggle={e => setOpened(e.currentTarget.open)}>
    <summary>
      <span class="ep-avatar" aria-hidden="true">{p().namespace[0].toUpperCase()}</span>
      <span class="ep-identity"><strong><bdi dir="ltr">{p().namespace}</bdi></strong>
        <span>{tr("Owner")} <bdi dir="ltr">@{p().owner}</bdi></span></span>
      <span class="ep-status" data-status={p().status}>{states[p().status]()}</span>
      <Icon name="chevron-down" size={16} />
    </summary>
    <Show when={opened()}><div class="ep-body">
      <Show when={p().status !== "active"}>
        <p role="note">{p().status === "frozen" ? tr("New releases are suspended. These records are for reference.")
          : tr("This name is reserved. The publisher has ended support.")}</p>
      </Show>
      <Show when={latest()} fallback={<p>{tr("No releases yet.")}</p>}>{release =>
        <>
          <h4>{tr("Latest catalog %1", release().catalogVersion)} <span>{tr("Packages (%1)", release().packages.length)}</span></h4>
          <ReleaseDetails release={release()} namespace={p().namespace} />
          <Show when={p().releases.length > 1}>
            <details class="ep-section">
              <summary>{tr("Earlier releases (%1)", p().releases.length - 1)}</summary>
              <Paged rows={p().releases.slice(1)} label={tr("Earlier releases")}>{older =>
                <details class="ep-section">
                  <summary>{older.catalogVersion}</summary>
                  <ReleaseDetails release={older} namespace={p().namespace} />
                </details>
              }</Paged>
            </details>
          </Show>
        </>
      }</Show>
      <details class="ep-section">
        <summary>{tr("Publishing access")}</summary>
        <p>{tr("Owner")} <bdi dir="ltr">@{p().owner} (#{p().ownerId})</bdi></p>
        <Show when={p().maintainers.length} fallback={<p>{tr("No other maintainers.")}</p>}>
          <Paged rows={p().maintainers} label={tr("Maintainers")}>{m =>
            <p>{tr("Maintainer")} <bdi dir="ltr">@{m.login} (#{m.id})</bdi></p>
          }</Paged>
        </Show>
        <GitHub path="blob/main/catalog/PUBLISHERS.md" label={tr("How to change access")} />
      </details>
      <details class="ep-section">
        <summary>{tr("Decision history (%1)", p().events.length)}</summary>
        <Paged rows={p().events} label={tr("Decision history")}>{event =>
          <div class="ep-event">
            <strong>{decisions[event.action]()}</strong>
            <bdi dir="ltr">@{event.subject} (#{event.subjectId})</bdi>
            <Show when={event.actor}><span>{tr("Requested by @%1", event.actor!)}</span></Show>
            <Show when={event.reason}><p dir="auto">{event.reason}</p></Show>
            <Show when={event.reviewers?.length}><span>{tr("Reviewed by %1", event.reviewers!.map(v => "@" + v).join(", "))}</span></Show>
            <Show when={reference(event)}>{path => <GitHub path={path()} label={event.source ? tr("Original commit") : tr("View supporting evidence")} />}</Show>
          </div>
        }</Paged>
      </details>
    </div></Show>
  </details>;
}

export function ExtensionPublishers(props: { query: string; clear(): void }) {
  onMount(() => void refreshAppBuildInfo());
  const [rows] = createResource(async () => {
    try { return (await import("../../../extensions/publisherDirectory")).publisherDirectory(); }
    catch { return null; }
  });
  const searchText = new WeakMap<Publisher, string>();
  function search(p: Publisher) {
    const cached = searchText.get(p);
    if (cached) return cached;
    const tokens = new Set([p.namespace, p.owner, p.status, ...p.maintainers.map(m => m.login)]);
    for (const r of p.releases) {
      tokens.add(r.catalogVersion);
      for (const row of [...r.packages, ...r.withdrawn]) {
        tokens.add(row.id);
        tokens.add(row.version);
      }
    }
    const value = [...tokens].join(" ");
    searchText.set(p, value);
    return value;
  }
  const matches = createMemo(() => {
    const words = props.query.toLowerCase().split(/[^\p{L}\p{N}]+/u).filter(Boolean);
    return rows()?.filter(p => {
      if (!words.length) return true;
      const text = search(p) + " " + states[p.status]().toLowerCase();
      return words.every(w => text.includes(w));
    }) ?? [];
  });
  return <section class="ep-directory" aria-label={tr("Publisher registry")}>
    <header>
      <div>
        <h3>{tr("Publisher registry")}</h3>
        <p>{tr("This build lists who can propose releases on GitHub. Verify signing keys separately.")}</p>
      </div>
      <div class="ep-actions">
        <GitHub registry path="pulls" label={tr("Review queue")} />
        <GitHub registry path="blob/main/catalog/publishers.json" label={tr("Current registry")} />
      </div>
    </header>
    <Show when={!rows.loading} fallback={<p role="status">{tr("Loading publishers…")}</p>}>
      <Show when={rows()} fallback={<p role="alert">{tr("Could not read the publisher registry in this build.")}</p>}>
        <Show when={matches().length} fallback={<div class="ep-empty" role="status">
          {tr("No matching publishers")}
          <button type="button" class="btn small" onClick={props.clear}>{tr("Clear search")}</button>
        </div>}>
          <Show keyed when={props.query || " "}>{_query =>
            <Paged rows={matches()} label={tr("Publishers")}>{p =>
              <PublisherCard publisher={p} expanded={matches().length === 1} />
            }</Paged>
          }</Show>
        </Show>
      </Show>
    </Show>
  </section>;
}
