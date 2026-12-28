import { For, Show, onMount } from "solid-js";
import { Icon } from "../lib/icons";
import { ZerusLogo } from "./ZerusLogo";
import { page, setPage, counts, setMenu, logoMotion } from "../../store/ui";
import { markAllEntry } from "../sessions/mark-entries";
import { expandAllCollapsedEntry } from "../sessions/background-menu";
import { windowLayer, setWindowLayer } from "../../store/windowLayer";
import { skin } from "../../skin/runtime";
import { newSessionFromRail } from "../sessions/newsession-view";
import { attentionBadgeText } from "./rail-badge";
import { shortcutTooltip } from "../../store/shortcuts";
import { openAbout } from "../../store/desk";
import { trNoop, tr } from "../../i18n";
import { appBuildInfo, refreshAppBuildInfo } from "../../store/buildInfo";
import { installedAppName, railVersion } from "../screens/settings/about-version";
import { workspaceRail, type RailEntry } from "../../extensions/workspacePages";

// The side screen switcher stays on the side (owner decision 2026-10-27).
// Order follows SessionsWindow: brand -> Overview, New session, Sessions,
// Projects, Machines, Accounts, Analytics, then the preview Teams entries; window pin,
// Settings and the version stay at the bottom.
// Glyphs and the 24px icon size follow tray/src/SessionsWindow.cpp:328-351.

const sessionsTip = () => counts().attention > 0 ? tr("Sessions — %1 need attention", counts().attention) : tr("Sessions");
const ITEMS: RailEntry[] = [
  { id: "sessions", icon: "sessions", label: "Sessions", tip: sessionsTip, command: "go.sessions", badge: () => counts().attention },
  { id: "projects", icon: "projects", label: "Projects", tip: "Projects", command: "go.projects" },
  { id: "machines", icon: "machines", label: "Machines", tip: trNoop("Machines and connection status"), command: "go.machines" },
  { id: "accounts", icon: "accounts", label: "Accounts", tip: trNoop("Agent accounts"), command: "go.accounts" },
  { id: "analytics", icon: "analytics", label: trNoop("Analytics"), tip: trNoop("Analytics"), command: "go.analytics" },
];

export function Rail() {
  onMount(() => { void refreshAppBuildInfo(); });
  const active = (id: string) => page() === id || (id === "accounts" && page() === "account-priority");
  const shown = () => [...ITEMS, ...workspaceRail.filter(item => item.visible())];
  const tooltip = (item: RailEntry) => {
    // The capped Sessions badge keeps its exact count on hover in either rail layout.
    if (labeled() && !(item.id === "sessions" && counts().attention > 0)) return undefined;
    const tip = typeof item.tip === "function" ? item.tip() : tr(item.tip);
    return item.command ? shortcutTooltip(tip, item.command) : tip;
  };
  const labeled = () => skin().layout.rail === "labeled";
  return (
    <nav class="rail" classList={{ labeled: labeled() }} aria-label={tr("Screens")}>
      <button class="rail-brand" aria-label={tr("Overview")} classList={{ on: page() === "dashboard" }} data-tip={shortcutTooltip(tr("Home — %1", installedAppName(appBuildInfo())), "go.overview")} data-tip-pos="right" onClick={() => setPage("dashboard")}>
        <ZerusLogo attention={counts().attention > 0} motion={logoMotion()} size={28} />
        <Show when={labeled()}><span>{tr("Overview")}</span></Show>
      </button>
      <button class="rail-new" aria-label={tr("New session")} data-tip={shortcutTooltip(tr("New session"), "session.new")} data-tip-pos="right" onClick={newSessionFromRail}>
        <Icon name="add" size={24} />
        <Show when={labeled()}><span>{tr("New")}</span></Show>
      </button>
      <For each={shown()}>
        {(item) => (
          <button class="rail-btn" classList={{ on: active(item.id) }} aria-current={active(item.id) ? "page" : undefined}
            aria-label={typeof item.tip === "function" ? item.tip() : tr(item.label)}
            data-tip={tooltip(item)} data-tip-pos="right" onClick={() => setPage(item.id)}
            onContextMenu={(e) => { if (item.id !== "sessions") return; e.preventDefault(); setMenu({ x: e.clientX, y: e.clientY, items: [markAllEntry(), expandAllCollapsedEntry()] }); }}>
            <Icon name={item.icon} size={24} />
            <Show when={item.badge?.()}>{count =>
              <span class="rail-badge" aria-hidden="true">{attentionBadgeText(count())}</span>
            }</Show>
            <Show when={labeled()}><span>{tr(item.label)}</span></Show>
          </button>
        )}
      </For>
      <div class="grow" />
      <button class="rail-btn pin" classList={{ pinned: windowLayer().on }} aria-pressed={windowLayer().on} aria-label={tr("Keep Zerus above other windows")} disabled={!windowLayer().supported}
        data-tip={!windowLayer().supported ? windowLayer().hint : windowLayer().on ? tr("Unpin Zerus") : tr("Keep Zerus above other windows")} data-tip-pos="right"
        onClick={() => void setWindowLayer(!windowLayer().on)}>
        <Icon name={windowLayer().on ? "pinned" : "unpinned"} size={24} />
      </button>
      <button class="rail-btn" aria-label={tr("Settings")} classList={{ on: page() === "settings" }} data-tip={labeled() ? undefined : shortcutTooltip(tr("Settings"), "go.settings")} data-tip-pos="right" onClick={() => setPage("settings")}>
        <Icon name="settings" size={24} />
        <Show when={labeled()}><span>{tr("Settings")}</span></Show>
      </button>
      <button class="rail-version" data-tip={tr("%1\nOpen About", installedAppName(appBuildInfo()))} data-tip-pos="right" onClick={openAbout}>{railVersion(appBuildInfo()) || tr("About")}</button>
    </nav>
  );
}
