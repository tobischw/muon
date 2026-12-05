import { GitBranch, History, ListChecks, Network, Radar, Shapes, type LucideIcon } from "lucide-react";
import { Button } from "@/components/ui/button";
import { DitherArt, orbScene } from "@/features/brand";
import { useEnterKey } from "./use-enter-key";

interface Feature {
  icon: LucideIcon;
  title: string;
  body: string;
}

const FEATURES: Feature[] = [
  {
    icon: Radar,
    title: "See what every agent is doing",
    body: "Live status, the current step, time and cost for each agent, and a timeline you can scrub.",
  },
  {
    icon: Network,
    title: "Split big jobs",
    body: "A thread hands parts of the work to subagents that run side by side. You can open any of them.",
  },
  {
    icon: GitBranch,
    title: "A branch per thread",
    body: "Each thread works in its own git worktree, so your checkout stays untouched until you merge.",
  },
  {
    icon: History,
    title: "Go back to any turn",
    body: "Every turn is saved as a checkpoint. Fork from one to try a different approach.",
  },
  {
    icon: ListChecks,
    title: "Plans you can change",
    body: "Agents keep a task list. Add to it, reorder it, or tell them what to do next.",
  },
  {
    icon: Shapes,
    title: "Bring any model",
    body: "Claude, GPT, Gemini, OpenRouter or a local model. Pick one per thread.",
  },
];

/** The first thing a new user sees: the mark, what Muon does, and the way in. */
export function WelcomeStep({ onNext }: { onNext: () => void }) {
  useEnterKey(onNext);

  return (
    <div className="flex flex-col items-center gap-10 text-center">
      <div className="flex animate-fade-up flex-col items-center gap-6">
        <DitherArt scene={orbScene} scale={3} label="Muon" />
        <header className="flex flex-col gap-2">
          <h1 className="text-4xl font-semibold tracking-tight">Welcome to Muon</h1>
          <p className="text-lg text-muted-foreground">Run coding agents and follow every step they take.</p>
        </header>
      </div>
      <ul className="grid w-full grid-cols-1 gap-3 text-left sm:grid-cols-2 lg:grid-cols-3">
        {FEATURES.map((feature, i) => (
          <FeatureCard key={feature.title} feature={feature} delayMs={120 + i * 50} />
        ))}
      </ul>
      <Button size="lg" onClick={onNext} autoFocus className="min-w-40 animate-fade-up">
        Get started
      </Button>
    </div>
  );
}

function FeatureCard({ feature: { icon: Icon, title, body }, delayMs }: { feature: Feature; delayMs: number }) {
  return (
    <li
      className="flex animate-fade-up flex-col gap-2 rounded-lg border bg-card/40 p-4 [animation-fill-mode:backwards]"
      style={{ animationDelay: `${delayMs}ms` }}
    >
      <Icon className="size-4 text-muted-foreground" />
      <h2 className="font-medium">{title}</h2>
      <p className="text-sm leading-relaxed text-muted-foreground">{body}</p>
    </li>
  );
}
