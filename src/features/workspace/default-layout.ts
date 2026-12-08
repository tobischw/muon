// The layout a project tab starts with: [Threads, Files] | [agent] | [Project, Source control] over [Artifacts].
// With the activity bar on, just the sidebar (on Threads) and the agent.
import type { DockviewApi } from "dockview-react";
import type { AgentId } from "@/lib/protocol";
import { placePanel } from "./placement";
import type { PanelParams } from "./panels";
import { activityBarOn } from "./sidebar/setting";
import { applySidebarLayout } from "./sidebar/sidebar-group";

export function applyProjectLayout(api: DockviewApi, agentId: AgentId | null): void {
  if (activityBarOn()) {
    applySidebarLayout(api, agentId ? { kind: "agent", agentId } : { kind: "newThread" });
    return;
  }
  api.clear();
  const threads = placePanel(api, { kind: "threads" });
  placePanel(api, { kind: "fileTree" }, { position: { referencePanel: threads, direction: "within" } });
  threads.api.setActive();

  const main = placePanel(api, agentId ? { kind: "agent", agentId } : { kind: "newThread" }, {
    keep: true,
    position: { referencePanel: threads, direction: "right" },
  });
  const project = placePanel(api, { kind: "project" }, { position: { referencePanel: main, direction: "right" } });
  const source = placePanel(api, { kind: "sourceControl" }, { position: { referencePanel: project, direction: "within" } });
  const artifacts = placePanel(api, { kind: "artifacts" }, { position: { referencePanel: project, direction: "below" } });
  // Without a thread, the project (and its context being built) is what there is to follow.
  (agentId ? source : project).api.setActive();

  threads.group.api.setSize({ width: 280 });
  project.group.api.setSize({ width: 380 });
  // Roughly 60/40 between the side views and artifacts; before the dock is measured the split stays even.
  if (api.height > 0) artifacts.group.api.setSize({ height: Math.round(api.height * 0.4) });
  main.api.setActive();
}

export function applyDetachedLayout(api: DockviewApi, panel: PanelParams, title: string): void {
  api.clear();
  placePanel(api, panel, { keep: true, title });
}
