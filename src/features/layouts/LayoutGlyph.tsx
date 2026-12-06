import type { LayoutSpec } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { wireframeRects } from "./describe";

/** A layout drawn small, beside its name in menus: the sidebar and the groups as outlines, the thread's group filled in. */
export function LayoutGlyph({ spec, className }: { spec: LayoutSpec; className?: string }) {
  return <Wireframe spec={spec} width={20} height={14} radius={1.25} className={cn("h-3.5 w-5 shrink-0", className)} />;
}

/** The same picture large enough to read the arrangement at a glance, for a suggestion's toast. */
export function LayoutWireframe({ spec, className }: { spec: LayoutSpec; className?: string }) {
  return <Wireframe spec={spec} width={56} height={40} radius={2} className={cn("h-10 w-14 shrink-0", className)} />;
}

function Wireframe({ spec, width, height, radius, className }: { spec: LayoutSpec; width: number; height: number; radius: number; className: string }) {
  return (
    <svg viewBox={`0 0 ${width} ${height}`} aria-hidden className={className}>
      {wireframeRects(spec, width, height).map((rect, i) => (
        <rect
          key={i}
          x={rect.x}
          y={rect.y}
          width={rect.width}
          height={rect.height}
          rx={radius}
          fill={rect.thread ? "currentColor" : "none"}
          fillOpacity={rect.thread ? 0.35 : undefined}
          stroke="currentColor"
          strokeWidth={1}
        />
      ))}
    </svg>
  );
}
