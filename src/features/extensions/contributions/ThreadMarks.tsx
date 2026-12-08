import { cn } from "@/lib/utils";
import type { AgentId } from "@/lib/protocol";
import { iconSource } from "../icons";
import { useExtensions } from "../store";
import { useThreadMarks } from "../host/marks-store";
import { marksFor } from "./thread-marks";

const NO_MARKS = [] as const;

/** The marks extensions set on a thread's row (`muon.ui.setThreadMark`): quiet icons with their tooltip. */
export function ThreadMarks({ agentId, className }: { agentId: AgentId; className?: string }) {
  const declared = useExtensions((s) => s.contributions?.threadMarks ?? NO_MARKS);
  const on = useThreadMarks((s) => s.marks[agentId]);
  const marks = on ? marksFor({ [agentId]: on }, agentId, declared) : [];
  return marks.map((mark) => {
    const icon = iconSource(mark.icon);
    if (icon.kind !== "lucide") return null;
    return (
      <span key={`${mark.extensionId}/${mark.id}`} title={mark.tooltip} className={cn("shrink-0 text-muted-foreground", className)}>
        <icon.icon aria-label={mark.tooltip} className="size-3" />
      </span>
    );
  });
}
