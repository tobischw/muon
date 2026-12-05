import { count, type ContextProgress } from "../context-progress";

/** "23 files read · 8 searches · 6 folders" */
export function BuildStats({ progress }: { progress: ContextProgress }) {
  const parts = [`${count(progress.filesRead, "file")} read`, count(progress.searches, "search", "searches"), count(progress.folders, "folder")];
  return <p className="text-xs text-muted-foreground tabular-nums">{parts.join(" · ")}</p>;
}
