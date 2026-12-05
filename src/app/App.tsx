import { useEffect } from "react";
import { toast } from "sonner";
import { Toaster } from "@/components/ui/sonner";
import { TooltipProvider } from "@/components/ui/tooltip";
import { notifyOnEvent } from "@/features/agents/notifications";
import { OnboardingGate } from "@/features/onboarding/OnboardingGate";
import { followProcessOutput } from "@/features/processes/output-store";
import { followExternalAgents } from "@/features/external/store";
import { followModelChanges } from "@/features/providers";
import { DeleteArtifactDialog } from "@/features/artifacts/DeleteArtifactDialog";
import { DiscardFileDialog } from "@/features/file-chat/DiscardFileDialog";
import { ExtensionDialogs, ExtensionsPage, useExtensionsRuntime } from "@/features/extensions";
import { ExtensionHost } from "@/features/extensions/host";
import { CommandPalette } from "@/features/palette/CommandPalette";
import { StartScreen } from "@/features/projects/StartScreen";
import { PreferencesPage, useApplyPreferences } from "@/features/preferences";
import { useActiveTab } from "@/features/workspace/tabs-store";
import { StaleEngineBanner } from "@/features/handshake/StaleEngineBanner";
import { followDeletedAgents } from "@/features/workspace/close-deleted";
import { followTurnedOffExtensions } from "@/features/workspace/close-extension-panels";
import { Workspace } from "@/features/workspace/Workspace";
import { startSync } from "@/store/sync";
import { useWorkspace } from "@/store/workspace";
import { PaneBoundary } from "./PaneBoundary";
import { TitleBar } from "./TitleBar";
import { useNativeMenuGuard } from "./use-native-menu-guard";
import { useShortcuts } from "./use-shortcuts";

export function App() {
  useShortcuts();
  useNativeMenuGuard();
  useApplyPreferences();
  useExtensionsRuntime();

  useEffect(() => {
    let stop: (() => void) | undefined;
    let cancelled = false;
    const stopClosingDeleted = followDeletedAgents();
    const stopClosingExtensionPanels = followTurnedOffExtensions();
    Promise.all([useWorkspace.getState().load(), startSync(notifyOnEvent), followModelChanges(), followProcessOutput(), followExternalAgents()])
      .then(([, unlistenAgents, unlistenModels, unlistenOutput, unlistenExternal]) => {
        const unlisten = () => {
          unlistenAgents();
          unlistenModels();
          unlistenOutput();
          unlistenExternal();
        };
        if (cancelled) unlisten();
        else stop = unlisten;
      })
      .catch((err) => toast.error("Couldn't connect to the engine", { description: String(err) }));
    return () => {
      cancelled = true;
      stop?.();
      stopClosingDeleted();
      stopClosingExtensionPanels();
    };
  }, []);

  return (
    <TooltipProvider>
      <OnboardingGate>
        <div className="flex h-full flex-col">
          <TitleBar />
          <StaleEngineBanner />
          <div className="min-h-0 flex-1">
            <ActiveWorkspace />
          </div>
        </div>
        <CommandPalette />
        <ExtensionDialogs />
        <ExtensionHost />
        <DeleteArtifactDialog />
        <DiscardFileDialog />
      </OnboardingGate>
      <Toaster position="bottom-right" />
    </TooltipProvider>
  );
}

/**
 * Only the active top-level tab's dock is mounted; the others are restored from their saved
 * layouts. Each tab's content fades in as it's switched to.
 */
function ActiveWorkspace() {
  const tab = useActiveTab();
  return (
    <div key={tab?.id ?? "start"} className="h-full animate-fade-in">
      {!tab ? (
        <StartScreen />
      ) : tab.kind === "settings" ? (
        <PreferencesPage />
      ) : tab.kind === "extensions" ? (
        <ExtensionsPage />
      ) : (
        <PaneBoundary>
          <Workspace tab={tab} />
        </PaneBoundary>
      )}
    </div>
  );
}
