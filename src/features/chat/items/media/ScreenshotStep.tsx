import { Camera } from "lucide-react";
import { useState, type CSSProperties } from "react";
import type { AgentId, ToolCall, ToolResult } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { isActive, type TranscriptItem } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { ARTIFACT_HINT } from "@/features/artifacts/kind";
import { artifactLabel } from "@/features/artifacts/kind";
import { RelativeTime } from "@/components/RelativeTime";
import { LazyImage } from "./LazyImage";
import { ScreenshotLightbox } from "./ScreenshotLightbox";
import { blankNote, formatTarget, parseSize, screenshotsOf, screenshotTarget } from "./screenshots";
import "./screenshot.css";

/** The tallest a preview gets in the transcript; wider shots crop from the top, taller ones fit. */
const MAX_HEIGHT = 320;
const NO_ITEMS: readonly TranscriptItem[] = [];

interface ScreenshotStepProps {
  agentId: AgentId;
  call: ToolCall;
  result: ToolResult | null;
}

/**
 * A screenshot step as a picture: a placeholder while capturing, then each saved image. A capture
 * that came out blank shows the tool's note instead of a flat white box.
 */
export function ScreenshotStep({ agentId, call, result }: ScreenshotStepProps) {
  const target = screenshotTarget(call);
  if (!result) return <Capturing agentId={agentId} target={target} />;
  const note = blankNote(result);
  return (
    <div className="flex flex-col gap-2">
      {result.images.map((path) => (
        <ScreenshotCard
          key={path}
          agentId={agentId}
          call={call}
          path={path}
          size={result.summary}
          target={target}
          note={note}
        />
      ))}
    </div>
  );
}

/** Reserves the image's shape before it loads, so the transcript doesn't jump. */
function frameStyle(size: string): { style: CSSProperties; portrait: boolean } {
  const dims = parseSize(size);
  const ratio = dims ? dims.width / dims.height : 16 / 10;
  return { style: { aspectRatio: String(ratio), maxHeight: MAX_HEIGHT }, portrait: ratio < 1 };
}

interface CardProps {
  agentId: AgentId;
  call: ToolCall;
  path: string;
  size: string;
  target: string;
  /** Set when the capture came out blank. */
  note: string | null;
}

function ScreenshotCard({ agentId, call, path, size, target, note }: CardProps) {
  const [open, setOpen] = useState(false);
  const at = useAgents(
    (s) => screenshotsOf(agentId, s.agents[agentId]?.transcript ?? NO_ITEMS).find((shot) => shot.callId === call.id)?.at ?? null,
  );
  const { style, portrait } = frameStyle(size);
  const caption = formatTarget(target);

  return (
    <figure className="overflow-hidden rounded-lg border border-dashed">
      {note ? (
        <button
          type="button"
          onClick={() => setOpen(true)}
          title={`${artifactLabel(path)} · ${ARTIFACT_HINT}`}
          className="block w-full cursor-zoom-in px-3 py-3 text-left text-sm text-muted-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
        >
          {note}
        </button>
      ) : (
        <button
          type="button"
          onClick={() => setOpen(true)}
          title={`${artifactLabel(path)} · ${ARTIFACT_HINT}`}
          className="block w-full cursor-zoom-in bg-muted/40 outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
          style={style}
        >
          <LazyImage
            agentId={agentId}
            path={path}
            alt={`Screenshot of ${caption}`}
            className="size-full bg-transparent"
            imgClassName={portrait ? "object-contain object-center" : undefined}
          />
        </button>
      )}
      <figcaption className="flex h-8 items-center gap-2 border-t border-dashed px-3 text-xs text-muted-foreground">
        <Camera className="size-3.5 shrink-0" />
        <span className="min-w-0 flex-1 truncate font-mono text-foreground/80" title={target}>
          {caption}
        </span>
        <span className="shrink-0 tabular-nums">{size}</span>
        {at !== null && <RelativeTime at={at} className="shrink-0 tabular-nums" />}
      </figcaption>
      {open && <ScreenshotLightbox agentId={agentId} start={{ callId: call.id, path }} onClose={() => setOpen(false)} />}
    </figure>
  );
}

/** The step before its result: a shimmering placeholder naming the target, still once the agent stops. */
function Capturing({ agentId, target }: { agentId: AgentId; target: string }) {
  const running = useAgents((s) => isActive(s.agents[agentId]?.status ?? "idle"));
  return (
    <div
      className={cn("grid place-items-center rounded-lg border border-dashed bg-muted/40", running && "screenshot-shimmer")}
      style={{ aspectRatio: String(16 / 10), maxHeight: MAX_HEIGHT }}
    >
      <span className="flex max-w-full min-w-0 items-center gap-2 px-4 text-xs text-muted-foreground">
        <Camera className={cn("size-3.5 shrink-0", running && "animate-pulse-dot")} />
        <span className="shrink-0">{running ? "Capturing" : "Not captured"}</span>
        <span className="min-w-0 truncate font-mono text-foreground/70" title={target}>
          {formatTarget(target)}
        </span>
      </span>
    </div>
  );
}
