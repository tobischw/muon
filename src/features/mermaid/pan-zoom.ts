// Pan and zoom as a translate-then-scale transform. Pure.

export interface View {
  x: number;
  y: number;
  scale: number;
}

export const INITIAL_VIEW: View = { x: 0, y: 0, scale: 1 };

const MIN_SCALE = 0.2;
const MAX_SCALE = 8;

/** Zooms by `factor`, keeping the content under `point` (viewport coordinates) where it is. */
export function zoomAt(view: View, factor: number, point: { x: number; y: number }): View {
  const scale = Math.min(MAX_SCALE, Math.max(MIN_SCALE, view.scale * factor));
  const ratio = scale / view.scale;
  return { scale, x: point.x - (point.x - view.x) * ratio, y: point.y - (point.y - view.y) * ratio };
}

/** Moves the content by a pointer's travel. */
export function panBy(view: View, dx: number, dy: number): View {
  return { ...view, x: view.x + dx, y: view.y + dy };
}

/** A wheel's travel as a zoom factor: down zooms out, up zooms in, finer for trackpads. */
export function wheelFactor(deltaY: number): number {
  return Math.exp(-deltaY * 0.002);
}

export function isInitialView(view: View): boolean {
  return view.x === 0 && view.y === 0 && view.scale === 1;
}
