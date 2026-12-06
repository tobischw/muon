import { PanelRightClose } from "lucide-react";
import { useCallback, useMemo, useRef, useState, type RefObject } from "react";
import { useShallow } from "zustand/react/shallow";
import type { AgentId } from "@/lib/protocol";
import { useElementSize } from "@/hooks/use-element-size";
import { useSeenKeys } from "@/hooks/use-seen-keys";
import { isActive, type AgentState } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { useFocus } from "@/store/focus";
import { completedAt } from "@/features/tasks/tasks";
import { openAgent } from "@/features/workspace/open";
import { markerPositions, toTrackY, TRACK_INSET, viewportBand } from "./layout";
import { openKey, useTidy } from "../tidy/store";
import { useTidyTranscript } from "../tidy/use-tidy-transcript";
import { deriveEntryMarkers, type ChildSummary, type SidelineMarker } from "./markers";
import { MarkerCard } from "./MarkerCard";
import { PeerMarks } from "./PeerMarks";
import { Track } from "./Track";
import { useScrollTop, useTranscriptGeometry } from "./use-transcript-geometry";
import { useRailDrag } from "./use-rail-drag";
import { ViewportBand } from "./ViewportBand";

interface SidelineProps {
  agent: AgentState;
  scrollRef: RefObject<HTMLElement | null>;
  onHide: () => void;
}

/**
 * A slim rail beside a transcript: one mark per key moment, placed where it sits in the
 * transcript, with a band for the part on screen. Click a mark to jump to it; press and drag
 * anywhere on the rail to scroll.
 */
export function Sideline({ agent, scrollRef, onHide }: SidelineProps) {
  const markers = useMarkers(agent);
  const geometry = useTranscriptGeometry(scrollRef, agent.transcript.length);
  const scrollTop = useScrollTop(scrollRef);
  const trackRef = useRef<HTMLDivElement>(null);
  const trackHeight = useElementSize(trackRef).height;
  const seen = useSeenKeys(markers.map((m) => m.key), agent.info.id);
  const [hovered, setHovered] = useState<number | null>(null);

  const ys = useMemo(
    () => markerPositions(markers.map((m) => m.key), geometry.offsets, geometry.scrollHeight, trackHeight),
    [markers, geometry, trackHeight],
  );
  const active = isActive(agent.status);
  const liveY = active ? liveHeadY(geometry.contentHeight, geometry.scrollHeight, trackHeight) : null;
  const band = viewportBand(scrollTop, geometry.clientHeight, geometry.scrollHeight, trackHeight);
  const hoveredMarker = hovered === null ? undefined : markers[hovered];

  const agentId = agent.info.id;
  const select = useCallback(
    (marker: SidelineMarker) => {
      if (marker.kind === "subagent" && marker.childId) openAgent(marker.childId);
      else useFocus.getState().focusTranscriptItem(agentId, marker.key);
    },
    [agentId],
  );

  const rail = useRailDrag({ scrollRef, band, trackHeight, onSelectMarker: (i) => markers[i] && select(markers[i]) });

  // The native scrollbar is hidden while the rail shows, so the wheel works over the rail too.
  const wheel = (e: React.WheelEvent<HTMLElement>) => {
    scrollRef.current?.scrollBy({ top: e.deltaMode === WheelEvent.DOM_DELTA_LINE ? e.deltaY * 16 : e.deltaY });
  };

  return (
    <aside
      aria-label="Transcript timeline"
      onWheel={wheel}
      onMouseDown={(e) => e.preventDefault()}
      className="group/rail absolute inset-y-0 right-0 flex w-6 flex-col select-none"
    >
      {/* The rail's surface: a hairline at rest, opening a little over the transcript's gutter on hover. */}
      <span
        aria-hidden
        className="pointer-events-none absolute inset-y-0 right-0 w-full border-l border-border/40 bg-background transition-[width,border-color] duration-150 group-hover/rail:w-8 group-hover/rail:border-border motion-reduce:transition-none"
      />
      <button
        type="button"
        onClick={onHide}
        title="Hide timeline"
        aria-label="Hide timeline"
        className="relative mx-auto mt-1.5 flex size-5 shrink-0 items-center justify-center rounded-md text-muted-foreground opacity-0 transition-opacity group-hover/rail:opacity-100 hover:bg-accent hover:text-foreground focus-visible:opacity-100"
      >
        <PanelRightClose className="size-3" />
      </button>
      <div ref={trackRef} {...rail.handlers} className="relative min-h-0 flex-1 cursor-grab touch-none active:cursor-grabbing">
        {band && <ViewportBand band={band} dragging={rail.dragging} />}
        <Track
          markers={markers}
          ys={ys}
          liveY={liveY}
          waiting={agent.status === "waiting"}
          seen={seen}
          onHover={setHovered}
          onSelect={select}
        />
        {hoveredMarker && hovered !== null && !rail.dragging && <MarkerCard marker={hoveredMarker} y={ys[hovered]} trackHeight={trackHeight} />}
        {/* Other people in this transcript, on the rail's inner edge. */}
        <PeerMarks agent={agent} geometry={geometry} trackHeight={trackHeight} />
      </div>
    </aside>
  );
}

/** Markers for the agent's transcript as it shows (a folded group is one mark), with its subagents' colors and statuses. */
function useMarkers(agent: AgentState): SidelineMarker[] {
  const children = useAgents(useShallow((s) => agent.children.map((id) => s.agents[id])));
  const { status, pendingPermission, tasks } = agent;
  const entries = useTidyTranscript(agent);
  const open = useTidy((s) => s.open);
  const agentId = agent.info.id;
  return useMemo(() => {
    const byId = new Map<AgentId, ChildSummary>();
    for (const child of children) {
      if (child) byId.set(child.info.id, { title: child.info.title, color: child.info.color, status: child.status });
    }
    return deriveEntryMarkers(entries, (groupKey) => open.has(openKey(agentId, groupKey)), {
      active: isActive(status),
      pendingPermissionId: pendingPermission?.id ?? null,
      child: (id) => byId.get(id),
      completedTasks: completedAt(tasks),
    });
  }, [entries, open, agentId, status, pendingPermission, children, tasks]);
}

/** Where the transcript's content ends on the track, for a running agent's live head. */
function liveHeadY(contentHeight: number, scrollHeight: number, trackHeight: number): number {
  return scrollHeight > 0 ? toTrackY(contentHeight, scrollHeight, trackHeight) : TRACK_INSET;
}
