import { useMemo } from "react";
import { participantOf } from "@/features/external/reply";
import { UI_SETTINGS, useSetting } from "@/features/preferences";
import { isActive, type AgentState } from "@/store/agents";
import { tidyTranscript, type TranscriptEntry } from "./groups";

/** An agent's transcript with superseded runs folded, as both the transcript and its sideline show it. */
export function useTidyTranscript(agent: AgentState): TranscriptEntry[] {
  const auto = useSetting<boolean>(UI_SETTINGS.collapseRevisions, true);
  const groupRepeats = useSetting<boolean>(UI_SETTINGS.groupRepeatedTools, true);
  const { transcript, collapses, everJoined } = agent;
  const working = isActive(agent.status);
  // External replies show in the thread's transcript, not a subagent's.
  const inThread = agent.info.kind !== "subagent";
  return useMemo(() => {
    const externalNames = inThread ? (id: string) => participantOf(everJoined, id).name : undefined;
    const repeats = groupRepeats ? { working } : undefined;
    return tidyTranscript(transcript, collapses, { auto, externalNames, repeats });
  }, [transcript, collapses, auto, everJoined, inThread, groupRepeats, working]);
}
