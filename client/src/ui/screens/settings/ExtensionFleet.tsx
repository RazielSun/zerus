import { Show, createMemo, createSignal, onCleanup } from "solid-js";
import { tr } from "../../../i18n";
import { fleetFiles, fleetReport, saveDevice, type FleetReport } from "../../../extensions/fleet";
import { packages, validPackageLabel } from "../../../extensions/packages";
import { savedProfiles } from "../../../extensions/profileManager";
import { Dropdown } from "../../lib/Dropdown";
import { TextInput } from "../../lib/TextField";
import { Icon } from "../../lib/icons";
import { FleetResults } from "./FleetResults";
import "../../styles/extension-fleet.css";

function reportError(reason: unknown) {
  switch (reason) {
    case "profile": return tr("Choose an exported profile with packages. Kits and settings-only profiles cannot be compared.");
    case "group": return tr("Choose a group of 1 to 16 devices.");
    case "fleet": return tr("Choose one device list or individual snapshots with unique names.");
    case "input": return tr("Check the files. A profile can be up to 16 KiB and device data up to 4 MiB.");
    case "busy": return tr("Another comparison is in progress. Try again shortly.");
    case "storage": return tr("Could not read the local packages. Check My extensions.");
    case "digest_mismatch": return tr("The comparison changed. Start again from the first page.");
    default: return tr("Could not compare packages. Check the files and try again.");
  }
}

function SnapshotExport() {
  const [device, setDevice] = createSignal("");
  const [saving, setSaving] = createSignal(false);
  const [status, setStatus] = createSignal("");
  const valid = () => validPackageLabel(device());
  async function save() {
    const rev = packages.snapshot()?.revision;
    if (rev === undefined || !valid() || saving()) return;
    setSaving(true);
    setStatus("");
    try {
      if (await saveDevice(device(), rev) === true) setStatus(tr("Device snapshot saved."));
    } catch { setStatus(tr("Could not save this snapshot. Check the packages and try again.")); }
    finally { setSaving(false); }
  }
  return <details class="ef-export">
    <summary><Icon name="download" size={15} />{tr("Export this device")}<Icon name="chevron-down" size={14} /></summary>
    <p>{tr("Only share with a trusted administrator. The file includes package IDs, versions, permissions, fingerprints, publisher keys and safety blocks. It excludes accounts and sessions.")}</p>
    <label for="ef-alias">{tr("Device alias")}</label>
    <div class="ef-controls">
      <TextInput id="ef-alias" class="field" placeholder="desk-a" autocomplete="off" spellcheck={false} maxlength={40}
        value={device()} disabled={saving()} aria-describedby="ef-hint" aria-invalid={!!device() && !valid()}
        onInput={e => { setDevice(e.currentTarget.value); setStatus(""); }} />
      <button type="button" class="btn small" disabled={!valid() || !packages.snapshot() || saving() || packages.saving()}
        onClick={() => void save()}>{tr("Save snapshot…")}</button>
    </div>
    <p id="ef-hint">{tr("Use a unique alias up to 40 characters. Start with a lowercase English letter. Use digits and internal hyphens if needed.")}</p>
    <Show when={status()}><p role="status">{status()}</p></Show>
  </details>;
}

export function ExtensionFleet(props: { profiles(): void }) {
  const saved = createMemo(() => (savedProfiles() ?? []).filter(p => p.schema === 2));
  const [selected, setSelected] = createSignal<string>();
  const current = () => saved().find(p => p.name === selected()) ?? saved()[0];
  const [imported, setImported] = createSignal<{ name: string; text?: string; error?: string }>();
  const [source, setSource] = createSignal<{ label: string; files?: string[]; error?: string }>();
  const [error, setError] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const [result, setResult] = createSignal<{ report: FleetReport; profile: string }>();
  const profile = createMemo(() => imported() ? imported()?.text : JSON.stringify(current()));
  const stale = () => {
    const last = result();
    return !!last && (profile() !== last.profile ||
      (!source() && last.report.devices[0].revision !== packages.snapshot()?.revision));
  };
  let profileFile!: HTMLInputElement, devices!: HTMLInputElement;
  let active = true;
  onCleanup(() => { active = false; });
  function clear() { setError(""); setResult(undefined); }
  async function picked(input: HTMLInputElement, isProfile: boolean) {
    const list = Array.from(input.files ?? []);
    input.value = "";
    if (!list.length || busy()) return;
    clear();
    setBusy(true);
    const label = list.length === 1 ? list[0].name : tr("Snapshot files: %1", list.length);
    try {
      const files = await fleetFiles(list, isProfile);
      if (!active) return;
      if (isProfile) setImported({ name: list[0].name, text: files[0] });
      else setSource({ label, files });
    } catch (reason) {
      if (!active) return;
      const error = reason === "input" ? reportError(reason) : tr("Could not read the selected files as UTF-8.");
      if (isProfile) setImported({ name: label, error });
      else setSource({ label, error });
    } finally { if (active) setBusy(false); }
  }
  async function compare(page = 1, group: string | null = null) {
    const text = profile();
    if (!text || source()?.error || busy()) return;
    const previous = result()?.report;
    setBusy(true);
    setError("");
    try {
      const report = await fleetReport({ profile: text, files: source()?.files ?? null, page, group,
        pin: page > 1 ? previous?.sha256 ?? null : null });
      if (active) setResult({ report, profile: text });
    } catch (reason) {
      if (active) { setResult(undefined); setError(reportError(reason)); }
    } finally { if (active) setBusy(false); }
  }
  return <section class="ef-panel" aria-label={tr("Device comparison")}>
    <header>
      <h3>{tr("Compare packages across devices")}</h3>
      <p>{tr("Check package versions and permissions against a profile. No devices are contacted or changed.")}</p>
    </header>
    <div class="ef-form" aria-busy={busy()}>
      <input type="file" hidden ref={profileFile} accept=".json,application/json" onChange={e => void picked(e.currentTarget, true)} />
      <input type="file" hidden multiple ref={devices} accept=".json,application/json" onChange={e => void picked(e.currentTarget, false)} />
      <div class="ef-field">
        <strong>{tr("Package profile")}</strong>
        <div class="ef-controls">
          <Show when={!imported()} fallback={<span class="ef-file"><bdi>{imported()?.name}</bdi>
            <button type="button" class="icon-btn" disabled={busy()} aria-label={tr("Clear profile file")}
              onClick={() => { clear(); setImported(undefined); }}><Icon name="x" size={15} /></button></span>}>
            <Show when={saved().length} fallback={
              <button type="button" class="btn small" disabled={busy()} onClick={props.profiles}>{tr("Create profile…")}</button>}>
              <Dropdown class="field set-select" aria-label={tr("Package profile")} disabled={busy()}
                value={current()?.name ?? ""} options={saved().map(p => ({ value: p.name, label: p.name }))}
                onChange={v => { clear(); setSelected(v); }} />
            </Show>
          </Show>
          <button type="button" class="btn small" disabled={busy()} onClick={() => profileFile.click()}>{tr("Open profile…")}</button>
        </div>
        <Show when={imported()?.error}><p class="ef-warn" role="alert">{imported()?.error}</p></Show>
        <Show when={!profile() && !imported()}><p>{tr("Save a profile that includes packages or open an exported profile file.")}</p></Show>
      </div>
      <div class="ef-field">
        <strong>{tr("Devices")}</strong>
        <div class="ef-controls">
          <Show when={source()} fallback={<span class="ef-file"><Icon name="monitor" size={16} />{tr("This computer")}</span>}>
            {current => <span class="ef-file"><bdi>{current().label}</bdi>
              <button type="button" class="icon-btn" aria-label={tr("Use this computer")} disabled={busy()}
                onClick={() => { clear(); setSource(undefined); }}><Icon name="x" size={15} /></button></span>}
          </Show>
          <button type="button" class="btn small" disabled={busy()} onClick={() => devices.click()}>{tr("Open snapshots…")}</button>
        </div>
        <Show when={source()?.error}><p class="ef-warn" role="alert">{source()?.error}</p></Show>
        <p>{tr("Choose snapshots from the last hour or one fleet file with its own age limit.")}</p>
      </div>
      <div class="ef-submit">
        <button type="button" class="btn primary" disabled={!profile() || !!source()?.error || busy()} onClick={() => void compare()}>
          {busy() ? tr("Checking…") : result() ? tr("Compare again") : tr("Compare packages")}</button>
        <Show when={source() || imported()}><button type="button" class="btn small" disabled={busy()}
          onClick={() => { clear(); setSource(undefined); setImported(undefined); }}>{tr("Clear files")}</button></Show>
      </div>
    </div>
    <Show when={error()}><p class="ef-warn" role="alert">{error()}</p></Show>
    <Show when={!stale()} fallback={<p class="ef-warn" role="status">{tr("Packages or profile changed. Compare again.")}</p>}>
      <Show when={result()}>{data =>
        <FleetResults report={data().report} busy={busy()} local={!source()} show={(page, group) => void compare(page, group)} />
      }</Show>
    </Show>
    <SnapshotExport />
  </section>;
}
