import type { LayoutSpec } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { glyphBoxes } from "./describe";

const WIDTH = 20;
const HEIGHT = 14;

/** A layout drawn small: the sidebar and the groups as outlines, the thread's group filled in. */
export function LayoutGlyph({ spec, className }: { spec: LayoutSpec; className?: string }) {
  return (
    <svg viewBox={`0 0 ${WIDTH} ${HEIGHT}`} aria-hidden className={cn("h-3.5 w-5 shrink-0", className)}>
      {glyphBoxes(spec).map((box, i) => (
        <rect
          key={i}
          x={box.x * WIDTH + 0.5}
          y={box.y * HEIGHT + 0.5}
          width={Math.max(box.w * WIDTH - 1, 0.5)}
          height={Math.max(box.h * HEIGHT - 1, 0.5)}
          rx={1.25}
          fill={box.thread ? "currentColor" : "none"}
          fillOpacity={box.thread ? 0.35 : undefined}
          stroke="currentColor"
          strokeWidth={1}
        />
      ))}
    </svg>
  );
}
