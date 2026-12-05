// What the user does with a process. Failures surface as toasts.
import { toast } from "sonner";
import { api } from "@/lib/api";
import type { ProcessId, ProcessInfo } from "@/lib/protocol";
import { openExternal } from "@/features/widgets/actions";
import { openPanel } from "@/features/workspace/open";
import { portUrl, shortCommand } from "./processes";

function failed(what: string) {
  return (err: unknown) => toast.error(what, { description: String(err) });
}

export function stopProcess(id: ProcessId): void {
  api.stopProcess(id).catch(failed("Couldn't stop the process"));
}

/** Writes a line to a running background process's stdin. */
export function sendInput(id: ProcessId, line: string): void {
  api.writeProcessInput(id, `${line}\n`).catch(failed("Couldn't send the input"));
}

export function openPort(port: number): void {
  openExternal(portUrl(port));
}

/** Opens a process's output as a terminal tab. */
export function openProcess(process: ProcessInfo, options: { keep?: boolean } = {}): void {
  openPanel({ kind: "process", processId: process.id }, { keep: options.keep, title: shortCommand(process.command, 40) });
}

/** Shows the Processes panel, following the active thread. */
export function openProcesses(): void {
  openPanel({ kind: "processes" });
}
