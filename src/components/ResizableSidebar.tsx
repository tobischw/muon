import { useRef, useState, type KeyboardEvent, type PointerEvent, type ReactNode } from "react";
import { cn } from "@/lib/utils";
import { clampWidth, useSidebarWidths, type WidthLimits } from "./sidebar-width";

/** The arrow keys move the edge by this much. */
const KEY_STEP = 16;

interface ResizableSidebarProps {
  /** Keys the remembered width, e.g. "settings". */
  id: string;
  /** The nav's accessible name. */
  label: string;
  limits: WidthLimits;
  /** Classes for the nav inside, e.g. its padding and scrolling. */
  className?: string;
  children: ReactNode;
}

/** A left column with a border the user drags to resize it. The width is remembered per `id`. */
export function ResizableSidebar({ id, label, limits, className, children }: ResizableSidebarProps) {
  const width = clampWidth(useSidebarWidths((s) => s.widths[id]), limits);
  const setWidth = useSidebarWidths((s) => s.setWidth);
  return (
    <div className="relative shrink-0 border-r" style={{ width }}>
      <nav aria-label={label} className={cn("flex h-full min-h-0 flex-col", className)}>
        {children}
      </nav>
      <ResizeHandle label={label} width={width} limits={limits} onResize={(next) => setWidth(id, clampWidth(next, limits))} />
    </div>
  );
}

/** A heading over a group of rows in a sidebar. */
export function SidebarHeading({ className, children }: { className?: string; children: ReactNode }) {
  // Quiet, like the threads sidebar's section headings: the selected row is what should stand out.
  return <h3 className={cn("px-2.5 pb-1.5 text-xs font-medium text-muted-foreground", className)}>{children}</h3>;
}

interface ResizeHandleProps {
  label: string;
  width: number;
  limits: WidthLimits;
  onResize: (width: number) => void;
}

/** The sidebar's right edge: drag it or use the arrow keys. A double-click resets the width. */
function ResizeHandle({ label, width, limits, onResize }: ResizeHandleProps) {
  // Where the drag started; null when no drag is in progress.
  const drag = useRef<{ x: number; width: number } | null>(null);
  const [dragging, setDragging] = useState(false);

  const start = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    // Stops the drag from selecting text.
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { x: e.clientX, width };
    setDragging(true);
  };
  const move = (e: PointerEvent<HTMLDivElement>) => {
    if (drag.current) onResize(drag.current.width + e.clientX - drag.current.x);
  };
  const end = () => {
    drag.current = null;
    setDragging(false);
  };
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const step = e.key === "ArrowLeft" ? -KEY_STEP : e.key === "ArrowRight" ? KEY_STEP : 0;
    if (step === 0) return;
    e.preventDefault();
    onResize(width + step);
  };

  return (
    <div
      role="separator"
      aria-label={`Resize ${label}`}
      aria-orientation="vertical"
      aria-valuemin={limits.min}
      aria-valuemax={limits.max}
      aria-valuenow={width}
      tabIndex={0}
      onPointerDown={start}
      onPointerMove={move}
      onPointerUp={end}
      onPointerCancel={end}
      onDoubleClick={() => onResize(limits.initial)}
      onKeyDown={onKeyDown}
      className={cn(
        "absolute inset-y-0 -right-1 z-10 w-2 cursor-col-resize outline-none",
        "after:absolute after:inset-y-0 after:left-1/2 after:w-px after:transition-colors hover:after:bg-foreground/25 focus-visible:after:bg-ring",
        dragging && "after:bg-foreground/25",
      )}
    />
  );
}
