import { useNow } from "@/hooks/use-now";
import { formatRelative } from "@/lib/format";
import { formatDuration } from "@/features/agents/format";
import { LazyImage } from "../items/media/LazyImage";
import { useTranscriptAgentId } from "../transcript-agent";
import type { MarkerKind, MarkerTone, SidelineMarker } from "./markers";

const KIND_LABEL: Record<MarkerKind, string> = {
  turn: "Message",
  tool: "Tool call",
  screenshot: "Screenshot",
  subagent: "Subagent",
  permission: "Permission",
  question: "Question",
  widget: "Widget",
  task: "Task",
  folded: "Folded steps",
  checkpoint: "Checkpoint",
  compaction: "Compaction",
  problem: "Problem",
  end: "Finished",
};

const TONE_TEXT: Record<MarkerTone, string> = {
  neutral: "",
  done: "",
  running: "text-status-working",
  waiting: "text-status-waiting",
  failed: "text-status-failed",
};

/** Keeps the card's center far enough from the track ends that it isn't cut off (taller with a preview). */
const EDGE = 40;
const EDGE_WITH_IMAGE = 110;

/** A small card beside the rail describing the hovered marker. */
export function MarkerCard({ marker, y, trackHeight }: { marker: SidelineMarker; y: number; trackHeight: number }) {
  const running = marker.tone === "running" && marker.durationMs === null;
  const now = useNow(true);
  const edge = marker.image ? EDGE_WITH_IMAGE : EDGE;
  const top = Math.max(edge, Math.min(y, trackHeight - edge));
  const agentId = useTranscriptAgentId();
  const timing = running ? `Running · ${formatDuration(now - marker.at)}` : marker.durationMs !== null ? `Took ${formatDuration(marker.durationMs)}` : null;

  return (
    <div
      role="tooltip"
      className="pointer-events-none absolute right-full z-20 mr-3 w-60 -translate-y-1/2 rounded-md border bg-popover px-2.5 py-2 text-xs text-popover-foreground shadow-md animate-fade-in"
      style={{ top }}
    >
      <div className="flex items-center gap-2 text-[11px] text-muted-foreground">
        <span className={TONE_TEXT[marker.tone]}>{marker.kind === "turn" ? `Turn ${marker.turn}` : KIND_LABEL[marker.kind]}</span>
        <span className="ml-auto tabular-nums">{formatRelative(marker.at, now)}</span>
      </div>
      {agentId && marker.image && (
        <LazyImage
          agentId={agentId}
          path={marker.image}
          alt={marker.title}
          className="mt-1.5 mb-1 aspect-[16/10] w-full rounded-sm border border-dashed"
        />
      )}
      <p className="mt-0.5 line-clamp-2 font-medium">{marker.title || KIND_LABEL[marker.kind]}</p>
      {marker.detail && <p className="mt-0.5 line-clamp-2 text-muted-foreground">{marker.detail}</p>}
      {(timing || marker.kind === "subagent") && (
        <p className="mt-1 flex gap-2 text-[11px] text-muted-foreground tabular-nums">
          {timing}
          {marker.kind === "subagent" && <span className="ml-auto">Click to open</span>}
        </p>
      )}
    </div>
  );
}
