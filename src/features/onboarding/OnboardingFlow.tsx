import { useState } from "react";
import type { AgentOptions, Settings } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { DefaultsStep } from "./DefaultsStep";
import { FolderStep } from "./FolderStep";
import { KeyStep } from "./KeyStep";
import { WelcomeStep } from "./WelcomeStep";

type Step = "welcome" | "key" | "defaults" | "folder";

/** Steps are planned once, so saving the key doesn't shift the ones after it. */
function planSteps(hasKey: boolean, hasProjects: boolean): Step[] {
  const steps: Step[] = ["welcome"];
  if (!hasKey) steps.push("key");
  steps.push("defaults");
  if (!hasProjects) steps.push("folder");
  return steps;
}

interface OnboardingFlowProps {
  settings: Settings;
  hasProjects: boolean;
  onDone: () => void;
}

/** First run: a welcome, a provider key, how agents work, and a first folder, one card at a time. */
export function OnboardingFlow({ settings, hasProjects, onDone }: OnboardingFlowProps) {
  const [steps] = useState(() => planSteps(settings.hasApiKey, hasProjects));
  const [index, setIndex] = useState(0);
  // Auto-allow is the default, but the user confirms it here.
  const [draft, setDraft] = useState<AgentOptions>({ ...settings.defaults, mode: "fullAuto" });

  const next = () => (index + 1 < steps.length ? setIndex(index + 1) : onDone());
  const back = index > 0 ? () => setIndex(index - 1) : undefined;
  const step = steps[index];

  return (
    <div className="flex h-full flex-col">
      <div data-tauri-drag-region className="h-11 shrink-0" />
      <main className="flex flex-1 flex-col items-center justify-center overflow-y-auto px-6 pb-11">
        {/* The welcome is wider: its feature cards sit in a grid. */}
        <div className={cn("flex w-full flex-col gap-8 py-8", step === "welcome" ? "max-w-4xl" : "max-w-lg")}>
          {/* The welcome stands alone; the dots count the setup steps after it. */}
          {step !== "welcome" && steps.length > 2 && <StepDots count={steps.length - 1} current={index - 1} />}
          <div key={step}>
            {step === "welcome" && <WelcomeStep onNext={next} />}
            {step === "key" && (
              <KeyStep
                model={draft.model}
                onNext={(model) => {
                  setDraft({ ...draft, model });
                  next();
                }}
              />
            )}
            {step === "defaults" && <DefaultsStep draft={draft} onChange={setDraft} onNext={next} onBack={back} />}
            {step === "folder" && <FolderStep onDone={onDone} onBack={() => setIndex(index - 1)} />}
          </div>
        </div>
      </main>
    </div>
  );
}

function StepDots({ count, current }: { count: number; current: number }) {
  return (
    <div role="img" aria-label={`Step ${current + 1} of ${count}`} className="flex gap-1.5">
      {Array.from({ length: count }, (_, i) => (
        <span
          key={i}
          className={cn(
            "h-1.5 rounded-full transition-all duration-300",
            i === current ? "w-5 bg-foreground" : i < current ? "w-1.5 bg-foreground/40" : "w-1.5 bg-border",
          )}
        />
      ))}
    </div>
  );
}
