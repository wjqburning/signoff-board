import { type Message } from "./i18n";
import { isPersonalWork, type TaskAction, type TaskDetail } from "./contract";

export function availableActions(task: TaskDetail["task"]) {
  const actions: TaskAction[] = [];
  if (task.in_inbox) actions.push("plan");
  if (task.status === "planned") actions.push("mark_ready", "start");
  if (task.status === "ready") actions.push("plan", "start");
  if (task.status === "in_progress" && isPersonalWork(task)) actions.push("complete");
  return actions;
}

export const taskActionLabels = {
  plan: "Move to planning", mark_ready: "Mark ready", start: "Start myself", complete: "Mark complete",
} as const satisfies Record<TaskAction, Message>;
