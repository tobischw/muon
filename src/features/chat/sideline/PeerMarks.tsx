import { useMemo, useState } from "react";
import { agentColor } from "@/features/agents/status";
import { useTranscriptPeers } from "@/features/multiplayer/use-transcript-peers";
import { cn } from "@/lib/utils";
import type { AgentState } from "@/store/agents";
import { useFocus } from "@/store/focus";
import { useTidyTranscript } from "../tidy/use-tidy-transcript";
import { hereLine, peerMarks, stackMarks, transcriptPlaces } from "./peers";
import type { TranscriptGeometry } from "./use-transcript-geometry";

/** Dots shown in one stack; more people there are named on hover. */
const STACK_DOTS = 3;

interface PeerMarksProps {
  agent: AgentState;
  geometry: TranscriptGeometry;
  trackHeight: number;
}

/**
 * Other people in this transcript, on the rail's inner edge (subagents' dots use the outer one): a
 * dot in each one's color where they are, faded once idle, stacked where several are together.
 * Hover says who; click goes there.
 */
export function PeerMarks({ agent, geometry, trackHeight }: PeerMarksProps) {
  const { id: agentId, projectId } = agent.info;
  const peers = useTranscriptPeers(projectId, agentId);
  const entries = useTidyTranscript(agent);
  const stacks = useMemo(
    () => stackMarks(peerMarks(peers, transcriptPlaces(entries), geometry.offsets, geometry.scrollHeight, trackHeight)),
    [peers, entries, geometry, trackHeight],
  );
  const [hovered, setHovered] = useState<number | null>(null);
  const shownStack = hovered === null ? undefined : stacks[hovered];

  return (
    <>
      {stacks.map((stack, i) => (
        <button
          key={stack.marks[0].member}
          type="button"
          aria-label={hereLine(stack.marks.map((m) => m.label))}
          // Not the rail's: a press here isn't a drag.
          onPointerDown={(e) => e.stopPropagation()}
          onClick={() => useFocus.getState().focusTranscriptItem(agentId, stack.marks[0].key)}
          onMouseEnter={() => setHovered(i)}
          onMouseLeave={() => setHovered(null)}
          onFocus={() => setHovered(i)}
          onBlur={() => setHovered(null)}
          className="absolute left-0 z-10 flex w-2 -translate-y-1 flex-col items-center -space-y-0.5 rounded-sm outline-none focus-visible:ring-1 focus-visible:ring-ring"
          style={{ top: stack.y }}
        >
          {stack.marks.slice(0, STACK_DOTS).map((mark) => (
            <span
              key={mark.member}
              aria-hidden
              style={{ backgroundColor: agentColor(mark.color) }}
              className={cn("size-1.5 rounded-full ring-1 ring-background", mark.idle && "opacity-40")}
            />
          ))}
        </button>
      ))}
      {shownStack && (
        <p
          role="tooltip"
          className="pointer-events-none absolute right-full z-20 mr-3 -translate-y-1/2 rounded-md border bg-popover px-2 py-1 text-xs whitespace-nowrap text-popover-foreground shadow-md"
          style={{ top: shownStack.y }}
        >
          {hereLine(shownStack.marks.map((m) => m.label))}
        </p>
      )}
    </>
  );
}
