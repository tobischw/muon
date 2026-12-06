import { BookOpen, Square, ArrowUpRight } from "lucide-react";
import { Button } from "@/components/ui/button";
import { isActive, type AgentState } from "@/store/agents";
import { activityLine } from "@/features/agents/activity";
import { Elapsed } from "@/features/agents/Elapsed";
import { stopAgent } from "@/features/chat/actions";
import { openAgent } from "@/features/workspace/open";
import type { ContextProgress } from "../context-progress";
import { BuildCardFrame } from "./BuildCardFrame";
import { BuildStats } from "./BuildStats";
import { ExploreSteps } from "./ExploreSteps";
import { PhaseStepper } from "./PhaseStepper";

interface BuildingCardProps {
  agent: AgentState;
  progress: ContextProgress;
  /** Whether you may stop it: not as a viewer of a project someone shares with you. */
  canStop: boolean;
}

/** Live progress of a context agent: what it is doing, how far along, and a way to follow or stop it. */
export function BuildingCard({ agent, progress, canStop }: BuildingCardProps) {
  const exploring = progress.phase === "exploring";
  const running = isActive(agent.status);

  return (
    <BuildCardFrame>
      <div className="flex items-center gap-2">
        <BookOpen aria-hidden className="context-breathe size-3.5 shrink-0 text-foreground/80" />
        <span className="min-w-0 flex-1 truncate text-sm font-medium">{agent.info.updatesContext ? "Updating" : "Building"} project context</span>
        <Elapsed agent={agent} className="text-xs text-muted-foreground" />
      </div>
      <p className="truncate text-xs text-muted-foreground" aria-live="polite">
        {exploring ? activityLine(agent) : "Writing the document"}
      </p>
      <PhaseStepper phase={exploring ? "exploring" : "writing"} />
      {exploring && <div className="context-bar" role="progressbar" aria-label="Exploring the project" />}
      <BuildStats progress={progress} />
      {exploring && <ExploreSteps steps={progress.steps} />}
      <div className="-mx-1.5 flex items-center gap-1">
        <Button size="xs" variant="ghost" onClick={() => openAgent(agent.info.id)}>
          <ArrowUpRight />
          Open agent
        </Button>
        {running && canStop && (
          <Button size="xs" variant="ghost" onClick={() => void stopAgent(agent.info.id)}>
            <Square />
            Stop
          </Button>
        )}
      </div>
    </BuildCardFrame>
  );
}
