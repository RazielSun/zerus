import { Index, Show, createMemo, createSignal, onCleanup } from "solid-js";
import { tr } from "../../i18n";
import { useNow } from "../../store/latest";
import { Icon } from "../lib/icons";
import { MachineTile } from "../components/MachineTile";
import { MachineBadge } from "../sessions/SessionCard";
import { parentKeyOf } from "../sessions/model";
import { plainComputers, plainRows } from "../../store/catalog";
import { machineCards, requestMachine } from "../../store/machines";
import { createOverview, mainSessions, type MachineCardModel, type OverviewStats } from "../../store/overview";
import { favorite } from "../../store/favorites";
import { setMachineFilter, setPage, setProjectFilter, setAccountFilter, setFolderFilter, setStateFilter, type StateFilter } from "../../store/ui";
import { flag, num, setSetting } from "../../store/settings";
import { machineKey } from "./machines-ui";
import { level, loadTip, machineFigures, sampleNote, sampleTip, sessionsLabel } from "./overview-ui";
import { OverviewDialog } from "./OverviewDialog";
import { OverviewLimits, overviewLimits } from "./OverviewLimits";
import { OverviewSessions } from "./OverviewSessions";
import { Pager } from "../usage/Pager";
import "../usage/usage.css";
import "./overview.css";

function sessions(filter: StateFilter, machine?: string) {
  setMachineFilter(machine ? [machine] : []);
  setProjectFilter([]);
  setAccountFilter([]);
  setFolderFilter(undefined);
  setStateFilter(filter);
  setPage("sessions");
}

function MachineCard(p: { m: MachineCardModel; stats: OverviewStats; now: number; open(): void }) {
  const counts = () => p.stats.per[p.m.computer] ?? { sessions: 0, attention: 0 };
  const figures = createMemo(() => machineFigures(p.m.meta));
  const connection = () => p.m.connection;
  const note = () => sampleNote(p.m.meta, connection(), p.now);
  return <button class="ov-mcard" title={[p.m.name, connection().text, sessionsLabel(counts().sessions, counts().attention), note(), note() ? sampleTip(connection()) : ""].filter(Boolean).join("\n")} onClick={p.open}>
    <span class="ov-mtop">
      <MachineTile os={p.m.platform} state={connection().tile} size={26} />
      <MachineBadge alias={p.m.name} computer={p.m.computer} />
      <span class="ov-local ell">{connection().fresh && note() || (p.m.local ? tr("This machine") : "")}</span>
      <span class="grow" />
      <span class="ell" classList={{ "ov-warn": !connection().fresh }}>{connection().fresh ? sessionsLabel(counts().sessions, 0) : connection().text}</span>
      <Icon name="chevron-right" size={13} />
    </span>
    <Show when={connection().fresh} fallback={
      <span class="ov-offline"><span class="ell">{note()}</span><span class="ell">{sessionsLabel(counts().sessions, 0)}</span></span>
    }>
      <span class="ov-meters">
        <Index each={figures()}>{f =>
          <span class="ov-metric" data-level={level(f().percent, true)} title={[f().detail, f().tip, f().percent === undefined ? "" : loadTip(f().percent, true), note()].filter(Boolean).join("\n")}>
            {f().label}<b class="tabular ell">{f().value}</b>
            <Show when={f().percent !== undefined}>
              <span class="ov-track"><i style={{ transform: `scaleX(${Math.max(0, Math.min(1, f().percent! / 100))})` }} /></span>
            </Show>
          </span>
        }</Index>
      </span>
    </Show>
  </button>;
}

function MachineDetails(p: { m: MachineCardModel; stats: OverviewStats; now: number; close(): void }) {
  return <OverviewDialog title={p.m.name} close={p.close}>
    <div class="dlg-body">
      <div class="ov-mtop"><MachineTile os={p.m.platform} state={p.m.connection.tile} size={26} />
        <MachineBadge alias={p.m.name} computer={p.m.computer} />{p.m.connection.text}
        <span class="grow" />{sampleNote(p.m.meta, p.m.connection, p.now)}
      </div>
      <Show when={p.m.connection.fresh}><Index each={machineFigures(p.m.meta)}>{f =>
        <div class="ov-fact"><b>{f().label}</b><span>{f().value}</span><span class="muted">{f().detail || f().tip}</span></div>
      }</Index></Show>
    </div>
    <div class="dlg-foot">
      <button class="btn" onClick={() => { requestMachine(machineKey(p.m.computer)); setPage("machines"); }}>{tr("Machine settings")}</button>
      <button class="btn primary" title={p.m.connection.fresh ? tr("View sessions on %1", p.m.name) : tr("View last known sessions on %1", p.m.name)}
        onClick={() => sessions("all", p.m.filter)}>{sessionsLabel(p.stats.per[p.m.computer]?.sessions ?? 0, p.stats.per[p.m.computer]?.attention ?? 0)}</button>
    </div>
  </OverviewDialog>;
}

// A centred column like Activity: both edges drag together, double-click
// returns to the default. The width is Settings > Appearance > Overview width
// (client/overviewWidth, client/overviewFullWidth); a drag shows it live and
// stores it once, when the pointer lets go.
const OVERVIEW = { min: 720, max: 2400, edge: 12, fallback: 1200 } as const;
const clampWidth = (width: number) => Math.round(Math.max(OVERVIEW.min, Math.min(OVERVIEW.max, width)));
const [dragWidth, setDragWidth] = createSignal<number | undefined>();
const overviewWidth = () => dragWidth() ?? clampWidth(num("client/overviewWidth"));
const overviewFullWidth = () => flag("client/overviewFullWidth");
/** Attention & in progress lists main sessions only unless the person asks for sub-sessions too (owner 2026-11-07). */
const withSubSessions = () => flag("client/overviewSubSessions");
/** Stores a width once, and only when it differs from the stored one. */
function storeOverviewWidth(width: number) {
  setDragWidth(undefined);
  const next = clampWidth(width);
  if (next !== clampWidth(num("client/overviewWidth"))) void setSetting("client/overviewWidth", next);
}

function OverviewEdge(props: { right?: boolean }) {
  const [dragging, setDragging] = createSignal(false);
  // A drag cut off (capture lost, the page switched) leaves the stored width.
  const endDrag = () => { if (dragging()) { setDragging(false); setDragWidth(undefined); } };
  onCleanup(endDrag);
  let origin = 0, start = 0, widest = 0;
  return (
    <div class="col-edge ov-edge" classList={{ right: props.right, dragging: dragging() }} role="separator" aria-orientation="vertical" tabindex="0"
      aria-label={tr("Overview width")} aria-valuemin={OVERVIEW.min} aria-valuemax={OVERVIEW.max} aria-valuenow={overviewWidth()}
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        e.preventDefault();
        const el = e.currentTarget;
        el.setPointerCapture(e.pointerId);
        origin = e.clientX;
        start = el.parentElement!.getBoundingClientRect().width;
        widest = (el.closest(".ov-page") as HTMLElement).clientWidth - 2 * OVERVIEW.edge;
        setDragging(true);
      }}
      onPointerMove={(e) => {
        if (!dragging()) return;
        const distance = (e.clientX - origin) * (props.right ? 1 : -1);
        setDragWidth(clampWidth(Math.min(widest, start + 2 * distance)));
      }}
      onPointerUp={() => {
        if (!dragging()) return;
        setDragging(false);
        // A click without movement stores nothing.
        const moved = dragWidth();
        if (moved !== undefined) storeOverviewWidth(moved);
      }}
      onPointerCancel={endDrag}
      onLostPointerCapture={endDrag}
      onDblClick={() => storeOverviewWidth(OVERVIEW.fallback)}
      onKeyDown={(e) => {
        if (e.key === "ArrowLeft" || e.key === "ArrowRight") { e.preventDefault(); storeOverviewWidth(overviewWidth() + ((e.key === "ArrowRight") === !!props.right ? 40 : -40)); }
        else if (e.key === "Home") { e.preventDefault(); storeOverviewWidth(OVERVIEW.fallback); }
      }} />
  );
}


export function OverviewScreen() {
  let scroller!: HTMLDivElement;
  const ov = createOverview(plainRows, plainComputers, () => machineCards);
  const now = useNow(15_000);
  const limits = overviewLimits(now);
  // Only plain rows participate in grouping. The bounded preview subscribes
  // to the reactive catalog rows it actually mounts.
  const main = createMemo(() => new Set(mainSessions(ov.live(), plainRows(), parentKeyOf(), favorite).map(row => row.key)));
  const groups = createMemo(() => withSubSessions() ? ov.bands() : ov.bands().map(group => group.filter(s => main().has(s.key))));
  const online = () => ov.cards().filter(m => m.connection.fresh).length;
  const [collapsed, collapse] = createSignal(false);
  const [offset, setOffset] = createSignal(0);
  const [detail, inspect] = createSignal<string>();
  const machine = () => ov.cards().find(m => m.computer === detail());
  const size = 3;
  const start = () => Math.min(offset(), Math.max(0, Math.ceil(ov.cards().length / size) - 1) * size);
  const visible = createMemo(() => ov.cards().slice(start(), start() + size));
  return (
    <div class="su-page ov-page" ref={scroller}>
      <div class="ov-content" classList={{ full: overviewFullWidth() }} style={{ "--ovw": `${overviewWidth()}px` }}>
        <Show when={!overviewFullWidth()}><OverviewEdge /><OverviewEdge right /></Show>
        <div class="ov-layout">
          <header class="su-head ov-top">
            <h1>{tr("Overview")}</h1>
            <div class="ov-machines">
              <Show when={ov.cards().length}>
                <button aria-controls="ov-shelf" aria-expanded={!collapsed()} onClick={() => collapse(!collapsed())}>
                  {tr("Machines")} <Icon name={collapsed() ? "chevron-right" : "chevron-down"} size={14} />
                </button>
              </Show>
              <button class="su-link" classList={{ "ov-warn": online() < ov.cards().length }} onClick={() => setPage("machines")}
                title={tr("Machines online")}>{tr("%1 / %2 online", online(), ov.cards().length)} <Icon name="chevron-right" size={14} /></button>
              <Show when={ov.cards().length > size && !collapsed()}>
                <Pager count={ov.cards().length} at={start()} size={size} move={setOffset} />
              </Show>
            </div>
            <span class="grow" />
            <button class="ov-shortcut" onClick={() => limits.show(limits.risk() ? "risk" : "all")}>
              <Icon name="accounts" size={15} />{limits.risk() ? tr("%1 at risk", limits.risk()) : tr("Account limits")}
            </button>
            <button onClick={() => sessions("active")}><Icon name="zap" size={14} />{tr("Active")} <b>{ov.stats().active}</b></button>
            <button onClick={() => sessions("all")}>{tr("All sessions")} <b>{ov.stats().all}</b><Icon name="chevron-right" size={14} /></button>
          </header>
          <div class="ov-shelf" id="ov-shelf" inert={collapsed() || !visible().length}>
            <div><div class="ov-mgrid" data-count={Math.min(ov.cards().length, size)}>
              <Index each={visible()}>{m => <MachineCard m={m()} now={now()} stats={ov.stats()} open={() => inspect(m().computer)} />}</Index>
            </div></div>
          </div>
          <OverviewSessions groups={groups()} now={now()} scroller={() => scroller} expanded={withSubSessions()}
            extra={ov.live().length - main().size} scope={value => void setSetting("client/overviewSubSessions", value)} />
          <OverviewLimits model={limits} />
        </div>
        <Show when={machine()}>{m => <MachineDetails m={m()} stats={ov.stats()} now={now()} close={() => inspect(undefined)} />}</Show>
      </div>
    </div>
  );
}
