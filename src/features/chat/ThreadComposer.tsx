import { useMemo } from "react";
import { toast } from "sonner";
import { useDone } from "@/features/agents/done-store";
import { useMentionableAgents } from "@/features/external/store";
import { offerProjectModel } from "@/features/project/actions";
import { recordModelUse } from "@/features/providers";
import { ComputerLabel } from "@/features/multiplayer/ComputerLabel";
import { ThreadHeaderPresence } from "@/features/multiplayer/PresenceAvatars";
import { noteTyping } from "@/features/multiplayer/presence-store";
import { useSharedComposer } from "@/features/multiplayer/use-shared-composer";
import { RunnerLabel } from "@/features/runners/RunnerBadges";
import { sendBlocked } from "@/features/runners/runners";
import { useRunner } from "@/features/runners/store";
import { useOfferedSkills } from "@/features/skills/use-slash-menu";
import { useSlashCommands } from "@/features/extensions/contributions/use-slash-commands";
import { api } from "@/lib/api";
import type { AgentOptions } from "@/lib/protocol";
import { finishedTurn, isActive, type AgentState } from "@/store/agents";
import { sendFromComposer, stopAgent } from "./actions";
import { Composer } from "./Composer";
import { useDrafts } from "./drafts-store";

/** A thread's composer: replies when it's idle; steers, queues or stops and sends while it works. */
export function ThreadComposer({ agent, onSent }: { agent: AgentState; onSent?: () => void }) {
  const id = agent.info.id;
  const draft = useDrafts((s) => s.drafts[id] ?? "");
  const restored = useDrafts((s) => s.restored[id] ?? 0);
  const setDraft = useDrafts((s) => s.setDraft);
  const externalAgents = useMentionableAgents(agent.info.projectId);
  const skills = useOfferedSkills(agent.info.projectId);
  const slashCommands = useSlashCommands(agent);
  const joined = useMemo(() => agent.participants.map((p) => p.id), [agent.participants]);
  const runnerId = agent.info.runner;
  const shared = useSharedComposer(agent.info.projectId);
  const blocked = sendBlocked(useRunner(runnerId)) ?? shared.blocked;

  const configure = async (options: AgentOptions) => {
    const previous = agent.info.options.model;
    try {
      await api.configureAgent(id, options);
    } catch (err) {
      toast.error("Couldn't change settings", { description: String(err) });
      return;
    }
    offerProjectModel(agent.info.projectId, previous, options.model);
  };

  return (
    <Composer
      options={agent.info.options}
      onOptionsChange={configure}
      context={agent.context}
      onSend={async (text, action, attachments, shareWith, focusFile) => {
        // Replying answers "Done with this thread?": not yet.
        const turn = finishedTurn(agent);
        if (turn !== null) useDone.getState().dismiss(id, turn);
        await sendFromComposer(id, text, action, attachments, shareWith, focusFile);
        recordModelUse(agent.info.options.model);
        onSent?.();
      }}
      mentions={{ agents: externalAgents, joined }}
      skills={skills}
      slashCommands={slashCommands}
      attachKey={id}
      placeholder={agent.archived ? "Reply to reopen this thread" : (shared.placeholder ?? "Reply")}
      draft={draft}
      onDraftChange={(text) => {
        setDraft(id, text);
        noteTyping(id, text);
      }}
      steering={isActive(agent.status)}
      onStop={() => void stopAgent(id)}
      focusKey={restored}
      runner={
        <>
          {runnerId ? <RunnerLabel runnerId={runnerId} /> : <ComputerLabel projectId={agent.info.projectId} className="h-8 px-2 text-sm" />}
          <ThreadHeaderPresence projectId={agent.info.projectId} threadId={id} />
        </>
      }
      blocked={blocked}
    />
  );
}
