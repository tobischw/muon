import { memo } from "react";
import { fadeIn } from "@/lib/motion";
import { cn } from "@/lib/utils";
import type { SidelineMarker } from "./markers";
import { LINE_X } from "./layout";
import { MarkerGlyph } from "./MarkerGlyph";

const ROW_H = 14;

interface TrackProps {
  markers: readonly SidelineMarker[];
  /** Track y of each marker, parallel to `markers`. */
  ys: readonly number[];
  /** Where a running agent's line ends and its live head pulses; null while idle. */
  liveY: number | null;
  waiting: boolean;
  /** Keys present when the rail mounted; later markers fade in. */
  seen: ReadonlySet<string>;
  onHover: (index: number | null) => void;
  onSelect: (marker: SidelineMarker) => void;
}

/** The rail's line and its marks. Memoized so scrolling, which only moves the band, skips it. */
export const Track = memo(function Track({ markers, ys, liveY, waiting, seen, onHover, onSelect }: TrackProps) {
  const top = ys[0] ?? liveY;
  const bottom = liveY ?? ys.at(-1);

  return (
    <>
      {top !== undefined && top !== null && bottom !== undefined && bottom > top && (
        <span aria-hidden className="absolute w-px -translate-x-1/2 bg-foreground/[0.08] transition-colors group-hover/rail:bg-foreground/15" style={{ left: LINE_X, top, height: bottom - top }} />
      )}
      {markers.map((marker, i) => (
        <button
          key={marker.key}
          type="button"
          aria-label={marker.title}
          onMouseEnter={() => onHover(i)}
          onMouseLeave={() => onHover(null)}
          onFocus={() => onHover(i)}
          onBlur={() => onHover(null)}
          // Pointer clicks are handled by the rail (a press can turn into a drag); this is for the keyboard.
          onClick={(e) => e.detail === 0 && onSelect(marker)}
          data-marker={i}
          ref={seen.has(marker.key) ? undefined : fadeIn}
          className="absolute inset-x-0 rounded-sm outline-none focus-visible:bg-accent"
          style={{ top: ys[i] - ROW_H / 2, height: ROW_H }}
        >
          <MarkerGlyph marker={marker} />
        </button>
      ))}
      {liveY !== null && (
        <span
          aria-hidden
          className={cn("absolute size-1.5 -translate-1/2 rounded-full animate-pulse-dot", waiting ? "bg-status-waiting" : "bg-status-working")}
          style={{ left: LINE_X, top: liveY }}
        />
      )}
    </>
  );
});
