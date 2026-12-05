import { useMemo } from "react";
import { UI_SETTINGS, useSetting } from "@/features/preferences";
import type { AgentState } from "@/store/agents";
import { tidyTranscript, type TranscriptEntry } from "./groups";

/** An agent's transcript with superseded runs folded, as both the transcript and its sideline show it. */
export function useTidyTranscript(agent: AgentState): TranscriptEntry[] {
  const auto = useSetting<boolean>(UI_SETTINGS.collapseRevisions, true);
  const { transcript, collapses } = agent;
  return useMemo(() => tidyTranscript(transcript, collapses, { auto }), [transcript, collapses, auto]);
}
