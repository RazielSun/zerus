import { agentTeams } from "./agentTeams";
import { featureSupported } from "./registry";

// Sessions can open independently of the shell. Load only workspaces that
// contribute session tabs, keeping unrelated discovery stores out of this path.
export const tabWorkspaces = [agentTeams].filter(item => featureSupported(item.id));
export const workspaceTabs = tabWorkspaces.flatMap(item => item.tabs);
