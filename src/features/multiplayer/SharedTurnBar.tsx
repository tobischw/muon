import { useState, type ReactNode } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { COLUMN, COLUMN_INSET } from "@/features/chat/column";
import { resumeTurn, stopAgent } from "@/features/chat/actions";
import { api } from "@/lib/api";
import type { AgentId, MemberId } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import type { AgentState, PausedTurn } from "@/store/agents";
import { atLeast, authorName, pausedActions, pausedLine, possessive } from "./people";
import { claimOffer, dismissOffer, useRequests } from "./store";
import { useAuthor, useMultiplayerEnabled, useRole, useYou } from "./use-people";

const time = (at: number) => new Date(at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });

/**
 * Above a shared thread's composer: its paused turn with Resume or "Continue on my account", a turn
 * waiting for its person, or a turn a host offered you (ux §9). Nothing otherwise.
 */
export function SharedTurnBar({ agent }: { agent: AgentState }) {
  const enabled = useMultiplayerEnabled();
  const offer = useRequests((s) => s.offers.find((o) => o.agentId === agent.info.id));
  if (!enabled) return null;
  if (agent.paused) return <PausedTurnBar agent={agent} paused={agent.paused} />;
  if (agent.waitingFor) return <WaitingTurnBar agent={agent} member={agent.waitingFor.member} turn={agent.waitingFor.turn} />;
  if (offer)
    return (
      <Bar text="A scheduled turn of this thread is due. Run it on your account?">
        <Button size="xs" onClick={() => void claimOffer(offer).catch((err) => toast.error("Couldn't run it", { description: String(err) }))}>
          Run on my account
        </Button>
        <Button size="xs" variant="ghost" onClick={() => dismissOffer(offer.agentId, offer.turn)}>
          Not now
        </Button>
      </Bar>
    );
  return null;
}

function PausedTurnBar({ agent, paused }: { agent: AgentState; paused: PausedTurn }) {
  const { projectId, id } = agent.info;
  const you = useYou(projectId);
  const role = useRole(projectId);
  const name = authorName(useAuthor(projectId, paused.loop));
  const actions = pausedActions(paused, you, role);
  return (
    <Bar text={pausedLine(paused, name, time(paused.at))}>
      {actions.resume && (
        <Button size="xs" onClick={() => void resumeTurn(id)}>
          Resume
        </Button>
      )}
      {actions.takeOver && <TakeOver agentId={id} turn={paused.turn} owner={name} />}
      {actions.stop && (
        <Button size="xs" variant="ghost" onClick={() => void stopAgent(id)}>
          Stop
        </Button>
      )}
    </Bar>
  );
}

function WaitingTurnBar({ agent, member, turn }: { agent: AgentState; member: MemberId; turn: number }) {
  const { projectId, id } = agent.info;
  const role = useRole(projectId);
  const name = authorName(useAuthor(projectId, member));
  const queued = agent.queued.find((m) => m.by === member);
  const moveToEnd = () => queued && void api.moveQueuedToEnd(id, queued.id).catch((err) => toast.error("Couldn't move it", { description: String(err) }));
  return (
    <Bar text={`Waiting for ${name}`}>
      {atLeast(role, "collaborator") && <TakeOver agentId={id} turn={turn} owner={name} label="Run on my account" />}
      {queued && atLeast(role, "approver") && (
        <Button size="xs" variant="ghost" onClick={moveToEnd}>
          Move to end
        </Button>
      )}
    </Bar>
  );
}

/** "Continue on my account", asked once more before it runs on this person's keys. */
function TakeOver({ agentId, turn, owner, label = "Continue on my account" }: { agentId: AgentId; turn: number; owner: string; label?: string }) {
  const [asking, setAsking] = useState(false);
  const take = () =>
    void api.takeOverTurn(agentId, turn).then(
      () => setAsking(false),
      (err) => toast.error("Couldn't take over", { description: String(err) }),
    );
  if (!asking)
    return (
      <Button size="xs" variant="outline" onClick={() => setAsking(true)}>
        {label}
      </Button>
    );
  return (
    <span className="flex items-center gap-2">
      <span>Continue {possessive(owner)} turn on your account?</span>
      <Button size="xs" onClick={take} autoFocus>
        Continue
      </Button>
      <Button size="xs" variant="ghost" onClick={() => setAsking(false)}>
        Cancel
      </Button>
    </span>
  );
}

function Bar({ text, children }: { text: string; children: ReactNode }) {
  return (
    <div className={cn(COLUMN, "pt-2")}>
      <div role="status" className={cn(COLUMN_INSET, "flex flex-wrap items-center gap-x-3 gap-y-1.5 text-sm text-muted-foreground")}>
        <span className="mr-auto">{text}</span>
        {children}
      </div>
    </div>
  );
}
