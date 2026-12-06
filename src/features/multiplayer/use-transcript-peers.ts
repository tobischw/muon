// The other people in a transcript, for its sideline: where each is, faded once idle (ux §6).
import { useMemo } from "react";
import type { AgentId, ProjectId } from "@/lib/protocol";
import { useSpots } from "./presence-store";
import { peersIn, type TranscriptPeer } from "./transcript-spots";
import { useMultiplayerEnabled, useSharedProject, useYou } from "./use-people";
import { usePeopleHere } from "./use-presence";

export function useTranscriptPeers(projectId: ProjectId, agentId: AgentId): TranscriptPeer[] {
  const enabled = useMultiplayerEnabled();
  const project = useSharedProject(projectId);
  const you = useYou(projectId);
  const { people, now } = usePeopleHere();
  const spots = useSpots();
  return useMemo(
    () => (enabled && project ? peersIn(spots, people, agentId, now, project.members, you) : []),
    [enabled, project, you, people, now, spots, agentId],
  );
}
