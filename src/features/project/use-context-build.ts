import { useEffect, useMemo, useState } from "react";
import type { AgentId, ProjectContext, ProjectId } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import type { AgentState } from "@/store/agents";
import { selectLatestContextAgent } from "./context-agents";
import { buildCard, contextProgress, SAVED_SHOWN_MS, type BuildCard, type ContextProgress } from "./context-progress";

export interface ContextBuild {
  agent: AgentState;
  progress: ContextProgress;
  card: BuildCard;
}

interface ContextBuildState {
  /** The build to show a card for, or null when there is nothing to report. */
  build: ContextBuild | null;
  /** Hides the card of a failed or stopped build. */
  dismiss: () => void;
}

/** The project's latest context build, as the overview should present it given the current document. */
export function useContextBuild(projectId: ProjectId, context: ProjectContext | null): ContextBuildState {
  const agent = useAgents((s) => selectLatestContextAgent(s, projectId));
  const progress = useMemo(() => (agent ? contextProgress(agent) : null), [agent]);
  const [dismissed, setDismissed] = useState<AgentId | null>(null);
  const savedUntil = progress?.phase === "saved" && agent?.endedAt != null ? agent.endedAt + SAVED_SHOWN_MS : null;
  const now = useNowUntil(savedUntil);

  const dismiss = () => setDismissed(agent?.info.id ?? null);
  if (!agent || !progress) return { build: null, dismiss };
  const card = buildCard(agent, progress.phase, context, now);
  if (!card || (card === "ended" && dismissed === agent.info.id)) return { build: null, dismiss };
  return { build: { agent, progress, card }, dismiss };
}

/** The current time, refreshed when `deadline` changes and once more when it passes. */
function useNowUntil(deadline: number | null): number {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    if (deadline === null) return;
    setNow(Date.now());
    const remaining = deadline - Date.now();
    if (remaining <= 0) return;
    const id = setTimeout(() => setNow(Date.now()), remaining);
    return () => clearTimeout(id);
  }, [deadline]);
  return now;
}
