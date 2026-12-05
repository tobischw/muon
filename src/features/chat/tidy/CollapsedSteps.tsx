import { Layers } from "lucide-react";
import type { ReactNode } from "react";
import { ContextMenuFor } from "@/components/ContextMenuFor";
import type { AgentId } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { Expandable } from "../items/Expandable";
import { toolIcon } from "../tool-icons";
import type { StepGroup } from "./groups";
import { useGroupOpen, useTidy } from "./store";

interface CollapsedStepsProps {
  agentId: AgentId;
  group: StepGroup;
  /** The folded items, rendered as the transcript renders them. */
  children: ReactNode;
}

/**
 * A folded run of steps: one quiet line that opens in place to show them. Repeated calls look like
 * the tool rows they stand for; other folds carry their summary.
 */
export function CollapsedSteps({ agentId, group, children }: CollapsedStepsProps) {
  const open = useGroupOpen(agentId, group.key);
  const setOpen = (next: boolean) => useTidy.getState().setOpen(agentId, group.key, next);
  const menu = () => [[{ label: open ? "Hide steps" : "Show steps", onSelect: () => setOpen(!open) }]];
  const repeat = group.source === "repeat";
  const Icon = repeat && group.tool ? toolIcon(group.tool) : Layers;

  return (
    <ContextMenuFor items={menu}>
      <div>
        <Expandable
          open={open}
          onOpenChange={setOpen}
          header={
            <>
              <Icon className="size-4 shrink-0" />
              <span className={cn("min-w-0 truncate", !repeat && "text-foreground/90")}>
                {group.label}
                {group.failed ? (
                  <>
                    {" · "}
                    <span className="text-status-failed">{group.failed}</span> failed
                  </>
                ) : null}
                {group.detail && <span className="ml-2 text-muted-foreground/70">{group.detail}</span>}
              </span>
            </>
          }
          meta={
            repeat ? (
              group.count && <span className="shrink-0 font-mono text-xs text-muted-foreground tabular-nums">{group.count}</span>
            ) : (
              <span className="text-xs text-muted-foreground tabular-nums">
                {open ? "Collapse" : (group.count ?? `${group.steps} ${group.steps === 1 ? "step" : "steps"}`)}
              </span>
            )
          }
          body={<div className="flex flex-col gap-[22px] py-2">{children}</div>}
        />
      </div>
    </ContextMenuFor>
  );
}
