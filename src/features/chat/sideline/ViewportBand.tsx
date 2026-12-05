import { cn } from "@/lib/utils";
import type { Band } from "./layout";

/**
 * The on-screen part of the transcript, drawn on the rail. Purely visual: the rail itself takes
 * the pointer (see use-rail-drag). A faint wash at rest, it firms up while the rail is hovered or dragged.
 */
export function ViewportBand({ band, dragging }: { band: Band; dragging: boolean }) {
  return (
    <div
      aria-hidden
      data-dragging={dragging || undefined}
      className={cn(
        "pointer-events-none absolute right-0.5 left-0.5 rounded-sm bg-foreground/[0.04] ring-foreground/10 ring-inset",
        "transition-[left,background-color] duration-150 motion-reduce:transition-none",
        "group-hover/rail:-left-1.5 group-hover/rail:bg-foreground/[0.07] group-hover/rail:ring-1",
        "data-dragging:-left-1.5 data-dragging:bg-foreground/[0.1] data-dragging:ring-1",
      )}
      style={{ top: band.top, height: band.height }}
    />
  );
}
