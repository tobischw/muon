import { useEffect, useRef, useState } from "react";
import { PanelMessage } from "@/features/inspector/PanelMessage";
import { shellFor } from "@/features/processes/actions";
import { ProcessList } from "@/features/processes/ProcessList";
import { isRunning, shortCommand } from "@/features/processes/processes";
import { ProcessView } from "@/features/processes/ProcessView";
import { fileName } from "@/lib/path";
import { useAgents } from "@/store/agents-store";
import { useActiveProject } from "../tabs-store";
import { useActiveThreadId, useThreadFor } from "../use-active-thread";
import type { PanelProps } from "./types";

export function ProcessesPanel({ params, api }: PanelProps<"processes">) {
  const threadId = useThreadFor(params.threadId);
  const projectId = useActiveProject();
  if (!threadId && !projectId) return <PanelMessage>Open a project to see its processes.</PanelMessage>;
  return <ProcessList listId={api.id} threadId={threadId} projectId={projectId} />;
}

export function ProcessPanel({ params, api }: PanelProps<"process">) {
  const command = useAgents((s) => s.processes[params.processId]?.command);

  useEffect(() => {
    if (command) api.setTitle(shortCommand(command, 40));
  }, [api, command]);

  return <ProcessView processId={params.processId} />;
}

/**
 * The user's shell. It starts one when opened, and again when a restored layout finds its shell
 * gone (Muon quit). Exiting the shell closes the tab, as in other terminals.
 */
export function TerminalPanel({ params, api }: PanelProps<"terminal">) {
  const activeThread = useActiveThreadId();
  const threadId = params.agentId ?? activeThread;
  const process = useAgents((s) => (params.processId ? s.processes[params.processId] : undefined));
  const [error, setError] = useState<string | null>(null);
  // Whether its shell was already over when the tab appeared, rather than ending while shown.
  const endedBeforeShown = useRef(process !== undefined && !isRunning(process));
  const needsShell = !params.processId || endedBeforeShown.current;

  useEffect(() => {
    if (!needsShell || !threadId) return;
    let current = true;
    shellFor(api.id, threadId).then(
      (shell) => {
        if (!current) return;
        endedBeforeShown.current = false;
        api.updateParameters({ ...params, processId: shell.id, agentId: threadId });
      },
      (err: unknown) => current && setError(String(err)),
    );
    return () => {
      current = false;
    };
  }, [api, params, needsShell, threadId]);

  const exited = process?.status.state === "exited" && !endedBeforeShown.current;
  useEffect(() => {
    if (exited) api.close();
  }, [api, exited]);

  useEffect(() => {
    if (process) api.setTitle(fileName(process.command));
  }, [api, process]);

  if (error) return <PanelMessage>Couldn't start a shell: {error}</PanelMessage>;
  if (!threadId) return <PanelMessage>Open a thread to start a terminal in its folder.</PanelMessage>;
  if (needsShell || !params.processId) return null;
  return <ProcessView processId={params.processId} autoFocus />;
}
