import { For, Show, createSignal } from "solid-js";
import { tr, uiLanguage } from "../../../i18n";
import type { Comparison, Device, FleetReport } from "../../../extensions/fleet";
import { permissionLabel } from "../../../extensions/permissionLabels";
import { Dropdown } from "../../lib/Dropdown";
import { Icon } from "../../lib/icons";

function time(seconds: number) {
  return new Date(seconds * 1000).toLocaleString(uiLanguage(), { dateStyle: "short", timeStyle: "short" });
}

function difference(status: Comparison["status"]) {
  switch (status) {
    case "missing": return tr("Not installed");
    case "older": return tr("Older version installed");
    case "newer": return tr("Newer version installed");
    case "disabled": return tr("Disabled");
    case "different": return tr("Different package fingerprint");
    case "publisherMismatch": return tr("Publisher key not confirmed");
    case "incompatible": return tr("Newer API required");
    case "withdrawn": return tr("Withdrawn");
    case "blocked": return tr("Installed copy blocked");
    case "targetBlocked": return tr("Requested copy blocked");
    case "permissions": return tr("Permissions differ");
    case "match": return tr("Matches");
  }
}

function explanation(device: Device) {
  switch (device.reason) {
    case "unsupportedClient": return tr("Only a desktop client can report installed packages.");
    case "unavailable": return tr("No snapshot received.");
    case "wrongDevice": return tr("The snapshot belongs to another device.");
    case "invalidOrUnsupportedSnapshot": return tr("Unreadable snapshot. Export it again with a current desktop.");
    case "clock": return tr("Check the clock on this device.");
    case "stale": return tr("Snapshot too old. Request a new one.");
    case "capacity": return tr("Not enough free package slots.");
    case "incident": return tr("Check blocked and withdrawn copies before proceeding.");
    case "incompatible": return tr("Some installed packages need different APIs.");
    case "conflict": return tr("Review versions, permissions and publisher keys.");
    case null: return device.state === "match" ? tr("All requested packages match.") :
      tr("Packages to review: %1", device.packages?.filter(p => p.status !== "match").length ?? 0);
    default: return tr("Could not verify this device.");
  }
}

function InstalledInfo(props: { item: NonNullable<Comparison["installed"]> }) {
  const item = props.item;
  return <>
    <p>{tr("Installed version: %1", item.version)} — {item.enabled ? tr("Enabled") : tr("Disabled")}</p>
    <Show when={item.blocked}><p class="ef-warn">{tr("Installed copy blocked")}</p></Show>
    <Show when={item.withdrawn}><p class="ef-warn">{tr("Withdrawn")}</p></Show>
    <Show when={!item.compatible}><p class="ef-warn">{tr("Newer API required")}</p></Show>
    <Show when={item.rollbackWithdrawn}><p class="ef-warn">{tr("The publisher withdrew rollback version %1.", item.rollbackVersion!)}</p></Show>
    <Show when={item.rollbackBlocked}><p class="ef-warn">{tr("Rollback to %1 is blocked.", item.rollbackVersion!)}</p></Show>
    <details>
      <summary>{tr("Installed package details")}</summary>
      <For each={item.permissions}>{name => <p>{permissionLabel(name)}</p>}</For>
      <code dir="ltr">SHA-256 {item.digest}</code>
      <Show when={item.publisherKey}>{key => <><p>{tr("Publisher key")}</p><code dir="ltr">{key()}</code></>}</Show>
      <Show when={item.rollbackDigest}>{digest => <><p>{tr("Rollback copy: %1", item.rollbackVersion!)}</p>
        <code dir="ltr">SHA-256 {digest()}</code></>}</Show>
    </details>
  </>;
}

function DeviceRow(props: { device: Device; report: FleetReport; local: boolean }) {
  const [open, setOpen] = createSignal(false);
  const d = props.device;
  const title = () => props.local ? tr("This computer") : d.device;
  const status = () => d.state === "hold" ? tr("On hold") : d.state === "review" ? tr("Needs review") : tr("Matches");
  const heading = <><span class="ef-title"><strong><bdi>{title()}</bdi></strong>
    <Show when={!props.local}><span><bdi>{d.group}</bdi> — <bdi>{d.client === "desktop" ? tr("Desktop") : d.client}</bdi></span></Show>
    <Show when={d.capturedAt}>{at => <time>{time(at())}</time>}</Show></span>
    <span class="ef-reason">{explanation(d)}</span>
    <span class="ef-badge" data-status={d.state}>{status()}</span></>;
  return <article class="ef-device" data-identity={d.device}>
    <Show when={d.packages} fallback={<div class="ef-line">{heading}</div>}>{items =>
      <details onToggle={e => setOpen(e.currentTarget.open)}>
        <summary class="ef-line">{heading}<Icon name="chevron-down" size={16} /></summary>
        <Show when={open()}>
          <p class="ef-check">{d.incidentCheckedAt ? tr("Last safety decision check: %1", time(d.incidentCheckedAt)) :
            tr("No safety journal reported.")}</p>
          <For each={items()}>{p =>
            <div class="ef-package">
              <strong><bdi>{p.id}</bdi></strong>
              <span classList={{ "ef-warn": p.status !== "match" }}>{difference(p.status)}</span>
              <p>{tr("Requested version: %1", p.desiredVersion)}</p>
              <details>
                <summary>{tr("Profile requirements")}</summary>
                <For each={p.desiredPermissions}>{name => <p>{permissionLabel(name)}</p>}</For>
                <code dir="ltr">SHA-256 {p.desiredDigest}</code>
                <Show when={props.report.publisherPins[p.id]}>{key => <><p>{tr("Required publisher key")}</p><code dir="ltr">{key()}</code></>}</Show>
              </details>
              <Show when={p.installed}>{item => <InstalledInfo item={item()} />}</Show>
            </div>
          }</For>
          <Show when={d.extra?.length}>
            <h5>{tr("Other packages on this device")}</h5>
            <For each={d.extra}>{item => <div class="ef-package">
              <strong><bdi>{item.id}</bdi></strong><InstalledInfo item={item} />
            </div>}</For>
          </Show>
        </Show>
      </details>
    }</Show>
  </article>;
}

export function FleetResults(props: {
  report: FleetReport; local: boolean; busy: boolean;
  show(page: number, group: string | null): void;
}) {
  const r = () => props.report;
  const groups = () => Object.entries(r().groups);
  const counts = () => r().pageCounts;
  return <section class="ef-results" aria-label={tr("Device comparison")}>
    <header>
      <div>
        <h4>{r().pilot ? tr("Pilot group preview") : tr("Comparison results")}</h4>
        <p>{tr("Checked %1", time(r().evaluatedAt))}</p>
      </div>
      <Show when={!props.local && groups().length > 0}>
        <Dropdown class="field set-select" aria-label={tr("Pilot group")} disabled={props.busy}
          value={r().pilot ?? ""} options={[
            { value: "", label: tr("All devices (%1)", groups().reduce((n, [, size]) => n + size, 0)) },
            ...groups().map(([name, size]) => ({ value: name, label: size > 16 ?
              tr("%1 (%2, over pilot limit)", name, size) : tr("%1 (%2)", name, size), disabled: size > 16 })),
          ]} onChange={group => props.show(1, group || null)} />
      </Show>
    </header>
    <Show when={!props.local}>
      <p>{tr("These files do not verify device identity. Confirm the source of each snapshot.")}</p>
    </Show>
    <div class="ef-counts" role="status">
      <strong>{tr("Devices %1–%2 of %3", (r().page - 1) * 16 + 1, (r().page - 1) * 16 + r().devices.length, r().selected)}</strong>
      <Show when={r().selected > 16}><span>{tr("On this page")}</span></Show>
      <span>{tr("Matching: %1", counts().match)}</span>
      <span>{tr("Review: %1", counts().review)}</span>
      <span>{tr("On hold: %1", counts().hold)}</span>
    </div>
    <For each={r().devices}>{device => <DeviceRow device={device} report={r()} local={props.local} />}</For>
    <Show when={r().selected > 16}>
      <footer>
        <button type="button" class="btn small" disabled={props.busy || r().page === 1}
          onClick={() => props.show(r().page - 1, null)}><Icon name="chevron-left" size={14} />{tr("Previous page")}</button>
        <span>{tr("Page %1 of %2", r().page, Math.ceil(r().selected / 16))}</span>
        <button type="button" class="btn small" disabled={props.busy || !r().nextPage}
          onClick={() => props.show(r().page + 1, null)}>{tr("Next page")}<Icon name="chevron-right" size={14} /></button>
      </footer>
    </Show>
  </section>;
}
