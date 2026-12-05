import { useEffect, useRef, useState, type PointerEvent } from "react";
import { RotateCcw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { INITIAL_VIEW, isInitialView, panBy, wheelFactor, zoomAt } from "./pan-zoom";
import { SVG_FIT } from "./theme";

/** A rendered diagram filling its box: wheel to zoom at the pointer, drag to pan, reset to fit again. */
export function PanZoom({ svg, className }: { svg: string; className?: string }) {
  const viewport = useRef<HTMLDivElement>(null);
  const dragFrom = useRef<{ x: number; y: number } | null>(null);
  const [view, setView] = useState(INITIAL_VIEW);

  // Not React's onWheel: that listener is passive, and a trackpad pinch would zoom the whole page.
  useEffect(() => {
    const el = viewport.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      const rect = el.getBoundingClientRect();
      setView((v) => zoomAt(v, wheelFactor(e.deltaY), { x: e.clientX - rect.left, y: e.clientY - rect.top }));
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, []);

  const onPointerDown = (e: PointerEvent) => {
    if (e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    dragFrom.current = { x: e.clientX, y: e.clientY };
  };
  const onPointerMove = (e: PointerEvent) => {
    const from = dragFrom.current;
    if (!from) return;
    dragFrom.current = { x: e.clientX, y: e.clientY };
    setView((v) => panBy(v, e.clientX - from.x, e.clientY - from.y));
  };
  const endDrag = () => {
    dragFrom.current = null;
  };

  return (
    <div className={cn("relative overflow-hidden", className)}>
      <div
        ref={viewport}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={endDrag}
        onPointerCancel={endDrag}
        className="h-full w-full cursor-grab touch-none select-none active:cursor-grabbing"
      >
        {/* Translate moves, `zoom` scales: a scale() transform lets WebKit stretch a cached bitmap
            of the diagram (blurry when zoomed in); zoom lays it out again at the new size, so the
            vector stays sharp. Same geometry: a point p lands at translate + scale × p. */}
        <div className="h-full w-full" style={{ transform: `translate(${view.x}px, ${view.y}px)` }}>
          <div
            className={cn("h-full w-full p-6", SVG_FIT)}
            style={{ zoom: view.scale }}
            dangerouslySetInnerHTML={{ __html: svg }}
          />
        </div>
      </div>
      <div className="absolute right-2 bottom-2 flex items-center gap-2">
        <span className="text-xs text-muted-foreground tabular-nums">{Math.round(view.scale * 100)}%</span>
        <Button size="xs" variant="outline" disabled={isInitialView(view)} onClick={() => setView(INITIAL_VIEW)}>
          <RotateCcw />
          Reset
        </Button>
      </div>
    </div>
  );
}
