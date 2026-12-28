import { pageWorkspaces } from "./workspacePages";
import { sessionOnlyWorkspaces } from "./workspaceTabs";
export { workspacePages, workspaceRail, workspaceSettings, workspaceWidths } from "./workspacePages";
export { workspaceTabs } from "./workspaceTabs";

// Only the app needs every workspace. Import the page and tab registries
// independently for navigation and session views.
export const workspaces = [...pageWorkspaces, ...sessionOnlyWorkspaces];
export const workspaceDialogs = workspaces.flatMap(item => "dialog" in item ? [item.dialog] : []);
