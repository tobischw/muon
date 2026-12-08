import { useEffect } from "react";
import { toast } from "sonner";
import { Toaster } from "@/components/ui/sonner";
import { TooltipProvider } from "@/components/ui/tooltip";
import { announceMissedReminders, notifyOnEvent } from "@/features/agents/notifications";
import { followWaitingOnYou } from "@/features/agents/dock-waiting";
import { useDockCommands } from "@/features/dock/dock-commands";
import { OnboardingGate } from "@/features/onboarding/OnboardingGate";
import { followProcessOutput } from "@/features/processes/output-store";
import { followExternalAgents } from "@/features/external/store";
import { announceLayoutSuggestion } from "@/features/layouts/announce";
import { followModelChanges, ProfileBuilderDialog } from "@/features/providers";
import { MultiplayerDialogs } from "@/features/multiplayer/MultiplayerDialogs";
import { RecurringDialogs } from "@/features/schedule/RecurringDialogs";
import { followJoinRequests } from "@/features/multiplayer/join-announcements";
import { followMultiplayer } from "@/features/multiplayer/store";
import { usePresenceReport } from "@/features/multiplayer/use-presence-report";
import { AddRunnerDialog } from "@/features/runners/AddRunnerDialog";
import { followRunners } from "@/features/runners/store";
import { followUpdates } from "@/features/updates/store";
import { DeleteArtifactDialog } from "@/features/artifacts/DeleteArtifactDialog";
import { DiscardFileDialog } from "@/features/file-chat/DiscardFileDialog";
import { GitDialogs } from "@/features/git/GitDialogs";
import { ExtensionDialogs, ExtensionsPage, GuardOffBanner, useExtensionsRuntime } from "@/features/extensions";
import { ExtensionHost } from "@/features/extensions/host";
import { CommandPalette } from "@/features/palette/CommandPalette";
import { followOpenedFolders } from "@/features/projects/opened-folders";
import { followPopouts, restorePopouts } from "@/features/popout/main-window";
import { PopoutTitleBar } from "@/features/popout/PopoutTitleBar";
import { inMainWindow, isMainWindow } from "@/features/popout/window-mode";
import { StartScreen } from "@/features/projects/StartScreen";
import { PreferencesPage, useApplyPreferences } from "@/features/preferences";
import { useKeptDockTabs } from "@/features/workspace/kept-tabs";
import { useActiveTab } from "@/features/workspace/tabs-store";
import { StaleEngineBanner } from "@/features/handshake/StaleEngineBanner";
import { followDeletedAgents } from "@/features/workspace/close-deleted";
import { followTurnedOffExtensions } from "@/features/workspace/close-extension-panels";
import { followThreadPins } from "@/features/workspace/thread-pins";
import { Workspace } from "@/features/workspace/Workspace";
import { cn } from "@/lib/utils";
import { startSync } from "@/store/sync";
import { useWorkspace } from "@/store/workspace";
import { PaneBoundary } from "./PaneBoundary";
import { TitleBar } from "./TitleBar";
import { useNativeMenuGuard } from "./use-native-menu-guard";
import { useShortcuts } from "./use-shortcuts";

export function App() {
  useShortcuts();
  useDockCommands();
  useNativeMenuGuard();
  useApplyPreferences();
  useExtensionsRuntime();
  usePresenceReport();

  useEffect(() => {
    let stop: (() => void) | undefined;
    let cancelled = false;
    const stopClosingDeleted = followDeletedAgents();
    const stopClosingExtensionPanels = followTurnedOffExtensions();
    // Once per app, so the main window's; pop-out windows follow the engine for themselves.
    const stopCheckingForUpdates = inMainWindow(followUpdates);
    const stopFollowingPins = inMainWindow(followThreadPins);
    const stopTellingDock = inMainWindow(followWaitingOnYou);
    const stopAnnouncingJoinRequests = inMainWindow(followJoinRequests);
    const loaded = useWorkspace.getState().load();
    Promise.all([
      loaded,
      startSync((env, before) => {
        if (!isMainWindow()) return;
        notifyOnEvent(env, before);
        announceLayoutSuggestion(env);
      }),
      followModelChanges(),
      followProcessOutput(),
      followExternalAgents(),
      followRunners(),
      followMultiplayer(),
      // After the projects load, so a folder that's already a project is recognised.
      inMainWindow(() => loaded.then(followOpenedFolders)),
      inMainWindow(followPopouts),
    ])
      .then(([, unlistenAgents, unlistenModels, unlistenOutput, unlistenExternal, unlistenRunners, unlistenMultiplayer, unlistenFolders, unlistenPopouts]) => {
        const unlisten = () => {
          unlistenPopouts();
          unlistenFolders();
          unlistenAgents();
          unlistenModels();
          unlistenOutput();
          unlistenExternal();
          unlistenRunners();
          unlistenMultiplayer();
        };
        if (cancelled) unlisten();
        else stop = unlisten;
        if (!isMainWindow()) return;
        announceMissedReminders();
        // Projects and threads are known by now, so pop-outs of removed ones are dropped.
        if (!cancelled) restorePopouts();
      })
      .catch((err) => toast.error("Couldn't connect to the engine", { description: String(err) }));
    return () => {
      cancelled = true;
      stop?.();
      stopClosingDeleted();
      stopClosingExtensionPanels();
      stopCheckingForUpdates();
      stopFollowingPins();
      stopTellingDock();
      stopAnnouncingJoinRequests();
    };
  }, []);

  return (
    <TooltipProvider>
      <OnboardingGate>
        <div className="flex h-full flex-col">
          {isMainWindow() ? (
            <>
              <TitleBar />
              <StaleEngineBanner />
              <GuardOffBanner />
            </>
          ) : (
            <PopoutTitleBar />
          )}
          <div className="min-h-0 flex-1">
            <ActiveWorkspace />
          </div>
        </div>
        <CommandPalette />
        <ExtensionDialogs />
        <ExtensionHost />
        <DeleteArtifactDialog />
        <DiscardFileDialog />
        <GitDialogs />
        <MultiplayerDialogs />
        <RecurringDialogs />
        <AddRunnerDialog />
        <ProfileBuilderDialog />
      </OnboardingGate>
      <Toaster position="bottom-right" />
    </TooltipProvider>
  );
}

/**
 * The active top-level tab. The docks of the last few tabs shown stay mounted and hidden, so
 * switching back is instant; older ones are restored from their saved layouts. The start screen,
 * Settings and Extensions fade in as they're switched to.
 */
function ActiveWorkspace() {
  const tab = useActiveTab();
  const docks = useKeptDockTabs();
  const page = !tab ? <StartScreen /> : tab.kind === "settings" ? <PreferencesPage /> : tab.kind === "extensions" ? <ExtensionsPage /> : null;
  return (
    <>
      {docks.map((dockTab) => (
        <div key={dockTab.id} className={cn("h-full", dockTab.id !== tab?.id && "hidden")}>
          <PaneBoundary>
            <Workspace tab={dockTab} shown={dockTab.id === tab?.id} />
          </PaneBoundary>
        </div>
      ))}
      {page && (
        <div key={tab?.id ?? "start"} className="h-full animate-fade-in">
          {page}
        </div>
      )}
    </>
  );
}
