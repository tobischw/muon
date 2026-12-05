// The project overview's MCP servers and hook files: labels, order and when to refetch. Pure.
import type { EngineEvent, HookContribution, McpServerDetail, McpServerState, McpServerStatus, ProjectHookFileStatus, ProjectId } from "@/lib/protocol";

/** A project server's or hook file's approval. */
export type Decision = "pending" | "approved" | "denied";

/** How a server's state reads at a glance; only `ok`, `attention` and `failed` get a status color. */
export type ServerTone = "ok" | "attention" | "failed" | "off";

export function serverTone(state: McpServerState): ServerTone {
  switch (state.kind) {
    case "running":
      return "ok";
    case "needsApproval":
      return "attention";
    case "invalid":
    case "failed":
      return "failed";
    case "stopped":
    case "denied":
      return "off";
  }
}

export function serverStateLabel(state: McpServerState): string {
  switch (state.kind) {
    case "needsApproval":
      return "Needs approval";
    case "denied":
      return "Denied";
    case "invalid":
      return "Can't start";
    case "stopped":
      return "Starts when needed";
    case "running":
      return `Running · ${state.tools.length === 1 ? "1 tool" : `${state.tools.length} tools`}`;
    case "failed":
      return "Failed";
  }
}

/** Servers and files waiting for approval first; otherwise the engine's order. */
export function pendingFirst<T>(items: readonly T[], isPending: (item: T) => boolean): T[] {
  return [...(items ?? [])].sort((a, b) => Number(isPending(b)) - Number(isPending(a)));
}

export const serverIsPending = (server: McpServerStatus): boolean => server.state.kind === "needsApproval";
export const hookFileIsPending = (file: ProjectHookFileStatus): boolean => file.state === "needsApproval";

/**
 * Which approval a project server holds, for its Approve/Deny buttons; null for an extension's,
 * which was consented to at install.
 */
export function serverDecision(server: McpServerStatus): Decision | null {
  if (server.extensionId !== null) return null;
  if (server.state.kind === "needsApproval") return "pending";
  return server.state.kind === "denied" ? "denied" : "approved";
}

/** What a project server's approval covers besides its target, Muon's own keys first. */
export function approvalDetails(server: McpServerStatus): McpServerDetail[] {
  // An engine from before `details` existed sends none; the UI can reload ahead of the engine.
  return [...(server.details ?? [])].sort((a, b) => Number(b.warning) - Number(a.warning));
}

export function hookFileDecision(file: ProjectHookFileStatus): Decision {
  return file.state === "needsApproval" ? "pending" : file.state;
}

/** "PreToolUse · bash", or the event alone when it matches every tool. */
export function hookTrigger(hook: Pick<HookContribution, "event" | "matcher">): string {
  return hook.matcher && hook.matcher !== "*" ? `${hook.event} · ${hook.matcher}` : hook.event;
}

/** Whether an engine event can change `projectId`'s server list. */
export function changesServers(event: EngineEvent, projectId: ProjectId): boolean {
  return (event.type === "mcpServersChanged" && event.projectId === projectId) || event.type === "extensionsChanged";
}
