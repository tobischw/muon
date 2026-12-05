import { AgentView } from "@/features/chat/AgentView";
import { useFadeOnChange } from "@/hooks/use-fade-on-change";
import { keep, type PanelProps } from "./types";

export function AgentPanel(props: PanelProps<"agent">) {
  // A preview panel reused for another agent fades to it, like a tab switch.
  const ref = useFadeOnChange<HTMLDivElement>(props.params.agentId);
  return (
    <div ref={ref} className="h-full">
      <AgentView agentId={props.params.agentId} onSent={() => keep(props)} />
    </div>
  );
}
