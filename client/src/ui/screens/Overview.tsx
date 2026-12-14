import { Index, Show, createMemo, createSignal } from "solid-js";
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
import { CenteredPage } from "../components/CenteredPage";
import { flag, setSetting } from "../../store/settings";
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

/** Attention & in progress lists main sessions only unless the person asks for sub-sessions too (owner 2026-11-07). */
const withSubSessions = () => flag("client/overviewSubSessions");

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
    <CenteredPage page="overview" scroller={el => { scroller = el; }}>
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
    </CenteredPage>
  );
}
