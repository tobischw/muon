import type { InstallProgress } from "./store";
import { installFraction, installLabel } from "./model";

/** Stands in for the main button while an install runs: a thin bar and what's happening. */
export function InstallProgressBar({ progress }: { progress: InstallProgress }) {
  const { phase, received, total } = progress;
  const label = installLabel(phase, received, total);
  const percent = Math.round(installFraction(phase, received, total) * 100);
  return (
    <div role="progressbar" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent} className="flex w-40 flex-col gap-1">
      <span className="text-xs text-muted-foreground tabular-nums">{label}</span>
      <span className="h-0.5 w-full overflow-hidden rounded-full bg-border">
        <span className="block h-full bg-foreground transition-[width]" style={{ width: `${percent}%` }} />
      </span>
    </div>
  );
}
