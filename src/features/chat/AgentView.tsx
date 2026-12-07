import { memo } from "react";
import type { AgentId } from "@/lib/protocol";
import type { AgentState } from "@/store/agents";
import { TaskDock } from "@/features/tasks/TaskDock";
import { isPendingSchedule } from "@/features/schedule/schedule";
import { SchedulePlan } from "@/features/schedule/SchedulePlan";
import { ProcessDock } from "@/features/processes/ProcessDock";
import { PinnedDock } from "@/features/widgets/PinnedDock";
import { RunnerNotice } from "@/features/runners/RunnerNotice";
import { SharedTurnBar } from "@/features/multiplayer/SharedTurnBar";
import { DoneBanner } from "./DoneBanner";
import { FileDropZone } from "./attachments/FileDropZone";
import { WorktreeFiles } from "./items/media/WorktreeFiles";
import { SubagentComposer } from "./SubagentComposer";
import { ThreadComposer } from "./ThreadComposer";
import { ThreadPrompt } from "./ThreadPrompt";
import { TranscriptAgentContext } from "./transcript-agent";
import { Transcript } from "./Transcript";
import { useShownAgent } from "./use-shown-agent";

interface AgentViewProps {
  agentId: AgentId;
  /** Called after the user sends a message, e.g. to keep a preview panel open. */
  onSent?: () => void;
}

export function AgentView({ agentId, onSent }: AgentViewProps) {
  const agent = useShownAgent(agentId);
  return agent ? <AgentViewOf agent={agent} onSent={onSent} /> : null;
}

/** Memoized: showing or hiding its dock re-renders `AgentView`, not all of this, unless the agent changed meanwhile. */
const AgentViewOf = memo(function AgentViewOf({ agent, onSent }: { agent: AgentState; onSent?: () => void }) {
  const agentId = agent.info.id;
  // Before it starts, a scheduled thread shows its plan instead of a conversation.
  if (isPendingSchedule(agent)) return <SchedulePlan agent={agent} />;

  const view = (
    // Every linked path in the view resolves against the same files.
    <WorktreeFiles agentId={agentId}>
      <main className="relative flex h-full min-h-0 flex-col">
        <DoneBanner rootId={agent.info.rootId} />
        <TranscriptAgentContext value={agentId}>
          <Transcript agent={agent} />
        </TranscriptAgentContext>
        {/* The stack above the composer: what stays put on top, the live plan nearest the composer. */}
        <PinnedDock key={agentId} agent={agent} />
        <ProcessDock threadId={agent.info.rootId} />
        <TaskDock agent={agent} />
        <RunnerNotice runnerId={agent.info.runner} />
        <SharedTurnBar agent={agent} />
        {agent.info.kind === "subagent" ? (
          <SubagentComposer agent={agent} />
        ) : (
          <>
            <ThreadPrompt agent={agent} />
            <ThreadComposer agent={agent} onSent={onSent} />
          </>
        )}
      </main>
    </WorktreeFiles>
  );
  // Files can be attached to messages to threads, not subagents.
  return agent.info.kind === "subagent" ? (
    view
  ) : (
    <FileDropZone attachKey={agentId} className="h-full">
      {view}
    </FileDropZone>
  );
});
