// Maps transcript scroll geometry onto the sideline track and back. Pure.

/** x of the rail's vertical line inside the 24px rail. */
export const LINE_X = 12;

/** Space kept free at the top and bottom of the track so end marks aren't clipped. */
export const TRACK_INSET = 8;
const MIN_BAND = 14;

function usable(trackHeight: number): number {
  return Math.max(0, trackHeight - TRACK_INSET * 2);
}

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

/** The track y of a content offset, scaled so the whole scroll height fills the track. */
export function toTrackY(offset: number, scrollHeight: number, trackHeight: number): number {
  return TRACK_INSET + clamp(offset / scrollHeight, 0, 1) * usable(trackHeight);
}

/**
 * The track y of each marker, proportional to its item's offset in the transcript so the
 * rail doubles as a minimap. Spaces markers evenly when nothing is measured yet, and puts a
 * not-yet-measured marker where the previous one is.
 */
export function markerPositions(
  keys: readonly string[],
  offsets: ReadonlyMap<string, number>,
  scrollHeight: number,
  trackHeight: number,
): number[] {
  if (scrollHeight <= 0 || offsets.size === 0) {
    return keys.map((_, i) => TRACK_INSET + (usable(trackHeight) * (i + 0.5)) / keys.length);
  }
  const out: number[] = [];
  for (const key of keys) {
    const offset = offsets.get(key);
    out.push(offset === undefined ? (out.at(-1) ?? TRACK_INSET) : toTrackY(offset, scrollHeight, trackHeight));
  }
  return out;
}

export interface Band {
  top: number;
  height: number;
}

/** The part of the track that is on screen, or null when the whole transcript fits. */
export function viewportBand(scrollTop: number, clientHeight: number, scrollHeight: number, trackHeight: number): Band | null {
  const span = usable(trackHeight);
  if (span <= 0 || scrollHeight <= clientHeight + 1) return null;
  const height = Math.min(span, Math.max(MIN_BAND, (clientHeight / scrollHeight) * span));
  const top = TRACK_INSET + clamp((scrollTop / scrollHeight) * span, 0, span - height);
  return { top, height };
}

/** The scrollTop that centers the transcript viewport on track position `y`. */
export function scrollTopFor(y: number, clientHeight: number, scrollHeight: number, trackHeight: number): number {
  const span = usable(trackHeight);
  if (span <= 0) return 0;
  const fraction = clamp((y - TRACK_INSET) / span, 0, 1);
  return clamp(fraction * scrollHeight - clientHeight / 2, 0, Math.max(0, scrollHeight - clientHeight));
}

/** Transcript pixels scrolled per pixel of track, for dragging the band. */
export function scrollPerTrackPixel(scrollHeight: number, trackHeight: number): number {
  const span = usable(trackHeight);
  return span > 0 ? scrollHeight / span : 0;
}
