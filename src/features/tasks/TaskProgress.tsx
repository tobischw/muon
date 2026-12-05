import type { Task } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { formatProgress, taskProgress } from "./tasks";

/** A tiny "3/7" for rows that follow an agent. Nothing without tasks. */
export function TaskProgress({ tasks, className }: { tasks: readonly Task[]; className?: string }) {
  const text = formatProgress(tasks);
  if (!text) return null;
  const { done, total } = taskProgress(tasks);
  return (
    <span title={`${done} of ${total} tasks done`} className={cn("tabular-nums", className)}>
      {text}
    </span>
  );
}
