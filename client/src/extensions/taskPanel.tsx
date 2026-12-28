import { TasksPanel } from "../ui/screens/Tasks";
import { agentTeamTasks } from "./agentTeamTasks";
import { featureSupported } from "./registry";

// The optional integration consumes the bundled Tasks board, so only
// assemble it with that board. Opening the shell never loads the adapter.
const actions = [agentTeamTasks].filter(item => featureSupported(item.id));

export default function TaskPanel() {
  return <TasksPanel actions={actions} />;
}
