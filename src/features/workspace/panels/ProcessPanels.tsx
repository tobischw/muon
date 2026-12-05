import { useEffect } from "react";
import { PanelMessage } from "@/features/inspector/PanelMessage";
import { ProcessList } from "@/features/processes/ProcessList";
import { shortCommand } from "@/features/processes/processes";
import { ProcessView } from "@/features/processes/ProcessView";
import { useAgents } from "@/store/agents-store";
import { useActiveProject } from "../tabs-store";
import { useThreadFor } from "../use-active-thread";
import type { PanelProps } from "./types";

export function ProcessesPanel({ params }: PanelProps<"processes">) {
  const threadId = useThreadFor(params.threadId);
  const projectId = useActiveProject();
  if (!threadId && !projectId) return <PanelMessage>Open a project to see its processes.</PanelMessage>;
  return <ProcessList threadId={threadId} projectId={projectId} />;
}

export function ProcessPanel({ params, api }: PanelProps<"process">) {
  const command = useAgents((s) => s.processes[params.processId]?.command);

  useEffect(() => {
    if (command) api.setTitle(shortCommand(command, 40));
  }, [api, command]);

  return <ProcessView processId={params.processId} />;
}
