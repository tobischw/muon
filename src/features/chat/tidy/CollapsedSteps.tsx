import { Layers } from "lucide-react";
import type { ReactNode } from "react";
import { ContextMenuFor } from "@/components/ContextMenuFor";
import type { AgentId } from "@/lib/protocol";
import { Expandable } from "../items/Expandable";
import type { StepGroup } from "./groups";
import { useGroupOpen, useTidy } from "./store";

interface CollapsedStepsProps {
  agentId: AgentId;
  group: StepGroup;
  /** The folded items, rendered as the transcript renders them. */
  children: ReactNode;
}

/** A folded run of superseded steps: one quiet line that opens in place to show them. */
export function CollapsedSteps({ agentId, group, children }: CollapsedStepsProps) {
  const open = useGroupOpen(agentId, group.key);
  const setOpen = (next: boolean) => useTidy.getState().setOpen(agentId, group.key, next);
  const menu = () => [[{ label: open ? "Hide steps" : "Show steps", onSelect: () => setOpen(!open) }]];

  return (
    <ContextMenuFor items={menu}>
      <div>
        <Expandable
          open={open}
          onOpenChange={setOpen}
          header={
            <>
              <Layers className="size-4 shrink-0" />
              <span className="min-w-0 truncate text-foreground/90">{group.label}</span>
            </>
          }
          meta={
            <span className="text-xs text-muted-foreground tabular-nums">
              {open ? "Collapse" : (group.count ?? `${group.steps} ${group.steps === 1 ? "step" : "steps"}`)}
            </span>
          }
          body={<div className="flex flex-col gap-[22px] py-2">{children}</div>}
        />
      </div>
    </ContextMenuFor>
  );
}
