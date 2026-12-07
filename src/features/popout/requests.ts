// What a pop-out asks of the main window: opening things that need a top-level tab of their own
// (a project, Settings, another thread, a web page) and taking panels back. Sent as app events
// from one window's page to the other's.
import { emitTo, listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { PanelParams } from "@/features/workspace/panels";
import type { AgentId, ProjectId } from "@/lib/protocol";
import { MAIN_WINDOW_LABEL } from "./window-mode";

const CHANNEL = "muon://main-window-request";

/** A panel on its way to another window, with the title its tab had. */
export interface MovedPanel {
  params: PanelParams;
  title: string;
}

export type MainWindowRequest =
  | { type: "openAgent"; agentId: AgentId; keep?: boolean; beside?: boolean; itemKey?: string }
  | { type: "openProjectThread"; projectId: ProjectId; threadId: AgentId }
  | { type: "openBrowser"; url?: string }
  | { type: "openProject"; projectId: ProjectId }
  | { type: "openSettings" }
  | { type: "openExtensions" }
  | { type: "showStart" }
  | { type: "detach"; projectId: ProjectId; panel: PanelParams; title: string }
  /** Panels moving back into their project's tab; the last one is focused. */
  | { type: "takePanels"; projectId: ProjectId; panels: MovedPanel[] };

export function askMainWindow(request: MainWindowRequest): void {
  emitTo(MAIN_WINDOW_LABEL, CHANNEL, request).catch((err) => console.warn("couldn't reach the main window", err));
}

/** The main window's end. Resolves to the unlisten function. */
export function onMainWindowRequest(handler: (request: MainWindowRequest) => void): Promise<UnlistenFn> {
  return listen<MainWindowRequest>(CHANNEL, (e) => handler(e.payload));
}
