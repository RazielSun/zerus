import { createEffect, lazy, on, onCleanup, type Component } from "solid-js";
import { extensionEnabled, extensionsReady, featureSupported, type ExtensionFor } from "./registry";
import { trNoop } from "../i18n";
import { modelServers } from "../store/modelServers";
import { page, setPage, type Page } from "../store/ui";
import { LazyBoundary } from "../ui/lazy-boundary";
import { tabWorkspaces } from "./workspaceTabs";
export { workspaceTabs } from "./workspaceTabs";

const id = "workspace.model-servers" satisfies ExtensionFor<"workspace.page">;
const route = "modelservers";
const enabled = () => extensionEnabled(id);
const visible = () => enabled() && modelServers.listed() && modelServers.available();
const label = trNoop("Model servers");
const ServerSettings = lazy(() => import("../ui/screens/settings/ModelServersSection").then(m => ({ default: m.ModelServersSection })));

// Discovery needs only the configured list. The page owns its status reads
// and the store owns commands even when the last page goes away.
const modelServerWorkspace = {
  id,
  pages: [{
    id: route, visible,
    screen: lazy(() => import("../ui/screens/ModelServers").then(m => ({ default: m.ModelServersScreen }))),
  }],
  rail: [{ id: route, icon: "hard-drive", label, tip: label, command: "go.modelservers", visible }],
  settings: {
    id: route, label, icon: "cpu", visible: enabled,
    component: () => <LazyBoundary><ServerSettings /></LazyBoundary>,
    topics: [{ label: trNoop("Server root") }, { label: trNoop("API key") }, { label: trNoop("SSH host") }],
  },
  mount() {
    createEffect(on(enabled, active => {
      if (!active) return;
      void modelServers.refreshList();
      onCleanup(modelServers.suspendDiscovery);
    }));
    createEffect(() => {
      if (page() !== route || !extensionsReady()) return;
      if (!enabled() || (modelServers.listed() && !modelServers.available())) setPage("sessions");
    });
  },
} as const;

export interface RailEntry {
  id: Page;
  icon: string;
  label: string;
  tip: string | (() => string);
  command?: string;
  badge?: () => number;
}

type WorkspacePage = { id: Page; screen: Component; visible?: () => boolean };

// Trusted modules can own several pages and shell contributions. Version
// admission is shared. Each module owns discovery and its live visibility.
export const workspaces = [...[modelServerWorkspace].filter(item => featureSupported(item.id)), ...tabWorkspaces];
export const workspacePages = workspaces.flatMap<WorkspacePage>(item => item.pages);
export const workspaceRail = workspaces.flatMap<RailEntry & { visible: () => boolean }>(item => item.rail);
export const workspaceDialogs = workspaces.flatMap(item => "dialog" in item ? [item.dialog] : []);
export const workspaceWidths = workspaces.flatMap(item => "widths" in item ? item.widths : []);
export const workspaceSettings = workspaces.flatMap(item => "settings" in item ? [item.settings] : []).reverse();

export function workspaceSettingsOpened() {
  for (const item of workspaces) if ("settingsOpened" in item) item.settingsOpened();
}
