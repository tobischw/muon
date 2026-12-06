import { SquareTerminal } from "lucide-react";
import type { ProcessId } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { selectTerminalName } from "../processes";

/** In the transcript: the user shared one of their terminals with the agent, or stopped. */
export function TerminalSharedRow({ processId, shared }: { processId: ProcessId; shared: boolean }) {
  const name = useAgents((s) => selectTerminalName(s, processId));
  return (
    <div className="flex items-center gap-2.5 text-sm text-muted-foreground">
      <SquareTerminal className="size-4 shrink-0" />
      <span className="min-w-0">{shared ? `You shared ${name}` : `You stopped sharing ${name}`}</span>
    </div>
  );
}
