import { useEffect } from "react";
import { PanelMessage } from "@/features/inspector/PanelMessage";
import { ExtensionFrame } from "@/features/extensions/host";
import { useExtensions } from "@/features/extensions/store";
import type { FrameContext } from "@/lib/extension-host-api";
import { useActiveProject } from "../tabs-store";
import { useThreadFor } from "../use-active-thread";
import type { PanelProps } from "./types";

/** A panel an extension contributes. Thread-scoped panels follow the active thread, project-scoped ones the tab's project. */
export function ExtensionPanel({ params, api }: PanelProps<"extension">) {
  const panel = useExtensions((s) => s.contributions?.panels.find((p) => p.extensionId === params.extensionId && p.id === params.panelId));
  const threadId = useThreadFor(params.threadId);
  const activeProject = useActiveProject();
  const projectId = params.projectId ?? activeProject;

  useEffect(() => {
    if (panel) api.setTitle(panel.title);
  }, [api, panel]);

  if (!panel) return <PanelMessage>This extension panel isn't available. The extension may be disabled.</PanelMessage>;
  const context: FrameContext = {
    surface: "panel",
    panelId: panel.id,
    projectId: panel.scope === "global" ? undefined : (projectId ?? undefined),
    threadId: panel.scope === "thread" ? (threadId ?? undefined) : undefined,
    params: params.params,
  };
  return <ExtensionFrame extensionId={panel.extensionId} entry={panel.entry} context={context} onTitle={(title) => api.setTitle(title)} />;
}
