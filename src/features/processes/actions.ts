// What the user does with a process. Failures surface as toasts.
import { toast } from "sonner";
import { api } from "@/lib/api";
import type { AgentId, ProcessId, ProcessInfo } from "@/lib/protocol";
import { openLink } from "@/features/browser/open";
import { mayOpenTerminalNow } from "@/features/multiplayer/use-people";
import { useAgents } from "@/store/agents-store";
import { activeThreadId, openPanel } from "@/features/workspace/open";
import { portUrl, processLabel } from "./processes";
import { inputQueue } from "./terminal/input-queue";
import type { TerminalSize } from "./terminal/Terminal";

function failed(what: string) {
  return (err: unknown) => toast.error(what, { description: String(err) });
}

export function stopProcess(id: ProcessId): void {
  api.stopProcess(id).catch(failed("Couldn't stop the process"));
}

/** Returns a function that types into a running process's terminal, in order. */
export function typeInto(id: ProcessId): (text: string) => void {
  // One toast however many keys fail, e.g. while the process is ending.
  return inputQueue(
    (text) => api.writeProcessInput(id, text),
    (err) => toast.error("Couldn't send the input", { id: `input:${id}`, description: String(err) }),
  );
}

/** Makes a running process's terminal the size of its view. */
export function resizeTerminal(id: ProcessId, size: TerminalSize): void {
  // Failing only means it ended meanwhile; its status says so.
  api.resizeProcess(id, size.cols, size.rows).catch(() => {});
}

/**
 * Opens a new terminal: the user's own shell in a thread's folder, the active thread's unless
 * given. Terminals belong to a thread (its processes, its worktree), so there's none without one.
 * On someone else's computer, only those allowed a shell there get one.
 */
export function openTerminal(threadId: AgentId | null = activeThreadId()): void {
  if (!threadId) {
    toast("Open a thread to start a terminal in its folder");
    return;
  }
  const projectId = useAgents.getState().agents[threadId]?.info.projectId;
  if (projectId && !mayOpenTerminalNow(projectId)) {
    toast("Only the host's owner opens terminals in this project");
    return;
  }
  openPanel({ kind: "terminal", agentId: threadId }, { keep: true });
}

/** Lets the thread's agents read the user's terminal and, asking each time, type into it; or stops. */
export function shareTerminal(id: ProcessId, shared: boolean): void {
  api.shareTerminal(id, shared).catch(failed(shared ? "Couldn't share the terminal" : "Couldn't stop sharing the terminal"));
}

const shells = new Map<string, Promise<ProcessInfo>>();

/** Starts the shell a terminal panel shows; asking again for the same panel gets the same shell. */
export function shellFor(panelId: string, threadId: AgentId): Promise<ProcessInfo> {
  let shell = shells.get(panelId);
  if (!shell) {
    shell = api.openTerminal(threadId);
    shells.set(panelId, shell);
    shell.catch(() => shells.delete(panelId));
  }
  return shell;
}

/** ⌘-click opens it in the system browser, whatever the setting. */
export function openPort(port: number, options: { metaKey?: boolean } = {}): void {
  openLink(portUrl(port), options);
}

/** Opens a process's output as a terminal tab. */
export function openProcess(process: ProcessInfo, options: { keep?: boolean } = {}): void {
  openPanel({ kind: "process", processId: process.id }, { keep: options.keep, title: processLabel(process, 40) });
}

/** Shows the Processes panel, following the active thread. */
export function openProcesses(): void {
  openPanel({ kind: "processes" });
}
