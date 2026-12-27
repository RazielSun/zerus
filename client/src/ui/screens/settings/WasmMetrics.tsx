import { For, Show, createSignal, onCleanup, onMount } from "solid-js";
import { extensionsPaused } from "../../../extensions/diagnostics";
import { wasmMetrics, type Change, type InstalledMetric, type Inventory, type Metric } from "../../../extensions/wasmMetrics";
import { tr } from "../../../i18n";
import { Icon } from "../../lib/icons";
import { TextInput } from "../../lib/TextField";
import "../../styles/wasm-metrics.css";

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
    <div class="dlg-head"><h2 id="wm-head">{tr("Executable metric")}</h2></div>
    <div class="dlg-body">
      <strong><bdi>{metric.id}</bdi> {action === "update" && props.old ? props.old.version + " → " : ""}{metric.version}</strong>
      <Show when={action === "update" && props.old && props.old.grant !== metric.grant}>
        <p>{tr("Previous inputs")}</p><p>{access(props.old!)}</p>
      </Show>
      <p>{access(metric)}</p>
      <p>{remove ? tr("Remove this module and its local settings?") :
        action === "install" || action === "update"
          ? tr("Only install code from a source you trust. Check the fingerprint with the author. Installation and updates leave the module disabled.")
          : tr("Enabling this module lets you run it manually. No session data is read automatically.")}</p>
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
export function WasmMetrics() {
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
      if (write || e === "stale") setInventory(undefined);
      setError(e === "stale" ? tr("The package changed. Refresh and review it again.")
        : e === "invalid" || e === "input" ? tr("Check the module file, version and fingerprint.")
        : e === "busy" ? tr("Another module operation is in progress. Try again shortly.")
        : e === "execution" ? tr("The module could not produce a valid result.")
        : write ? tr("Change unconfirmed. Refresh the list before continuing.")
        : tr("Executable metrics require a compatible local Zerus CLI on Linux or macOS."));
    } finally { setBusy(false); }
  }
  const refresh = () => execute(async () => { setInventory(await wasmMetrics.list()); });
  onMount(refresh);
  const select = (blob: File) => execute(async () => {
    if (!blob.size || blob.size > 8192) throw "input";
    const text = await blob.text();
    const metric = await wasmMetrics.check(text);
    if (!alive || document.querySelector("dialog[open]")) return;
    const old = inventory()?.packages.find(p => p.id === metric.id);
    if (old) {
      const current = old.version.split(".").map(Number);
      const delta = metric.version.split(".").map((n, i) => Number(n) - current[i]).find(n => n !== 0);
      if (!delta || delta < 0) { setError(tr("Choose a newer version of this module.")); return; }
    }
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
      <button type="button" class="btn small" disabled={busy()} onClick={refresh}><Icon name="refresh-cw" size={14} />{tr("Refresh")}</button>
    </header>
    <p>{tr("Run a local WebAssembly module with two numbers you enter. It has no access to messages, files or the network.")}</p>
    <input type="file" accept=".json,application/json" hidden ref={file} onChange={event => {
      const blob = event.currentTarget.files?.[0];
      event.currentTarget.value = "";
      if (blob && inventory()) void select(blob);
    }} />
    <Show when={inventory()}>
      <button type="button" class="btn small" disabled={busy()} onClick={() => file.click()}>{tr("Review a module file…")}</button>
    </Show>
    <Show when={error()}><p role="alert">{error()}</p></Show>
    <Show when={extensionsPaused()}><p role="status">{tr("Paused for diagnostics")}</p></Show>
    <Show when={inventory()?.packages.length === 0}><p>{tr("No executable metrics installed. Choose a JSON package prepared with hgs extension wasm pack.")}</p></Show>
    <For each={inventory()?.packages}>{item =>
      <article>
        <header><strong><bdi>{item.id}</bdi> {item.version}</strong>
          <span>{item.enabled ? tr("Enabled") : tr("Disabled")}</span>
        </header>
        <p>{access(item)}</p>
        <Show when={item.enabled}><Calculator item={item} busy={busy()} execute={execute} /></Show>
        {fingerprint(item)}
        <div class="set-actions">
          <button type="button" class="btn small" disabled={busy() || (!item.enabled && extensionsPaused())}
            onClick={() => item.enabled ? apply({ action: "disable", metric: item }) : setReview({ action: "enable", metric: item })}>
            {item.enabled ? tr("Disable") : tr("Enable")}
          </button>
          <button type="button" class="btn small" disabled={busy()} onClick={() => setReview({ action: "remove", metric: item })}>{tr("Remove")}</button>
        </div>
      </article>
    }</For>
    <Show when={review()} keyed>{change => <Review change={change}
      old={inventory()?.packages.find(p => p.id === change.metric.id)} close={() => setReview(undefined)} apply={() => apply(change)} />}</Show>
  </section>;
}
