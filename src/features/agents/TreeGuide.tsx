import { guideLeft } from "./tree";

/** The faint vertical line joining a row's children to it; sits in their `relative` container. */
export function TreeGuide({ level }: { level: number }) {
  return (
    <span aria-hidden className="pointer-events-none absolute top-0 bottom-2 w-px bg-border" style={{ left: guideLeft(level) }} />
  );
}
