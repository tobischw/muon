import { Camera, Check, TriangleAlert } from "lucide-react";
import type { CSSProperties } from "react";
import { cn } from "@/lib/utils";
import { LINE_X } from "./layout";
import type { MarkerTone, SidelineMarker } from "./markers";

const STUB_W = 5;

const TICK_TONE: Record<MarkerTone, string> = {
  neutral: "bg-muted-foreground/35",
  done: "bg-muted-foreground/35",
  running: "bg-status-working animate-pulse-dot",
  waiting: "bg-status-waiting animate-pulse-dot",
  failed: "bg-status-failed",
};

const ICON_TONE: Record<MarkerTone, string> = {
  neutral: "text-foreground/45",
  done: "text-foreground/45",
  running: "text-status-working animate-pulse-dot",
  waiting: "text-status-waiting animate-pulse-dot",
  failed: "text-status-failed",
};

/** A subagent's mark: its status color, the same for every subagent (done is green). */
const SUBAGENT_TONE: Record<MarkerTone, string> = {
  neutral: "var(--muted-foreground)",
  done: "var(--status-done)",
  running: "var(--status-working)",
  waiting: "var(--status-waiting)",
  failed: "var(--status-failed)",
};

const CAP_TONE: Record<MarkerTone, string> = {
  neutral: "bg-muted-foreground/70",
  done: "bg-foreground/55",
  running: "bg-foreground/55",
  waiting: "bg-foreground/55",
  failed: "bg-status-failed",
};

/** Centers a mark on the line (or at `x`) in the middle of its row. */
function centered(x = LINE_X, extra = ""): CSSProperties {
  return { left: x, top: "50%", transform: `translate(-50%, -50%) ${extra}` };
}

/** The mark drawn for a marker; its shape says what kind of moment it is, color only its state. */
export function MarkerGlyph({ marker }: { marker: SidelineMarker }) {
  switch (marker.kind) {
    case "turn":
      return (
        <>
          {/* Shown on hover, in the room the rail's backdrop opens to its left. */}
          <span
            className="absolute top-1/2 -translate-y-1/2 text-right text-[10px] leading-none whitespace-nowrap text-muted-foreground tabular-nums opacity-0 transition-opacity group-hover/rail:opacity-100"
            style={{ right: `calc(100% - ${LINE_X - 6}px)` }}
          >
            {marker.turn}
          </span>
          <span className="absolute size-[9px] rounded-full border-[1.5px] border-foreground/45 bg-background" style={centered()} />
        </>
      );
    case "tool":
      return <span className={cn("absolute h-[1.5px] w-2 rounded-full", TICK_TONE[marker.tone])} style={centered()} />;
    case "screenshot":
      return (
        <span className="absolute grid size-[14px] place-items-center rounded-[2px] bg-background" style={centered()}>
          <Camera className={cn("size-[11px]", ICON_TONE[marker.tone])} strokeWidth={2.25} />
        </span>
      );
    case "subagent": {
      const color = SUBAGENT_TONE[marker.tone];
      const live = marker.tone === "running" || marker.tone === "waiting";
      return (
        <>
          <span
            className={cn("absolute top-1/2 h-px -translate-y-1/2 opacity-70", live ? "stub-live" : "bg-current")}
            style={{ left: LINE_X, width: STUB_W, color }}
          />
          <span
            className={cn(
              "absolute size-[7px] rounded-full",
              marker.tone === "waiting" && "animate-pulse-dot",
            )}
            style={{ ...centered(LINE_X + STUB_W + 3), background: color }}
          />
        </>
      );
    }
    case "permission":
    case "question":
      return (
        <span
          className={cn(
            "absolute size-[8px] rounded-[1.5px]",
            marker.tone === "waiting" ? "bg-status-waiting animate-pulse-dot" : "border border-muted-foreground/50 bg-background",
          )}
          style={centered(LINE_X, "rotate(45deg)")}
        />
      );
    case "widget":
      return (
        <span
          className={cn(
            "absolute size-[9px] rounded-[2px] border-[1.5px]",
            marker.tone === "waiting" ? "border-status-waiting bg-status-waiting animate-pulse-dot" : "border-foreground/45 bg-background",
          )}
          style={centered()}
        />
      );
    case "task":
      return (
        <span className="absolute grid size-[14px] place-items-center rounded-full bg-background" style={centered()}>
          <Check className="size-[11px] text-foreground/45" strokeWidth={2.75} />
        </span>
      );
    case "folded":
      // A small stack: several steps lying folded on top of each other.
      return (
        <span className="absolute flex w-2.5 flex-col gap-[2.5px] bg-background py-px" style={centered()}>
          <span className="h-px rounded-full bg-muted-foreground/60" />
          <span className="h-px rounded-full bg-muted-foreground/60" />
          <span className="h-px rounded-full bg-muted-foreground/60" />
        </span>
      );
    case "checkpoint":
      return <span className="absolute size-[7px] rounded-[1.5px] bg-foreground/40" style={centered()} />;
    case "compaction":
      return (
        <span className="absolute h-4 w-[6px] bg-background" style={centered()}>
          <span className="mx-auto block h-full w-0 border-l border-dashed border-muted-foreground/60" />
        </span>
      );
    case "problem":
      return (
        <span className="absolute grid size-[14px] place-items-center rounded-[2px] bg-background" style={centered()}>
          <TriangleAlert className="size-[11px] text-status-waiting" strokeWidth={2.25} />
        </span>
      );
    case "end":
      return <span className={cn("absolute size-[8px] rounded-full", CAP_TONE[marker.tone])} style={centered()} />;
  }
}
