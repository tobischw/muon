// Running a contributed command from ⌘K or the composer. Shell commands go through the engine;
// prompts go to the active thread or start one; panels and code commands go to the frame host.
import { toast } from "sonner";
import { create } from "zustand";
import { api } from "@/lib/api";
import type { AgentId, CommandContribution, ExtensionCommandOutput } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { useDrafts } from "@/features/chat/drafts-store";
import { activeThreadId, openAgent, openProjectThread } from "@/features/workspace/open";
import { runCodeCommand } from "../host/frames";
import { openExtensionPanel } from "../host/open-panel";
import { errorMessage, useExtensions } from "../store";

interface CommandDialogsStore {
  /** A shell command waiting for the user's go-ahead. */
  confirm: { title: string; command: string; answer: (run: boolean) => void } | null;
  /** The output of the last command the user asked to see. */
  output: { title: string; result: ExtensionCommandOutput } | null;
}

export const useCommandDialogs = create<CommandDialogsStore>(() => ({ confirm: null, output: null }));

function confirmRun(title: string, command: string): Promise<boolean> {
  return new Promise((resolve) => {
    useCommandDialogs.setState({
      confirm: {
        title,
        command,
        answer: (run) => {
          useCommandDialogs.setState({ confirm: null });
          resolve(run);
        },
      },
    });
  });
}

/** The command's own id, as the engine wants it: "acme.web-kit.audit" → "audit". */
export function localCommandId(command: Pick<CommandContribution, "id" | "extensionId">): string {
  return command.id.startsWith(`${command.extensionId}.`) ? command.id.slice(command.extensionId.length + 1) : command.id;
}

/** "<Category>: <Title>", as ⌘K lists it. */
export function commandLabel(command: Pick<CommandContribution, "category" | "title">): string {
  return command.category ? `${command.category}: ${command.title}` : command.title;
}

/** The last non-empty line of a command's output, for its toast. */
export function lastLine(output: string): string {
  return output.trimEnd().split("\n").at(-1)?.trim() ?? "";
}

/**
 * Runs a command. With `forAgent` (a task-list action), a panel opens with `params: { agentId }`
 * and a code command gets `args: { agentId }`.
 */
export async function runCommand(command: CommandContribution, forAgent?: AgentId): Promise<void> {
  const { action } = command;
  const target = forAgent ? { agentId: forAgent } : undefined;
  switch (action.kind) {
    case "shell":
      if (action.confirm && !(await confirmRun(command.title, action.command))) return;
      return runShell(command);
    case "prompt":
      return runPrompt(command, action.text, action.send);
    case "panel":
      return openExtensionPanel(command.extensionId, action.panel, target);
    case "code":
      try {
        await runCodeCommand(command.extensionId, action.name, target ?? null);
      } catch (err) {
        toast.error(`${command.title} failed`, { description: errorMessage(err) });
      }
      return;
  }
}

async function runShell(command: CommandContribution): Promise<void> {
  const showOutput = (result: ExtensionCommandOutput) => ({
    label: "Show output",
    onClick: () => useCommandDialogs.setState({ output: { title: command.title, result } }),
  });
  try {
    const result = await api.extensionRunCommand(command.extensionId, localCommandId(command), activeThreadId(), useExtensions.getState().projectId);
    if (result.exitCode === 0) {
      toast.success(command.title, { description: lastLine(result.output) || undefined, action: showOutput(result) });
    } else {
      const why = result.timedOut ? "timed out" : result.exitCode === null ? "was stopped" : `failed with exit code ${result.exitCode}`;
      toast.error(`${command.title} ${why}`, { description: lastLine(result.output) || undefined, action: showOutput(result) });
    }
  } catch (err) {
    toast.error(`Couldn't run ${command.title}`, { description: errorMessage(err) });
  }
}

/**
 * Puts the text in the active thread's composer to edit first, or sends it: to the active thread,
 * or to a new thread in the project when none is active. Then shows the thread it went to.
 */
async function runPrompt(command: CommandContribution, text: string, send: boolean): Promise<void> {
  const threadId = activeThreadId();
  if (!send) {
    if (threadId) useDrafts.getState().restore(threadId, text);
    else toast(`Open a thread to use ${command.title}`);
    return;
  }
  const { projectId } = useExtensions.getState();
  try {
    const sentTo = await api.extensionRunPrompt(command.extensionId, localCommandId(command), threadId, projectId);
    if (useAgents.getState().agents[sentTo]) openAgent(sentTo);
    else if (projectId) openProjectThread(projectId, sentTo);
  } catch (err) {
    toast.error(`Couldn't send ${command.title}`, { description: errorMessage(err) });
  }
}
