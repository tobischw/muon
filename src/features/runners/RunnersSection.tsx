import { useEffect, useState } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { usePreferences } from "@/features/preferences/store";
import type { RunnerSummary } from "@/lib/protocol";
import { openAddRunner } from "./add-runner-store";
import { RemoveRunnerDialog } from "./RemoveRunnerDialog";
import { RunnerDot } from "./RunnerBadges";
import { computerLine, defaultRunnerId, RUNNER_STATE_LABEL, runnerName, takesThisMacsProjects } from "./runners";
import { DEFAULT_RUNNER_KEY } from "./settings";
import { loadRunners, setDefaultRunner, useRunners } from "./store";

/** Settings → Computers: this Mac, your runners and hosts shared with you, where new threads go, and adding one. */
export function RunnersSection() {
  const runners = useRunners((s) => s.list);
  const [removing, setRemoving] = useState<RunnerSummary | null>(null);

  useEffect(() => {
    void loadRunners().catch((err) => toast.error("Couldn't list runners", { description: String(err) }));
  }, []);

  return (
    <div className="flex flex-col gap-1 py-2 pl-5">
      <p className="pb-2 text-sm text-muted-foreground">
        Where agents run: this Mac, servers of yours that stay on, and computers others shared projects from. Threads on a server keep going while this
        Mac sleeps or Muon is closed.
      </p>
      {runners.map((runner) => (
        <RunnerRow key={runner.id} runner={runner} onRemove={() => setRemoving(runner)} />
      ))}
      {runners.filter(takesThisMacsProjects).length > 1 && <DefaultRunner runners={runners.filter(takesThisMacsProjects)} />}
      <button
        type="button"
        onClick={openAddRunner}
        className="self-start py-2 text-sm text-muted-foreground underline-offset-2 hover:text-foreground hover:underline"
      >
        Add a runner…
      </button>
      {removing && <RemoveRunnerDialog runner={removing} onClose={() => setRemoving(null)} />}
    </div>
  );
}

function RunnerRow({ runner, onRemove }: { runner: RunnerSummary; onRemove: () => void }) {
  return (
    <div className="flex items-start gap-3 border-b py-3 last:border-b-0">
      <RunnerDot runner={runner} className="mt-2" />
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <div className="flex items-baseline gap-2">
          <span className="font-medium">{runnerName(runner)}</span>
          {runner.url && <span className="selectable truncate font-mono text-xs text-muted-foreground">{runner.url}</span>}
        </div>
        {computerLine(runner) && <p className="text-xs text-muted-foreground">{computerLine(runner)}</p>}
        {runner.state !== "connected" && (
          <p className="selectable text-xs text-muted-foreground">
            {RUNNER_STATE_LABEL[runner.state]}
            {runner.error && `: ${runner.error}`}
          </p>
        )}
      </div>
      {!runner.local && (
        <Button size="sm" variant="ghost" onClick={onRemove} className="text-muted-foreground">
          Remove
        </Button>
      )}
    </div>
  );
}

/** The default target, titled as the registry names `runners.defaultTarget`. */
function DefaultRunner({ runners }: { runners: RunnerSummary[] }) {
  const title = usePreferences((s) => s.prefs?.specs.find((spec) => spec.key === DEFAULT_RUNNER_KEY)?.title) ?? "Run new threads on";
  const change = (id: string) =>
    void setDefaultRunner(id).catch((err) => toast.error("Couldn't change the default", { description: String(err) }));
  return (
    <label className="flex items-center justify-between gap-4 py-3 text-sm">
      <span className="font-medium">{title}</span>
      <select
        value={defaultRunnerId(runners)}
        onChange={(e) => change(e.target.value)}
        className="h-8 rounded-md border bg-transparent px-2 text-sm text-foreground"
      >
        {runners.map((runner) => (
          <option key={runner.id} value={runner.id}>
            {runnerName(runner)}
          </option>
        ))}
      </select>
    </label>
  );
}
