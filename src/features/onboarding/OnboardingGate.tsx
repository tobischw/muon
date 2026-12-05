import { useRef, useState, type ReactNode } from "react";
import { useTabs } from "@/features/workspace/tabs-store";
import { useWorkspace } from "@/store/workspace";
import { OnboardingFlow } from "./OnboardingFlow";

/**
 * Shows first-run onboarding until there is an API key and confirmed defaults.
 * Settings are loaded elsewhere; until they arrive this renders nothing.
 */
export function OnboardingGate({ children }: { children: ReactNode }) {
  const settings = useWorkspace((s) => s.settings);
  const hasProjects = useWorkspace((s) => s.projects.length > 0);
  // Latched: saving the defaults completes onboarding, but the flow still offers its last step.
  const [onboarding, setOnboarding] = useState(false);
  const tabAtStart = useRef<string | null>(null);
  if (settings && (!settings.hasApiKey || !settings.onboarded) && !onboarding) {
    tabAtStart.current = useTabs.getState().activeTabId;
    setOnboarding(true);
  }

  if (!settings) return null;
  if (onboarding) return <OnboardingFlow settings={settings} hasProjects={hasProjects} onDone={() => finish(tabAtStart.current, setOnboarding)} />;
  return children;
}

/**
 * Lands on the start screen ("What do you want to build?"), not whatever tab was open before,
 * often Settings. A project tab opened during onboarding (its folder step) stays in front.
 */
function finish(tabAtStart: string | null, setOnboarding: (on: boolean) => void) {
  const tabs = useTabs.getState();
  const active = tabs.tabs.find((t) => t.id === tabs.activeTabId);
  const openedProject = active?.kind === "project" && active.id !== tabAtStart;
  if (!openedProject) tabs.showStart();
  setOnboarding(false);
}
