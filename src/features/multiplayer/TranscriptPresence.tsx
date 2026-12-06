import type { RefObject } from "react";
import type { AgentId } from "@/lib/protocol";
import type { Place } from "@/features/chat/sideline/peers";
import { followLine } from "./follow";
import { useFollow } from "./follow-store";
import { useMultiplayerEnabled } from "./use-people";
import { useTranscriptPresence } from "./use-transcript-presence";

interface TranscriptPresenceProps {
  agentId: AgentId;
  /** The transcript's scroll container. */
  scrollRef: RefObject<HTMLElement | null>;
  places: readonly Place[];
}

/** A transcript's presence: where it's scrolled to goes to hosts, and it follows whoever you follow. */
export function TranscriptPresence({ agentId, scrollRef, places }: TranscriptPresenceProps) {
  const on = useMultiplayerEnabled();
  useTranscriptPresence(scrollRef, agentId, places, on);
  return on ? <FollowLine agentId={agentId} /> : null;
}

/** "Following Ana · Esc to stop", one quiet line over the transcript they're in. */
function FollowLine({ agentId }: { agentId: AgentId }) {
  const following = useFollow((s) => s.following);
  if (!following || (following.place && following.place.agentId !== agentId)) return null;
  return (
    <p className="pointer-events-none absolute top-2 left-1/2 z-10 -translate-x-1/2 rounded-md bg-background px-2 py-0.5 text-xs text-muted-foreground">
      {followLine(following.target.label)}
    </p>
  );
}
