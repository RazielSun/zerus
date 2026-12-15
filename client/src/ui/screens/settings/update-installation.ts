import type { DesktopService, UpdatesView } from "../../../types";

type LocalState = Pick<UpdatesView, "restart_required" | "disk_release" | "gui_source">;
type Backend = Pick<DesktopService, "connected" | "executable_upgrade" | "cli_installation">;

/** Presentation only. An absent status on a legacy service proves no mismatch. */
export function installationState(app: LocalState, service?: Backend) {
  const cli = service?.connected ? service.cli_installation : undefined;
  const incomplete = app.disk_release === "";
  const restart = app.restart_required && !incomplete;
  const changing = !!service?.executable_upgrade || cli?.disk === "replaced";
  const mismatch = !!cli?.source && !!app.gui_source && cli.source !== app.gui_source;
  return {
    cli,
    incomplete,
    restart,
    changing,
    mismatch: mismatch && !changing && !restart && !incomplete && cli?.disk === "current",
  };
}
