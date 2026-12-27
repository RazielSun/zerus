import { For, Show, createEffect, createSignal, onCleanup, onMount } from "solid-js";
import { extensionsPaused } from "../../../extensions/diagnostics";
import { wasmMetrics, type Change, type InstalledMetric, type Inventory, type Metric, type Release } from "../../../extensions/wasmMetrics";
import { tr } from "../../../i18n";
import { Icon } from "../../lib/icons";
import { TextInput } from "../../lib/TextField";
import "../../styles/wasm-metrics.css";

function title(r: Release) {
  switch (r.title) {
    case "Phase completion": return tr("Phase completion");
    case "Tool failure rate": return tr("Tool failure rate");
    default: return r.title;
  }
}
function MetricName(props: { metric: Metric; release?: Release }) {
  const phase = props.metric.grant === "teams.progress/1";
  return <div class="wm-name">
    <span class="wm-icon" classList={{ phase }}><Icon name={phase ? "circle-check" : "activity"} size={18} /></span>
    <div><strong><bdi>{props.release ? title(props.release) : props.metric.id}</bdi></strong>
      <small><Show when={props.release}><bdi>{props.metric.id}</bdi> </Show>{props.metric.version}</small>
    </div>
  </div>;
}
function blockedMessage(reason: "withdrawn" | "revoked") {
  return reason === "revoked" ? tr("This module was revoked. Its code cannot run.")
    : tr("This package has been withdrawn. You can update or remove it.");
}
function newer(metric: Metric, old: InstalledMetric) {
  const current = old.version.split(".").map(Number);
  return (metric.version.split(".").map((n, i) => Number(n) - current[i]).find(n => n !== 0) ?? 0) > 0;
}
function access(m: Metric) {
  return m.grant === "teams.progress/1"
    ? tr("Accepted and remaining tasks in one phase, excluding cancellations.")
    : tr("Successful and failed tool calls in one session.");
}
function fingerprint(m: Metric) {
  return <details>
    <summary>{tr("Package fingerprint")}</summary>
    <p>{tr("Package")} SHA-256</p><code dir="ltr">{m.digest}</code>
    <p>WebAssembly SHA-256</p><code dir="ltr">{m.sha256}</code>
  </details>;
}
function actionLabel(action: Change["action"]) {
  switch (action) {
    case "install": return tr("Install");
    case "update": return tr("Update");
    case "enable": return tr("Enable");
    case "disable": return tr("Disable");
    case "remove": return tr("Remove");
  }
}

function Review(props: { change: Change; old?: InstalledMetric; close(): void; apply(): void }) {
  let dialog!: HTMLDialogElement;
  const { action, metric } = props.change;
  const remove = action === "remove";
  onMount(() => { dialog.showModal(); dialog.querySelector<HTMLButtonElement>("[data-cancel]")?.focus(); });
  onCleanup(() => { if (dialog.open) dialog.close(); });
  return <dialog ref={dialog} class="dlg wm-review" aria-labelledby="wm-head" onCancel={e => { e.preventDefault(); props.close(); }}>
    <div class="dlg-head"><h2 id="wm-head">{props.change.offer ? title(props.change.offer) : tr("Executable metric")}</h2></div>
    <div class="dlg-body">
      <strong><bdi>{metric.id}</bdi> {action === "update" && props.old ? props.old.version + " → " : ""}{metric.version}</strong>
      <Show when={action === "update" && props.old && props.old.grant !== metric.grant}>
        <p>{tr("Previous inputs")}</p><p>{access(props.old!)}</p>
      </Show>
      <p>{access(metric)}</p>
      <p>{props.change.offer ? tr("Included with Zerus") : remove ? tr("Remove this module and its local settings?") :
        action === "install" || action === "update"
          ? tr("Only install code from a source you trust. Check the fingerprint with the author. Installation and updates leave the module disabled.")
          : tr("Enabling this module lets you run it manually. No session data is read automatically.")}</p>
      <Show when={props.change.offer}><p>{tr("Installation and updates leave the module disabled.")}</p></Show>
      {fingerprint(metric)}
    </div>
    <div class="dlg-foot">
      <button type="button" class="btn" data-cancel onClick={props.close}>{tr("Cancel")}</button>
      <span class="spacer" />
      <button type="button" class={remove ? "btn solid-danger" : "btn primary"} data-confirm
        disabled={action === "enable" && extensionsPaused()} onClick={props.apply}>{actionLabel(action)}</button>
    </div>
  </dialog>;
}

function Calculator(props: { item: InstalledMetric; busy: boolean; execute(fn: () => Promise<void>): void }) {
  const team = props.item.grant === "teams.progress/1";
  const [left, setLeft] = createSignal("");
  const [right, setRight] = createSignal("");
  const [result, setResult] = createSignal<number | null>();
  const valid = () => [left(), right()].every(s => /^\d{1,5}$/.test(s)) && Number(left()) + Number(right()) <= 65535;
  const field = (label: string, value: () => string, set: (s: string) => void) =>
    <label>{label}<TextInput type="text" inputmode="numeric" maxlength={5} value={value()} disabled={props.busy}
      onInput={e => { setResult(undefined); set(e.currentTarget.value); }} /></label>;
  return <form onSubmit={e => {
    e.preventDefault();
    if (props.busy || !valid() || extensionsPaused()) return;
    setResult(undefined);
    props.execute(async () => { setResult(await wasmMetrics.run(props.item, Number(left()), Number(right()))); });
  }}>
    {field(team ? tr("Accepted") : tr("Successful"), left, setLeft)}
    {field(team ? tr("Remaining") : tr("Failed"), right, setRight)}
    <button class="btn primary" type="submit" disabled={props.busy || !valid() || extensionsPaused()}>{tr("Run once")}</button>
    <Show when={left() && right() && !valid()}><small>{tr("Enter two whole numbers with a total up to 65,535.")}</small></Show>
    <Show when={result() !== undefined}>
      <output>{tr("Module result")} {result() === null ? tr("No observations") : (result()! / 100).toLocaleString() + "%"}</output>
    </Show>
  </form>;
}

// Loading the manager, opening the catalog and installing a data card never
// enumerate these modules. Only this view makes an explicit local request.
export function WasmMetrics(props: { request?: { anchor: string } }) {
  const [inventory, setInventory] = createSignal<Inventory>();
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal("");
  const [review, setReview] = createSignal<Change>();
  let file!: HTMLInputElement;
  let alive = true;
  onCleanup(() => { alive = false; });
  async function execute(fn: () => Promise<void>, write = false) {
    if (busy() || !alive) return;
    setBusy(true);
    setError("");
    try { await fn(); }
    catch (e) {
      // Never replay an uncertain write. Require fresh state first.
      if (write || e === "stale" || e === "catalog-pin" || e === "withdrawn" || e === "revoked") setInventory(undefined);
      setError(e === "stale" ? tr("The package changed. Refresh and review it again.")
        : e === "catalog-pin" ? tr("The desktop and CLI have different metric catalogs. Update both before continuing.")
        : e === "withdrawn" || e === "revoked" ? blockedMessage(e)
        : e === "invalid" || e === "input" ? tr("Check the module file, version and fingerprint.")
        : e === "busy" ? tr("Another module operation is in progress. Try again shortly.")
        : e === "execution" ? tr("The module could not produce a valid result.")
        : write ? tr("Change unconfirmed. Refresh the list before continuing.")
        : tr("Executable metrics require a compatible local Zerus CLI on Linux or macOS."));
    } finally { setBusy(false); }
  }
  const [loading, setLoading] = createSignal(true);
  const refresh = async () => {
    await execute(async () => { setInventory(await wasmMetrics.list()); });
    setLoading(false);
  };
  onMount(refresh);
  const installed = (id: string) => inventory()?.packages.find(p => p.id === id);
  const offers = () => inventory()?.releases.filter(r => {
    const current = installed(r.id);
    return r.state === "available" && (!current || newer(r, current));
  });
  const reviewOffer = (offer: Release) => {
    if (busy() || review() || document.querySelector("dialog[open]")) return;
    const current = installed(offer.id);
    if (current && !newer(offer, current)) {
      setError(current.digest === offer.digest ? tr("This version is already installed.") : tr("Choose a newer version of this module."));
      return;
    }
    setError("");
    setReview({ action: current ? "update" : "install", metric: offer, offer });
  };
  // Match a link once, against this build only. A second activation must
  // never replace a confirmation or queue a new action behind a write.
  let handled: typeof props.request;
  createEffect(() => {
    const request = props.request, snapshot = inventory();
    if (!request || handled === request || loading()) return;
    handled = request;
    if (!snapshot || busy() || review() || document.querySelector("dialog[open]")) return;
    const offer = snapshot.releases.find(r => r.state === "available" && request.anchor === `wasm-${r.id}@${r.digest}`);
    if (offer) reviewOffer(offer);
    else setError(tr("This link does not match an available metric in this build."));
  });
  const select = (blob: File) => execute(async () => {
    if (!blob.size || blob.size > 8192) throw "input";
    const text = await blob.text();
    const metric = await wasmMetrics.check(text);
    if (!alive || document.querySelector("dialog[open]")) return;
    const old = installed(metric.id);
    if (old && !newer(metric, old)) { setError(tr("Choose a newer version of this module.")); return; }
    setReview({ action: old ? "update" : "install", text, metric });
  });
  const apply = (change: Change) => {
    const current = inventory();
    if (!current || busy() || (change.action === "enable" && extensionsPaused())) return;
    setReview(undefined);
    void execute(async () => { setInventory(await wasmMetrics.apply(current, change)); }, true);
  };
  return <section class="wasm-metrics" aria-busy={busy()}>
    <header>
      <h3>{tr("Executable metrics")}</h3>
      <div class="wm-tools">
        <Show when={inventory()}>
          <button type="button" class="btn small" disabled={busy()} onClick={() => file.click()}>{tr("Review a module file…")}</button>
        </Show>
        <button type="button" class="btn small" disabled={busy()} onClick={refresh}><Icon name="refresh-cw" size={14} />{tr("Refresh")}</button>
      </div>
    </header>
    <p>{tr("Run a local WebAssembly module with two numbers you enter. It has no access to messages, files or the network.")}</p>
    <input type="file" accept=".json,application/json" hidden ref={file} onChange={event => {
      const blob = event.currentTarget.files?.[0];
      event.currentTarget.value = "";
      if (blob && inventory()) void select(blob);
    }} />
    <Show when={error()}><p role="alert">{error()}</p></Show>
    <Show when={extensionsPaused()}><p role="status">{tr("Paused for diagnostics")}</p></Show>
    <Show when={inventory()?.packages.length === 0 && !offers()?.length}><p>{tr("No executable metrics installed. Choose a JSON package prepared with hgs extension wasm pack.")}</p></Show>
    <For each={inventory()?.packages}>{item =>
      <article>
        <header>
          <MetricName metric={item} release={inventory()?.releases.find(r => r.digest === item.digest && r.id === item.id)} />
          <span class="wm-state" classList={{ active: item.enabled && !item.blocked, blocked: !!item.blocked }}>{item.blocked === "withdrawn" ? tr("Withdrawn") : item.blocked === "revoked" ? tr("Revoked") :
            item.enabled ? tr("Enabled") : tr("Disabled")}</span>
        </header>
        <p>{access(item)}</p>
        <Show when={item.blocked}>{reason => <p role="status">{blockedMessage(reason())}</p>}</Show>
        <Show when={item.enabled && !item.blocked}><Calculator item={item} busy={busy()} execute={execute} /></Show>
        {fingerprint(item)}
        <div class="set-actions">
          <Show when={!item.blocked || item.enabled}>
            <button type="button" class="btn small" disabled={busy() || (!item.enabled && extensionsPaused())}
              onClick={() => item.enabled ? apply({ action: "disable", metric: item }) : setReview({ action: "enable", metric: item })}>
              {item.enabled ? tr("Disable") : tr("Enable")}
            </button>
          </Show>
          <button type="button" class="btn small" disabled={busy()} onClick={() => setReview({ action: "remove", metric: item })}>{tr("Remove")}</button>
        </div>
      </article>
    }</For>
    <Show when={offers()?.length}>
      <h4>{tr("Included with Zerus")}</h4>
      <div class="wm-offers">
        <For each={offers()}>{offer =>
          <article>
            <MetricName metric={offer} release={offer} />
            <p>{access(offer)}</p>
            <button type="button" class="btn small" disabled={busy()} onClick={() => reviewOffer(offer)}>
              {installed(offer.id) ? tr("Review update") : tr("Review installation")}
            </button>
          </article>
        }</For>
      </div>
    </Show>
    <Show when={inventory()?.releases.length}>
      <details class="wm-history"><summary>{tr("Release history")}</summary>
        <For each={inventory()?.releases.slice().reverse()}>{r =>
          <details>
            <summary><bdi>{r.id}</bdi> {r.version} — {r.state === "available" ? tr("Available") :
              r.state === "withdrawn" ? tr("Withdrawn") : r.state === "revoked" ? tr("Revoked") : tr("Archived")}</summary>
            <p>{access(r)}</p>
            {fingerprint(r)}
          </details>
        }</For>
      </details>
    </Show>
    <Show when={review()} keyed>{change => <Review change={change}
      old={inventory()?.packages.find(p => p.id === change.metric.id)} close={() => setReview(undefined)} apply={() => apply(change)} />}</Show>
  </section>;
}
