// Where a menu or tooltip goes next to its anchor: on the preferred side, flipped to the
// opposite side when it doesn't fit, and kept inside the viewport.

export type Side = "top" | "bottom" | "left" | "right";
export type Align = "start" | "center";

export interface Rect {
  top: number;
  left: number;
  width: number;
  height: number;
}

export interface Size {
  width: number;
  height: number;
}

export interface Placement {
  top: number;
  left: number;
  side: Side;
}

/** Distance kept from the viewport edges. */
const MARGIN = 8;

const OPPOSITE: Record<Side, Side> = { top: "bottom", bottom: "top", left: "right", right: "left" };

export function parseSide(value: string | null, fallback: Side): Side {
  return value === "top" || value === "bottom" || value === "left" || value === "right" ? value : fallback;
}

function fits(side: Side, anchor: Rect, floating: Size, viewport: Size, gap: number): boolean {
  switch (side) {
    case "top":
      return anchor.top - gap - floating.height >= MARGIN;
    case "bottom":
      return anchor.top + anchor.height + gap + floating.height <= viewport.height - MARGIN;
    case "left":
      return anchor.left - gap - floating.width >= MARGIN;
    case "right":
      return anchor.left + anchor.width + gap + floating.width <= viewport.width - MARGIN;
  }
}

function clamp(value: number, size: number, limit: number): number {
  return Math.max(MARGIN, Math.min(value, limit - size - MARGIN));
}

export function place(anchor: Rect, floating: Size, viewport: Size, preferred: Side, align: Align, gap = 4): Placement {
  const side =
    fits(preferred, anchor, floating, viewport, gap) || !fits(OPPOSITE[preferred], anchor, floating, viewport, gap)
      ? preferred
      : OPPOSITE[preferred];

  if (side === "top" || side === "bottom") {
    const top = side === "top" ? anchor.top - gap - floating.height : anchor.top + anchor.height + gap;
    const left = align === "start" ? anchor.left : anchor.left + (anchor.width - floating.width) / 2;
    return { side, top, left: clamp(left, floating.width, viewport.width) };
  }
  const left = side === "left" ? anchor.left - gap - floating.width : anchor.left + anchor.width + gap;
  const top = align === "start" ? anchor.top : anchor.top + (anchor.height - floating.height) / 2;
  return { side, left, top: clamp(top, floating.height, viewport.height) };
}
