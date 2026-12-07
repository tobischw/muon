// What the items of Muon's macOS Dock menu do. The menu itself is native (src-tauri/src/dock.rs);
// a click shows the window and sends one of these.
import { useEffect } from "react";
import { listen } from "@tauri-apps/api/event";
import type { AgentId, ProjectId } from "@/lib/protocol";
import { isMainWindow } from "@/features/popout/window-mode";
import { openPreferences } from "@/features/preferences";
import { openAgent, openNewThread } from "@/features/workspace/open";
import { useTabs } from "@/features/workspace/tabs-store";
import { useFocus } from "@/store/focus";

/** Must match DOCK_COMMAND in src-tauri/src/dock.rs. */
export const DOCK_COMMAND = "muon://dock-command";

/** Mirrors `DockAction` in crates/muon-core/src/dock.rs. */
export type DockCommand =
  | { type: "newThread" }
  | { type: "newProject" }
  | { type: "openThread"; threadId: AgentId }
  | { type: "openProject"; projectId: ProjectId }
  | { type: "settings" };

export function runDockCommand(command: DockCommand): void {
  switch (command.type) {
    case "newThread":
      openNewThread();
      break;
    case "newProject":
      useTabs.getState().showStart();
      useFocus.getState().focusInput("composer");
      break;
    case "openThread":
      openAgent(command.threadId);
      break;
    case "openProject":
      useTabs.getState().openProject(command.projectId);
      break;
    case "settings":
      openPreferences();
      break;
  }
}

/** Runs the Dock menu's commands while the app is mounted, in the main window, which they show. */
export function useDockCommands(): void {
  useEffect(() => {
    if (!isMainWindow()) return;
    const unlisten = listen<DockCommand>(DOCK_COMMAND, (e) => runDockCommand(e.payload));
    return () => void unlisten.then((stop) => stop());
  }, []);
}
