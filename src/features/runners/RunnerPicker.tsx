import { Server } from "lucide-react";
import { useShallow } from "zustand/react/shallow";
import { Choice, Picker } from "@/features/chat/ComposerPicker";
import type { RunnerId } from "@/lib/protocol";
import { RUNNER_STATE_LABEL, runnerName, takesThisMacsProjects } from "./runners";
import { useRunners } from "./store";

interface RunnerPickerProps {
  value: RunnerId;
  onChange: (id: RunnerId) => void;
  /** Words before the picker, where the toolbar's context doesn't say what it picks. */
  label?: string;
}

/**
 * Where a new thread in one of this Mac's projects runs. Only shown once a runner can take them;
 * until then everything runs here. A runner's own projects start their threads there anyway.
 */
export function RunnerPicker({ value, onChange, label }: RunnerPickerProps) {
  const runners = useRunners(useShallow((s) => s.list.filter(takesThisMacsProjects)));
  if (runners.length < 2) return null;
  const current = runners.find((r) => r.id === value);
  const picker = (
    <Picker label={current ? runnerName(current) : "Choose a runner"} heading="Runs on" icon={Server} keepIcon>
      {runners.map((runner) => (
        <Choice
          key={runner.id}
          selected={runner.id === value}
          onSelect={() => onChange(runner.id)}
          hint={runner.state === "connected" ? undefined : RUNNER_STATE_LABEL[runner.state]}
        >
          {runnerName(runner)}
        </Choice>
      ))}
    </Picker>
  );
  return label ? (
    <div className="flex items-center gap-2">
      <span className="text-sm text-muted-foreground">{label}</span>
      {picker}
    </div>
  ) : (
    picker
  );
}
