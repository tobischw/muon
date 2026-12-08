import { useMemo } from "react";
import type { AgentId } from "@/lib/protocol";
import { iconSource } from "../icons";
import { useExtensions } from "../store";
import { runCommand } from "./commands";
import { taskListButtons } from "./task-list";

/** Contributed buttons next to an agent's task list (e.g. the ticket board); each runs its command for that agent. */
export function ExtensionTaskListActions({ agentId }: { agentId: AgentId }) {
  const contributions = useExtensions((s) => s.contributions);
  const buttons = useMemo(
    () => taskListButtons(contributions?.taskListActions ?? [], contributions?.commands ?? []),
    [contributions],
  );
  return buttons.map(({ command, title, icon }) => {
    const source = iconSource(icon ?? command.icon);
    return (
      <button
        key={command.id}
        type="button"
        title={command.title}
        onClick={() => void runCommand(command, { agentId, args: { agentId } })}
        className="mr-2.5 flex h-6 shrink-0 items-center gap-1.5 rounded-md px-1.5 text-xs text-muted-foreground hover:bg-accent hover:text-foreground"
      >
        {source.kind === "lucide" ? <source.icon className="size-3.5" /> : <img src={source.url} alt="" className="size-3.5 grayscale" />}
        {title}
      </button>
    );
  });
}
