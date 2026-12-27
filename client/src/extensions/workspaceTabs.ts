import { agentTeams } from "./agentTeams";
import { boardWorkspace } from "./boardWorkspace";
import { featureSupported } from "./registry";

// Sessions can open independently of the shell. Load only workspaces that
// contribute session tabs, keeping unrelated discovery stores out of this path.
// The board host checks the individual package contracts at each surface.
export const tabWorkspaces = [...[agentTeams].filter(item => featureSupported(item.id)), boardWorkspace];
export const workspaceTabs = tabWorkspaces.flatMap(item => [...item.tabs]);
