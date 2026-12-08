import { AppWindow, GitCompare, type LucideIcon } from "lucide-react";
import { useDrafts } from "@/features/chat/drafts-store";
import { iconSource } from "@/features/extensions/icons";
import { useExtensions } from "@/features/extensions/store";
import { barActions } from "@/features/merging/merge-state";
import { useMergePrompt } from "@/features/merging/use-merge";
import { useSetting } from "@/features/preferences/store";
import { finishedTurn, type AgentState } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { pickStep } from "./actions";
import { nextSteps, OPEN_PR_COMMAND, SUGGEST_KEY, type NextStep } from "./next-steps";
import { useNextSteps } from "./next-steps-store";

/** Under a finished thread's last reply: a quiet row of what to do next, until the user types, sends or picks one. */
export function NextSteps({ agent }: { agent: AgentState }) {
  const id = agent.info.id;
  const draft = useDrafts((s) => s.drafts[id] ?? "");
  const cleared = useNextSteps((s) => s.cleared[id]);
  const mergePrompt = useMergePrompt(agent);
  const processes = useAgents((s) => s.processes);
  const openPr = useExtensions((s) => s.contributions?.commands.find((c) => c.id === OPEN_PR_COMMAND) ?? null);
  const suggest = useSetting<boolean>(SUGGEST_KEY, true);
  const turn = finishedTurn(agent);
  const steps = nextSteps(agent, {
    draft,
    cleared,
    mergeBarReviews: mergePrompt !== null && barActions(mergePrompt).includes("review"),
    processes: Object.values(processes),
    openPr,
    suggest,
  });
  if (turn === null || steps.length === 0) return null;

  return (
    <div className="-mt-3 flex flex-wrap items-center gap-2" aria-label="Next steps">
      {steps.map((step) => (
        <button
          key={`${step.kind}:${step.label}`}
          type="button"
          title={step.kind === "prompt" ? "Click to edit before sending, ⌘-click to send" : undefined}
          onClick={(e) => pickStep(agent.info, turn, step, e.metaKey || e.ctrlKey)}
          className="inline-flex h-7 max-w-full items-center gap-1.5 rounded-full border px-3 text-sm text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
        >
          <StepIcon step={step} />
          <span className="truncate">{step.label}</span>
        </button>
      ))}
    </div>
  );
}

const ICONS: Partial<Record<NextStep["kind"], LucideIcon>> = { review: GitCompare, preview: AppWindow };

/** App actions carry an icon; requests for the agent read as plain words. */
function StepIcon({ step }: { step: NextStep }) {
  if (step.kind === "command") {
    const source = iconSource(step.command.icon ?? null);
    return source.kind === "lucide" ? <source.icon className="size-3.5 shrink-0" /> : <img src={source.url} alt="" className="size-3.5 shrink-0 grayscale" />;
  }
  const Icon = ICONS[step.kind];
  return Icon ? <Icon className="size-3.5 shrink-0" /> : null;
}
