// Following the bottom of a scroll container smoothly. When new content lands, the view eases
// down to it instead of jumping, so earlier items slide up as the new one rises in.

/** How quickly the view closes the gap: about 95% of the way in three of these. */
const TIME_CONSTANT_MS = 80;
/**
 * The smallest move per frame. The browser may round scrollTop to whole pixels, and a smaller
 * step would round back to where it was and never arrive.
 */
const MIN_STEP_PX = 1;

/** Where the view should be `dtMs` after `current`, easing toward `target`. */
export function glideStep(current: number, target: number, dtMs: number): number {
  const gap = target - current;
  const step = Math.max(Math.abs(gap) * (1 - Math.exp(-dtMs / TIME_CONSTANT_MS)), MIN_STEP_PX);
  return step >= Math.abs(gap) ? target : current + Math.sign(gap) * step;
}

/** The furthest an element can scroll down. */
export function bottomOf(el: HTMLElement): number {
  return Math.max(0, el.scrollHeight - el.clientHeight);
}

/**
 * Eases `el` to its bottom, retargeting every frame as content keeps growing (streamed text).
 * Stops by itself at the bottom, or as soon as anything else moves the view (the user scrolling,
 * a jump to an item), so it never fights another scroll.
 */
export class ScrollGlide {
  private frame: number | null = null;
  /** The scrollTop this glide last set; a scroll event finding anything else came from elsewhere. */
  private lastSet: number | null = null;

  constructor(private readonly el: HTMLElement) {}

  get running(): boolean {
    return this.frame !== null;
  }

  /** Whether the container's current position is the one this glide just set. */
  owns(scrollTop: number): boolean {
    return this.lastSet !== null && Math.abs(scrollTop - this.lastSet) < 1;
  }

  start(): void {
    if (this.frame !== null) return;
    if (Math.abs(bottomOf(this.el) - this.el.scrollTop) < 1) return;
    this.lastSet = this.el.scrollTop;
    let previous = performance.now();
    const tick = (now: number) => {
      // Moved by someone else since the last frame: leave the view where they put it.
      if (!this.owns(this.el.scrollTop)) return this.stop();
      const target = bottomOf(this.el);
      const next = glideStep(this.el.scrollTop, target, now - previous);
      previous = now;
      this.el.scrollTop = next;
      this.lastSet = this.el.scrollTop;
      if (next === target) return this.stop();
      this.frame = requestAnimationFrame(tick);
    };
    this.frame = requestAnimationFrame(tick);
  }

  stop(): void {
    if (this.frame !== null) cancelAnimationFrame(this.frame);
    this.frame = null;
  }
}
