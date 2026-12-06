import { Laptop } from "lucide-react";
import type { ProjectId } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { computerLabel, computerTooltip } from "./people";
import { useComputer, useMultiplayerEnabled } from "./use-people";

/**
 * Whose computer a shared project's agents work on: "This Mac", "Tobi's Mac", or
 * "Tobi's Mac · offline". Nothing for a project nobody shares (ux §2).
 */
interface ComputerLabelProps {
  projectId: ProjectId;
  glyph?: boolean;
  /** Also for a project this Mac shares; the project row leaves your own Mac unsaid. */
  showMine?: boolean;
  className?: string;
}

export function ComputerLabel({ projectId, glyph = true, showMine = true, className }: ComputerLabelProps) {
  const enabled = useMultiplayerEnabled();
  const computer = useComputer(projectId);
  if (!enabled || !computer || (computer.mine && !showMine)) return null;
  return (
    <span title={computerTooltip(computer)} className={cn("flex min-w-0 items-center gap-1 text-muted-foreground", className)}>
      {glyph && <Laptop className="size-3.5 shrink-0" />}
      <span className="truncate">{computerLabel(computer)}</span>
    </span>
  );
}
